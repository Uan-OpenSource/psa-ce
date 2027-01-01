//! My account: the theme, your own email address and your own password.

use super::{head, labelled, refresh_me};
use crate::data::Me;
use crate::theme::*;
use crate::widgets::{card, field, pick};
use crate::State;
use rune::{El, TextEdit, Tx, col, row, text_input};
use serde_json::{Value, json};

#[derive(Default)]
pub struct Account {
    pub email: TextEdit,
    pub old: TextEdit,
    pub next: TextEdit,
    pub again: TextEdit,
}

impl Account {
    pub fn start(&mut self, me: Option<&Me>) {
        self.email = TextEdit::new(me.map(|m| m.email.clone()).unwrap_or_default());
    }
}

const THEMES: [(&str, &str); 3] = [("system", "Follow the system"), ("uan-dark", "Uan Dark"), ("uan-light", "Uan Light")];

/// Draws it at once and keeps it with the person on the server.
pub fn choose_theme(s: &mut State, theme: &'static str) {
    (s.system_theme, s.light) = chosen(Some(theme));
    if let Some(me) = &mut s.me {
        me.theme = Some(theme.to_string());
    }
    s.ask("set_my_theme", json!({ "theme": theme }), |_, _: Value| {});
}

fn save_email(s: &mut State) {
    let email = s.settings.account.email.text.clone();
    s.change("set_own_email", json!({ "email": email }), |s, said: String| {
        s.note = Some(said);
        refresh_me(s);
    });
}

fn change_password(s: &mut State) {
    let a = &s.settings.account;
    if a.next.text != a.again.text {
        s.note = None;
        s.error = Some("The two new passwords are not the same.".to_string());
        return;
    }
    let args = json!({ "old": a.old.text.clone(), "new": a.next.text.clone() });
    s.change("change_own_password", args, |s, _: Value| {
        let a = &mut s.settings.account;
        (a.old, a.next, a.again) = Default::default();
        s.note = Some("Your password is changed. Use it next time you sign in.".to_string());
    });
}

fn secret(edit: &TextEdit, key: &'static str, label: &str, p: &Pal, at: fn(&mut State) -> &mut TextEdit) -> El {
    let input = text_input(edit, BODY).key(key).label(label.to_string()).color(p.ink).single_line().secure()
        .on_edit(at).on_submit(|s: &mut State, _: &mut Tx| change_password(s));
    crate::widgets::input_box(input, p).key(format!("box-{key}")).w(300.0)
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let Some(me) = &s.me else { return col() };
    let a = &s.settings.account;
    let roles = if me.role_names.is_empty() { "none".to_string() } else { me.role_names.join(", ") };
    let stored = me.theme.as_deref().unwrap_or("uan-dark");
    let current = match stored {
        "light" => "Uan Light",
        "dark" => "Uan Dark",
        other => THEMES.iter().find(|t| t.0 == other).map_or("Uan Dark", |t| t.1),
    };
    let options = THEMES.iter().map(|(key, name)| (name.to_string(), *key)).collect();
    let theme = card("Theme", p)
        .child(row().key("theme-row").child(pick(s, layer, "theme", "Theme", current.to_string(), options, p, choose_theme).w(220.0)))
        .child(t("Kept with you on the server, so it follows you to another computer.", BODY, p.muted).wrap());
    let email = card("My email", p)
        .child(t("SLA escalations for a board you manage are emailed here; with no address, to the board's escalation email.", BODY, p.muted).wrap())
        .child(labelled("My email", row().gap(8.0)
            .child(field(&a.email, "my-email", "My email address", "Optional", p, |s: &mut State| &mut s.settings.account.email, save_email).w(300.0))
            .child(button("save-email", "Save email", false, p).h(28.0).on_press(save_email)), p));
    let password = card("Change my password", p)
        .child(labelled("Current password", secret(&a.old, "old-password", "Current password", p, |s| &mut s.settings.account.old), p))
        .child(labelled("New password", secret(&a.next, "new-password", "My new password", p, |s| &mut s.settings.account.next), p))
        .child(labelled("New password again", secret(&a.again, "again-password", "My new password again", p, |s| &mut s.settings.account.again), p))
        .child(labelled("", button("change-password", "Change password", true, p).h(28.0).on_press(change_password), p));
    col().key("account").w_full().max_w(720.0).gap(10.0)
        .child(head("My account", format!("Signed in as {} ({}), roles: {roles}.", me.user.name, me.user.username), p))
        .child(theme)
        .child(email)
        .child(password)
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let a = &s.settings.account;
    let email = s.me.as_ref().map_or("", |m| m.email.as_str());
    a.email.text.trim() != email || [&a.old, &a.next, &a.again].iter().any(|e| !e.text.is_empty())
}
