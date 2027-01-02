//! A team server, before sign-in: joining one, saying where the
//! data is, and what to do when the chosen one cannot be reached. The work itself is
//! `psa_server::host`. Also what a screen does when others change the data, or a team server ends
//! the sign-in.

use crate::theme::*;
use crate::widgets::field;
use crate::{Screen, State};
use psa_server::TeamStatus;
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde_json::json;

/// What comes back from trying to join: "connected", "new_server", "changed" or "enrol".
#[derive(Deserialize, Clone, Default)]
pub struct Answer {
    status: String,
    #[serde(default)]
    fingerprint: String,
    #[serde(default)]
    message: String,
}

#[derive(Default)]
pub struct Team {
    pub status: Option<TeamStatus>,
    /// The join form is open.
    joining: bool,
    address: TextEdit,
    code: TextEdit,
    /// Why the last try did not connect, and the address it was for.
    answer: Option<(String, Answer)>,
}

/// On a team server now, or meant to be.
fn on_team(s: &State) -> bool {
    s.team.status.as_ref().is_some_and(|t| t.mode == "team")
}

/// The chosen team server could not be reached at start.
fn unreached(s: &State) -> Option<&TeamStatus> {
    s.team.status.as_ref().filter(|t| t.mode == "team" && t.problem.is_some())
}

/// Where the data is comes first: a team server that cannot be reached is said plainly.
pub fn start(s: &mut State) {
    s.ask("team_status", json!({}), |s, status: TeamStatus| {
        let reached = status.mode != "team" || status.problem.is_none();
        s.team.status = Some(status);
        if reached {
            crate::signin::start(s);
        }
    });
}

/// Joined or left a team server: nobody is signed in on the other side; start again.
pub fn start_again(s: &mut State) {
    let mut backend = s.backend.take();
    if let Some(b) = &mut backend {
        b.forget();
    }
    *s = State { backend, light: s.light, system_theme: s.system_theme, ..Default::default() };
    start(s);
    crate::schedule::start(s);
}

/// A team server ends a sign-in left unused, or when the person or computer is taken away: back
/// to the sign-in screen, saying why. False when `error` is something else.
pub fn signed_out(s: &mut State, error: &str) -> bool {
    let ended = error.starts_with("Nobody is signed in") || error.starts_with("You were signed out");
    if !(ended && on_team(s) && s.me.is_some()) {
        return false;
    }
    start_again(s);
    s.error = Some(error.to_string());
    true
}

/// Someone on another computer changed the data: the screen that is open reads it again. What
/// reading would drop, because it is being typed, is left until it is opened again.
pub fn refresh(s: &mut State) {
    if s.me.is_none() {
        return;
    }
    match s.screen {
        Screen::Dashboard if s.dashboard.list.is_none() && s.dashboard.stopping.is_none() => crate::dashboard::load(s),
        Screen::Queue => crate::queue::load(s),
        Screen::Schedule if !s.schedule.date.is_empty() => crate::schedule::load(s),
        Screen::Ticket => crate::ticket::reload(s),
        Screen::Settings if s.settings.page == "team" => crate::settings::team::load(s),
        Screen::Unsorted => crate::unsorted::load(s),
        Screen::Clients => crate::clients::load(s),
        Screen::Assets => crate::assets::load(s),
        Screen::Projects => crate::projects::refresh(s),
        Screen::Timesheets => crate::timesheets::load(s),
        Screen::Invoices => crate::invoices::refresh(s),
        Screen::Contracts => crate::contracts::refresh(s),
        Screen::Quotes => crate::quotes::refresh(s),
        Screen::Owed => crate::owed::load(s),
        Screen::Accounting => crate::accounting::refresh(s),
        Screen::Reports => crate::reports::refresh(s),
        // New ticket is all typing, and the rest of Settings is forms.
        _ => {}
    }
    crate::unsorted::count(s);
}

fn joined(s: &mut State, address: String, answer: Answer) {
    s.saving = false;
    if answer.status == "connected" {
        start_again(s);
    } else {
        s.team.answer = Some((address, answer));
    }
}

fn join(s: &mut State) {
    let address = s.team.address.text.trim().to_string();
    if address.is_empty() {
        return;
    }
    let code = s.team.code.text.trim().to_string();
    s.team.answer = None;
    s.change("team_connect", json!({ "address": address.clone(), "code": code }), move |s, a: Answer| joined(s, address, a));
}

fn trust(s: &mut State) {
    let Some((address, answer)) = s.team.answer.clone() else { return };
    s.change("team_trust", json!({ "address": address.clone(), "fingerprint": answer.fingerprint }), move |s, a: Answer| joined(s, address, a));
}

fn retry(s: &mut State) {
    let Some(address) = unreached(s).and_then(|t| t.addresses.first().cloned()) else { return };
    s.change("team_connect", json!({ "address": address }), |s, a: Answer| {
        s.saving = false;
        if a.status == "connected" {
            start_again(s);
        } else {
            s.error = Some(if a.message.is_empty() { format!("The server's fingerprint is {}.", a.fingerprint) } else { a.message });
        }
    });
}

fn leave(s: &mut State) {
    s.change("team_leave", json!({}), |s, _: TeamStatus| start_again(s));
}

fn sentence(text: impl Into<String>, color: rune::Color) -> El {
    t(text, BODY, color).wrap()
}

