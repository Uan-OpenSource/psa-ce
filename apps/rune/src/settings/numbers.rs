//! Ticket numbers: the prefix and minimum digits of references, previewed by the server while
//! typing.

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
}

#[derive(Deserialize)]
pub struct View {
    numbering: Numbering,
    next_ref: String,
}

#[derive(Default)]
pub struct Numbers {
    loaded: bool,
    /// The boxes as they were read.
    saved: (String, String),
    prefix: TextEdit,
    digits: TextEdit,
    /// The next reference as stored.
    next: String,
    /// The next reference with what is typed; unset while asking, or when it is refused.
    preview: Option<String>,
}

impl Numbers {
    /// Text that is not a whole number goes as 0 (or a large number), so the server answers in its
    /// own words.
    fn typed(&self) -> Value {
        let text = self.digits.text.trim();
        let digits = if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) { text.parse::<i64>().map_or(99, |n| n.min(99)) } else { 0 };
        json!({ "prefix": self.prefix.text, "digits": digits })
    }
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("numbering", json!({}), |s: &mut Settings, v: View| {
        let f = &mut s.numbers;
        f.loaded = true;
        f.prefix = TextEdit::new(v.numbering.prefix);
        f.digits = TextEdit::new(v.numbering.digits.to_string());
        f.saved = (f.prefix.text.clone(), f.digits.text.clone());
        f.preview = Some(v.next_ref.clone());
        f.next = v.next_ref;
    })]
}

/// Asks what the next reference would be. An answer to older typing is dropped.
fn preview(s: &mut State) {
    let typed = s.settings.numbers.typed();
    s.settings.numbers.preview = None;
    s.error = None;
    s.note = None;
    let asked = typed.clone();
    s.ask("preview_numbering", json!({ "numbering": typed }), move |s, next: String| {
        if s.settings.numbers.typed() == asked {
            s.settings.numbers.preview = Some(next);
            s.error = None;
        }
    });
}

fn submit(s: &mut State) {
    if !may_change(s) || !s.settings.numbers.loaded {
        return;
    }
    let args = json!({ "numbering": s.settings.numbers.typed() });
    s.change("set_numbering", args, |s, _: Value| {
        s.note = Some("Saved. Every reference now uses it.".to_string());
        reload(s);
    });
}

fn input(edit: &TextEdit, key: &'static str, label: &str, p: &Pal, at: fn(&mut State) -> &mut TextEdit) -> El {
    let input = text_input(edit, BODY).key(key).label(label.to_string()).color(p.ink).single_line()
        .on_edit(at)
        .on_input_change(|s: &mut State, _: &mut Tx| preview(s))
        .on_submit(|s: &mut State, _: &mut Tx| submit(s));
    input_box(input, p).key(format!("box-{key}"))
}

pub fn view(s: &State, p: &Pal) -> El {
    let f = &s.settings.numbers;
    let change = may_change(s);
    let out = col().key("numbers").w_full().max_w(720.0).gap(10.0).child(head("Ticket numbers",
        "Choose how ticket references look. The numbers themselves never restart or change; only how they are shown. Search finds a ticket by any form of its number (with or without the prefix and the leading zeros, and the old T-000123 form).", p));
    if !f.loaded {
        return out.child(t("Loading…", BODY, p.muted));
    }
    out.child(card("Ticket references", p)
        .child(labelled("Prefix", locked(input(&f.prefix, "prefix", "Prefix", p, |s| &mut s.settings.numbers.prefix).w(160.0), change), p))
        .child(labelled("Minimum digits", locked(input(&f.digits, "digits", "Minimum digits", p, |s| &mut s.settings.numbers.digits).w(70.0), change), p))
        .child(labelled("Next ticket", t(f.preview.clone().unwrap_or_else(|| "—".to_string()), STRONG, p.ink), p))
        .child(labelled("Next ticket today", t(f.next.clone(), BODY, p.muted), p))
        .child(labelled("", locked(button("save-numbering", "Save numbering", true, p).h(28.0).on_press(submit), change), p)))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let f = &s.settings.numbers;
    f.loaded && (f.prefix.text != f.saved.0 || f.digits.text != f.saved.1)
}
