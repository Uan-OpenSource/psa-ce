//! Tax rates: one rate per region.

use super::{Settings, head, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, empty, field, grid};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Clone, PartialEq)]
pub struct Region {
    id: i64,
    name: String,
    retired: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct View {
    region: Region,
    rate_input: String,
}

struct Row {
    from: View,
    name: TextEdit,
    rate: TextEdit,
}

#[derive(Default)]
pub struct Tax {
    loaded: bool,
    rows: Vec<Row>,
    name: TextEdit,
    rate: TextEdit,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("tax_regions", json!({}), |s: &mut Settings, v: Vec<View>| {
        let page = &mut s.tax;
        page.loaded = true;
        // What was typed on a row that has not changed stays.
        let mut old = std::mem::take(&mut page.rows);
        page.rows = v.into_iter().map(|x| match old.iter().position(|r| r.from == x) {
            Some(i) => old.swap_remove(i),
            None => Row { name: TextEdit::new(x.region.name.clone()), rate: TextEdit::new(x.rate_input.clone()), from: x },
        }).collect();
    })]
}

fn add(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let f = &s.settings.tax;
    let args = json!({ "form": { "id": null, "name": f.name.text, "rate": f.rate.text } });
    s.change("save_tax_region", args, |s, _: i64| {
        (s.settings.tax.name, s.settings.tax.rate) = Default::default();
        s.note = Some("Tax region added.".to_string());
        reload(s);
    });
}

fn typed(edit: &TextEdit, id: i64, key: &str, label: &str, p: &Pal, at: fn(&mut Row) -> &mut TextEdit) -> El {
    field(edit, format!("{key}-{id}"), label, "", p, move |s: &mut State| {
        let page = &mut s.settings.tax;
        match page.rows.iter_mut().find(|r| r.from.region.id == id) {
            Some(r) => at(r),
            None => &mut page.lost,
        }
    }, |_| {})
}

fn line(s: &State, r: &Row, p: &Pal) -> (String, Vec<El>) {
    let change = may_change(s);
    let (id, was, retired) = (r.from.region.id, r.from.region.name.as_str(), r.from.region.retired);
    let name = typed(&r.name, id, "region-name", &format!("Name of {was}"), p, |r| &mut r.name).w_full();
    let rate = typed(&r.rate, id, "region-rate", &format!("Rate of {was}"), p, |r| &mut r.rate).w(90.0);
    let rate = row().w_full().gap(4.0).items_center().child(locked(rate, change)).child(t("%", BODY, p.muted));
    let save = button(format!("save-region-{id}"), "Save", false, p).on_press(move |s: &mut State| {
        let Some(r) = s.settings.tax.rows.iter().find(|r| r.from.region.id == id) else { return };
        let args = json!({ "form": { "id": id, "name": r.name.text, "rate": r.rate.text } });
        super::save(s, "save_tax_region", args, "Tax region saved.");
    });
    let retire = button(format!("retire-region-{id}"), if retired { "Restore" } else { "Retire" }, false, p).on_press(move |s: &mut State| {
        super::save(s, "set_tax_region_retired", json!({ "id": id, "retired": !retired }), if retired { "Tax region restored." } else { "Tax region retired." });
    });
    let changed = r.name.text != r.from.region.name || r.rate.text != r.from.rate_input;
    (format!("region-{id}"), vec![locked(name, change), rate, t(if retired { "Retired" } else { "Active" }, BODY, p.muted), locked(save, change && changed), locked(retire, change)])
}

pub fn view(s: &State, p: &Pal) -> El {
    let page = &s.settings.tax;
    let change = may_change(s);
    let out = col().key("tax").w_full().max_w(720.0).gap(10.0).child(head("Tax rates",
        "One rate per region, such as Trinidad and Tobago VAT or a US state or city sales tax. Each client is in one region (or none) on its billing panel; each service says whether it is taxable. Tax is worked out per invoice line and rounded to the cent, halves away from zero. A new rate applies to invoices generated after the change; finalized invoices keep the tax they were issued with.", p));
    if !page.loaded {
        return out.child(t("Loading…", BODY, p.muted));
    }
    let adding = card("Add region", p).child(row().w_full().gap(8.0).items_center()
        .child(field(&page.name, "new-region", "New region name", "Name", p, |s: &mut State| &mut s.settings.tax.name, add).w(240.0))
        .child(field(&page.rate, "new-region-rate", "New region rate", "0", p, |s: &mut State| &mut s.settings.tax.rate, add).w(90.0))
        .child(t("%", BODY, p.muted))
        .child(button("add-region", "Add region", false, p).h(28.0).on_press(add)));
    let rows = page.rows.iter().map(|r| line(s, r, p)).collect();
    let table = card("Tax regions", p).child(t("Each row saves on its own.", BODY, p.muted))
        .children(page.rows.is_empty().then(|| empty("No tax regions yet: invoices carry no tax.", p)))
        .children((!page.rows.is_empty()).then(|| grid(&[("Region", 0.0), ("Rate", 120.0), ("State", 60.0), ("", 60.0), ("", 70.0)], rows, p)));
    // Adding sits above the list, so it stays where it is however long the list is.
    out.child(locked(adding, change)).child(table)
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.tax;
    page.rows.iter().any(|r| r.name.text != r.from.region.name || r.rate.text != r.from.rate_input) || !page.name.text.trim().is_empty() || !page.rate.text.trim().is_empty()
}