fn labelled(label: &str, input: El, p: &Pal) -> El {
    col().key(format!("join-{label}")).w_full().gap(4.0).child(t(label, SMALL, p.muted)).child(input)
}

fn join_form(s: &State, p: &Pal) -> El {
    let address = field(&s.team.address, "join-address", "Server address", "192.168.1.20:47320", p, |s: &mut State| &mut s.team.address, join);
    let code = field(&s.team.code, "join-code", "Join code", "ABCD-EFGH-JKLM", p, |s: &mut State| &mut s.team.code, join);
    let answer = s.team.answer.as_ref().map(|(_, a)| {
        if a.status == "new_server" {
            col().key("new-server").w_full().gap(6.0).px(10.0).py(8.0).radius(5.0).fill(p.warn_soft)
                .child(sentence("This server is new to this computer. Its fingerprint is", p.ink))
                .child(t(a.fingerprint.clone(), STRONG, p.ink).selectable(true).wrap())
                .child(sentence("Trust it only if it matches the fingerprint the server shows; or enter a code, which checks it for you.", p.ink))
                .child(row().child(button("trust", "It matches: trust this server", false, p).on_press(trust)))
        } else {
            banner(&a.message, true, p).key("join-answer")
        }
    });
    col().key("join").w_full().gap(10.0)
        .child(t("Join a team server", STRONG, p.ink))
        .child(sentence("The data then stays on the team server; this computer keeps no copy. Ask whoever manages users for a code for this computer.", p.muted))
        .child(labelled("Server address", address, p))
        .child(labelled("Code for this computer", code, p))
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .children(answer)
        .child(row().w_full().gap(8.0)
            .child(button("join-go", if s.saving { "Connecting…" } else { "Join" }, true, p).grow(1.0).on_press(join))
            .child(button("join-cancel", "Cancel", false, p).on_press(|s: &mut State| {
                s.team.joining = false;
                s.team.answer = None;
                s.error = None;
            })))
}

/// Under the sign-in form: where the data is, and the way to join or leave a team server.
fn bar(s: &State, p: &Pal) -> Option<El> {
    let status = s.team.status.as_ref()?;
    let out = col().key("team-bar").gap(6.0).items_center();
    Some(match status.mode.as_str() {
        "team" => out
            .child(sentence(format!("Signing in to the team server at {}", status.addresses.first().map_or("", String::as_str)), p.muted))
            .child(button("leave", "Work on this computer only", false, p).on_press(leave)),
        "sharing" => out.child(sentence("This computer's data is shared with the team.", p.muted)),
        _ => out
            .child(sentence("Working on this computer's own data file.", p.muted))
            .child(button("join-open", "Join a team server", false, p).on_press(|s: &mut State| {
                s.team.joining = true;
                s.error = None;
            })),
    })
}

fn card(p: &Pal) -> El {
    col().key("team-card").w(360.0).gap(12.0).padding(20.0).radius(8.0).fill(p.panel).border(1.0, p.line).child(row().key("logo").child(crate::logo::lockup(30.0, p.light)))
}

fn centred(card: El, p: &Pal) -> El {
    col().w_full().h_full().center().fill(p.bg).child(card)
}

/// What is shown while nobody is signed in: the join form, the team server that cannot be reached,
/// or the sign-in form with where the data is under it.
pub fn signin_view(s: &State, p: &Pal) -> El {
    if let Some(status) = unreached(s) {
        let why = s.error.clone().or_else(|| status.problem.clone()).unwrap_or_default();
        return centred(
            card(p)
                .child(t("The team server cannot be reached", TITLE, p.ink).key("unreached").wrap())
                .child(banner(&why, true, p))
                .child(row().gap(8.0)
                    .child(button("retry", if s.saving { "Connecting…" } else { "Try again" }, true, p).on_press(retry))
                    .child(button("leave", "Work on this computer only", false, p).on_press(leave))),
            p,
        );
    }
    if s.team.joining {
        return centred(card(p).child(join_form(s, p)), p);
    }
    // An error is shown with the box, so that it is never "Opening" for good.
    if !s.signin.known && s.error.is_none() {
        return crate::signin::opening(p);
    }
    crate::signin::view(s, p, (!s.signin.first_run).then(|| bar(s, p)).flatten())
}

// ------------------------------------------------------------ pictures

fn status(mode: &str, problem: Option<&str>) -> TeamStatus {
    TeamStatus { mode: mode.into(), addresses: vec!["192.168.1.20:47320".into()], problem: problem.map(String::from), ..Default::default() }
}

pub fn scene_signin(s: &mut State) {
    s.signin.known = true;
    s.team.status = Some(status("solo", None));
}

pub fn scene_join(s: &mut State) {
    s.signin.known = true;
    s.team.status = Some(status("solo", None));
    s.team.joining = true;
    s.team.address = TextEdit::new("192.168.1.20:47320".to_string());
    s.team.answer = Some((String::new(), Answer { status: "new_server".into(), fingerprint: "3F2A 91C0 7B4D E655 0A1B 2C3D 4E5F 6071".into(), message: String::new() }));
}

pub fn scene_team(s: &mut State) {
    s.signin.known = true;
    s.team.status = Some(status("team", None));
}

pub fn scene_unreached(s: &mut State) {
    s.team.status = Some(status("team", Some("Cannot reach the team server at 192.168.1.20:47320: the connection was refused. Try again, or choose Work on this computer only.")));
}
