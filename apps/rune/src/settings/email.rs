//! Email: the mail server the PSA sends through, a test send and the send log. The stored password
//! is never read back; the box only takes a new one.

use super::{Settings, head, labelled, locked, may_change, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, empty, field, grid, input_box, pick};
use crate::State;
use rune::{El, TextEdit, Tx, col, row, text_input};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
pub struct Stored {
    host: String,
    port: i64,
    security: String,
    username: String,
    from_address: String,
    from_name: String,
    reply_to: String,
}

#[derive(Deserialize, Clone)]
pub struct Choice {
    key: String,
    label: String,
}

#[derive(Deserialize)]
pub struct View {
    settings: Stored,
    password_set: bool,
    securities: Vec<Choice>,
}

#[derive(Deserialize)]
pub struct Sent {
    state: String,
    to: String,
    subject: String,
    error: String,
}

#[derive(Deserialize)]
pub struct LogRow {
    entry: Sent,
    kind_label: String,
    when: String,
    state_text: String,
}

#[derive(Default)]
pub struct Email {
    loaded: bool,
    /// The boxes as they were read.
    saved: Vec<String>,
    host: TextEdit,
    port: TextEdit,
    security: String,
    securities: Vec<Choice>,
    username: TextEdit,
    password: TextEdit,
    password_set: bool,
    from_address: TextEdit,
    from_name: TextEdit,
    reply_to: TextEdit,
    test_to: TextEdit,
    log: Vec<LogRow>,
}

impl Email {
    fn typed(&self) -> Vec<String> {
        let texts = [&self.host, &self.port, &self.username, &self.password, &self.from_address, &self.from_name, &self.reply_to];
        texts.iter().map(|e| e.text.clone()).chain([self.security.clone()]).collect()
    }
}

pub fn parts() -> Vec<Part<Settings>> {
    vec![
        part("mail_settings", json!({}), |s: &mut Settings, v: View| {
            let c = v.settings;
            let f = &mut s.email;
            f.loaded = true;
            f.host = TextEdit::new(c.host);
            f.port = TextEdit::new(if c.port == 0 { String::new() } else { c.port.to_string() });
            f.security = c.security;
            f.securities = v.securities;
            f.username = TextEdit::new(c.username);
            f.password = TextEdit::default();
            f.password_set = v.password_set;
            f.from_address = TextEdit::new(c.from_address);
            f.from_name = TextEdit::new(c.from_name);
            f.reply_to = TextEdit::new(c.reply_to);
            f.saved = f.typed();
        }),
        part("mail_log", json!({}), |s: &mut Settings, log: Vec<LogRow>| s.email.log = log),
    ]
}

fn submit(s: &mut State) {
    let f = &s.settings.email;
    if !f.loaded || !may_change(s) {
        return;
    }
    let port: i64 = f.port.text.chars().filter(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0);
    let settings = json!({
        "host": f.host.text, "port": port, "security": f.security, "username": f.username.text,
        "from_address": f.from_address.text, "from_name": f.from_name.text, "reply_to": f.reply_to.text,
    });
    let password = if f.password.text.is_empty() { Value::Null } else { json!(f.password.text) };
    s.change("save_mail_settings", json!({ "settings": settings, "password": password }), |s, _: Value| {
        s.note = Some("Email settings saved.".to_string());
        reload(s);
    });
}

fn test(s: &mut State) {
    if s.saving {
        return;
    }
    let to = s.settings.email.test_to.text.clone();
    s.change("send_test_mail", json!({ "to": to }), |s, said: String| s.note = Some(said));
    // Asked for after the send, so it shows how that went, refused or not. What was typed stays.
    s.ask("mail_log", json!({}), |s, log: Vec<LogRow>| s.settings.email.log = log);
}

