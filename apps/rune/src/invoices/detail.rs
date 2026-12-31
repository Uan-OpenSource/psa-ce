//! The chosen invoice: its facts and lines. A draft takes changes here (line text, new lines,
//! products, pending ticket charges) and is finalized or deleted.

use super::{Row, can, money, reload};
use crate::State;
use crate::files::{self, After};
use crate::backend::{self, Ask, Part};
use crate::theme::*;
use crate::widgets::{card, checkbox, field, grid, input_box, pick, right, table};
use rune::{El, ScrollSpec, TextEdit, Tx, col, row, text_input};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct Parties {
    pub bill_to: String,
}

#[derive(Deserialize, Clone)]
pub struct Invoice {
    pub id: i64,
    pub state: String,
    pub number: Option<String>,
    pub parties: Parties,
}

#[derive(Deserialize, Clone)]
pub struct LineRecord {
    pub id: i64,
    pub description: String,
}

#[derive(Deserialize, Clone)]
pub struct Line {
    pub line: LineRecord,
    pub quantity: String,
    pub unit_price: String,
    pub amount: String,
    pub tax: String,
}

#[derive(Deserialize, Clone)]
pub struct Time {
    pub reference: String,
    pub title: String,
    pub date: String,
    pub hours: String,
}

/// One invoice as `invoice` answers it.
#[derive(Deserialize, Clone)]
pub struct View {
    pub row: Row,
    pub invoice: Invoice,
    pub terms: String,
    pub tax_label: String,
    pub lines: Vec<Line>,
    pub subtotal: String,
    pub tax: String,
    pub total: String,
    pub time: Vec<Time>,
    pub next_number: Option<String>,
    pub reminders: Vec<String>,
    pub product_margin: Option<String>,
    pub quote: Option<String>,
    pub project: Option<String>,
}

#[derive(Deserialize, Clone)]
pub struct ItemRecord {
    pub id: i64,
    pub name: String,
    pub category: String,
    pub unit: String,
    pub retired: bool,
}

#[derive(Deserialize, Clone)]
pub struct Item {
    pub item: ItemRecord,
    pub price_text: String,
    pub price_input: String,
}

impl Item {
    /// Items sold by the unit are products; labour and prepaid hours are not.
    pub fn is_product(&self) -> bool {
        self.item.unit == "each" && self.item.category != "prepay_hours"
    }
}

#[derive(Deserialize, Clone)]
pub struct Items {
    pub items: Vec<Item>,
}

#[derive(Deserialize, Clone)]
pub struct Charge {
    pub id: i64,
    pub ticket: String,
    pub title: String,
    pub status: String,
    pub item: String,
    pub quantity: String,
    pub amount: String,
    pub on: String,
}

#[derive(Deserialize, Clone)]
pub struct Pending {
    pub rows: Vec<Charge>,
    pub total: String,
}

#[derive(Deserialize, Clone)]
pub struct NodeBill {
    pub type_name: String,
    pub assets: i64,
    pub units: i64,
}

#[derive(Deserialize, Clone)]
pub struct NodeBillRow {
    pub bill: NodeBill,
    pub rate_text: String,
    pub amount_text: String,
    pub typed_text: String,
}

#[derive(Deserialize, Clone)]
pub struct NodeNames {
    pub type_name: String,
    pub names: Vec<String>,
}

#[derive(Deserialize, Clone)]
pub struct NodeSkip {
    pub name: String,
    pub type_name: String,
    pub detail: String,
}

