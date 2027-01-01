//! Payment reminders: the days late a reminder goes out on. The server sends them on its own.

use super::{Settings, head, labelled, locked, may_change};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, field};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct Stored {
    enabled: bool,
}

#[derive(Deserialize)]
pub struct View {
    settings: Stored,
    steps_text: String,
    mail_ready: bool,
    overdue_now: i64,
}

#[derive(Default)]
pub struct Reminders {
    loaded: bool,
    /// As it was read.
    saved: (bool, String),
    enabled: bool,
    steps: TextEdit,
    mail_ready: bool,
    overdue: i64,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("reminder_settings", json!({}), |s: &mut Settings, v: View| {
        s.reminders = Reminders { loaded: true, saved: (v.settings.enabled, v.steps_text.clone()), enabled: v.settings.enabled, steps: TextEdit::new(v.steps_text), mail_ready: v.mail_ready, overdue: v.overdue_now };
    })]
}

fn submit(s: &mut State) {
    let f = &s.settings.reminders;
    if !f.loaded || !may_change(s) {
        return;
    }
    let said = if f.enabled { "Saved. The server sends reminders on this schedule within a minute." } else { "Saved. No reminders are sent." };
    let args = json!({ "enabled": f.enabled, "steps": f.steps.text });
    super::save(s, "save_reminder_settings", args, said);
}

pub fn view(s: &State, p: &Pal) -> El {
    let f = &s.settings.reminders;
    let change = may_change(s);
    let out = col().key("reminders").w_full().max_w(720.0).gap(10.0).child(head("Payment reminders",
        "The server emails a reminder, with the invoice attached, when an invoice is the given number of days past its due date. Each reminder goes once per invoice; if several are due at once (the server was off), only the latest goes. Payment terms are set per client on the client page, and in Our company for everyone else.", p));
    if !f.loaded {
        return out.child(t("Loading…", BODY, p.muted));
    }
    let no_mail = (!f.mail_ready).then(|| banner("Email is not set up yet, so no reminder can go. An administrator sets the mail server in Settings > Email.", false, p).key("no-mail"));
    let on = checkbox("send-reminders", "Send reminders", "Send overdue reminders", f.enabled, p, |s: &mut State| s.settings.reminders.enabled = !s.settings.reminders.enabled);
    let steps = field(&f.steps, "reminder-days", "Reminder days", "", p, |s: &mut State| &mut s.settings.reminders.steps, submit).w(200.0);
    out.children(no_mail).child(card("Reminder schedule", p)
        .child(t("Whether reminders go out, and how many days late.", BODY, p.muted))
        .child(row().key("on").child(locked(on, change)))
        .child(labelled("Days late", locked(steps, change), p))
        .child(t(format!("Overdue now: {} invoices.", f.overdue), BODY, p.muted))
        .children(change.then(|| row().key("save-row").child(button("save-reminders", "Save reminders", true, p).h(28.0).on_press(submit)))))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let f = &s.settings.reminders;
    f.loaded && (f.enabled, f.steps.text.as_str()) != (f.saved.0, f.saved.1.as_str())
}
