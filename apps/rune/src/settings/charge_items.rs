//! Charge items: labour by the hour and fixed charges, with what each costs us and what the client
//! pays.

use super::{Settings, head, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, empty, field, grid, pick};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Clone, PartialEq)]
pub struct Item {
    id: i64,
    name: String,
    category: String,
    unit: String,
    taxable: bool,
    contract_covers: bool,
    draws_prepaid: bool,
    retired: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct ItemView {
    item: Item,
    category_label: String,
    unit_label: String,
    price_input: String,
    cost_input: String,
    margin: String,
}

#[derive(Deserialize)]
pub struct Choice {
    key: String,
    label: String,
}

#[derive(Deserialize)]
pub struct Catalog {
    items: Vec<ItemView>,
    categories: Vec<Choice>,
}

struct Row {
    from: ItemView,
    name: TextEdit,
    cost: TextEdit,
    price: TextEdit,
    ticks: [bool; 3],
}

impl Row {
    fn new(v: ItemView) -> Row {
        let i = &v.item;
        Row { name: TextEdit::new(i.name.clone()), cost: TextEdit::new(v.cost_input.clone()), price: TextEdit::new(v.price_input.clone()),
            ticks: [i.taxable, i.contract_covers, i.draws_prepaid], from: v }
    }

    fn changed(&self) -> bool {
        let i = &self.from.item;
        self.name.text != i.name || self.cost.text != self.from.cost_input || self.price.text != self.from.price_input || self.ticks != [i.taxable, i.contract_covers, i.draws_prepaid]
    }
}

/// The item being added. It starts as labour by the hour that a contract may cover.
struct New {
    name: TextEdit,
    category: String,
    each: bool,
    cost: TextEdit,
    price: TextEdit,
    ticks: [bool; 3],
}

impl Default for New {
    fn default() -> New {
        New { name: TextEdit::default(), category: "labor".to_string(), each: false, cost: TextEdit::default(), price: TextEdit::default(), ticks: [false, true, false] }
    }
}

#[derive(Default)]
pub struct ChargeItems {
    loaded: bool,
    rows: Vec<Row>,
    categories: Vec<Choice>,
    new: New,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("charge_items", json!({}), |s: &mut Settings, v: Catalog| {
        let page = &mut s.charge_items;
        page.loaded = true;
        page.categories = v.categories;
        // What was typed on a row that has not changed stays.
        let mut old = std::mem::take(&mut page.rows);
        page.rows = v.items.into_iter().map(|x| match old.iter().position(|r| r.from == x) {
            Some(i) => old.swap_remove(i),
            None => Row::new(x),
        }).collect();
    })]
}

fn add(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let f = &s.settings.charge_items.new;
    let args = json!({ "form": { "id": null, "name": f.name.text, "category": f.category, "unit": if f.each { "each" } else { "hour" }, "cost": f.cost.text,
        "price": f.price.text, "taxable": f.ticks[0], "contract_covers": f.ticks[1], "draws_prepaid": f.ticks[2] } });
    s.change("save_charge_item", args, |s, _: i64| {
        s.settings.charge_items.new = New::default();
        s.note = Some("Charge item added.".to_string());
        reload(s);
    });
}

fn typed(edit: &TextEdit, id: i64, key: &str, label: &str, p: &Pal, at: fn(&mut Row) -> &mut TextEdit) -> El {
    field(edit, format!("{key}-{id}"), label, "", p, move |s: &mut State| {
        let page = &mut s.settings.charge_items;
        match page.rows.iter_mut().find(|r| r.from.item.id == id) {
            Some(r) => at(r),
            None => &mut page.lost,
        }
    }, |_| {}).w_full()
}

fn line(s: &State, r: &Row, p: &Pal) -> (String, Vec<El>) {
    let change = may_change(s);
    let i = &r.from.item;
    let (id, was, retired, hourly) = (i.id, i.name.as_str(), i.retired, i.unit == "hour");
    let tick = |n: usize, what: &str| {
        let e = checkbox(format!("tick-{n}-{id}"), &format!("{was} {what}"), "", r.ticks[n], p, move |s: &mut State| {
            if let Some(r) = s.settings.charge_items.rows.iter_mut().find(|r| r.from.item.id == id) {
                r.ticks[n] = !r.ticks[n];
            }
        });
        // Only labour by the hour is covered or draws prepaid hours.
        locked(e, change && (n == 0 || hourly))
    };
    let save = button(format!("save-item-{id}"), "Save", false, p).on_press(move |s: &mut State| {
        let Some(r) = s.settings.charge_items.rows.iter().find(|r| r.from.item.id == id) else { return };
        let i = &r.from.item;
        let args = json!({ "form": { "id": id, "name": r.name.text, "category": i.category, "unit": i.unit, "cost": r.cost.text, "price": r.price.text,
            "taxable": r.ticks[0], "contract_covers": r.ticks[1], "draws_prepaid": r.ticks[2] } });
        super::save(s, "save_charge_item", args, "Charge item saved.");
    });
    let retire = button(format!("retire-item-{id}"), if retired { "Restore" } else { "Retire" }, false, p).on_press(move |s: &mut State| {
        super::save(s, "set_charge_item_retired", json!({ "id": id, "retired": !retired }), if retired { "Charge item restored." } else { "Charge item retired." });
    });
    let word = |w: &str| t(w.to_string(), BODY, p.muted).wrap();
    let cells = vec![
        locked(typed(&r.name, id, "item-name", &format!("Name of {was}"), p, |r| &mut r.name), change),
        word(&r.from.category_label),
        word(&r.from.unit_label),
        locked(typed(&r.cost, id, "item-cost", &format!("Cost of {was}"), p, |r| &mut r.cost), change),
        locked(typed(&r.price, id, "item-price", &format!("Price of {was}"), p, |r| &mut r.price), change),
        word(&r.from.margin),
        tick(0, "taxable"),
        tick(1, "contract covers"),
        tick(2, "draws prepaid"),
        t(if retired { "Retired" } else { "Active" }, BODY, p.muted),
        locked(save, change && r.changed()),
        locked(retire, change),
    ];
    (format!("item-{id}"), cells)
}

