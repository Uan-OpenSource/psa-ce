//! Credits: how long credit on account lasts, and when the client is reminded.

use super::{Settings, head, locked, may_change};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, field};
use crate::State;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
pub struct Stored {
    expire_days: i64,
    remind_days: i64,
}

#[derive(Deserialize)]
pub struct View {
    settings: Stored,
    mail_ready: bool,
}

#[derive(Default)]
pub struct Credits {
    loaded: bool,
    /// The two numbers as they were read.
    saved: (String, String),
    expire: TextEdit,
    remind: TextEdit,
    mail_ready: bool,
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![part("credit_expiry_settings", json!({}), |s: &mut Settings, v: View| {
        s.credits = Credits { loaded: true, saved: (v.settings.expire_days.to_string(), v.settings.remind_days.to_string()), expire: TextEdit::new(v.settings.expire_days.to_string()), remind: TextEdit::new(v.settings.remind_days.to_string()), mail_ready: v.mail_ready };
    })]
}

/// Nothing typed is 0; anything but a whole number is refused by the server.
fn days(edit: &TextEdit) -> i64 {
    let text = edit.text.trim();
    if text.is_empty() { 0 } else { text.parse().unwrap_or(-1) }
}

fn submit(s: &mut State) {
    let f = &s.settings.credits;
    if !f.loaded || !may_change(s) {
        return;
    }
    let args = json!({ "expireDays": days(&f.expire), "remindDays": days(&f.remind) });
    super::save(s, "set_credit_expiry_settings", args, "Saved. It applies to credit made from now on; credit already made keeps its date.");
}

pub fn view(s: &State, p: &Pal) -> El {
    let f = &s.settings.credits;
    let change = may_change(s);
    let out = col().key("credits").w_full().max_w(720.0).gap(10.0).child(head("Credits",
        "Credit on account can expire. Credit made from now on gets an expiry date this many days after it is made (0: it never expires; a credit note can still be given a date of its own, and anyone with the permission Set credit expiry can change one credit's date on the client page). The server writes an Expired line in the client's credit history the day after the last usable day, and expired credit can no longer be applied. A reminder goes to the client once, from the template Credit expiry reminder email, this many days before.", p));
    if !f.loaded {
        return out.child(t("Loading…", BODY, p.muted));
    }
    let no_mail = (!f.mail_ready).then(|| banner("Email is not set up yet, so no reminder can go. An administrator sets the mail server in Settings > Email.", false, p).key("no-mail"));
    let expire = field(&f.expire, "expire-days", "Credit expires after days", "", p, |s: &mut State| &mut s.settings.credits.expire, submit).w(90.0);
    let remind = field(&f.remind, "remind-days", "Credit reminder days", "", p, |s: &mut State| &mut s.settings.credits.remind, submit).w(90.0);
    let named = |label: &str, control: El| row().key(format!("f-{label}")).gap(8.0).items_center().child(row().w(330.0).min_w(330.0).child(t(label, BODY, p.muted))).child(control);
    out.children(no_mail).child(card("Credit expiry", p)
        .child(t("Days before new credit expires, and when the client is reminded. 0 turns either off.", BODY, p.muted))
        .child(named("New credit expires after (days, 0 = never)", locked(expire, change)))
        .child(named("Remind the client this many days before (0 = none)", locked(remind, change)))
        .children(change.then(|| row().key("save-row").child(button("save-credits", "Save credit settings", true, p).h(28.0).on_press(submit)))))
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let f = &s.settings.credits;
    f.loaded && (f.expire.text.as_str(), f.remind.text.as_str()) != (f.saved.0.as_str(), f.saved.1.as_str())
}
