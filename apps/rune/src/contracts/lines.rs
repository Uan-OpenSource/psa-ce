//! The lines of a contract, as typed. Contracts and the contract templates in Settings share them.

use super::editor::{LineView, Named, NodeRate, ServiceView};
use crate::State;
use crate::theme::*;
use crate::widgets::{checkbox, grid, input_box, pick};
use rune::{El, TextEdit, Tx, col, row, text_input};
use serde::Deserialize;
use serde_json::{Value, json};

/// Whose lines they are.
#[derive(Clone, Copy)]
pub struct Owner {
    /// Starts each control's key.
    pub key: &'static str,
    pub lines: fn(&mut State) -> Option<&mut Vec<LineDraft>>,
    /// What Enter in a box does.
    pub submit: fn(&mut State),
}

/// What the lines pick from.
pub struct Choices<'a> {
    pub services: &'a [ServiceView],
    pub work_types: &'a [Named],
    pub node_types: &'a [Named],
}

/// A line as `save_contract` takes it and `template_lines` gives it.
#[derive(Deserialize, Clone)]
pub struct LineForm {
    pub id: Option<i64>,
    pub service_id: i64,
    pub description: String,
    pub rate: String,
    pub quantity: String,
    pub work_type_id: Option<i64>,
    pub node_rates: Vec<NodeRate>,
    pub checked_in_only: bool,
}

#[derive(Default)]
pub struct LineDraft {
    id: Option<i64>,
    service: i64,
    description: TextEdit,
    rate: TextEdit,
    quantity: TextEdit,
    work_type: Option<i64>,
    node_rates: Vec<(i64, TextEdit)>,
    checked_in_only: bool,
}

fn text(s: &str) -> TextEdit {
    TextEdit::new(s.to_string())
}

impl LineDraft {
    /// See `widgets::carry`.
    pub fn carry(&mut self, old: &LineDraft) {
        use crate::widgets::carry;
        carry(&old.description, &mut self.description);
        carry(&old.rate, &mut self.rate);
        carry(&old.quantity, &mut self.quantity);
        for (id, new) in &mut self.node_rates {
            if let Some((_, old)) = old.node_rates.iter().find(|(other, _)| other == id) {
                carry(old, new);
            }
        }
    }

    pub fn of(l: &LineView) -> LineDraft {
        line_draft(&LineForm {
            id: Some(l.line.id),
            service_id: l.line.service_id,
            description: l.line.description.clone(),
            rate: l.rate_input.clone(),
            quantity: l.quantity_input.clone(),
            work_type_id: l.line.work_type_id,
            node_rates: l.node_rates.clone(),
            checked_in_only: l.line.nodes.checked_in_only,
        })
    }

    /// As `save_contract` and `save_template` take it.
    pub fn json(&self) -> Value {
        let rates: Vec<Value> = self.node_rates.iter().map(|(id, rate)| json!({ "type_id": id, "rate": rate.text })).collect();
        json!({ "id": self.id, "service_id": self.service, "description": self.description.text, "rate": self.rate.text, "quantity": self.quantity.text,
            "work_type_id": self.work_type, "node_rates": rates, "checked_in_only": self.checked_in_only })
    }
}

pub fn line_draft(l: &LineForm) -> LineDraft {
    LineDraft {
        id: l.id,
        service: l.service_id,
        description: text(&l.description),
        rate: text(&l.rate),
        quantity: text(&l.quantity),
        work_type: l.work_type_id,
        node_rates: l.node_rates.iter().map(|r| (r.type_id, text(&r.rate))).collect(),
        checked_in_only: l.checked_in_only,
    }
}

pub fn blank_line() -> LineDraft {
    LineDraft { quantity: text("1"), ..Default::default() }
}

/// A box in a line or a product. `at` finds what it edits.
pub fn box_of(edit: &TextEdit, key: String, label: String, hint: &str, p: &Pal, at: impl Fn(&mut State) -> Option<&mut TextEdit> + 'static, submit: fn(&mut State)) -> El {
    let input = text_input(edit, BODY).key(key).label(label).color(p.ink).placeholder(hint.to_string(), p.muted).single_line()
        .on_edit_opt(at)
        .on_submit(move |s: &mut State, _: &mut Tx| submit(s));
    input_box(input, p)
}

fn per(method: &str) -> &'static str {
    match method {
        "hourly" => "/ hour",
        "per_unit" => "/ unit",
        "per_node" => "/ other",
        _ => "/ month",
    }
}

