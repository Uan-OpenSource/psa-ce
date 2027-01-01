//! What the ticket is charged: its charges, adding one, charging time nothing bills, "Charge the
//! time as" on an update, and what the time rules make of time before it is saved.

use super::{Detail, act};
use crate::State;
use crate::backend::Ask;
use crate::theme::*;
use crate::widgets::{checkbox, input_box, pick};
use rune::{El, TextEdit, Tx, col, row, text_input};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct Charge {
    pub id: i64,
    pub description: String,
}

/// A charge as the ticket shows it.
#[derive(Deserialize, Clone)]
pub struct Line {
    pub charge: Charge,
    pub item_name: String,
    pub quantity: String,
    pub amount_text: String,
    /// "Pending", "On draft", "Invoiced", or "".
    pub invoice_state: String,
    pub note: String,
    pub by: String,
}

#[derive(Deserialize, Clone)]
pub struct Item {
    pub id: i64,
    pub name: String,
    /// "hour" or "each".
    pub unit: String,
    pub retired: bool,
}

#[derive(Deserialize, Clone)]
pub struct Priced {
    pub item: Item,
    pub price_text: String,
}

#[derive(Deserialize)]
struct Items {
    items: Vec<Priced>,
}

/// The client's prepaid hour block.
#[derive(Deserialize, Clone)]
pub struct Prepaid {
    /// "7h 05m left".
    pub balance: String,
    /// Said when it is low or used faster than it is bought, or "".
    pub alert_text: String,
}

#[derive(Deserialize, Clone)]
pub struct Preview {
    pub has_rule: bool,
    pub note_problem: Option<String>,
    pub summary: String,
}

/// What a preview was asked for, and the answer.
#[derive(Default)]
pub struct Asked {
    args: Value,
    answer: Option<Preview>,
}

#[derive(Default)]
pub struct Charges {
    pub items: Vec<Priced>,
    item: Option<i64>,
    quantity: TextEdit,
    description: TextEdit,
    no_charge: bool,
    /// The labour item for the time nothing bills.
    sweep: Option<i64>,
    /// "Charge the time as" on the update being typed.
    pub update_item: Option<i64>,
    log: Asked,
    update: Asked,
    /// What stopping the running timer now would make.
    timer: Asked,
}

fn can(s: &State, key: &str) -> bool {
    s.me.as_ref().is_some_and(|m| m.can(key))
}

pub fn load(s: &mut State) {
    if can(s, "charges.view") {
        s.ask("charge_items", json!({}), |s, v: Items| s.ticket.charges.items = v.items);
    }
}

pub fn scene(out: &mut Charges, ask: &Ask) -> Result<(), String> {
    out.items = ask.get::<Items>("charge_items", json!({}))?.items;
    Ok(())
}

/// For the picture: a charge on the ticket, one half typed, and a time rule's verdict.
pub fn scene_typed(s: &mut State, ask: &Ask) -> Result<(), String> {
    let id = s.ticket.id;
    let item = s.ticket.charges.items.iter().find(|x| !x.item.retired && x.item.unit == "each").map(|x| x.item.id).ok_or("there is nothing to charge")?;
    let form = json!({ "item_id": item, "quantity": "1", "time_entry_id": null, "description": "Replacement part", "no_charge": false });
    let _: i64 = ask.get("add_charge", json!({ "ticketId": id, "form": form }))?;
    s.ticket.detail = Some(ask.get("ticket_detail", json!({ "id": id }))?);
    s.ticket.charges.item = Some(item);
    let work = work_type(s);
    let rule = json!({ "id": 0, "work_type_id": work, "charge_item_id": null, "min_minutes": 60, "round_minutes": 15, "round_up": true, "min_visit_minutes": 0, "require_note": true });
    // The work type may have a rule already, which does as well.
    let _ = ask.get::<Value>("save_time_rule", json!({ "rule": rule }));
    s.ticket.minutes = TextEdit::new("10".to_string());
    s.ticket.charges.log.answer = Some(ask.get("time_preview", json!({ "ticketId": id, "minutes": 10, "workTypeId": work, "chargeItemId": null, "note": "" }))?);
    Ok(())
}

/// The items in use, by the hour only when `hourly`.
fn options(c: &Charges, hourly: bool) -> Vec<(String, i64)> {
    c.items.iter().filter(|x| !x.item.retired && (!hourly || x.item.unit == "hour")).map(|x| (format!("{} ({})", x.item.name, x.price_text), x.item.id)).collect()
}

fn name(c: &Charges, id: Option<i64>, none: &str) -> String {
    c.items.iter().find(|x| Some(x.item.id) == id).map_or_else(|| none.to_string(), |x| x.item.name.clone())
}

