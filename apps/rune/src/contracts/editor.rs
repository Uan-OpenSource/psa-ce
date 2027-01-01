//! The chosen contract, or the new one being typed: read until Edit is pressed, then its lines,
//! products and renewal terms are changed and saved together.

use super::lines::{self, Choices, LineDraft, LineForm, Owner, blank_line, line_draft};
use super::{can, reload};
use crate::State;
use crate::backend::{self, Ask, Part};
use crate::theme::*;
use crate::widgets::{card, empty, field, grid, pick, right, table};
use rune::{El, ScrollSpec, TextEdit, Tx, col, row};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct NodeRate {
    pub type_id: i64,
    pub rate: String,
}

#[derive(Deserialize, Clone)]
pub struct NodeCard {
    pub checked_in_only: bool,
}

#[derive(Deserialize, Clone)]
pub struct LineRecord {
    pub id: i64,
    pub service_id: i64,
    pub description: String,
    pub work_type_id: Option<i64>,
    pub nodes: NodeCard,
}

#[derive(Deserialize, Clone)]
pub struct LineView {
    pub line: LineRecord,
    pub service_name: String,
    pub rate_input: String,
    pub quantity_input: String,
    pub work_type_name: String,
    pub charge: String,
    pub node_rates: Vec<NodeRate>,
}

#[derive(Deserialize, Clone)]
pub struct ProductForm {
    pub id: Option<i64>,
    pub item_id: i64,
    pub description: String,
    pub quantity: String,
    pub price: String,
}

#[derive(Deserialize, Clone)]
pub struct ProductView {
    pub name: String,
    pub form: ProductForm,
    pub monthly: String,
}

#[derive(Deserialize, Clone)]
pub struct Renewal {
    pub kind: String,
    pub term_months: i64,
    pub notice_days: i64,
}

#[derive(Deserialize, Clone)]
pub struct Contract {
    pub id: i64,
    pub client_id: i64,
    pub name: String,
    pub start_on: String,
    pub end_on: Option<String>,
}

/// One contract as `contract` answers it.
#[derive(Deserialize, Clone)]
pub struct View {
    pub contract: Contract,
    pub client_name: String,
    pub state_label: String,
    pub monthly: String,
    pub lines: Vec<LineView>,
    pub products: Vec<ProductView>,
    pub products_margin: String,
    pub renewal: Renewal,
    pub renewal_text: String,
}

#[derive(Deserialize, Clone)]
pub struct Service {
    pub id: i64,
    pub name: String,
    pub method: String,
    pub retired: bool,
}

#[derive(Deserialize, Clone)]
pub struct ServiceView {
    pub service: Service,
    pub rate_input: String,
}

/// A work type or a node type.
#[derive(Deserialize, Clone)]
pub struct Named {
    pub id: i64,
    pub name: String,
    pub retired: bool,
}

#[derive(Deserialize, Clone)]
pub struct Template {
    pub id: i64,
    pub name: String,
    pub retired: bool,
}

#[derive(Deserialize, Clone)]
pub struct TemplateView {
    pub template: Template,
}

#[derive(Deserialize, Clone)]
pub struct Item {
    pub id: i64,
    pub name: String,
    pub category: String,
    pub unit: String,
    pub retired: bool,
}

#[derive(Deserialize, Clone)]
pub struct ItemView {
    pub item: Item,
    pub price_input: String,
    pub cost_input: String,
}

#[derive(Deserialize, Clone)]
pub struct Items {
    pub items: Vec<ItemView>,
}

#[derive(Deserialize, Clone)]
pub struct UnbilledTime {
    pub reference: String,
    pub title: String,
}

#[derive(Deserialize, Clone)]
pub struct UnbilledRow {
    pub time: UnbilledTime,
    pub date: String,
    pub work_type: String,
    pub hours: String,
    pub bills_to: String,
    pub amount: String,
}

#[derive(Deserialize, Clone)]
pub struct Unbilled {
    pub rows: Vec<UnbilledRow>,
    pub covered_hours: String,
    pub covered_amount: String,
    pub uncovered_hours: String,
}

#[derive(Default)]
pub struct ProductDraft {
    id: Option<i64>,
    item: i64,
    description: TextEdit,
    quantity: TextEdit,
    price: TextEdit,
}

