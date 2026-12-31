//! Changing what a client is billed by: the schedule, tax region, terms and billing email, the
//! recurring invoice plan, and usage counts. Each card's form is open until it is saved or
//! cancelled; a refusal leaves what was typed.

use super::money::{Money, Plan};
use super::{can, reload};
use crate::State;
use crate::theme::*;
use crate::widgets::{checkbox, field, pick};
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::{Value, json};

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

#[derive(Default)]
pub struct Edit {
    pub billing: Option<BillingForm>,
    pub plan: Option<PlanForm>,
    pub count: Option<CountForm>,
}

#[derive(Default)]
pub struct BillingForm {
    pub frequency: String,
    pub day: TextEdit,
    pub month: u32,
    pub region: Option<i64>,
    pub days: Option<i64>,
    pub email: TextEdit,
    /// The periods the typed schedule would give, while it can be read.
    pub preview: Option<Preview>,
}

#[derive(Deserialize, Clone)]
pub struct Preview {
    pub current: String,
    pub next: String,
}

#[derive(Default)]
pub struct PlanForm {
    pub enabled: bool,
    pub start: TextEdit,
    pub publish: bool,
    pub email: TextEdit,
    pub statuses: Vec<i64>,
    pub apply_credit: bool,
    pub top_up: TextEdit,
}

#[derive(Default)]
pub struct CountForm {
    pub line: i64,
    pub month: TextEdit,
    pub units: TextEdit,
    pub note: TextEdit,
}

fn form(s: &mut State) -> &mut BillingForm {
    s.clients.page.edit.billing.get_or_insert_default()
}

fn plan(s: &mut State) -> &mut PlanForm {
    s.clients.page.edit.plan.get_or_insert_default()
}

fn count(s: &mut State) -> &mut CountForm {
    s.clients.page.edit.count.get_or_insert_default()
}

fn clear(s: &mut State) {
    s.error = None;
    s.note = None;
}

fn saved(s: &mut State, words: &str) {
    s.clients.page.edit = Edit::default();
    s.note = Some(words.into());
    reload(s);
}

/// The billing form filled with what is saved.
pub fn billing_form(m: &Money) -> Option<BillingForm> {
    let b = m.billing.as_ref()?;
    let terms = m.terms.as_ref()?;
    Some(BillingForm {
        frequency: b.schedule.frequency.clone(),
        day: TextEdit::new(b.schedule.day.to_string()),
        month: b.schedule.anchor_month,
        region: m.region?,
        days: terms.terms.terms_days,
        email: TextEdit::new(terms.terms.billing_email.clone()),
        preview: Some(Preview { current: b.current.clone(), next: b.next.clone() }),
    })
}

fn open_billing(s: &mut State) {
    clear(s);
    s.clients.page.edit.billing = billing_form(&s.clients.page.money);
}

fn schedule_of(f: &BillingForm) -> Result<Value, String> {
    let day: u32 = f.day.text.trim().parse().map_err(|_| "Choose a billing day from 1 to 31 (31 means the last day of shorter months).".to_string())?;
    Ok(json!({ "frequency": f.frequency, "day": day, "anchor_month": f.month }))
}

/// Asks what the typed schedule would give.
fn preview(s: &mut State) {
    let f = form(s);
    f.preview = None;
    let Ok(schedule) = schedule_of(f) else { return };
    if !(1..=31).contains(&schedule["day"].as_u64().unwrap_or(0)) {
        return;
    }
    let asked = schedule.clone();
    s.ask("preview_schedule", json!({ "schedule": schedule }), move |s, p: Preview| {
        let still = s.clients.page.edit.billing.as_ref().is_some_and(|f| schedule_of(f).is_ok_and(|x| x == asked));
        if still {
            form(s).preview = Some(p);
        }
    });
}

/// The schedule, then the tax region, then the terms: the first refusal stops it there.
fn save_billing(s: &mut State) {
    let Some(f) = &s.clients.page.edit.billing else { return };
    let client = s.clients.page.id;
    let schedule = match schedule_of(f) {
        Ok(v) => v,
        Err(e) => {
            s.error = Some(e);
            return;
        }
    };
    let region = f.region;
    let terms = json!({ "client_id": client, "terms_days": f.days, "billing_email": f.email.text.trim() });
    s.change("set_billing_schedule", json!({ "clientId": client, "schedule": schedule }), move |s, _: Value| {
        s.change("set_client_tax_region", json!({ "clientId": client, "regionId": region }), move |s, _: Value| {
            s.change("set_client_terms", json!({ "terms": terms }), |s, _: Value| saved(s, "Billing saved."));
        });
    });
}

