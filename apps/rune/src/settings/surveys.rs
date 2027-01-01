//! Satisfaction surveys: on or off, how often one contact may be asked, and the score that opens a
//! follow-up for the board's manager.

use super::{Settings, head, locked, may_change};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, field, pick};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct Stored {
    enabled: bool,
    throttle_days: i64,
    low_score: i64,
}

#[derive(Default)]
pub struct Surveys {
    loaded: bool,
    /// As it was read.
    saved: (bool, String, i64),
    enabled: bool,
    days: TextEdit,
    low: i64,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("survey_settings", json!({}), |s: &mut Settings, v: Stored| {
        s.surveys = Surveys { loaded: true, saved: (v.enabled, v.throttle_days.to_string(), v.low_score), enabled: v.enabled, days: TextEdit::new(v.throttle_days.to_string()), low: v.low_score };
    })]
}

fn submit(s: &mut State) {
    let f = &s.settings.surveys;
    if !f.loaded || !may_change(s) {
        return;
    }
    let days: i64 = f.days.text.trim().parse().unwrap_or(0);
    let said = if f.enabled { "Saved. Each newly resolved ticket's contact is asked for a rating." } else { "Saved. No surveys go out." };
    let args = json!({ "settings": { "enabled": f.enabled, "throttle_days": days, "low_score": f.low } });
    super::save(s, "set_survey_settings", args, said);
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let f = &s.settings.surveys;
    let change = may_change(s);
    let out = col().key("surveys").w_full().max_w(720.0).gap(10.0).child(head("Satisfaction surveys",
        "The email has five links, one per score. Each opens an email to your reply address with the subject \"Rating N [T-004821]\"; email intake (Settings > Integrations > Email intake) records it on the ticket with any comment the contact writes. Email must be set up, and intake must read the reply address.", p));
    if !f.loaded {
        return out.child(t("Loading…", BODY, p.muted));
    }
    let on = checkbox("send-surveys", "Send surveys", "Email the contact a 1 to 5 rating when a ticket is resolved", f.enabled, p, |s: &mut State| {
        s.settings.surveys.enabled = !s.settings.surveys.enabled;
    });
    let days = field(&f.days, "throttle-days", "Survey throttle days", "", p, |s: &mut State| &mut s.settings.surveys.days, submit).w(60.0);
    let options = (1..=4).map(|n: i64| (n.to_string(), n)).collect();
    let low = pick(s, layer, "low-score", "Low score", f.low.to_string(), options, p, |s, n: i64| s.settings.surveys.low = n).w(60.0);
    let rules = card("Survey rules", p)
        .child(t("Whether to ask, how often, and which scores open a follow-up.", BODY, p.muted))
        .child(row().key("on").child(locked(on, change)))
        .child(row().key("days").gap(6.0).items_center().child(t("Ask one contact at most once in", BODY, p.ink)).child(locked(days, change)).child(t("days", BODY, p.ink)))
        .child(row().key("low").gap(6.0).items_center().child(t("A score of", BODY, p.ink)).child(locked(low, change)).child(t("or under opens a follow-up ticket for the board's manager", BODY, p.ink)))
        .children(change.then(|| row().key("save-row").child(button("save-surveys", "Save survey settings", true, p).h(28.0).on_press(submit))));
    out.child(rules)
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let f = &s.settings.surveys;
    f.loaded && (f.enabled, f.days.text.as_str(), f.low) != (f.saved.0, f.saved.1.as_str(), f.saved.2)
}