#[derive(Default)]
pub struct Draft {
    /// Nothing for a new contract.
    pub id: Option<i64>,
    client: i64,
    name: TextEdit,
    start: TextEdit,
    end: TextEdit,
    lines: Vec<LineDraft>,
    products: Vec<ProductDraft>,
    renewal_kind: String,
    term: TextEdit,
    notice: TextEdit,
}

impl Draft {
    /// See `widgets::carry`. Lines are matched by their place.
    fn carry(&mut self, old: &Draft) {
        use crate::widgets::carry;
        carry(&old.name, &mut self.name);
        carry(&old.start, &mut self.start);
        carry(&old.end, &mut self.end);
        carry(&old.term, &mut self.term);
        carry(&old.notice, &mut self.notice);
        for (old, new) in old.lines.iter().zip(&mut self.lines) {
            new.carry(old);
        }
        for (old, new) in old.products.iter().zip(&mut self.products) {
            carry(&old.description, &mut new.description);
            carry(&old.quantity, &mut new.quantity);
            carry(&old.price, &mut new.price);
        }
    }
}

#[derive(Default)]
pub struct Page {
    pub view: Option<View>,
    pub draft: Option<Draft>,
    pub editing: bool,
    /// A new contract as it started.
    start: Value,
    end_on: TextEdit,
    template_name: TextEdit,
    services: Vec<ServiceView>,
    templates: Vec<TemplateView>,
    items: Vec<ItemView>,
    work_types: Vec<Named>,
    node_types: Vec<Named>,
    /// The client it was asked for, and what came back.
    unbilled: Option<(i64, Unbilled)>,
}

fn text(s: &str) -> TextEdit {
    TextEdit::new(s.to_string())
}

fn draft_of(v: &View) -> Draft {
    let c = &v.contract;
    Draft {
        id: Some(c.id),
        client: c.client_id,
        name: text(&c.name),
        start: text(&c.start_on),
        end: text(c.end_on.as_deref().unwrap_or_default()),
        lines: v.lines.iter().map(LineDraft::of).collect(),
        products: v.products.iter().map(|p| {
            let f = &p.form;
            ProductDraft { id: f.id, item: f.item_id, description: text(&f.description), quantity: text(&f.quantity), price: text(&f.price) }
        }).collect(),
        renewal_kind: v.renewal.kind.clone(),
        term: text(&v.renewal.term_months.to_string()),
        notice: text(&v.renewal.notice_days.to_string()),
    }
}

fn part<T: DeserializeOwned>(cmd: &'static str, args: Value, put: impl FnOnce(&mut Page, T) + Send + 'static) -> Part<Page> {
    backend::part(cmd, args, put)
}

/// What the form picks from.
fn choice_parts(s: &State) -> Vec<Part<Page>> {
    let mut out = vec![
        part("services", json!({}), |p, v| p.services = v),
        part("templates", json!({}), |p, v| p.templates = v),
        part("work_types", json!({}), |p, v| p.work_types = v),
        part("node_types", json!({}), |p, v| p.node_types = v),
    ];
    if can(s, "charges.view") {
        out.push(part("charge_items", json!({}), |p, v: Items| p.items = v.items));
    }
    out
}

pub fn choices(s: &mut State) {
    let wanted = choice_parts(s);
    s.ask_parts(wanted, |s| Some(&mut s.contracts.page));
}

fn shown(p: &mut Page, v: View) {
    let mut draft = draft_of(&v);
    if let Some(old) = p.draft.as_ref().filter(|old| old.id == draft.id) {
        draft.carry(old);
    }
    p.draft = Some(draft);
    p.editing = false;
    let mut end_on = text(v.contract.end_on.as_deref().unwrap_or_default());
    crate::widgets::carry(&p.end_on, &mut end_on);
    p.end_on = end_on;
    p.view = Some(v);
}

fn unbilled(s: &mut State) {
    let Some(client) = s.contracts.page.draft.as_ref().map(|d| d.client) else { return };
    if !can(s, "time.view") {
        return;
    }
    s.ask("unbilled", json!({ "clientId": client }), move |s, v: Unbilled| {
        if s.contracts.page.draft.as_ref().is_some_and(|d| d.client == client) {
            s.contracts.page.unbilled = Some((client, v));
        }
    });
}

fn forget(p: &mut Page) {
    (p.view, p.draft, p.unbilled, p.editing) = (None, None, None, false);
    (p.end_on, p.template_name) = Default::default();
}