#[derive(Deserialize, Clone)]
pub struct NodeChange {
    pub type_name: String,
    pub before: i64,
    pub now: i64,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

#[derive(Deserialize, Clone)]
pub struct NodeMonth {
    pub month_text: String,
    pub line_id: i64,
    pub taken_text: String,
    pub bills: Vec<NodeBillRow>,
    pub total: String,
    pub counted: Vec<NodeNames>,
    pub skipped: Vec<NodeSkip>,
    pub compared_with: String,
    pub changes: Vec<NodeChange>,
}

/// What a draft line's description box holds, and what the server last said it was.
pub struct Description {
    pub line: i64,
    server: String,
    pub edit: TextEdit,
}

/// What has been answered and typed for the chosen invoice.
pub struct Page {
    pub id: i64,
    pub view: Option<View>,
    pub descriptions: Vec<Description>,
    /// Finalize was pressed once and waits for the yes.
    pub confirming: bool,
    pub line_text: TextEdit,
    pub line_amount: TextEdit,
    pub line_taxable: bool,
    pub items: Vec<Item>,
    pub product: Option<i64>,
    pub quantity: TextEdit,
    pub price: TextEdit,
    pub pending: Option<Pending>,
    pub picked: Vec<i64>,
    pub nodes: Vec<NodeMonth>,
    pub money: money::Money,
}

impl Default for Page {
    fn default() -> Page {
        Page {
            id: 0,
            view: None,
            descriptions: Vec::new(),
            confirming: false,
            line_text: TextEdit::default(),
            line_amount: TextEdit::default(),
            line_taxable: true,
            items: Vec::new(),
            product: None,
            quantity: TextEdit::new("1".to_string()),
            price: TextEdit::default(),
            pending: None,
            picked: Vec::new(),
            nodes: Vec::new(),
            money: money::Money::default(),
        }
    }
}

fn shown(p: &mut Page, v: View) {
    let mut before = std::mem::take(&mut p.descriptions);
    p.descriptions = v.lines.iter().map(|l| {
        // What is being typed in a line stays, unless the line itself changed.
        match before.iter().position(|d| d.line == l.line.id && d.server == l.line.description) {
            Some(i) => before.swap_remove(i),
            None => Description { line: l.line.id, server: l.line.description.clone(), edit: TextEdit::new(l.line.description.clone()) },
        }
    }).collect();
    p.view = Some(v);
}

fn part<T: DeserializeOwned>(cmd: &'static str, args: Value, put: impl FnOnce(&mut Page, T) + Send + 'static) -> Part<Page> {
    backend::part(cmd, args, put)
}

/// What this person may see of the invoice itself.
fn parts(s: &State) -> Vec<Part<Page>> {
    let of = || json!({ "invoiceId": s.invoices.page.id });
    let mut out = vec![
        part("invoice", json!({ "id": s.invoices.page.id }), shown),
        part("invoice_nodes", of(), |p, v| p.nodes = v),
    ];
    if can(s, "invoices.edit") {
        out.push(part("pending_charges", of(), |p, v: Pending| {
            p.picked.retain(|id| v.rows.iter().any(|r| r.id == *id));
            p.pending = Some(v);
        }));
        if can(s, "charges.view") {
            out.push(part("charge_items", json!({}), |p, v: Items| p.items = v.items));
        }
    }
    out
}

fn ask(s: &mut State, parts: Vec<Part<Page>>) {
    let id = s.invoices.page.id;
    s.ask_parts(parts, move |s| (s.invoices.page.id == id && s.invoices.selected == Some(id)).then_some(&mut s.invoices.page));
}

/// Reads the chosen invoice. What is showing for the same one stays until the new answers are in.
pub fn read(s: &mut State) {
    let Some(id) = s.invoices.selected else {
        s.invoices.page = Page::default();
        return;
    };
    if s.invoices.page.id != id {
        s.invoices.page = Page { id, ..Page::default() };
    }
    let wanted = parts(s);
    ask(s, wanted);
    let wanted = money::parts(s);
    ask(s, wanted);
}

pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    let id = s.invoices.selected.ok_or("there is no such invoice")?;
    s.invoices.page = Page { id, ..Page::default() };
    let wanted = parts(s);
    ask.fill(&mut s.invoices.page, wanted)?;
    let wanted = money::parts(s);
    ask.fill(&mut s.invoices.page, wanted)
}

/// Sends a change to the chosen invoice and, once it is accepted, says so and reads it again.
pub(super) fn act(s: &mut State, cmd: &'static str, args: Value, said: impl FnOnce(Value) -> String + Send + 'static, done: impl FnOnce(&mut State) + Send + 'static) {
    s.change(cmd, args, move |s, answer: Value| {
        s.note = Some(said(answer));
        done(s);
        reload(s);
    });
}