/// The Billing card's button, and its form while open.
pub(super) fn billing(s: &State, m: &Money, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    if !can(s, "contracts.edit") {
        return None;
    }
    let Some(f) = &s.clients.page.edit.billing else {
        return Some(row().key("change").child(button("edit-billing", "Change billing", false, p).h(28.0).on_press(open_billing)));
    };
    let choices = &m.billing.as_ref()?.frequencies;
    let frequency = choices.iter().find(|c| c.key == f.frequency).map(|c| c.label.clone()).unwrap_or_default();
    let frequencies = choices.iter().map(|c| (c.label.clone(), c.key.clone())).collect();
    let months = MONTHS.iter().enumerate().map(|(i, x)| (x.to_string(), i as u32 + 1)).collect();
    let month = MONTHS.get(f.month.saturating_sub(1) as usize).copied().unwrap_or("January").to_string();
    let region_text = m.regions.iter().find(|r| Some(r.region.id) == f.region).map(|r| format!("{} ({})", r.region.name, r.rate_text)).unwrap_or_else(|| "No tax".into());
    let mut regions = vec![("No tax".to_string(), None)];
    regions.extend(m.regions.iter().filter(|r| !r.region.retired || Some(r.region.id) == f.region).map(|r| (format!("{} ({})", r.region.name, r.rate_text), Some(r.region.id))));
    let terms = &m.terms.as_ref()?.choices;
    let terms_text = terms.iter().find(|c| c.days == f.days).map(|c| c.label.clone()).unwrap_or_default();
    let terms = terms.iter().map(|c| (c.label.clone(), c.days)).collect();
    let named = |name: &str, control: El| {
        row().key(format!("line-{name}")).w_full().gap(8.0).items_center().child(row().w(110.0).min_w(110.0).child(t(name, BODY, p.muted))).child(control)
    };
    let day = field(&f.day, "cb-day", "Billing day", "1", p, |s| &mut form(s).day, save_billing).w(60.0);
    let periods = match &f.preview {
        Some(x) => format!("This period {}; next {}", x.current, x.next),
        None => "Type a billing day from 1 to 31.".into(),
    };
    Some(col().key("billing-form").w_full().gap(6.0)
        .child(named("Bills", pick(s, layer, "cb-frequency", "Billing frequency", frequency, frequencies, p, |s, v| {
            form(s).frequency = v;
            preview(s);
        }).w(200.0)))
        .child(named("On day", row().gap(8.0).child(day).child(button("cb-preview", "Preview", false, p).h(28.0).on_press(preview))))
        .children((f.frequency != "monthly").then(|| {
            named("Cycle starts in", pick(s, layer, "cb-month", "Cycle start month", month, months, p, |s, v| {
                form(s).month = v;
                preview(s);
            }).w(200.0))
        }))
        .child(t(periods, BODY, p.muted).key("preview").wrap())
        .child(named("Tax region", pick(s, layer, "cb-region", "Tax region", region_text, regions, p, |s, v| form(s).region = v).w(240.0)))
        .child(named("Payment terms", pick(s, layer, "cb-terms", "Payment terms", terms_text, terms, p, |s, v| form(s).days = v).w(240.0)))
        .child(named("Billing email", field(&f.email, "cb-email", "Billing email", "Empty: see below", p, |s| &mut form(s).email, save_billing).w(280.0)))
        .child(row().key("buttons").gap(8.0)
            .child(button("cb-save", "Save billing", true, p).h(28.0).on_press(save_billing))
            .child(button("cb-cancel", "Cancel", false, p).h(28.0).on_press(|s: &mut State| {
                clear(s);
                s.clients.page.edit.billing = None;
            }))))
}

/// The plan form filled with what is saved.
pub fn plan_form(v: &Plan) -> PlanForm {
    let hours = if v.prepaid_top_up_minutes == 0 { String::new() } else { (v.prepaid_top_up_minutes as f64 / 60.0).to_string() };
    PlanForm {
        enabled: v.enabled,
        start: TextEdit::new(v.start_on.clone()),
        publish: v.publish,
        email: TextEdit::new(v.email_to.clone()),
        statuses: v.charge_status_ids.clone(),
        apply_credit: v.apply_credit,
        top_up: TextEdit::new(hours),
    }
}

fn open_plan(s: &mut State) {
    clear(s);
    s.clients.page.edit.plan = s.clients.page.money.recurring.as_ref().map(|r| plan_form(&r.plan));
}

fn save_plan(s: &mut State) {
    let Some(f) = &s.clients.page.edit.plan else { return };
    let typed = f.top_up.text.trim();
    let hours = if typed.is_empty() { Some(0.0) } else { typed.parse::<f64>().ok().filter(|h| h.is_finite()) };
    let Some(hours) = hours else {
        s.error = Some(format!("{typed} is not a number of hours."));
        return;
    };
    let plan = json!({
        "client_id": s.clients.page.id,
        "enabled": f.enabled,
        "start_on": f.start.text.trim(),
        "publish": f.publish,
        "email_to": f.email.text.trim(),
        "charge_status_ids": f.statuses,
        "apply_credit": f.apply_credit,
        "prepaid_top_up_minutes": (hours * 60.0).round() as i64,
    });
    let on = f.enabled;
    s.change("save_recurring_plan", json!({ "plan": plan }), move |s, _: Value| {
        saved(s, if on { "Saved. The server runs it at the start of each period." } else { "Saved." });
    });
}