/// The contract is being changed, or an end date has been typed: reading it again would drop that.
pub fn unsaved(p: &Page) -> bool {
    p.editing || p.view.as_ref().is_some_and(|v| p.end_on.text != v.contract.end_on.as_deref().unwrap_or_default())
}

/// Reads the chosen contract. A new one being typed is left alone.
pub fn read(s: &mut State) {
    let Some(id) = s.contracts.selected else {
        if s.contracts.page.draft.as_ref().is_none_or(|d| d.id.is_some()) {
            forget(&mut s.contracts.page);
        }
        return;
    };
    if s.contracts.page.view.as_ref().is_none_or(|v| v.contract.id != id) {
        forget(&mut s.contracts.page);
    }
    let asked_unsaved = unsaved(&s.contracts.page);
    s.ask("contract", json!({ "id": id }), move |s, v: View| {
        if s.contracts.selected == Some(id) {
            // Editing begun while this was on its way is left as it is.
            if !asked_unsaved && unsaved(&s.contracts.page) {
                s.contracts.page.view = Some(v);
                return;
            }
            shown(&mut s.contracts.page, v);
            unbilled(s);
        }
    });
}

pub fn scene(s: &mut State, ask: &Ask) -> Result<(), String> {
    let id = s.contracts.selected.ok_or("there is no such contract")?;
    let wanted = choice_parts(s);
    let page = &mut s.contracts.page;
    ask.fill(page, wanted)?;
    ask.fill(page, vec![part("contract", json!({ "id": id }), shown)])?;
    let client = page.draft.as_ref().map_or(0, |d| d.client);
    ask.fill(page, vec![part("unbilled", json!({ "clientId": client }), move |p, v| p.unbilled = Some((client, v)))])
}

pub fn new(s: &mut State, tx: &mut Tx) {
    if crate::leave::unsaved(s) {
        return crate::leave::ask(s, new);
    }
    let v = &mut s.contracts;
    let client = v.client.or(v.clients.first().map(|c| c.id)).unwrap_or(0);
    v.selected = None;
    forget(&mut v.page);
    v.page.draft = Some(Draft { client, lines: vec![blank_line()], renewal_kind: "ends".into(), term: text("12"), notice: text("30"), ..Default::default() });
    v.page.start = v.page.draft.as_ref().map_or(Value::Null, form_of);
    v.page.editing = true;
    s.error = None;
    s.note = None;
    unbilled(s);
    tx.focus_when_shown("ct-name", false);
}

fn editing(s: &State) -> bool {
    let p = &s.contracts.page;
    p.draft.as_ref().is_some_and(|d| d.id.is_none() || p.editing)
}

/// The whole number typed; anything else is left out.
fn whole(e: &TextEdit) -> i64 {
    e.text.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)
}

fn act(s: &mut State, cmd: &'static str, args: Value, said: String, done: impl FnOnce(&mut State, Value) + Send + 'static) {
    s.change(cmd, args, move |s, answer: Value| {
        s.note = Some(said);
        done(s, answer);
        reload(s);
    });
}

/// The draft as `save_contract` takes it.
fn form_of(d: &Draft) -> Value {
    let lines: Vec<Value> = d.lines.iter().map(LineDraft::json).collect();
    let products: Vec<Value> = d.products.iter().map(|p| json!({ "id": p.id, "item_id": p.item, "description": p.description.text, "quantity": p.quantity.text, "price": p.price.text })).collect();
    json!({
        "id": d.id, "client_id": d.client, "name": d.name.text, "start_on": d.start.text, "end_on": d.end.text, "lines": lines, "products": products,
        "renewal": { "kind": d.renewal_kind, "term_months": whole(&d.term), "notice_days": whole(&d.notice) },
    })
}

/// Something on the contract page differs from what is stored, so leaving would lose it. Being in
/// edit with nothing changed is not that (see `unsaved`, which guards reading again).
pub fn changed(s: &State) -> bool {
    let p = &s.contracts.page;
    let end_on = p.view.as_ref().is_some_and(|v| p.end_on.text != v.contract.end_on.as_deref().unwrap_or_default());
    let draft = p.editing && p.draft.as_ref().is_some_and(|d| match (d.id, &p.view) {
        (None, _) => form_of(d) != p.start,
        (Some(_), Some(v)) => form_of(d) != form_of(&draft_of(v)),
        (Some(_), None) => false,
    });
    end_on || draft || !p.template_name.text.trim().is_empty()
}

