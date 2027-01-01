//! The chosen quote, or the new one being typed.

use super::{can, reload};
use crate::State;
use crate::files::{self, After};
use crate::backend::{self, Ask, Part};
use crate::mailto::{self, Recipient};
use crate::theme::*;
use crate::widgets::{card, checkbox, field, grid, input_box, pick, right};
use rune::{El, ScrollSpec, TextEdit, Tx, auto_grow, col, row, text_input};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct LineForm {
    pub kind: String,
    pub item_id: Option<i64>,
    pub description: String,
    pub quantity: String,
    pub unit_price: String,
    pub taxable: bool,
}

#[derive(Deserialize, Clone)]
pub struct Form {
    pub id: Option<i64>,
    pub client_id: i64,
    pub contact_id: Option<i64>,
    pub title: String,
    pub valid_until: String,
    pub notes: String,
    pub lines: Vec<LineForm>,
}

#[derive(Deserialize, Clone)]
pub struct LineRecord {
    pub id: i64,
    pub kind: String,
    pub description: String,
}

#[derive(Deserialize, Clone)]
pub struct VersionLine {
    pub line: LineRecord,
    pub kind_label: String,
    pub quantity: String,
    pub price: String,
    pub amount: String,
    pub tax: String,
    pub used: String,
}

#[derive(Deserialize, Clone)]
pub struct Version {
    pub id: i64,
    pub version: i64,
    pub reference: String,
    pub state: String,
    pub state_label: String,
    pub valid_until: String,
    pub notes: String,
    pub lines: Vec<VersionLine>,
    pub one_off: String,
    pub one_off_tax: String,
    pub monthly: String,
    pub monthly_tax: String,
    pub margin: String,
    pub tax_label: String,
    pub sent: String,
    pub answer: String,
}

#[derive(Deserialize, Clone)]
pub struct Link {
    pub target: String,
    pub id: i64,
    pub label: String,
    pub may_undo: bool,
}

/// One quote as `quote` answers it.
#[derive(Deserialize, Clone)]
pub struct View {
    pub id: i64,
    pub client_id: i64,
    pub client: String,
    pub reference: String,
    pub state: String,
    pub state_label: String,
    pub form: Form,
    pub versions: Vec<Version>,
    pub may_edit: bool,
    pub may_send: bool,
    pub may_answer: bool,
    pub may_new_version: bool,
    pub may_discard: bool,
    pub links: Vec<Link>,
    pub may_convert: Vec<String>,
    pub quoted: String,
    pub billed: String,
    pub billed_parts: String,
}

#[derive(Deserialize, Clone)]
pub struct Pick {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub price: String,
    pub price_input: String,
    pub taxable: bool,
}

#[derive(Deserialize, Clone)]
pub struct Picks {
    pub items: Vec<Pick>,
    pub valid_days: i64,
}

#[derive(Deserialize, Clone)]
pub struct Contact {
    pub id: i64,
    pub name: String,
}

#[derive(Default)]
pub struct LineDraft {
    kind: String,
    item: Option<i64>,
    description: TextEdit,
    quantity: TextEdit,
    price: TextEdit,
    taxable: bool,
}

/// The newest version as it is being typed.
#[derive(Default)]
pub struct Draft {
    /// Nothing for a new quote.
    pub id: Option<i64>,
    client: i64,
    contact: Option<i64>,
    title: TextEdit,
    valid_until: TextEdit,
    notes: TextEdit,
    lines: Vec<LineDraft>,
}

impl Draft {
    /// See `widgets::carry`. Lines are matched by their place.
    fn carry(&mut self, old: &Draft) {
        use crate::widgets::carry;
        carry(&old.title, &mut self.title);
        carry(&old.valid_until, &mut self.valid_until);
        carry(&old.notes, &mut self.notes);
        for (old, new) in old.lines.iter().zip(&mut self.lines) {
            carry(&old.description, &mut new.description);
            carry(&old.quantity, &mut new.quantity);
            carry(&old.price, &mut new.price);
        }
    }

    fn same(&self, o: &Draft) -> bool {
        (self.client, self.contact, self.lines.len()) == (o.client, o.contact, o.lines.len())
            && [&self.title, &self.valid_until, &self.notes].iter().zip([&o.title, &o.valid_until, &o.notes]).all(|(a, b)| a.text == b.text)
            && self.lines.iter().zip(&o.lines).all(|(a, b)| {
                (&a.kind, a.item, a.taxable, &a.description.text, &a.quantity.text, &a.price.text) == (&b.kind, b.item, b.taxable, &b.description.text, &b.quantity.text, &b.price.text)
            })
    }
}