/// The Recurring invoices card's button, and its form while open.
pub(super) fn recurring_plan(s: &State, m: &Money, p: &Pal) -> Option<El> {
    if !can(s, "invoices.create") {
        return None;
    }
    let Some(f) = &s.clients.page.edit.plan else {
        return Some(row().key("change").child(button("edit-plan", "Change the plan", false, p).h(28.0).on_press(open_plan)));
    };
    let statuses = m.recurring.as_ref()?.statuses.iter().map(|x| {
        let id = x.key;
        checkbox(format!("rp-status-{id}"), &format!("Charges of {} tickets", x.label), &x.label, f.statuses.contains(&id), p, move |s| {
            let list = &mut plan(s).statuses;
            match list.iter().position(|x| *x == id) {
                Some(i) => {
                    list.remove(i);
                }
                None => list.push(id),
            }
        })
    });
    let none = if f.statuses.is_empty() { "(none ticked: every pending charge)" } else { "" };
    let line = |name: &str| row().key(format!("line-{name}")).w_full().gap(8.0).items_center().child(row().w(110.0).min_w(110.0).child(t(name, BODY, p.muted)));
    Some(col().key("plan-form").w_full().gap(6.0)
        .child(line("Runs")
            .child(checkbox("rp-on", "Recurring on", "On, from", f.enabled, p, |s| plan(s).enabled ^= true))
            .child(crate::picker::beside(field(&f.start, "rp-start", "Runs start", "2027-01-01", p, |s| &mut plan(s).start, save_plan).w(120.0), "rp-start", &f.start.text, p, |s: &mut State| &mut plan(s).start)))
        .child(line("Publish").child(checkbox("rp-publish", "Publish", "Finalize the invoice; off leaves a draft to check", f.publish, p, |s| plan(s).publish ^= true)))
        .child(line("Email to").child(field(&f.email, "rp-email", "Recurring email to", "Empty: do not email", p, |s| &mut plan(s).email, save_plan).w(280.0)))
        .child(line("Ticket charges").child(row().w(0.0).grow(1.0).shrink().gap(10.0).flex_wrap().items_center().children(statuses).child(t(none, BODY, p.muted))))
        .child(line("Credit").child(checkbox("rp-credit", "Apply credit", "Apply credit on account when there is any", f.apply_credit, p, |s| plan(s).apply_credit ^= true)))
        .child(line("Prepaid hours")
            .child(t("Top up by", BODY, p.ink))
            .child(field(&f.top_up, "rp-top-up", "Prepaid top-up hours", "0", p, |s| &mut plan(s).top_up, save_plan).w(70.0))
            .child(t("hours each run", BODY, p.ink)))
        .child(row().key("buttons").gap(8.0)
            .child(button("rp-save", "Save plan", true, p).h(28.0).on_press(save_plan))
            .child(button("rp-cancel", "Cancel", false, p).h(28.0).on_press(|s: &mut State| {
                clear(s);
                s.clients.page.edit.plan = None;
            }))))
}

fn record(s: &mut State) {
    let Some(f) = &s.clients.page.edit.count else { return };
    let args = json!({ "lineId": f.line, "month": f.month.text.trim(), "units": f.units.text, "note": f.note.text });
    s.change("record_usage", args, |s, words: String| saved(s, &words));
}

/// Under a usage line: the button to record a count, and its form while open.
pub(super) fn usage(s: &State, line: i64, next_month: &str, p: &Pal) -> Option<El> {
    if !can(s, "contracts.edit") {
        return None;
    }
    let Some(f) = s.clients.page.edit.count.as_ref().filter(|f| f.line == line) else {
        let month = next_month.to_string();
        return Some(row().key("record").child(button(format!("count-{line}"), "Record a count", false, p).h(24.0).on_press(move |s: &mut State| {
            clear(s);
            s.clients.page.edit.count = Some(CountForm { line, month: TextEdit::new(month.clone()), ..Default::default() });
        })));
    };
    Some(row().key("count-form").w_full().gap(8.0).items_center().flex_wrap()
        .child(t("From month", BODY, p.muted))
        .child(field(&f.month, "uc-month", "Count month", "2027-01", p, |s| &mut count(s).month, record).w(90.0))
        .child(field(&f.units, "uc-units", "Count", "Count", p, |s| &mut count(s).units, record).w(80.0))
        .child(field(&f.note, "uc-note", "Count note", "Note", p, |s| &mut count(s).note, record).w(220.0))
        .child(button("uc-save", "Record", true, p).h(28.0).on_press(record))
        .child(button("uc-cancel", "Cancel", false, p).h(28.0).on_press(|s: &mut State| {
            clear(s);
            s.clients.page.edit.count = None;
        })))
}
