//! Invoice numbers: invoices, credit notes and quotes each have their own prefix and counter. The
//! server previews the first two while they are typed.

use super::{Settings, head, labelled, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, input_box};
use crate::State;
use rune::{El, TextEdit, Tx, col, text_input};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct Numbering {
    prefix: String,
    digits: i64,
    next: i64,
    #[serde(default)]
    valid_days: i64,
}

#[derive(Deserialize)]
pub struct View {
    numbering: Numbering,
    last_issued: i64,
    #[serde(default)]
    next_ref: String,
    #[serde(default)]
    example: String,
}

const INVOICE: usize = 0;
const CREDIT: usize = 1;
const QUOTE: usize = 2;

struct Kind {
    title: &'static str,
    lower: &'static str,
    preview: &'static str,
    save: &'static str,
    said: &'static str,
}

const KINDS: [Kind; 3] = [
    Kind { title: "Invoice", lower: "invoice", preview: "preview_invoice_numbering", save: "set_invoice_numbering", said: "Saved. The next invoice finalized takes this number." },
    Kind { title: "Credit note", lower: "credit note", preview: "preview_credit_numbering", save: "set_credit_numbering", said: "Saved. The next credit note issued takes this number." },
    Kind { title: "Quote", lower: "quote", preview: "", save: "set_quote_numbering", said: "Saved. The next quote sent takes this number." },
];

#[derive(Default)]
struct Form {
    loaded: bool,
    /// The boxes as they were read.
    saved: [String; 4],
    prefix: TextEdit,
    digits: TextEdit,
    next: TextEdit,
    days: TextEdit,
    preview: Option<String>,
    last: i64,
}

#[derive(Default)]
pub struct InvoiceNumbers {
    forms: [Form; 3],
}

/// Text that is not a whole number goes as 0 (or the most allowed), so the server answers in its
/// own words.
fn whole(edit: &TextEdit, max: i64) -> i64 {
    let text = edit.text.trim();
    if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) { text.parse().map_or(max, |n: i64| n.min(max)) } else { 0 }
}

impl Form {
    fn typed(&self, kind: usize) -> Value {
        let mut v = json!({ "prefix": self.prefix.text, "digits": whole(&self.digits, 99), "next": whole(&self.next, 9_999_999_999) });
        if kind == QUOTE {
            v["valid_days"] = json!(whole(&self.days, 9999));
        }
        v
    }
}

fn load_part(cmd: &'static str, kind: usize) -> Part<Settings> {
    part(cmd, json!({}), move |s: &mut Settings, v: View| {
        let n = v.numbering;
        s.invoice_numbers.forms[kind] = Form {
            loaded: true,
            saved: [n.prefix.clone(), n.digits.to_string(), n.next.to_string(), n.valid_days.to_string()],
            prefix: TextEdit::new(n.prefix),
            digits: TextEdit::new(n.digits.to_string()),
            next: TextEdit::new(n.next.to_string()),
            days: TextEdit::new(n.valid_days.to_string()),
            preview: Some(if kind == QUOTE { v.example } else { v.next_ref }),
            last: v.last_issued,
        };
    })
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![load_part("invoice_numbering", INVOICE), load_part("credit_numbering", CREDIT), load_part("quote_numbering", QUOTE)]
}

/// Asks what the next number would be. An answer to older typing is dropped.
fn preview(s: &mut State, kind: usize) {
    let cmd = KINDS[kind].preview;
    if cmd.is_empty() {
        return;
    }
    let typed = s.settings.invoice_numbers.forms[kind].typed(kind);
    s.settings.invoice_numbers.forms[kind].preview = None;
    s.error = None;
    s.note = None;
    let asked = typed.clone();
    s.ask(cmd, json!({ "numbering": typed }), move |s, next: String| {
        let f = &mut s.settings.invoice_numbers.forms[kind];
        if f.typed(kind) == asked {
            f.preview = Some(next);
            s.error = None;
        }
    });
}

fn submit(s: &mut State, kind: usize) {
    let f = &s.settings.invoice_numbers.forms[kind];
    if !may_change(s) || !f.loaded {
        return;
    }
    let args = json!({ "numbering": f.typed(kind) });
    let said = KINDS[kind].said;
    s.change(KINDS[kind].save, args, move |s, _: Value| {
        s.note = Some(said.to_string());
        reload(s);
    });
}

fn input(edit: &TextEdit, kind: usize, key: &str, label: String, p: &Pal, at: fn(&mut Form) -> &mut TextEdit) -> El {
    let key = format!("{key}-{kind}");
    let input = text_input(edit, BODY).key(key.clone()).label(label).color(p.ink).single_line()
        .on_edit(move |s: &mut State| at(&mut s.settings.invoice_numbers.forms[kind]))
        .on_input_change(move |s: &mut State, _: &mut Tx| preview(s, kind))
        .on_submit(move |s: &mut State, _: &mut Tx| submit(s, kind));
    input_box(input, p).key(format!("box-{key}"))
}

fn form(s: &State, kind: usize, p: &Pal) -> El {
    let f = &s.settings.invoice_numbers.forms[kind];
    let k = &KINDS[kind];
    let change = may_change(s);
    let boxed = |e: El, w: f32| locked(e.w(w), change);
    let last = if f.last > 0 { f.last.to_string() } else { "None yet".to_string() };
    let days = (kind == QUOTE).then(|| labelled("Valid for (days)", boxed(input(&f.days, kind, "days", "Quote valid days".to_string(), p, |f| &mut f.days), 70.0), p));
    let note = if kind == QUOTE {
        "A quote takes its number when it is first sent; later versions keep it (Q-00012 v2)."
    } else {
        "The next number can be set to anything above the last number given, never to a number already used."
    };
    card(&format!("{} numbers", k.title), p)
        .child(labelled("Prefix", boxed(input(&f.prefix, kind, "number-prefix", format!("{} prefix", k.title), p, |f| &mut f.prefix), 140.0), p))
        .child(labelled("Minimum digits", boxed(input(&f.digits, kind, "number-digits", format!("{} minimum digits", k.title), p, |f| &mut f.digits), 70.0), p))
        .child(labelled("Next number", boxed(input(&f.next, kind, "number-next", format!("Next {} number", k.lower), p, |f| &mut f.next), 140.0), p))
        .children(days)
        .child(labelled(&format!("Next {}", k.lower), t(f.preview.clone().unwrap_or_else(|| "—".to_string()), STRONG, p.ink), p))
        .child(labelled("Last number given", t(last, BODY, p.muted), p))
        .child(t(note, BODY, p.muted).wrap())
        .child(labelled("", locked(button(format!("save-numbers-{kind}"), &format!("Save {} numbering", k.lower), true, p).h(28.0).on_press(move |s: &mut State| submit(s, kind)), change), p))
}

pub fn view(s: &State, p: &Pal) -> El {
    let out = col().key("invoice-numbers").w_full().max_w(720.0).gap(10.0).child(head("Invoice numbers",
        "Choose how invoice and credit note numbers look and where they carry on from, for example after moving from another system. A number is given only when an invoice is finalized or a credit note issued. Documents already numbered keep the number they were issued with.", p));
    if s.settings.invoice_numbers.forms.iter().any(|f| !f.loaded) {
        return out.child(t("Loading…", BODY, p.muted));
    }
    out.child(form(s, INVOICE, p)).child(form(s, CREDIT, p)).child(form(s, QUOTE, p))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    s.settings.invoice_numbers.forms.iter().any(|f| f.loaded && [&f.prefix, &f.digits, &f.next, &f.days].map(|e| e.text.as_str()) != f.saved.each_ref().map(String::as_str))
}