fn password(f: &Email, p: &Pal) -> El {
    let hint = if f.password_set { "Kept; type to change it" } else { "Not set" };
    let input = text_input(&f.password, BODY).key("mail-password").label("Mail password".to_string()).color(p.ink).placeholder(hint.to_string(), p.muted).single_line().secure()
        .on_edit(|s: &mut State| &mut s.settings.email.password).on_submit(|s: &mut State, _: &mut Tx| submit(s));
    input_box(input, p).key("box-mail-password")
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let f = &s.settings.email;
    let change = may_change(s);
    let out = col().key("email").w_full().gap(10.0).child(head("Email",
        "The mail server the PSA sends invoices, reminders and ticket replies through. Sending happens on the PSA server, so an email that fails is tried again later (after 5 minutes, 30 minutes and 2 hours) even with no desktop open.", p));
    if !f.loaded {
        return out.child(t("Loading…", BODY, p.muted));
    }
    let line = |edit: &TextEdit, key: &'static str, label: &str, hint: &str, width: f32, at: fn(&mut State) -> &mut TextEdit| {
        labelled(label, locked(field(edit, key, label, hint, p, at, submit).w(width), change), p)
    };
    let current = f.securities.iter().find(|c| c.key == f.security).map_or_else(|| f.security.clone(), |c| c.label.clone());
    let options = f.securities.iter().map(|c| (c.label.clone(), c.key.clone())).collect();
    let security = pick(s, layer, "security", "Security", current, options, p, |s, key: String| s.settings.email.security = key).w(260.0);
    let server = card("Mail server", p)
        .child(line(&f.host, "mail-host", "Mail server", "smtp.example.com", 300.0, |s| &mut s.settings.email.host))
        .child(line(&f.port, "mail-port", "Port", "", 90.0, |s| &mut s.settings.email.port))
        .child(labelled("Security", locked(security, change), p))
        .child(line(&f.username, "mail-user", "User name", "Empty if the server needs no sign-in", 300.0, |s| &mut s.settings.email.username))
        .child(labelled("Password", locked(password(f, p).w(300.0), change), p))
        .child(line(&f.from_address, "mail-from", "From address", "billing@example.com", 300.0, |s| &mut s.settings.email.from_address))
        .child(line(&f.from_name, "mail-name", "From name", "", 300.0, |s| &mut s.settings.email.from_name))
        .child(line(&f.reply_to, "mail-reply", "Reply-to", "Empty: the from address", 300.0, |s| &mut s.settings.email.reply_to))
        .child(labelled("", locked(button("save-mail", "Save", true, p).h(28.0).label("Save email settings".to_string()).on_press(submit), change), p));
    let tester = change.then(|| {
        card("Test", p).child(row().gap(8.0).items_center()
            .child(field(&f.test_to, "test-to", "Test address", "you@example.com", p, |s: &mut State| &mut s.settings.email.test_to, test).w(300.0))
            .child(button("send-test", "Send a test email", false, p).h(28.0).on_press(test)))
    });
    let rows = f.log.iter().enumerate().map(|(i, r)| {
        let state = if r.entry.error.is_empty() { r.state_text.clone() } else { format!("{}: {}", r.state_text, r.entry.error) };
        let colour = match r.entry.state.as_str() {
            "failed" => p.bad,
            "queued" => p.ink,
            _ => p.muted,
        };
        let word = |w: &str| cut(w.to_string(), BODY, p.ink);
        (format!("mail-{i}"), vec![word(&r.when), word(&r.kind_label), word(&r.entry.to), word(&r.entry.subject), t(state, BODY, colour).wrap()])
    }).collect();
    let log = card("Send log", p)
        .children(f.log.is_empty().then(|| empty("Nothing sent yet.", p)))
        .children((!f.log.is_empty()).then(|| grid(&[("When", 120.0), ("What", 110.0), ("To", 170.0), ("Subject", 220.0), ("State", 0.0)], rows, p)));
    out.child(col().key("server").w(520.0).child(server)).children(tester.map(|t| col().key("tester").w(520.0).child(t))).child(log)
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let f = &s.settings.email;
    f.loaded && f.typed() != f.saved
}