/// Puts the contract page back as stored.
pub fn discard(s: &mut State) {
    let p = &mut s.contracts.page;
    s.error = None;
    match &p.view {
        Some(v) if p.draft.as_ref().is_some_and(|d| d.id.is_some()) => {
            p.draft = Some(draft_of(v));
            p.end_on = text(v.contract.end_on.as_deref().unwrap_or_default());
            p.template_name = TextEdit::default();
            p.editing = false;
        }
        _ => forget(p),
    }
}

pub fn save(s: &mut State) {
    if !editing(s) {
        return;
    }
    let Some(d) = &s.contracts.page.draft else { return };
    let form = form_of(d);
    let said = if d.id.is_some() { "Contract saved." } else { "Contract added." };
    act(s, "save_contract", json!({ "form": form }), said.to_string(), |s, id| {
        s.contracts.selected = id.as_i64();
        // Read it as the server keeps it.
        s.contracts.page.view = None;
    });
}

fn cancel(s: &mut State) {
    let p = &mut s.contracts.page;
    s.error = None;
    match &p.view {
        Some(v) => {
            p.draft = Some(draft_of(v));
            p.editing = false;
        }
        None => {
            forget(p);
            s.contracts.selected = s.contracts.rows.first().map(|r| r.id);
            read(s);
        }
    }
}

fn end(s: &mut State) {
    let Some(id) = s.contracts.selected else { return };
    let args = json!({ "id": id, "endOn": s.contracts.page.end_on.text });
    act(s, "end_contract", args, "Contract ended.".to_string(), |_, _| {});
}

fn save_template(s: &mut State) {
    let Some(id) = s.contracts.selected else { return };
    let name = s.contracts.page.template_name.text.clone();
    let said = format!("Saved as the {} template.", name.trim());
    act(s, "save_contract_as_template", json!({ "contractId": id, "name": name }), said, |s, _| s.contracts.page.template_name = TextEdit::default());
}

fn copy_template(s: &mut State, id: i64, name: String) {
    s.ask("template_lines", json!({ "templateId": id }), move |s, lines: Vec<LineForm>| {
        if let Some(d) = s.contracts.page.draft.as_mut().filter(|d| d.id.is_none()) {
            d.lines = lines.iter().map(line_draft).collect();
            if d.name.text.is_empty() {
                d.name = text(&name);
            }
            s.note = Some(format!("Lines copied from {name}."));
            s.error = None;
        }
    });
}

fn lines_of(s: &mut State) -> Option<&mut Vec<LineDraft>> {
    s.contracts.page.draft.as_mut().map(|d| &mut d.lines)
}

const LINES: Owner = Owner { key: "ct", lines: lines_of, submit: save };

/// A box of a product.
fn box_of(edit: &TextEdit, key: String, label: String, hint: &str, p: &Pal, at: impl Fn(&mut State) -> Option<&mut TextEdit> + 'static) -> El {
    lines::box_of(edit, key, label, hint, p, at, save)
}

fn product_mut(s: &mut State, i: usize) -> Option<&mut ProductDraft> {
    s.contracts.page.draft.as_mut()?.products.get_mut(i)
}

fn draft_mut(s: &mut State) -> &mut Draft {
    s.contracts.page.draft.get_or_insert_default()
}

fn is_product(x: &ItemView) -> bool {
    x.item.unit == "each" && x.item.category != "prepay_hours"
}