fn add(s: &mut State) {
    let c = &s.ticket.charges;
    let Some(item) = c.item else {
        s.note = None;
        s.error = Some("Choose what to charge for.".to_string());
        return;
    };
    let form = json!({ "item_id": item, "quantity": c.quantity.text, "time_entry_id": null, "description": c.description.text, "no_charge": c.no_charge });
    act(s, "add_charge", json!({ "ticketId": s.ticket.id, "form": form }), |s, _: i64| {
        let c = &mut s.ticket.charges;
        (c.item, c.quantity, c.description, c.no_charge) = Default::default();
        s.note = Some("Charge added.".to_string());
    });
}

fn sweep(s: &mut State) {
    let Some(item) = s.ticket.charges.sweep else {
        s.note = None;
        s.error = Some("Choose the labour item for that time.".to_string());
        return;
    };
    act(s, "charge_uncharged", json!({ "ticketId": s.ticket.id, "itemId": item }), |s, n: usize| {
        s.note = Some(format!("Charged {n} time entr{}.", if n == 1 { "y" } else { "ies" }));
    });
}

/// The Charges section; nothing for a person who may not see charges and has none to see.
pub fn section_rows(s: &State, d: &Detail, p: &Pal, layer: &mut Vec<El>) -> Vec<El> {
    let c = &s.ticket.charges;
    let open = d.merged_into.is_none();
    let remove = open && can(s, "charges.delete");
    let mut out: Vec<El> = d.charge_rows.iter().map(|l| {
        let id = l.charge.id;
        let what = if l.charge.description.is_empty() { l.item_name.clone() } else { format!("{}: {}", l.item_name, l.charge.description) };
        let about = [l.quantity.as_str(), &l.invoice_state, &l.note, &l.by].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
        row().key(format!("charge-{id}")).w_full().gap(8.0).items_center()
            .child(col().w(0.0).grow(1.0).shrink().child(cut(what, BODY, p.ink)).child(cut(about, SMALL, p.muted)))
            .child(t(l.amount_text.clone(), BODY, p.ink))
            .children((remove && l.invoice_state != "Invoiced").then(|| button(format!("remove-charge-{id}"), "Remove", false, p).h(22.0).label(format!("Remove charge {}", l.item_name))
                .on_press(move |s: &mut State| act(s, "remove_charge", json!({ "chargeId": id }), |_, _: Value| {}))))
    }).collect();
    if out.is_empty() {
        out.push(t("Nothing charged.", BODY, p.muted).key("no-charges"));
    }
    if let Some(v) = &d.prepaid {
        out.insert(0, col().key("prepaid").w_full().child(t(format!("Prepaid hours: {}", v.balance), BODY, p.ink).key("prepaid-balance"))
            .children((!v.alert_text.is_empty()).then(|| t(v.alert_text.clone(), BODY, p.bad).key("prepaid-alert").wrap())));
    }
    let may = open && can(s, "charges.create") && !c.items.is_empty();
    if !d.uncharged_text.is_empty() {
        out.push(t(d.uncharged_text.clone(), BODY, p.bad).key("uncharged").wrap());
        if may {
            let which = pick(s, layer, "sweep-item", "Charge that time as", name(c, c.sweep, "Charge that time as…"), options(c, true), p, |s, v| s.ticket.charges.sweep = Some(v));
            out.push(row().key("sweeping").w_full().gap(6.0).items_center()
                .child(which.w(0.0).grow(1.0).shrink())
                .child(button("charge-uncharged", "Charge it", false, p).h(28.0).on_press(sweep)));
        }
    }
    if may {
        let which = pick(s, layer, "charge-item", "Charge item", name(c, c.item, "Add a charge…"), options(c, false), p, |s, v| s.ticket.charges.item = Some(v));
        out.push(which.w_full());
        if let Some(item) = c.items.iter().find(|x| Some(x.item.id) == c.item) {
            let hint = if item.item.unit == "hour" { "Minutes" } else { "Count" };
            let quantity = text_input(&c.quantity, BODY).key("charge-quantity").label("Charge quantity".to_string()).color(p.ink).placeholder(hint.to_string(), p.muted).single_line()
                .on_edit(|s: &mut State| &mut s.ticket.charges.quantity).on_submit(|s: &mut State, _: &mut Tx| add(s));
            let words = text_input(&c.description, BODY).key("charge-text").label("Charge description".to_string()).color(p.ink).placeholder("Description".to_string(), p.muted).single_line()
                .on_edit(|s: &mut State| &mut s.ticket.charges.description).on_submit(|s: &mut State, _: &mut Tx| add(s));
            out.push(row().key("charge-fields").w_full().gap(6.0).items_center()
                .child(input_box(quantity, p).w(80.0))
                .child(input_box(words, p).w(0.0).grow(1.0).shrink()));
            out.push(row().key("charge-add").w_full().gap(8.0).items_center()
                .child(checkbox("no-charge", "No charge", "No charge", c.no_charge, p, |s| s.ticket.charges.no_charge = !s.ticket.charges.no_charge))
                .child(row().grow(1.0))
                .child(button("add-charge", "Add charge", false, p).h(28.0).on_press(add)));
        }
    }
    out
}