/// Something in the draft has been typed or chosen and not saved.
pub fn unsaved(p: &Page) -> bool {
    p.draft.as_ref().is_some_and(|d| p.view.as_ref().is_none_or(|v| !d.same(&draft_of(&v.form))))
}

#[derive(Default)]
pub struct Page {
    pub view: Option<View>,
    pub draft: Option<Draft>,
    picks: Option<Picks>,
    contacts: Vec<Contact>,
    to: mailto::To,
    person: TextEdit,
    answer_note: TextEdit,
    start_on: TextEdit,
    taken: Vec<i64>,
    billing: Option<&'static str>,
}

const KINDS: [(&str, &str, &str); 4] = [("product", "Product", "Add product"), ("labour", "Labour", "Add labour"), ("service", "Service (monthly)", "Add service"), ("custom", "Other", "Add other")];

fn blank(kind: &str) -> LineDraft {
    LineDraft { kind: kind.to_string(), quantity: TextEdit::new("1".to_string()), ..Default::default() }
}

fn draft_of(f: &Form) -> Draft {
    let text = |s: &str| TextEdit::new(s.to_string());
    Draft {
        id: f.id,
        client: f.client_id,
        contact: f.contact_id,
        title: text(&f.title),
        valid_until: text(&f.valid_until),
        notes: text(&f.notes),
        lines: f.lines.iter().map(|l| LineDraft { kind: l.kind.clone(), item: l.item_id, description: text(&l.description), quantity: text(&l.quantity), price: text(&l.unit_price), taxable: l.taxable }).collect(),
    }
}

fn part<T: DeserializeOwned>(cmd: &'static str, args: Value, put: impl FnOnce(&mut Page, T) + Send + 'static) -> Part<Page> {
    backend::part(cmd, args, put)
}

fn shown(p: &mut Page, v: View) {
    let mut draft = draft_of(&v.form);
    if let Some(old) = p.draft.as_ref().filter(|old| old.id == draft.id) {
        draft.carry(old);
    }
    p.draft = Some(draft);
    p.view = Some(v);
}

pub fn picks(s: &mut State) {
    s.ask("quote_picks", json!({}), |s, v: Picks| s.quotes.page.picks = Some(v));
}

fn contacts(s: &mut State, client: i64) {
    if !can(s, "clients.view") {
        return;
    }
    s.ask("contacts", json!({ "clientId": client }), move |s, v: Vec<Contact>| {
        if s.quotes.page.draft.as_ref().is_some_and(|d| d.client == client) {
            s.quotes.page.contacts = v;
        }
    });
}

/// Reads the chosen quote. A new one being typed is left alone.
pub fn read(s: &mut State) {
    let Some(id) = s.quotes.selected else {
        if s.quotes.page.draft.as_ref().is_none_or(|d| d.id.is_some()) {
            (s.quotes.page.view, s.quotes.page.draft) = (None, None);
        }
        return;
    };
    if s.quotes.page.view.as_ref().is_some_and(|v| v.id != id) || s.quotes.page.view.is_none() {
        let p = &mut s.quotes.page;
        (p.view, p.draft, p.billing) = (None, None, None);
        (p.person, p.answer_note, p.start_on) = Default::default();
        p.taken.clear();
        p.contacts.clear();
        p.to = mailto::To::default();
    }
    let asked_unsaved = unsaved(&s.quotes.page);
    s.ask("quote", json!({ "id": id }), move |s, v: View| {
        if s.quotes.selected == Some(id) {
            // Typing begun while this was on its way is left as it is.
            if !asked_unsaved && unsaved(&s.quotes.page) {
                s.quotes.page.view = Some(v);
                return;
            }
            let client = v.client_id;
            shown(&mut s.quotes.page, v);
            contacts(s, client);
            if can(s, "quotes.edit") {
                s.ask("quote_recipients", json!({ "id": id }), move |s, v: Vec<Recipient>| {
                    if s.quotes.selected == Some(id) {
                        s.quotes.page.to.offer(v);
                    }
                });
            }
        }
    });
}

pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    let id = s.quotes.selected.ok_or("there is no such quote")?;
    let page = &mut s.quotes.page;
    ask.fill(page, vec![part("quote_picks", json!({}), |p, v| p.picks = Some(v)), part("quote", json!({ "id": id }), shown)])?;
    let client = page.view.as_ref().map_or(0, |v| v.client_id);
    ask.fill(page, vec![
        part("contacts", json!({ "clientId": client }), |p, v| p.contacts = v),
        part("quote_recipients", json!({ "id": id }), |p, v| p.to.offer(v)),
    ])
}