fn edit_products(s: &State, d: &Draft, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    if d.products.is_empty() {
        return None;
    }
    let items = &s.contracts.page.items;
    let columns = [("Product", 160.0), ("Description on the invoice", 0.0), ("Quantity", 62.0), ("Price", 130.0), ("Unit cost", 70.0), ("", 60.0)];
    let rows = d.products.iter().enumerate().map(|(i, x)| {
        let n = i + 1;
        let item = items.iter().find(|y| y.item.id == x.item);
        let current = item.map_or("Choose a product".to_string(), |y| y.item.name.clone());
        let options = items.iter().filter(|y| is_product(y) && (!y.item.retired || y.item.id == x.item)).map(|y| (y.item.name.clone(), (y.item.id, y.price_input.clone()))).collect();
        let which = pick(s, layer, format!("ct-product-{i}"), &format!("Product {n}"), current, options, p, move |s, (id, price): (i64, String)| {
            if let Some(x) = product_mut(s, i) {
                (x.item, x.price) = (id, text(&price));
            }
        });
        let price = row().w_full().gap(4.0).items_center()
            .child(box_of(&x.price, format!("ct-price-{i}"), format!("Product {n} price"), "0.00", p, move |s| product_mut(s, i).map(|x| &mut x.price)).w(76.0))
            .child(t("/ month", BODY, p.muted));
        let cells = vec![
            which,
            box_of(&x.description, format!("ct-product-text-{i}"), format!("Product {n} description"), item.map_or("", |y| &y.item.name), p, move |s| product_mut(s, i).map(|x| &mut x.description)),
            box_of(&x.quantity, format!("ct-product-quantity-{i}"), format!("Product {n} quantity"), "1", p, move |s| product_mut(s, i).map(|x| &mut x.quantity)),
            price,
            right(t(item.map_or(String::new(), |y| y.cost_input.clone()), BODY, p.muted)),
            button(format!("ct-product-remove-{i}"), "Remove", false, p).h(28.0).label(format!("Remove product {n}")).on_press(move |s: &mut State| {
                if let Some(d) = &mut s.contracts.page.draft
                    && i < d.products.len()
                {
                    d.products.remove(i);
                }
            }),
        ];
        (format!("ct-product-{i}"), cells)
    }).collect();
    Some(col().key("products").w_full().child(grid(&columns, rows, p)))
}

const RENEWALS: [(&str, &str); 3] = [("Ends on its end date", "ends"), ("Renews automatically", "auto"), ("Evergreen (reviewed yearly)", "evergreen")];

fn renewal_name(kind: &str) -> String {
    RENEWALS.iter().find(|r| r.1 == kind).map(|r| r.0).unwrap_or_default().to_string()
}

fn heading(label: &str, p: &Pal) -> El {
    row().w(60.0).min_w(60.0).child(t(label, BODY, p.muted))
}

fn form(s: &State, d: &Draft, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.contracts.page;
    let new = d.id.is_none();
    let name = page.view.as_ref().filter(|_| !new).map(|v| v.client_name.clone())
        .or_else(|| s.contracts.clients.iter().find(|c| c.id == d.client).map(|c| c.name.clone())).unwrap_or_default();
    // A contract never moves to another client.
    let client = if new {
        let options = s.contracts.clients.iter().map(|c| (c.name.clone(), c.id)).collect();
        pick(s, layer, "ct-client", "Contract client", name, options, p, |s, id| {
            if let Some(d) = &mut s.contracts.page.draft {
                d.client = id;
            }
            s.contracts.page.unbilled = None;
            unbilled(s);
        })
    } else {
        row().h(28.0).items_center().child(cut(name, BODY, p.ink))
    };
    let line = || row().w_full().gap(8.0).items_center();
    let templates = page.templates.iter().filter(|x| !x.template.retired).map(|x| (x.template.name.clone(), (x.template.id, x.template.name.clone()))).collect();
    let from = new.then(|| pick(s, layer, "ct-template", "Start from template", "Choose a template".to_string(), templates, p, |s, (id, name)| copy_template(s, id, name)));
    let renewal = pick(s, layer, "ct-renewal", "Renewal terms", renewal_name(&d.renewal_kind), RENEWALS.iter().map(|r| (r.0.to_string(), r.1)).collect(), p, |s, v: &str| draft_mut(s).renewal_kind = v.to_string());
    let auto = d.renewal_kind == "auto";
    let mut terms = line().key("renewal").child(heading("Renewal", p)).child(renewal.w(220.0));
    if auto {
        terms = terms.child(t("every", BODY, p.muted))
            .child(field(&d.term, "ct-term", "Renewal term months", "12", p, |s: &mut State| &mut draft_mut(s).term, save).w(50.0))
            .child(t("months", BODY, p.muted));
    }
    terms = terms.child(t("notice", BODY, p.muted))
        .child(field(&d.notice, "ct-notice", "Notice days", "30", p, |s: &mut State| &mut draft_mut(s).notice, save).w(50.0))
        .child(t("days before", BODY, p.muted));
    col().key("form").w_full().gap(8.0)
        .child(line().key("l1").child(heading("Client", p)).child(client.w(250.0))
            .children(from.map(|x| x.w(220.0))))
        .child(line().key("l2").child(heading("Name", p))
            .child(field(&d.name, "ct-name", "Contract name", "Name", p, |s: &mut State| &mut draft_mut(s).name, save).w(0.0).grow(1.0).shrink()))
        .child(line().key("l3").child(heading("Starts", p))
            .child(crate::picker::beside(field(&d.start, "ct-start", "Contract start", "2027-01-01", p, |s: &mut State| &mut draft_mut(s).start, save).w(120.0), "ct-start", &d.start.text, p, |s: &mut State| &mut draft_mut(s).start))
            .child(t("Ends", BODY, p.muted))
            .child(crate::picker::beside(field(&d.end, "ct-end", "Contract end", "No end date", p, |s: &mut State| &mut draft_mut(s).end, save).w(120.0), "ct-end", &d.end.text, p, |s: &mut State| &mut draft_mut(s).end)))
        .child(lines::edit(s, &LINES, &d.lines, &Choices { services: &page.services, work_types: &page.work_types, node_types: &page.node_types }, p, layer))
        .children(edit_products(s, d, p, layer))
        .child(terms)
        .child(row().key("adds").w_full().gap(8.0)
            .child(button("ct-add-line", "Add line", false, p).h(28.0).on_press(|s: &mut State| draft_mut(s).lines.push(blank_line())))
            .child(button("ct-add-product", "Add product", false, p).h(28.0).on_press(|s: &mut State| draft_mut(s).products.push(ProductDraft { quantity: text("1"), ..Default::default() }))))
}

