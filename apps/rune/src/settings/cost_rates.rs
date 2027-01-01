//! Cost rates: what each person costs an hour, from a date. A rate is never edited: a change is a
//! later date.

use super::{Settings, head, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, field, grid, pick};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct Rate {
    from: String,
    rate_text: String,
}

#[derive(Deserialize)]
pub struct Person {
    tech_id: i64,
    name: String,
    current: String,
    rates: Vec<Rate>,
}

#[derive(Deserialize)]
pub struct View {
    people: Vec<Person>,
    today: String,
    can_set: bool,
}

#[derive(Default)]
pub struct CostRates {
    view: Option<View>,
    person: Option<i64>,
    from: TextEdit,
    rate: TextEdit,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("cost_rates", json!({}), |s: &mut Settings, v: View| {
        s.cost_rates.from = TextEdit::new(v.today.clone());
        s.cost_rates.view = Some(v);
    })]
}

fn submit(s: &mut State) {
    if !may_change(s) {
        return;
    }
    let f = &s.settings.cost_rates;
    let Some(person) = f.person else {
        s.error = Some("Choose a person.".to_string());
        return;
    };
    let today = f.view.as_ref().map_or("", |v| v.today.as_str());
    let from = if f.from.text.trim().is_empty() { today } else { f.from.text.trim() };
    let args = json!({ "techId": person, "from": from, "rate": f.rate.text });
    s.change("set_cost_rate", args, |s, _: i64| {
        s.settings.cost_rates.rate = TextEdit::default();
        s.note = Some("The rate is saved.".to_string());
        reload(s);
    });
}

fn form(s: &State, v: &View, p: &Pal, layer: &mut Vec<El>) -> El {
    let f = &s.settings.cost_rates;
    let current = v.people.iter().find(|x| Some(x.tech_id) == f.person).map_or("Choose...", |x| x.name.as_str()).to_string();
    let options = v.people.iter().map(|x| (x.name.clone(), x.tech_id)).collect();
    let person = pick(s, layer, "rate-person", "Cost rate person", current, options, p, |s, id: i64| s.settings.cost_rates.person = Some(id)).w(200.0);
    let from = field(&f.from, "rate-from", "Cost rate from", &v.today, p, |s: &mut State| &mut s.settings.cost_rates.from, submit).w(120.0);
    let rate = field(&f.rate, "rate-cost", "Cost per hour", "45.00", p, |s: &mut State| &mut s.settings.cost_rates.rate, submit).w(100.0);
    let named = |label: &str, control: El| col().key(format!("f-{label}")).gap(2.0).child(t(label, SMALL, p.muted)).child(control);
    card("Add a rate", p)
        .child(t("To change a rate, add one from a later date.", BODY, p.muted))
        .child(row().w_full().gap(10.0).items_end()
            .child(named("Person", person))
            .child(named("From", from))
            .child(named("Cost per hour ($)", rate))
            .child(button("save-rate", "Save rate", true, p).h(28.0).on_press(submit)))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.cost_rates;
    let out = col().key("cost-rates").w_full().max_w(900.0).gap(10.0).child(head("Cost rates",
        "What each person costs us per hour, from a date. Time logged on a day costs its minutes at the rate in force that day; time before a person's first rate has no cost rate and is counted in Reports > Profit, not guessed. Only people who may see costs see this; technicians never see anyone's rate.", p));
    let Some(v) = &page.view else { return out.child(t("Loading…", BODY, p.muted)) };
    let rows = v.people.iter().map(|x| {
        let history = if x.rates.is_empty() { "No rate set".to_string() } else { x.rates.iter().map(|r| format!("{}  {}", r.from, r.rate_text)).collect::<Vec<_>>().join("   ·   ") };
        (format!("person-{}", x.tech_id), vec![cut(x.name.clone(), BODY, p.ink), t(x.current.clone(), BODY, p.ink), t(history, BODY, p.muted).wrap()])
    }).collect();
    let table = card("Cost by person", p)
        .child(t("Today's rate and the history. A rate applies from its date to the next one.", BODY, p.muted))
        .child(grid(&[("Person", 180.0), ("Today", 100.0), ("History (from, per hour)", 0.0)], rows, p));
    out.child(table).children(v.can_set.then(|| form(s, v, p, layer)))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let f = &s.settings.cost_rates;
    let today = f.view.as_ref().map_or("", |v| v.today.as_str());
    !f.rate.text.trim().is_empty() || f.view.is_some() && f.from.text.trim() != today
}