pub fn new(s: &mut State, tx: &mut Tx) {
    empty_draft(s);
    tx.focus_when_shown("qt-title", false);
}

/// An empty draft for the filtered client, else the first one.
pub fn empty_draft(s: &mut State) {
    let v = &mut s.quotes;
    let client = v.client.or(v.clients.first().map(|c| c.id)).unwrap_or(0);
    v.selected = None;
    let picks = v.page.picks.take();
    v.page = Page { picks, draft: Some(Draft { client, lines: vec![blank("product")], ..Default::default() }), ..Default::default() };
    s.error = None;
    s.note = None;
    contacts(s, client);
}

/// Sends a change and, once it is accepted, says so and reads the list and the quote again.
fn act(s: &mut State, cmd: &'static str, args: Value, said: impl FnOnce(&Value) -> String + Send + 'static, done: impl FnOnce(&mut State, Value) + Send + 'static) {
    s.change(cmd, args, move |s, answer: Value| {
        s.note = Some(said(&answer));
        done(s, answer);
        reload(s);
    });
}

fn sentence(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

pub fn save(s: &mut State) {
    let Some(d) = &s.quotes.page.draft else { return };
    if !(d.id.is_none() && can(s, "quotes.create") || s.quotes.page.view.as_ref().is_some_and(|v| v.may_edit)) {
        return;
    }
    let lines: Vec<Value> = d.lines.iter().map(|l| json!({ "kind": l.kind, "item_id": l.item, "description": l.description.text, "quantity": l.quantity.text, "unit_price": l.price.text, "taxable": l.taxable })).collect();
    let form = json!({ "id": d.id, "client_id": d.client, "contact_id": d.contact, "title": d.title.text, "valid_until": d.valid_until.text, "notes": d.notes.text, "lines": lines });
    let said = if d.id.is_some() { "Quote saved." } else { "Quote added." };
    act(s, "save_quote", json!({ "form": form }), move |_| said.to_string(), |s, id| {
        s.quotes.selected = id.as_i64();
        // Read it as the server keeps it.
        s.quotes.page.view = None;
    });
}

fn discard(s: &mut State) {
    let Some(id) = s.quotes.selected else { return };
    act(s, "discard_quote_draft", json!({ "id": id }), |gone| {
        if gone.as_bool() == Some(true) { "The draft quote was thrown away." } else { "The draft version was thrown away." }.to_string()
    }, |s, gone| {
        if gone.as_bool() == Some(true) {
            s.quotes.selected = None;
            (s.quotes.page.view, s.quotes.page.draft) = (None, None);
        }
    });
}

fn mark_sent(s: &mut State) {
    let Some(id) = s.quotes.selected else { return };
    act(s, "send_quote", json!({ "id": id, "to": "" }), sentence, |_, _| {});
}

/// Sends the newest version with its PDF. With no address the server would only mark it sent,
/// which is the other button.
fn email(s: &mut State) {
    let Some(id) = s.quotes.selected else { return };
    let Some(to) = s.quotes.page.to.typed() else {
        s.note = None;
        s.error = Some("Type the email address to send the quote to.".to_string());
        return;
    };
    act(s, "send_quote", json!({ "id": id, "to": to }), sentence, |_, _| {});
}

fn answer(s: &mut State, accepted: bool) {
    let Some(id) = s.quotes.selected else { return };
    let p = &s.quotes.page;
    let args = json!({ "id": id, "accepted": accepted, "clientPerson": p.person.text, "note": p.answer_note.text });
    act(s, "record_quote_answer", args, sentence, |s, _| (s.quotes.page.person, s.quotes.page.answer_note) = Default::default());
}

fn new_version(s: &mut State) {
    let Some(id) = s.quotes.selected else { return };
    act(s, "new_quote_version", json!({ "id": id }), |n| format!("Version {n} is a draft with the same lines. Change it, then send it."), |_, _| {});
}

fn convert(s: &mut State, target: &'static str) {
    let Some(id) = s.quotes.selected else { return };
    let p = &s.quotes.page;
    let (start, lines, billing, said) = match target {
        "project" => ("".to_string(), p.taken.clone(), p.billing.unwrap_or("fixed_fee"), "The chosen lines are now a project, billed through the project only."),
        "invoice" => ("".to_string(), p.taken.clone(), "", "A draft invoice of its own was made for those lines."),
        _ => (p.start_on.text.clone(), Vec::new(), "", "The services are now a contract."),
    };
    let args = json!({ "id": id, "target": target, "startOn": start, "lineIds": lines, "billing": billing });
    act(s, "convert_quote", args, move |_| said.to_string(), |s, _| s.quotes.page.taken.clear());
}

fn line_mut(s: &mut State, i: usize) -> Option<&mut LineDraft> {
    s.quotes.page.draft.as_mut()?.lines.get_mut(i)
}

/// A box in line `i`.
fn box_of(edit: &TextEdit, key: String, label: String, hint: &str, p: &Pal, at: impl Fn(&mut LineDraft) -> &mut TextEdit + Clone + 'static) -> El {
    let i: usize = key.rsplit('-').next().and_then(|n| n.parse().ok()).unwrap_or(0);
    let input = text_input(edit, BODY).key(key).label(label).color(p.ink).placeholder(hint.to_string(), p.muted).single_line()
        .on_edit_opt(move |s: &mut State| line_mut(s, i).map(&at))
        .on_submit(|s: &mut State, _: &mut Tx| save(s));
    input_box(input, p)
}

const COLUMNS: [(&str, f32); 7] = [("Kind", 108.0), ("Item", 170.0), ("Description", 0.0), ("Qty / hours", 62.0), ("Price", 80.0), ("Tax", 20.0), ("", 60.0)];

fn edit_lines(s: &State, d: &Draft, p: &Pal, layer: &mut Vec<El>) -> El {
    let empty = Vec::new();
    let items = s.quotes.page.picks.as_ref().map_or(&empty, |x| &x.items);
    let rows = d.lines.iter().enumerate().map(|(i, l)| {
        let n = i + 1;
        let current = KINDS.iter().find(|k| k.0 == l.kind).map(|k| k.1).unwrap_or_default().to_string();
        let kind = pick(s, layer, format!("qt-kind-{i}"), &format!("Line {n} kind"), current, KINDS.iter().map(|k| (k.1.to_string(), k.0)).collect(), p, move |s, kind: &str| {
            if let Some(l) = line_mut(s, i) {
                let quantity = std::mem::take(&mut l.quantity);
                *l = LineDraft { quantity, ..blank(kind) };
            }
        });
        let item = if l.kind == "custom" {
            t("Typed", BODY, p.muted)
        } else {
            let of_kind: Vec<&Pick> = items.iter().filter(|x| x.kind == l.kind).collect();
            let current = of_kind.iter().find(|x| Some(x.id) == l.item).map_or("Choose...".to_string(), |x| x.name.clone());
            let options = of_kind.iter().map(|x| (format!("{} ({})", x.name, x.price), (x.id, x.price_input.clone(), x.taxable))).collect();
            pick(s, layer, format!("qt-item-{i}"), &format!("Line {n} item"), current, options, p, move |s, (id, price, taxable): (i64, String, bool)| {
                if let Some(l) = line_mut(s, i) {
                    (l.item, l.price, l.taxable) = (Some(id), TextEdit::new(price), taxable);
                }
            })
        };
        let hint = if l.kind == "custom" { "Describe the line" } else { "The item's name" };
        let cells = vec![
            kind,
            item,
            box_of(&l.description, format!("qt-description-{i}"), format!("Line {n} description"), hint, p, |l| &mut l.description),
            box_of(&l.quantity, format!("qt-quantity-{i}"), format!("Line {n} quantity"), "1", p, |l| &mut l.quantity),
            box_of(&l.price, format!("qt-price-{i}"), format!("Line {n} price"), "Catalog", p, |l| &mut l.price),
            checkbox(format!("qt-taxable-{i}"), &format!("Line {n} taxable"), "", l.taxable, p, move |s| {
                if let Some(l) = line_mut(s, i) {
                    l.taxable = !l.taxable;
                }
            }),
            button(format!("qt-remove-{i}"), "Remove", false, p).h(28.0).label(format!("Remove line {n}")).on_press(move |s: &mut State| {
                if let Some(d) = &mut s.quotes.page.draft
                    && i < d.lines.len()
                {
                    d.lines.remove(i);
                }
            }),
        ];
        (format!("qt-line-{i}"), cells)
    }).collect();
    let none = d.lines.is_empty().then(|| t("No lines yet.", BODY, p.muted).key("none"));
    col().key("lines").w_full().gap(4.0).child(grid(&COLUMNS, rows, p)).children(none)
}

fn read_lines(v: &Version, p: &Pal) -> El {
    let rows = v.lines.iter().map(|l| {
        let word = |x: &str| t(x, BODY, p.ink).wrap();
        (format!("line-{}", l.line.id), vec![word(&l.kind_label), word(&l.line.description), right(word(&l.quantity)), right(word(&l.price)), right(word(&l.amount)), right(word(&l.tax))])
    }).collect();
    col().key("lines-read").w_full().gap(6.0)
        .child(grid(&[("Kind", 110.0), ("Description", 0.0), (">Qty / hours", 80.0), (">Price", 90.0), (">Amount", 90.0), (">Tax", 70.0)], rows, p))
        .children((!v.notes.is_empty()).then(|| t(format!("Notes: {}", v.notes), BODY, p.ink).key("notes").wrap()))
}

fn heading(label: &str, p: &Pal) -> El {
    row().w(70.0).min_w(70.0).child(t(label, BODY, p.muted))
}

fn form(s: &State, d: &Draft, editable: bool, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.quotes.page;
    let name = page.view.as_ref().filter(|_| d.id.is_some()).map(|v| v.client.clone())
        .or_else(|| s.quotes.clients.iter().find(|c| c.id == d.client).map(|c| c.name.clone())).unwrap_or_default();
    // A quote never moves to another client.
    let client = if d.id.is_none() {
        let options = s.quotes.clients.iter().map(|c| (c.name.clone(), c.id)).collect();
        pick(s, layer, "qt-client", "Quote client", name, options, p, |s, id| {
            if let Some(d) = &mut s.quotes.page.draft {
                (d.client, d.contact) = (id, None);
            }
            s.quotes.page.contacts.clear();
            contacts(s, id);
        })
    } else {
        row().h(28.0).items_center().child(cut(name, BODY, p.ink))
    };
    let chosen = page.contacts.iter().find(|c| Some(c.id) == d.contact).map_or("No contact".to_string(), |c| c.name.clone());
    let line = || row().w_full().gap(8.0).items_center();
    if !editable {
        return col().key("form-read").w_full().gap(4.0)
            .child(line().key("l1").child(heading("Contact", p)).child(t(chosen, BODY, p.ink)))
            .child(line().key("l2").child(heading("Valid until", p)).child(t(d.valid_until.text.clone(), BODY, p.ink)))
            .child(line().key("l3").child(heading("Title", p)).child(cut(d.title.text.clone(), STRONG, p.ink)));
    }
    let mut options = vec![("No contact".to_string(), None)];
    options.extend(page.contacts.iter().map(|c| (c.name.clone(), Some(c.id))));
    let contact = pick(s, layer, "qt-contact", "Quote contact", chosen, options, p, |s, v| {
        if let Some(d) = &mut s.quotes.page.draft {
            d.contact = v;
        }
    });
    let days = page.picks.as_ref().filter(|_| d.id.is_none()).map(|x| format!("Blank: {} days from today", x.valid_days));
    col().key("form").w_full().gap(8.0)
        .child(line().key("l1").child(heading("Client", p)).child(client.w(250.0)).child(t("Contact", BODY, p.muted)).child(contact.w(200.0)))
        .child(line().key("l2").child(heading("Valid until", p))
            .child(crate::picker::beside(field(&d.valid_until, "qt-valid", "Valid until", "2027-01-31", p, |s: &mut State| &mut s.quotes.page.draft.get_or_insert_default().valid_until, save).w(120.0), "qt-valid", &d.valid_until.text, p, |s: &mut State| &mut s.quotes.page.draft.get_or_insert_default().valid_until))
            .children(days.map(|x| t(x, BODY, p.muted))))
        .child(line().key("l3").child(heading("Title", p))
            .child(field(&d.title, "qt-title", "Quote title", "What the quote is for", p, |s: &mut State| &mut s.quotes.page.draft.get_or_insert_default().title, save).w(0.0).grow(1.0).shrink()))
}

fn editing(s: &State, d: &Draft, p: &Pal) -> El {
    let add = KINDS.iter().map(|k| {
        let kind = k.0;
        button(format!("qt-add-{kind}"), k.2, false, p).h(28.0).on_press(move |s: &mut State| {
            if let Some(d) = &mut s.quotes.page.draft {
                d.lines.push(blank(kind));
            }
        })
    });
    let discard_button = s.quotes.page.view.as_ref().filter(|v| v.may_discard && can(s, "quotes.delete")).map(|v| {
        let label = if v.versions.len() > 1 { "Throw away this draft version" } else { "Throw away draft" };
        button("qt-discard", label, false, p).h(28.0).on_press(discard)
    });
    let notes = text_input(&d.notes, BODY).key("qt-notes").label("Quote notes".to_string()).color(p.ink)
        .placeholder("Printed on the quote (delivery, terms)".to_string(), p.muted).w_full().min_h(48.0).return_inserts_newline(true)
        .on_edit(|s: &mut State| &mut s.quotes.page.draft.get_or_insert_default().notes)
        .on_submit(|s: &mut State, _: &mut Tx| save(s));
    col().key("editing").w_full().gap(8.0)
        .child(row().w_full().gap(8.0).child(heading("Notes", p))
            .child(col().w(0.0).grow(1.0).shrink().px(8.0).py(6.0).radius(5.0).fill(p.bg).border(1.0, p.line).child(auto_grow(notes, 2, 6))))
        .child(row().key("adds").w_full().gap(8.0).items_center().flex_wrap()
            .children(add)
            .child(button("qt-save", if d.id.is_some() { "Save quote" } else { "Add quote" }, true, p).h(28.0).on_press(save))
            .children(discard_button))
        .child(t("Saving keeps the draft; nothing is sent to the client.", BODY, p.muted))
}

fn totals(v: &View, n: &Version, p: &Pal) -> El {
    let sum = |label: &str, value: &str, tax: Option<&str>| {
        row().key(format!("sum-{label}")).gap(4.0).child(t(label, BODY, p.muted)).child(t(value, STRONG, p.ink)).children(tax.map(|x| t(format!("+ tax {x}"), BODY, p.ink)))
    };
    let saved = v.may_edit.then(|| t("Totals as last saved.", BODY, p.muted));
    row().key("totals").w_full().px(10.0).py(6.0).gap(20.0).flex_wrap().radius(6.0).fill(p.panel).border(1.0, p.line)
        .child(sum("One-off", &n.one_off, Some(&n.one_off_tax)))
        .child(sum("Monthly", &n.monthly, Some(&n.monthly_tax)))
        .child(sum("Margin", &n.margin, None))
        .child(t(format!("Tax: {}", n.tax_label), BODY, p.muted))
        .children(saved)
}

/// Send, by email or by hand, and the client's answer.
fn state_actions(s: &State, v: &View, p: &Pal, layer: &mut Vec<El>) -> Vec<El> {
    let page = &s.quotes.page;
    let edit = can(s, "quotes.edit");
    let mut out = Vec::new();
    if edit && v.may_send {
        let draft = v.state == "draft";
        let to = mailto::line(s, layer, "quote", &page.to, |s| &mut s.quotes.page.to, p);
        out.push(card("Send", p)
            .child(to)
            .child(row().key("send").w_full().gap(8.0).items_center()
                .child(button("qt-email", if v.state == "sent" { "Email again" } else { "Email the quote" }, true, p).h(28.0).on_press(email))
                .children(draft.then(|| button("qt-mark-sent", "Mark sent", false, p).h(28.0).on_press(mark_sent))))
            .child(t("Sending numbers the quote, freezes this version and attaches its PDF. Mark sent is for one handed over another way.", BODY, p.muted).wrap()));
    }
    if edit && v.may_answer {
        let expired = v.state == "expired";
        out.push(card("Client's answer", p)
            .child(row().key("answer").w_full().gap(8.0).items_center()
                .child(field(&page.person, "qt-person", "Answered by", "Who answered", p, |s: &mut State| &mut s.quotes.page.person, |_| {}).w(180.0))
                .child(field(&page.answer_note, "qt-answer-note", "Answer note", "Note (PO number)", p, |s: &mut State| &mut s.quotes.page.answer_note, |_| {}).w(180.0))
                .children((!expired).then(|| button("qt-accepted", "Accepted", true, p).h(28.0).on_press(|s: &mut State| answer(s, true))))
                .child(button("qt-declined", "Declined", false, p).h(28.0).on_press(|s: &mut State| answer(s, false))))
            .children(expired.then(|| t("Expired: send a new version before it can be accepted.", BODY, p.muted))));
    }
    let again = (edit && v.may_new_version).then(|| button("qt-new-version", "New version", false, p).h(28.0).on_press(new_version));
    let id = v.id;
    let pdf = v.versions.first().filter(|n| n.state != "draft")
        .map(|_| button("qt-pdf", "Save PDF", false, p).h(28.0).on_press(move |s: &mut State| save_pdf(s, id, None, After::Open)));
    if again.is_some() || pdf.is_some() {
        out.push(row().key("versioning").w_full().gap(8.0).children(again).children(pdf));
    }
    out
}

fn accepted(s: &State, v: &View, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    if v.state != "accepted" {
        return None;
    }
    let page = &s.quotes.page;
    let lines = v.versions.first().map(|n| n.lines.as_slice()).unwrap_or_default();
    let rows = lines.iter().map(|l| {
        let id = l.line.id;
        let take = if l.used.is_empty() && l.line.kind != "service" {
            let on = page.taken.contains(&id);
            checkbox(format!("take-{id}"), &format!("Take {}", l.line.description), "", on, p, move |s| {
                let taken = &mut s.quotes.page.taken;
                match taken.iter().position(|x| *x == id) {
                    Some(i) => {
                        taken.remove(i);
                    }
                    None => taken.push(id),
                }
            })
        } else {
            row()
        };
        let went = if !l.used.is_empty() {
            t(l.used.clone(), BODY, p.ink).wrap()
        } else {
            t(if l.line.kind == "service" { "Free for a contract" } else { "Free" }, BODY, p.muted)
        };
        let what = t(format!("{} · {}", l.line.description, l.kind_label), BODY, p.ink).wrap();
        (format!("use-{id}"), vec![take, what, right(t(l.amount.clone(), BODY, p.ink)), went])
    }).collect();
    let mut out = card("Accepted quote", p)
        .child(t("Accepting made nothing to bill. Choose what to make; each line is used once. Ticked lines only; none ticked takes every free one-off line.", BODY, p.muted).wrap())
        .child(grid(&[("", 20.0), ("Line", 0.0), (">Amount", 90.0), ("Went to", 220.0)], rows, p));
    let may = |what: &str, perm: &str| v.may_convert.iter().any(|x| x == what) && can(s, perm);
    let line = |key: &str| row().key(key.to_string()).w_full().gap(8.0).items_center();
    if may("project", "projects.create") {
        let billings = [("Fixed fee from the quote total (before tax)", "fixed_fee"), ("Time and materials (estimates per task)", "time_and_materials")];
        let current = billings.iter().find(|x| x.1 == page.billing.unwrap_or("fixed_fee")).map(|x| x.0).unwrap_or_default().to_string();
        let billing = pick(s, layer, "qt-billing", "Project billing", current, billings.iter().map(|x| (x.0.to_string(), x.1)).collect(), p, |s, v| s.quotes.page.billing = Some(v));
        out = out.child(line("make-project").child(billing.w(300.0)).child(button("qt-project", "Make project", true, p).h(28.0).on_press(|s: &mut State| convert(s, "project"))));
    }
    if may("invoice", "invoices.create") {
        out = out.child(line("make-invoice").child(button("qt-invoice", "Make one-off invoice", false, p).h(28.0).on_press(|s: &mut State| convert(s, "invoice"))));
    }
    if may("contract", "contracts.create") {
        out = out.child(line("make-contract")
            .child(t("Services start", BODY, p.muted))
            .child(crate::picker::beside(field(&page.start_on, "qt-start", "Contract starts", "2027-01-01", p, |s: &mut State| &mut s.quotes.page.start_on, |s| convert(s, "contract")).w(120.0), "qt-start", &page.start_on.text, p, |s: &mut State| &mut s.quotes.page.start_on))
            .child(button("qt-contract", "Make contract", false, p).h(28.0).on_press(|s: &mut State| convert(s, "contract"))));
    }
    let client = v.client_id;
    out = out.children(v.links.iter().map(|k| {
        let (target, id) = (k.target.clone(), k.id);
        let open = button(format!("open-{}-{id}", k.target), "Open", false, p).h(24.0).label(format!("Open {}", k.label)).on_press(move |s: &mut State| match target.as_str() {
            "project" => crate::projects::show(s, id),
            "contract" => crate::contracts::open_on(s, Some(client)),
            _ => crate::invoices::open_on(s, None, "", Some(id)),
        });
        let target = k.target.clone();
        let undo = (k.may_undo && can(s, "quotes.edit")).then(|| {
            button(format!("undo-{}-{id}", k.target), "Undo", false, p).h(24.0).label(format!("Undo {}", k.label)).on_press(move |s: &mut State| {
                let Some(quote) = s.quotes.selected else { return };
                act(s, "undo_quote_conversion", json!({ "id": quote, "target": target, "targetId": id }), |_| "Undone: its lines are free again.".to_string(), |_, _| {});
            })
        });
        line(&format!("link-{}-{id}", k.target)).child(t(k.label.clone(), BODY, p.ink)).child(open).children(undo)
    }));
    if !v.quoted.is_empty() {
        let tail = if v.billed_parts.is_empty() { "; finalized invoices only, a draft bills nothing".to_string() } else { format!("; billed is {}", v.billed_parts) };
        out = out.child(t(format!("Quoted {}, billed {} (both before tax{tail})", v.quoted, v.billed), BODY, p.ink).key("quoted").wrap());
    }
    Some(out)
}

/// Saves a quote's PDF in the documents folder; no version means the newest.
fn save_pdf(s: &mut State, id: i64, version: Option<i64>, after: After) {
    files::save(s, "save_quote_pdf", json!({ "id": id, "version": version }), format!("quote:{id}"), after);
}

fn versions(v: &View, p: &Pal) -> El {
    let id = v.id;
    let rows = v.versions.iter().map(|x| {
        let history = [&x.sent, &x.answer].iter().filter(|y| !y.is_empty()).map(|y| y.as_str()).collect::<Vec<_>>().join(". ");
        let words = [&x.reference, &x.state_label, &x.valid_until, &x.one_off, &x.monthly, &history];
        let mut cells: Vec<El> = words.into_iter().map(|w| t(w.clone(), BODY, p.ink).wrap()).collect();
        let version = x.version;
        cells.push(if x.state == "draft" {
            row()
        } else {
            button(format!("qt-pdf-{version}"), "Save PDF", false, p).h(22.0).label(format!("Save PDF of {}", x.reference)).on_press(move |s: &mut State| save_pdf(s, id, Some(version), After::Nothing))
        });
        (format!("version-{version}"), cells)
    }).collect();
    card("Versions", p).child(grid(&[("Version", 110.0), ("State", 70.0), ("Valid until", 90.0), ("One-off", 80.0), ("Monthly", 80.0), ("History", 0.0), ("", 80.0)], rows, p))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.quotes.page;
    let out = col().key("quote-page").w(0.0).grow(1.0).shrink().h_full();
    let messages = [s.error.as_deref().map(|e| banner(e, true, p)), s.note.as_deref().map(|n| banner(n, false, p))];
    let Some(d) = &page.draft else {
        let said = if s.quotes.selected.is_some() || !s.quotes.loaded { "Loading…" } else { "Choose a quote, or start a new one." };
        return out.child(col().grow(1.0).padding(16.0).child(t(said, BODY, p.muted))).children(messages.into_iter().flatten());
    };
    let v = page.view.as_ref().filter(|_| d.id.is_some());
    let editable = d.id.is_none() || v.is_some_and(|v| v.may_edit);
    let newest = v.and_then(|v| v.versions.first());
    let about = v.map(|v| {
        let sent = newest.filter(|n| !n.sent.is_empty()).map(|n| format!(" · {}", n.sent)).unwrap_or_default();
        format!("{} · {}{sent}", v.client, v.state_label)
    });
    let title = v.map_or("New quote".to_string(), |v| v.reference.clone());
    let head = row().key("quote-head").w_full().h(48.0).min_h(48.0).px(12.0).gap(12.0).items_center().fill(p.panel).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(t(title, TITLE, p.ink))
        .children(about.map(|a| row().key("about").w(0.0).grow(1.0).shrink().child(cut(a, BODY, p.muted))));
    let mut sheet = col().key("sheet").w_full().padding(10.0).gap(8.0).radius(6.0).fill(p.panel).border(1.0, p.line).child(form(s, d, editable, p, layer));
    if editable {
        sheet = sheet.child(edit_lines(s, d, p, layer)).child(editing(s, d, p));
    } else if let Some(n) = newest.filter(|n| n.state != "draft" || v.is_some()) {
        sheet = sheet.child(read_lines(n, p));
    }
    let mut body = col().w_full().padding(12.0).gap(12.0).child(sheet);
    if let Some(v) = v {
        body = body.children(newest.map(|n| totals(v, n, p))).children(state_actions(s, v, p, layer)).children(accepted(s, v, p, layer)).child(versions(v, p));
    }
    out.child(head)
        .child(col().key(format!("quote-scroll-{}", d.id.unwrap_or(0))).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body))
        // Below the page, so a message never moves what was just pressed.
        .children(messages.into_iter().flatten())
        .children(d.id.and_then(|id| files::saved(s, &format!("quote:{id}"), p)))
}
