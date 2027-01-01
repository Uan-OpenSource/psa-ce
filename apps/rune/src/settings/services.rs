//! Services: what we sell, how it is charged and its default rate.

use super::{Settings, head, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, empty, field, grid, pick};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Clone, PartialEq)]
pub struct Service {
    id: i64,
    name: String,
    kind: String,
    method: String,
    taxable: bool,
    retired: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct View {
    service: Service,
    rate_input: String,
    per: String,
}

#[derive(Deserialize, Clone)]
pub struct Choice {
    key: String,
    label: String,
}

#[derive(Deserialize, Default)]
pub struct Choices {
    service_kinds: Vec<Choice>,
    billing_methods: Vec<Choice>,
}

struct Row {
    from: View,
    name: TextEdit,
    kind: String,
    method: String,
    rate: TextEdit,
    taxable: bool,
}

impl Row {
    fn new(v: View) -> Row {
        let s = &v.service;
        Row { name: TextEdit::new(s.name.clone()), kind: s.kind.clone(), method: s.method.clone(), rate: TextEdit::new(v.rate_input.clone()), taxable: s.taxable, from: v }
    }

    fn changed(&self) -> bool {
        let s = &self.from.service;
        self.name.text != s.name || self.kind != s.kind || self.method != s.method || self.rate.text != self.from.rate_input || self.taxable != s.taxable
    }
}

#[derive(Default)]
pub struct Services {
    loaded: bool,
    rows: Vec<Row>,
    choices: Choices,
    name: TextEdit,
    /// Unset is hourly support, charged hourly.
    kind: Option<String>,
    method: Option<String>,
    rate: TextEdit,
    untaxed: bool,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![
        part("services", json!({}), |s: &mut Settings, v: Vec<View>| {
            let page = &mut s.services;
            page.loaded = true;
            // What was typed on a row that has not changed stays.
            let mut old = std::mem::take(&mut page.rows);
            page.rows = v.into_iter().map(|x| match old.iter().position(|r| r.from == x) {
                Some(i) => old.swap_remove(i),
                None => Row::new(x),
            }).collect();
        }),
        part("billing_choices", json!({}), |s: &mut Settings, v: Choices| s.services.choices = v),
    ]
}

fn add(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let f = &s.settings.services;
    let args = json!({ "form": { "id": null, "name": f.name.text, "kind": f.kind.as_deref().unwrap_or("hourly_support"),
        "method": f.method.as_deref().unwrap_or("hourly"), "rate": f.rate.text, "taxable": !f.untaxed } });
    s.change("save_service", args, |s, _: i64| {
        (s.settings.services.name, s.settings.services.rate) = Default::default();
        s.note = Some("Service added.".to_string());
        reload(s);
    });
}

#[allow(clippy::too_many_arguments)]
fn choice(s: &State, layer: &mut Vec<El>, id: String, label: &str, list: &[Choice], current: &str, p: &Pal, set: impl Fn(&mut State, String) + Clone + 'static) -> El {
    let shown = list.iter().find(|c| c.key == current).map_or_else(|| current.to_string(), |c| c.label.clone());
    let options = list.iter().map(|c| (c.label.clone(), c.key.clone())).collect();
    pick(s, layer, id, label, shown, options, p, set)
}

fn row_of(s: &mut State, id: i64) -> Option<&mut Row> {
    s.settings.services.rows.iter_mut().find(|r| r.from.service.id == id)
}

fn line(s: &State, layer: &mut Vec<El>, r: &Row, p: &Pal) -> (String, Vec<El>) {
    let change = may_change(s);
    let choices = &s.settings.services.choices;
    let (id, was, retired) = (r.from.service.id, r.from.service.name.as_str(), r.from.service.retired);
    let name = field(&r.name, format!("service-name-{id}"), &format!("Name of {was}"), "", p, move |s: &mut State| {
        let page = &mut s.settings.services;
        match page.rows.iter_mut().find(|r| r.from.service.id == id) {
            Some(r) => &mut r.name,
            None => &mut page.lost,
        }
    }, |_| {}).w_full();
    let kind = choice(s, layer, format!("kind-{id}"), &format!("Kind of {was}"), &choices.service_kinds, &r.kind, p, move |s, k| {
        if let Some(r) = row_of(s, id) {
            r.kind = k;
        }
    }).w_full();
    let method = choice(s, layer, format!("method-{id}"), &format!("Method of {was}"), &choices.billing_methods, &r.method, p, move |s, k| {
        if let Some(r) = row_of(s, id) {
            r.method = k;
        }
    }).w_full();
    let rate = field(&r.rate, format!("rate-{id}"), &format!("Rate of {was}"), "", p, move |s: &mut State| {
        let page = &mut s.settings.services;
        match page.rows.iter_mut().find(|r| r.from.service.id == id) {
            Some(r) => &mut r.rate,
            None => &mut page.lost,
        }
    }, |_| {}).w(80.0);
    let rate = row().w_full().gap(4.0).items_center().child(locked(rate, change)).child(t(format!("/ {}", r.from.per), BODY, p.muted));
    let taxable = checkbox(format!("taxable-{id}"), &format!("{was} taxable"), "", r.taxable, p, move |s: &mut State| {
        if let Some(r) = row_of(s, id) {
            r.taxable = !r.taxable;
        }
    });
    let save = button(format!("save-service-{id}"), "Save", false, p).on_press(move |s: &mut State| {
        let Some(r) = row_of(s, id) else { return };
        let args = json!({ "form": { "id": id, "name": r.name.text, "kind": r.kind, "method": r.method, "rate": r.rate.text, "taxable": r.taxable } });
        super::save(s, "save_service", args, "Service saved.");
    });
    let retire = button(format!("retire-service-{id}"), if retired { "Restore" } else { "Retire" }, false, p).on_press(move |s: &mut State| {
        super::save(s, "set_service_retired", json!({ "id": id, "retired": !retired }), if retired { "Service restored." } else { "Service retired." });
    });
    let cells = vec![
        locked(name, change),
        locked(kind, change),
        locked(method, change),
        rate,
        locked(taxable, change),
        t(if retired { "Retired" } else { "Active" }, BODY, p.muted),
        locked(save, change && r.changed()),
        locked(retire, change),
    ];
    (format!("service-{id}"), cells)
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.services;
    let change = may_change(s);
    let out = col().key("services").w_full().gap(10.0).child(head("Services",
        "The catalog of what we sell. A fixed fee is charged each month, hourly work by the time logged, per-unit services by the count. The rate here is the default a new contract line starts with; contracts keep their own rate. Retired services stay on contracts that have them but are not offered for new lines.", p));
    if !page.loaded {
        return out.child(t("Loading…", BODY, p.muted));
    }
    let c = &page.choices;
    let kind = choice(s, layer, "new-kind".to_string(), "New service kind", &c.service_kinds, page.kind.as_deref().unwrap_or("hourly_support"), p, |s, k| s.settings.services.kind = Some(k)).w(180.0);
    let method = choice(s, layer, "new-method".to_string(), "New service method", &c.billing_methods, page.method.as_deref().unwrap_or("hourly"), p, |s, k| s.settings.services.method = Some(k)).w(140.0);
    let taxable = checkbox("new-taxable", "New service taxable", "Taxable", !page.untaxed, p, |s: &mut State| s.settings.services.untaxed = !s.settings.services.untaxed);
    let adding = card("Add service", p).child(row().w_full().gap(8.0).items_center()
        .child(field(&page.name, "new-service", "New service name", "Name", p, |s: &mut State| &mut s.settings.services.name, add).w(220.0))
        .child(kind)
        .child(method)
        .child(field(&page.rate, "new-service-rate", "New service rate", "0.00", p, |s: &mut State| &mut s.settings.services.rate, add).w(90.0))
        .child(taxable)
        .child(button("add-service", "Add service", false, p).h(28.0).on_press(add)));
    let rows = page.rows.iter().map(|r| line(s, layer, r, p)).collect();
    let columns = [("Service", 0.0), ("Kind", 150.0), ("Charged", 140.0), ("Default rate", 140.0), ("Taxable", 45.0), ("State", 50.0), ("", 50.0), ("", 70.0)];
    let table = card("Service catalog", p).child(t("Each row saves on its own.", BODY, p.muted))
        .children(page.rows.is_empty().then(|| empty("No services yet. Add the first one above.", p)))
        .children((!page.rows.is_empty()).then(|| grid(&columns, rows, p)));
    // Adding sits above the list, so it stays where it is however long the list is.
    out.child(locked(adding, change)).child(table)
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let page = &s.settings.services;
    page.rows.iter().any(Row::changed) || !page.name.text.trim().is_empty() || !page.rate.text.trim().is_empty()
}