fn said(text: &'static str) -> impl FnOnce(Value) -> String + Send + 'static {
    move |_| text.to_string()
}

/// Saves a line's description, when it was changed.
fn save_text(s: &mut State, line: i64) {
    let p = &s.invoices.page;
    let Some(d) = p.descriptions.iter().find(|d| d.line == line) else { return };
    if d.edit.text == d.server {
        return;
    }
    let args = json!({ "invoiceId": p.id, "lineId": line, "text": d.edit.text.clone() });
    act(s, "set_invoice_line_text", args, said("Line saved."), |_| {});
}

fn add_line(s: &mut State) {
    let p = &s.invoices.page;
    let args = json!({ "invoiceId": p.id, "description": p.line_text.text.clone(), "amount": p.line_amount.text.clone(), "taxable": p.line_taxable });
    let id = p.id;
    act(s, "add_invoice_line", args, said("Line added."), move |s| {
        if s.invoices.page.id == id {
            (s.invoices.page.line_text, s.invoices.page.line_amount) = Default::default();
        }
    });
}

fn add_product(s: &mut State) {
    let p = &s.invoices.page;
    let args = json!({ "invoiceId": p.id, "itemId": p.product.unwrap_or(0), "quantity": p.quantity.text.clone(), "price": p.price.text.clone() });
    let id = p.id;
    act(s, "add_invoice_product", args, said("Product added."), move |s| {
        if s.invoices.page.id == id {
            s.invoices.page.quantity = TextEdit::new("1".to_string());
            s.invoices.page.price = TextEdit::default();
        }
    });
}

fn add_charges(s: &mut State, ids: Vec<i64>) {
    let text = if ids.len() == 1 { "Charge added.".to_string() } else { format!("{} charges added.", ids.len()) };
    let args = json!({ "invoiceId": s.invoices.page.id, "chargeIds": ids });
    act(s, "add_charges_to_invoice", args, move |_| text, |_| {});
}

fn finalize(s: &mut State) {
    let args = json!({ "invoiceId": s.invoices.page.id });
    act(s, "finalize_invoice", args, |n| format!("Finalized as {}.", n.as_str().unwrap_or_default()), |s| s.invoices.page.confirming = false);
}

fn delete(s: &mut State) {
    let args = json!({ "invoiceId": s.invoices.page.id });
    act(s, "delete_draft", args, said("Draft deleted; what it billed can be billed again."), |s| s.invoices.selected = None);
}

fn facts(v: &View, p: &Pal) -> El {
    let due = if v.row.due.is_empty() { "—" } else { &v.row.due };
    let issued = if v.row.issued.is_empty() { "On finalizing" } else { &v.row.issued };
    let fact = |label: &str, value: String| row().key(format!("fact-{label}")).w_full().gap(8.0).child(row().w(70.0).min_w(70.0).child(t(label, BODY, p.muted))).child(t(value, BODY, p.ink));
    col().key("facts").w_full().gap(2.0)
        .child(fact("Period", v.row.period.clone()))
        .child(fact("Issued", issued.to_string()))
        .child(fact("Due", format!("{due} ({})", v.terms)))
        .child(fact("Tax", v.tax_label.clone()))
}

const COLUMNS: [(&str, f32); 5] = [("Description", 0.0), (">Quantity", 80.0), (">Price", 80.0), (">Amount", 80.0), (">Tax", 60.0)];

fn lines(s: &State, v: &View, edit: bool, p: &Pal) -> El {
    let draft = v.invoice.state == "draft";
    let number = |text: &str| right(t(text, BODY, p.ink));
    let mut columns = COLUMNS.to_vec();
    if draft && edit {
        columns.push(("", 66.0));
    }
    let rows = v.lines.iter().enumerate().map(|(i, l)| {
        let id = l.line.id;
        let description = match s.invoices.page.descriptions.iter().find(|d| d.line == id).filter(|_| draft && edit) {
            Some(d) => {
                let input = text_input(&d.edit, BODY).key(format!("line-text-{id}")).label(format!("Invoice line {} description", i + 1)).color(p.ink).single_line()
                    .on_edit_opt(move |s: &mut State| s.invoices.page.descriptions.iter_mut().find(|d| d.line == id).map(|d| &mut d.edit))
                    .on_submit(move |s: &mut State, _: &mut Tx| save_text(s, id))
                    .on_focus_lost(move |s: &mut State, _: &mut Tx| save_text(s, id));
                input_box(input, p)
            }
            None => t(l.line.description.clone(), BODY, p.ink).wrap(),
        };
        let mut cells = vec![description, number(&l.quantity), number(&l.unit_price), number(&l.amount), number(&l.tax)];
        if draft && edit {
            let invoice = v.invoice.id;
            cells.push(button(format!("remove-{id}"), "Remove", false, p).h(22.0).label(format!("Remove invoice line {}", i + 1)).on_press(move |s: &mut State| {
                act(s, "remove_invoice_line", json!({ "invoiceId": invoice, "lineId": id }), said("Line removed; what it billed can be billed again."), |_| {});
            }));
        }
        (format!("line-{id}"), cells)
    }).collect();
    let total = |label: &str, value: &str, f: rune::TextStyle| {
        row().key(format!("sum-{label}")).w_full().justify_end().gap(12.0).child(t(label, f, p.muted)).child(row().w(90.0).justify_end().child(t(value, f, p.ink)))
    };
    col().key("lines").w_full().gap(3.0)
        .child(grid(&columns, rows, p))
        .child(total("Subtotal", &v.subtotal, BODY))
        .child(total("Tax", &v.tax, BODY))
        .child(total("Total", &v.total, STRONG))
}

fn adding(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.invoices.page;
    let line = row().key("add-line").w_full().gap(8.0).items_center()
        .child(field(&page.line_text, "nl-text", "New line description", "Description", p, |s: &mut State| &mut s.invoices.page.line_text, add_line).w(0.0).grow(1.0).shrink())
        .child(field(&page.line_amount, "nl-amount", "New line amount", "0.00", p, |s: &mut State| &mut s.invoices.page.line_amount, add_line).w(100.0))
        .child(checkbox("nl-taxable", "New line taxable", "Taxable", page.line_taxable, p, |s| s.invoices.page.line_taxable = !s.invoices.page.line_taxable))
        .child(button("add-line-button", "Add line", false, p).h(28.0).on_press(add_line));
    let products: Vec<_> = page.items.iter().filter(|x| x.is_product() && !x.item.retired).collect();
    let product = (!products.is_empty()).then(|| {
        let current = products.iter().find(|x| Some(x.item.id) == page.product).map_or("Choose a product".to_string(), |x| x.item.name.clone());
        let options = products.iter().map(|x| (format!("{} ({})", x.item.name, x.price_text), (x.item.id, x.price_input.clone()))).collect();
        let which = pick(s, layer, "in-product", "Product to add", current, options, p, |s, (id, price): (i64, String)| {
            s.invoices.page.product = Some(id);
            s.invoices.page.price = TextEdit::new(price);
        });
        row().key("add-product").w_full().gap(8.0).items_center()
            .child(which.w(0.0).grow(1.0).shrink())
            .child(field(&page.quantity, "np-quantity", "Product quantity", "1", p, |s: &mut State| &mut s.invoices.page.quantity, add_product).w(60.0))
            .child(field(&page.price, "np-price", "Product price", "0.00", p, |s: &mut State| &mut s.invoices.page.price, add_product).w(100.0))
            .child(button("add-product-button", "Add product", false, p).h(28.0).on_press(add_product))
    });
    col().key("adding").w_full().gap(6.0).child(line).children(product)
}

fn pending(s: &State, p: &Pal) -> El {
    let page = &s.invoices.page;
    let Some(v) = page.pending.as_ref().filter(|v| !v.rows.is_empty()) else {
        return t("No pending ticket charges for this client.", BODY, p.muted).key("pending-none").wrap();
    };
    let chosen = page.picked.len();
    let all: Vec<i64> = v.rows.iter().map(|r| r.id).collect();
    let head = row().key("card-head").w_full().gap(8.0).items_center()
        .child(t("Pending ticket charges", STRONG, p.ink))
        .child(t(format!("{} for {}", v.rows.len(), v.total), BODY, p.muted))
        .child(row().grow(1.0))
        .child(button("add-chosen", &format!("Add chosen ({chosen})"), false, p).h(24.0).on_press(move |s: &mut State| {
            let ids = s.invoices.page.picked.clone();
            if !ids.is_empty() {
                add_charges(s, ids);
            }
        }))
        .child(button("add-all", "Add all", false, p).h(24.0).on_press(move |s: &mut State| add_charges(s, all.clone())));
    let rows = v.rows.iter().map(|r| {
        let id = r.id;
        let on = page.picked.contains(&id);
        let tick = checkbox(format!("charge-{id}"), &format!("Choose charge {} {}", r.ticket, r.item), "", on, p, move |s| {
            let picked = &mut s.invoices.page.picked;
            match picked.iter().position(|x| *x == id) {
                Some(i) => {
                    picked.remove(i);
                }
                None => picked.push(id),
            }
        });
        let what = col().w_full().child(cut(format!("{} {}", r.ticket, r.title), BODY, p.ink)).child(cut(format!("{} · {} · {}", r.item, r.status, r.on), BODY, p.muted));
        let add = button(format!("add-charge-{id}"), "Add", false, p).h(22.0).label(format!("Add charge {} {}", r.ticket, r.item)).on_press(move |s: &mut State| add_charges(s, vec![id]));
        (format!("pending-{id}"), vec![tick, what, right(t(r.quantity.clone(), BODY, p.ink)), right(t(r.amount.clone(), BODY, p.ink)), add])
    }).collect();
    col().key("pending").w_full().padding(10.0).gap(6.0).radius(6.0).border(1.0, p.line)
        .child(head)
        .child(grid(&[("", 20.0), ("Ticket and charge", 0.0), (">Quantity", 70.0), (">Amount", 80.0), ("", 46.0)], rows, p))
}

fn nodes(v: &[NodeMonth], p: &Pal) -> Option<El> {
    if v.is_empty() {
        return None;
    }
    let months = v.iter().enumerate().map(|(i, m)| {
        let bills = m.bills.iter().map(|b| vec![b.bill.type_name.clone(), b.bill.assets.to_string(), b.bill.units.to_string(), b.rate_text.clone(), b.amount_text.clone(), b.typed_text.clone()]).collect();
        let head = row().key("month").w_full().gap(8.0).items_center()
            .child(t(m.month_text.clone(), STRONG, p.ink))
            .child(row().w(0.0).grow(1.0).shrink().child(cut(m.taken_text.clone(), BODY, p.muted)))
            .child(t(m.total.clone(), STRONG, p.ink));
        let mut changes: Vec<String> = m.changes.iter().map(|c| {
            let mut text = format!("{} {} → {}", c.type_name, c.before, c.now);
            if !c.added.is_empty() {
                text = format!("{text}. Added: {}", c.added.join(", "));
            }
            if !c.removed.is_empty() {
                text = format!("{text}. Removed: {}", c.removed.join(", "));
            }
            text
        }).collect();
        if changes.is_empty() && m.compared_with.starts_with("Changes") {
            changes.push("No node added or removed.".into());
        }
        let counted = m.counted.iter().map(|c| format!("{}: {}", c.type_name, c.names.join(", ")));
        let skipped = m.skipped.iter().map(|x| format!("Left out: {} ({}): {}", x.name, x.type_name, x.detail));
        let words = std::iter::once(m.compared_with.clone()).chain(changes).chain(counted).chain(skipped).enumerate()
            .map(|(i, text)| t(text, BODY, p.ink).key(format!("word-{i}")).wrap());
        col().key(format!("month-{}-{i}", m.line_id)).w_full().gap(3.0)
            .child(head)
            .child(table(&[("Node type", 130.0), ("Assets", 50.0), ("Billed", 50.0), ("Rate", 80.0), ("Amount", 80.0), ("Note", 0.0)], bills, p))
            .children(words)
    });
    Some(card("Managed nodes on this invoice", p).children(months))
}

/// Finalize, with its question, and delete.
fn actions(s: &State, v: &View, p: &Pal) -> El {
    let mut out = row().key("actions").w_full().gap(8.0).items_center().flex_wrap();
    if s.invoices.page.confirming {
        let number = v.next_number.clone().unwrap_or_else(|| "the next number".into());
        return out
            .child(t(format!("Give it number {number} and lock it? It cannot be changed afterwards."), BODY, p.ink))
            .child(button("finalize-now", "Finalize now", true, p).h(28.0).on_press(finalize))
            .child(button("finalize-cancel", "Cancel", false, p).h(28.0).on_press(|s: &mut State| s.invoices.page.confirming = false));
    }
    if can(s, "action.finalize_invoice") {
        out = out.child(button("finalize", "Finalize", true, p).h(28.0).on_press(|s: &mut State| s.invoices.page.confirming = true));
    }
    if can(s, "invoices.delete") {
        out = out.child(button("delete-draft", "Delete draft", false, p).h(28.0).on_press(delete));
    }
    out
}

/// Saves the invoice's PDF in the documents folder, then opens it or shows it there.
fn pdf_button(key: &'static str, label: &str, after: After, id: i64, p: &Pal) -> El {
    button(key, label, false, p).h(28.0).on_press(move |s: &mut State| files::save(s, "save_invoice_pdf", json!({ "invoiceId": id }), format!("invoice:{id}"), after))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.invoices.page;
    let out = col().key("invoice-page").w(0.0).grow(1.0).shrink().h_full();
    let messages = [s.error.as_deref().map(|e| banner(e, true, p)), s.note.as_deref().map(|n| banner(n, false, p))];
    // Never leave the previous invoice's actions in reach while the next one loads.
    let Some(v) = page.view.as_ref().filter(|v| Some(v.invoice.id) == s.invoices.selected) else {
        let said = if s.invoices.selected.is_some() || !s.invoices.loaded { "Loading…" } else { "Choose an invoice." };
        return out.child(col().grow(1.0).padding(16.0).child(t(said, BODY, p.muted))).children(messages.into_iter().flatten());
    };
    let draft = v.invoice.state == "draft";
    let edit = can(s, "invoices.edit");
    let title = match &v.invoice.number {
        Some(n) if !draft => format!("Invoice {n}"),
        _ => "Draft invoice".to_string(),
    };
    let mode = if draft { "Draft: lines save as you leave each one" } else { "Finalized: read only" };
    let head = row().key("invoice-head").w_full().h(48.0).min_h(48.0).px(12.0).gap(12.0).items_center().fill(p.panel).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(t(title, TITLE, p.ink))
        .child(row().key("about").w(0.0).grow(1.0).shrink().child(cut(format!("{} · {}", v.invoice.parties.bill_to, v.row.state_label), BODY, p.muted)))
        .child(t(mode, BODY, p.muted))
        .children((!draft).then(|| pdf_button("open-pdf", "Open PDF", After::Open, v.invoice.id, p)))
        .children((!draft).then(|| pdf_button("show-pdf", "Show in folder", After::Show, v.invoice.id, p)));
    let note = |key: &str, text: String| t(text, BODY, p.muted).key(key.to_string()).wrap();
    let mut sheet = col().key("sheet").w_full().padding(10.0).gap(8.0).radius(6.0).fill(p.panel).border(1.0, p.line)
        .child(facts(v, p))
        .child(lines(s, v, edit, p))
        .children(v.quote.as_ref().map(|q| note("from-quote", format!("One-off invoice from quote {q}. It is not this client's invoice for the month, which is made as usual."))))
        .children(v.project.as_ref().map(|x| note("from-project", format!("Milestone of project {x}, billed as a one-off invoice."))))
        .children(v.product_margin.as_ref().map(|x| note("margin", x.clone())));
    if draft && edit {
        sheet = sheet.child(adding(s, p, layer)).child(pending(s, p));
    }
    let mut body = col().w_full().padding(12.0).gap(12.0).child(sheet).children(nodes(&page.nodes, p));
    if draft {
        body = body.child(actions(s, v, p));
    } else {
        body = body.children(money::view(s, v, p, layer));
    }
    if !v.time.is_empty() {
        let rows = v.time.iter().map(|x| vec![x.reference.clone(), x.title.clone(), x.date.clone(), x.hours.clone()]).collect();
        body = body.child(card(&format!("Time on this invoice ({})", v.time.len()), p)
            .child(table(&[("Ticket", 80.0), ("Title", 0.0), ("Date", 100.0), ("Hours", 70.0)], rows, p)));
    }
    out.child(head)
        .child(col().key(format!("invoice-scroll-{}", page.id)).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body))
        // Below the page, so a message never moves what was just pressed.
        .children(messages.into_iter().flatten())
        .children(files::saved(s, &format!("invoice:{}", v.invoice.id), p))
}