/// "Charge the time as" for the update being typed, once it has time.
pub fn update_pick(s: &State, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    let c = &s.ticket.charges;
    let has_time = s.ticket.use_timer || !s.ticket.update_minutes.text.trim().is_empty();
    if !has_time || !can(s, "charges.create") || options(c, true).is_empty() {
        return None;
    }
    let mut list: Vec<(String, Option<i64>)> = vec![("Do not charge".into(), None)];
    list.extend(options(c, true).into_iter().map(|(text, id)| (text, Some(id))));
    Some(pick(s, layer, "update-charge", "Charge the time as", name(c, c.update_item, "Do not charge"), list, p, |s, v| s.ticket.charges.update_item = v))
}

fn shown(a: &Asked, key: &str, p: &Pal) -> Option<El> {
    let v = a.answer.as_ref().filter(|v| v.has_rule || v.note_problem.is_some())?;
    // The summary says what each rule did.
    Some(col().key(key.to_string()).w_full().child(t(v.summary.clone(), BODY, p.ink).wrap())
        .children(v.note_problem.as_ref().map(|x| t(x.clone(), BODY, p.bad).key("note-problem").wrap())))
}

pub fn timer_preview(s: &State, p: &Pal) -> Option<El> {
    shown(&s.ticket.charges.timer, "timer-preview", p)
}

pub fn log_preview(s: &State, p: &Pal) -> Option<El> {
    shown(&s.ticket.charges.log, "log-preview", p)
}

pub fn update_preview(s: &State, p: &Pal) -> Option<El> {
    shown(&s.ticket.charges.update, "update-preview", p)
}

/// The work type the next time entry takes.
fn work_type(s: &State) -> Option<i64> {
    let mut active = s.lists.work_types.iter().filter(|w| !w.retired);
    let first = active.clone().next();
    active.find(|w| Some(w.id) == s.work_type).or(first).map(|w| w.id)
}

fn typed(text: &str) -> Option<i64> {
    text.trim().parse().ok().filter(|m| *m > 0)
}

/// Asks for the previews again when what they are of has changed.
pub fn tick(s: &mut State) {
    if !can(s, "time.create") || s.ticket.detail.is_none() {
        return;
    }
    let id = s.ticket.id;
    let log = typed(&s.ticket.minutes.text).map_or(Value::Null, |m| {
        json!({ "ticketId": id, "minutes": m, "workTypeId": work_type(s), "chargeItemId": null, "note": s.ticket.time_note.text })
    });
    let running = s.ticket.detail.as_ref().and_then(|d| d.running_timer.as_ref());
    // "minute" is not sent: it has the verdict asked for again as the timer runs on.
    let stopped = running.map_or(Value::Null, |r| {
        json!({ "ticketId": id, "minutes": null, "workTypeId": null, "chargeItemId": null, "note": r.note, "minute": (s.ticket.now - r.started_at) / 60 })
    });
    let timer = s.ticket.use_timer && running.is_some();
    let minutes = typed(&s.ticket.update_minutes.text);
    let update = if timer || minutes.is_some() {
        json!({ "ticketId": id, "minutes": if timer { None } else { minutes }, "workTypeId": work_type(s), "chargeItemId": s.ticket.charges.update_item, "note": s.ticket.note.text })
    } else {
        Value::Null
    };
    if stopped != s.ticket.charges.timer.args {
        ask(s, stopped, |c| &mut c.timer);
    }
    if log != s.ticket.charges.log.args {
        ask(s, log, |c| &mut c.log);
    }
    if update != s.ticket.charges.update.args {
        ask(s, update, |c| &mut c.update);
    }
}

fn ask(s: &mut State, args: Value, at: fn(&mut Charges) -> &mut Asked) {
    let a = at(&mut s.ticket.charges);
    a.args = args.clone();
    if args.is_null() {
        a.answer = None;
        return;
    }
    let sent = args.clone();
    let mut args = args;
    if let Some(o) = args.as_object_mut() {
        o.remove("minute");
    }
    s.ask("time_preview", args, move |s, v: Preview| {
        let a = at(&mut s.ticket.charges);
        if a.args == sent {
            a.answer = Some(v);
        }
    });
}