fn adding(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.charge_items;
    let f = &page.new;
    let current = page.categories.iter().find(|c| c.key == f.category).map_or_else(|| f.category.clone(), |c| c.label.clone());
    let options = page.categories.iter().map(|c| (c.label.clone(), c.key.clone())).collect();
    let category = pick(s, layer, "new-category", "New item category", current, options, p, |s, k: String| s.settings.charge_items.new.category = k).w(150.0);
    let units = vec![("Per hour".to_string(), false), ("Each".to_string(), true)];
    let unit = pick(s, layer, "new-unit", "New item unit", units[usize::from(f.each)].0.clone(), units.clone(), p, |s, each: bool| {
        let f = &mut s.settings.charge_items.new;
        f.each = each;
        if each {
            (f.ticks[1], f.ticks[2]) = (false, false);
        }
    }).w(100.0);
    let tick = |n: usize, label: &str, shown: &str| {
        let e = checkbox(format!("new-tick-{n}"), label, shown, f.ticks[n], p, move |s: &mut State| {
            let f = &mut s.settings.charge_items.new;
            f.ticks[n] = !f.ticks[n];
        });
        locked(e, n == 0 || !f.each)
    };
    card("Add item", p)
        .child(t("Labour by the hour, or a fixed charge.", BODY, p.muted))
        .child(row().w_full().gap(8.0).items_center()
            .child(field(&f.name, "new-item", "New item name", "Name", p, |s: &mut State| &mut s.settings.charge_items.new.name, add).w(220.0))
            .child(category)
            .child(unit)
            .child(field(&f.cost, "new-item-cost", "New item cost", "Cost", p, |s: &mut State| &mut s.settings.charge_items.new.cost, add).w(90.0))
            .child(field(&f.price, "new-item-price", "New item price", "Price", p, |s: &mut State| &mut s.settings.charge_items.new.price, add).w(90.0)))
        .child(row().key("ticks").gap(14.0).items_center()
            .child(tick(0, "New item taxable", "Taxable"))
            .child(tick(1, "New item contract covers", "Contract covers"))
            .child(tick(2, "New item draws prepaid", "Draws prepaid"))
            .child(button("add-item", "Add item", false, p).h(28.0).on_press(add)))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.charge_items;
    let change = may_change(s);
    let out = col().key("charge-items").w_full().gap(10.0).child(head("Charge items",
        "What a ticket can be charged: labour by the hour (Labor, Rush labor, Contract labor) and fixed charges (a trip charge, a part), each with what it costs us and what the client pays. A contract covers labour whose item allows it when the client's contract has an hourly line for the work; an item that draws prepaid hours uses the client's prepaid hours first. Charges keep the price they were made with.", p));
    if !page.loaded {
        return out.child(t("Loading…", BODY, p.muted));
    }
    let rows = page.rows.iter().map(|r| line(s, r, p)).collect();
    let columns = [("Item", 0.0), ("Category", 80.0), ("Counted", 55.0), ("Cost", 75.0), ("Price", 75.0), ("Margin", 55.0), ("Taxable", 45.0), ("Covers", 45.0), ("Prepaid", 45.0), ("State", 45.0), ("", 48.0), ("", 68.0)];
    let table = card("Items", p).child(t("Each row saves on its own. Covers: a client's contract may cover this labour. Prepaid: uses the client's prepaid hours first.", BODY, p.muted).wrap())
        .children(page.rows.is_empty().then(|| empty("No charge items yet. Add the first one above.", p)))
        .children((!page.rows.is_empty()).then(|| grid(&columns, rows, p)));
    // Adding sits above the list, so it stays where it is however long the list is.
    out.child(locked(adding(s, p, layer), change)).child(table)
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.charge_items;
    let n = &page.new;
    page.rows.iter().any(Row::changed) || [&n.name, &n.cost, &n.price].iter().any(|e| !e.text.trim().is_empty())
}