fn read_only(v: &View, p: &Pal) -> El {
    let word = |x: &str| t(x, BODY, p.ink).wrap();
    let ends = v.contract.end_on.clone().unwrap_or_else(|| "no end date".into());
    let lines = v.lines.iter().map(|l| {
        (format!("line-{}", l.line.id), vec![word(&l.service_name), word(&l.line.description), word(&l.work_type_name), right(word(&l.quantity_input)), right(word(&l.rate_input)), right(word(&l.charge))])
    }).collect();
    let products = (!v.products.is_empty()).then(|| {
        let rows = v.products.iter().enumerate().map(|(i, x)| {
            (format!("product-{i}"), vec![word(&x.name), word(&x.form.description), right(word(&x.form.quantity)), right(word(&x.form.price)), right(word(&x.monthly))])
        }).collect();
        grid(&[("Product", 160.0), ("Description on the invoice", 0.0), (">Quantity", 70.0), (">Price", 90.0), (">A month", 90.0)], rows, p).key("product-table")
    });
    col().key("read").w_full().gap(8.0)
        .child(t(format!("From {} to {ends}", v.contract.start_on), BODY, p.ink).key("dates"))
        .child(grid(&[("Service", 150.0), ("Description on the invoice", 0.0), ("Work type", 110.0), (">Quantity", 56.0), (">Rate", 60.0), (">Charge", 130.0)], lines, p))
        .children(products)
        .child(t(format!("Renewal: {} · {}", renewal_name(&v.renewal.kind), v.renewal_text), BODY, p.ink).key("renewal-read").wrap())
}

/// Ending it, and keeping its lines as a template.
fn afterwards(s: &State, p: &Pal) -> El {
    let page = &s.contracts.page;
    let mut out = col().key("afterwards").w_full().gap(8.0);
    if can(s, "contracts.edit") && !page.editing {
        out = out.child(row().key("end").w_full().gap(8.0).items_center()
            .child(t("Last day billed", BODY, p.muted))
            .child(crate::picker::beside(field(&page.end_on, "ct-end-on", "End on", "2027-01-31", p, |s: &mut State| &mut s.contracts.page.end_on, end).w(120.0), "ct-end-on", &page.end_on.text, p, |s: &mut State| &mut s.contracts.page.end_on))
            .child(button("ct-end-contract", "End contract", false, p).h(28.0).on_press(end)));
    }
    if can(s, "contracts.create") && !page.editing {
        out = out.child(row().key("as-template").w_full().gap(8.0).items_center()
            .child(t("Save these lines as a template", BODY, p.muted))
            .child(field(&page.template_name, "ct-template-name", "New template name", "Template name", p, |s: &mut State| &mut s.contracts.page.template_name, save_template).w(220.0))
            .child(button("ct-save-template", "Save as template", false, p).h(28.0).on_press(save_template)));
    }
    out
}