/// The lines of a contract or a template: service, description, work type (hourly), quantity
/// (fixed) and rate, with a rate card under a per-node line.
pub fn edit(s: &State, owner: &Owner, drafts: &[LineDraft], page: &Choices, p: &Pal, layer: &mut Vec<El>) -> El {
    let owner = *owner;
    let key = owner.key;
    let columns = [("Service", 140.0), ("Description on the invoice", 0.0), ("Work type", 140.0), ("Quantity", 70.0), ("Rate", 124.0), ("", 60.0)];
    let mut out = col().key("lines").w_full().gap(4.0);
    let rows = |i: usize, l: &LineDraft, layer: &mut Vec<El>| {
        let n = i + 1;
        let service = page.services.iter().find(|x| x.service.id == l.service);
        let method = service.map_or("", |x| x.service.method.as_str());
        let current = service.map_or("Choose a service".to_string(), |x| x.service.name.clone());
        let options = page.services.iter().filter(|x| !x.service.retired || x.service.id == l.service).map(|x| (x.service.name.clone(), (x.service.id, x.rate_input.clone()))).collect();
        let which = pick(s, layer, format!("{key}-service-{i}"), &format!("Line {n} service"), current, options, p, move |s, (id, rate): (i64, String)| {
            if let Some(l) = (owner.lines)(s).and_then(|l| l.get_mut(i)) {
                (l.service, l.rate, l.quantity, l.work_type, l.checked_in_only) = (id, text(&rate), text("1"), None, false);
                l.node_rates.clear();
            }
        });
        let work = if method == "hourly" {
            let current = page.work_types.iter().find(|w| Some(w.id) == l.work_type).map_or("Any other work type".to_string(), |w| w.name.clone());
            let mut options = vec![("Any other work type".to_string(), None)];
            options.extend(page.work_types.iter().filter(|w| !w.retired || Some(w.id) == l.work_type).map(|w| (w.name.clone(), Some(w.id))));
            pick(s, layer, format!("{key}-work-{i}"), &format!("Line {n} work type"), current, options, p, move |s, v| {
                if let Some(l) = (owner.lines)(s).and_then(|l| l.get_mut(i)) {
                    l.work_type = v;
                }
            })
        } else {
            t(match method { "per_node" => "Per node type", "per_unit" => "Counted monthly", _ => "Monthly fee" }, BODY, p.muted)
        };
        let quantity = match method {
            "hourly" => t("time logged", BODY, p.muted),
            "per_node" => t("from assets", BODY, p.muted),
            _ => box_of(&l.quantity, format!("{key}-quantity-{i}"), format!("Line {n} quantity"), "1", p, move |s| (owner.lines)(s).and_then(|l| l.get_mut(i)).map(|l| &mut l.quantity), owner.submit),
        };
        let rate = row().w_full().gap(4.0).items_center()
            .child(box_of(&l.rate, format!("{key}-rate-{i}"), format!("Line {n} rate"), "0.00", p, move |s| (owner.lines)(s).and_then(|l| l.get_mut(i)).map(|l| &mut l.rate), owner.submit).w(76.0))
            .child(t(per(method), BODY, p.muted));
        let cells = vec![
            which,
            box_of(&l.description, format!("{key}-description-{i}"), format!("Line {n} description"), service.map_or("", |x| &x.service.name), p, move |s| (owner.lines)(s).and_then(|l| l.get_mut(i)).map(|l| &mut l.description), owner.submit),
            work,
            quantity,
            rate,
            button(format!("{key}-remove-{i}"), "Remove", false, p).h(28.0).label(format!("Remove line {n}")).on_press(move |s: &mut State| {
                if let Some(lines) = (owner.lines)(s)
                    && i < lines.len()
                {
                    lines.remove(i);
                }
            }),
        ];
        (format!("{key}-line-{i}"), cells)
    };
    // A node line has its rate card under it, so each line is a table of its own under one heading.
    out = out.child(grid(&columns, Vec::new(), p));
    let bare = columns.map(|c| ("", c.1));
    for (i, l) in drafts.iter().enumerate() {
        let line = rows(i, l, layer);
        out = out.child(grid(&bare, vec![line], p).key(format!("line-table-{i}")));
        if page.services.iter().any(|x| x.service.id == l.service && x.service.method == "per_node") {
            out = out.child(node_card(page, owner, i, l, p));
        }
    }
    out
}

fn node_card(page: &Choices, owner: Owner, i: usize, l: &LineDraft, p: &Pal) -> El {
    let n = i + 1;
    let key = owner.key;
    let priced = |id: i64| l.node_rates.iter().any(|r| r.0 == id);
    let rates = page.node_types.iter().filter(|x| !x.retired || priced(x.id)).map(|x| {
        let id = x.id;
        let empty = TextEdit::default();
        let edit = l.node_rates.iter().find(|r| r.0 == id).map_or(&empty, |r| &r.1);
        let input = text_input(edit, BODY).key(format!("{key}-node-{i}-{id}")).label(format!("Line {n} rate for {}", x.name)).color(p.ink)
            .placeholder("no rate".to_string(), p.muted).single_line()
            .on_edit_opt(move |s: &mut State| {
                let rates = &mut (owner.lines)(s)?.get_mut(i)?.node_rates;
                if !rates.iter().any(|r| r.0 == id) {
                    rates.push((id, TextEdit::default()));
                }
                rates.iter_mut().find(|r| r.0 == id).map(|r| &mut r.1)
            })
            .on_submit(move |s: &mut State, _: &mut Tx| (owner.submit)(s));
        row().key(format!("node-{id}")).w(230.0).gap(6.0).items_center()
            .child(row().w(0.0).grow(1.0).shrink().child(cut(x.name.clone(), BODY, p.ink)))
            .child(input_box(input, p).w(80.0))
            .child(t("/ node", BODY, p.muted))
    });
    let only = checkbox(format!("{key}-checked-{i}"), &format!("Line {n} checked in only"), "Count only nodes that checked in with the RMM since the month before", l.checked_in_only, p, move |s| {
        if let Some(l) = (owner.lines)(s).and_then(|l| l.get_mut(i)) {
            l.checked_in_only = !l.checked_in_only;
        }
    });
    col().key(format!("node-card-{i}")).w_full().px(10.0).pb(6.0).gap(6.0)
        .child(row().key("rates").w_full().gap(16.0).flex_wrap().children(rates))
        .child(only)
        .child(t("Each month bills one line per node type: the client's assets of that type times its rate. A type with no rate bills at the rate above when it is more than $0.00.", BODY, p.muted).wrap())
}