fn unbilled_card(s: &State, client: i64, p: &Pal) -> Option<El> {
    if !can(s, "time.view") {
        return None;
    }
    let name = s.contracts.clients.iter().find(|c| c.id == client).map(|c| c.name.clone()).unwrap_or_default();
    let out = card(&format!("Unbilled time for {name}"), p);
    let Some((_, u)) = s.contracts.page.unbilled.as_ref().filter(|u| u.0 == client) else { return Some(out.child(empty("Loading…", p))) };
    let out = out.child(t(format!("{} h covered, {}; {} h not covered by a contract", u.covered_hours, u.covered_amount, u.uncovered_hours), BODY, p.muted).wrap());
    // The newest hundred: the totals count them all.
    let shown = u.rows.len().min(100);
    let rows = u.rows.iter().take(shown).map(|r| {
        vec![r.date.clone(), format!("{} {}", r.time.reference, r.time.title), r.work_type.clone(), r.hours.clone(), r.bills_to.clone(), r.amount.clone()]
    }).collect();
    let more = (u.rows.len() > shown).then(|| empty(&format!("{} more not shown.", u.rows.len() - shown), p));
    if u.rows.is_empty() {
        return Some(out.child(empty("No unbilled time.", p)));
    }
    Some(out.child(table(&[("Date", 90.0), ("Ticket", 0.0), ("Work type", 100.0), ("Hours", 50.0), ("Bills to", 150.0), ("Amount", 70.0)], rows, p)).children(more))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.contracts.page;
    let out = col().key("contract-page").w(0.0).grow(1.0).shrink().h_full();
    let messages = [s.error.as_deref().map(|e| banner(e, true, p)), s.note.as_deref().map(|n| banner(n, false, p))];
    let Some(d) = &page.draft else {
        let said = if s.contracts.selected.is_some() || !s.contracts.loaded { "Loading…" } else { "Choose a contract, or start a new one." };
        return out.child(col().grow(1.0).padding(16.0).child(t(said, BODY, p.muted))).children(messages.into_iter().flatten());
    };
    let v = page.view.as_ref().filter(|_| d.id.is_some());
    let edit = editing(s);
    let title = v.map_or("New contract".to_string(), |v| v.contract.name.clone());
    let about = v.map(|v| {
        let products = if v.products.is_empty() { "" } else { " and products" };
        format!("{} · {} · {} a month in fixed fees{products}", v.client_name, v.state_label, v.monthly)
    });
    let may = can(s, "contracts.edit") || d.id.is_none() && can(s, "contracts.create");
    let mut head = row().key("contract-head").w_full().h(48.0).min_h(48.0).px(12.0).gap(12.0).items_center().fill(p.panel).border_sides([0.0, 0.0, 1.0, 0.0], p.line)
        .child(row().key("name").shrink().child(cut(title, TITLE, p.ink)))
        .child(row().key("about").w(0.0).grow(1.0).shrink().children(about.map(|a| cut(a, BODY, p.muted))));
    if may && edit {
        head = head.child(button("ct-save", if d.id.is_some() { "Save contract" } else { "Add contract" }, true, p).h(28.0).on_press(save))
            .child(button("ct-cancel", "Cancel", false, p).h(28.0).on_press(cancel));
    } else if may && v.is_some() {
        head = head.child(button("ct-edit", "Edit", false, p).h(28.0).label("Edit contract".to_string()).on_press(|s: &mut State| {
            s.contracts.page.editing = true;
            s.note = None;
        }));
    }
    let mut sheet = col().key("sheet").w_full().padding(10.0).gap(8.0).radius(6.0).fill(p.panel).border(1.0, p.line);
    if edit {
        sheet = sheet.child(form(s, d, p, layer));
    } else if let Some(v) = v {
        sheet = sheet.child(read_only(v, p));
    }
    sheet = sheet.children(v.filter(|v| !v.products_margin.is_empty()).map(|v| t(v.products_margin.clone(), BODY, p.muted).key("margin").wrap()));
    if d.id.is_some() {
        sheet = sheet.child(afterwards(s, p));
    }
    let body = col().w_full().padding(12.0).gap(12.0).child(sheet).children(unbilled_card(s, d.client, p));
    out.child(head)
        .child(col().key(format!("contract-scroll-{}", d.id.unwrap_or(0))).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(body))
        // Below the page, so a message never moves what was just pressed.
        .children(messages.into_iter().flatten())
}
