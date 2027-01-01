//! Team server: how this computer works, sharing, the computers that may join and the agents that
//! may read. Sharing, computers and agents need "Manage users"; `psa_server::host` and the server's
//! guard refuse them otherwise.

use super::{Settings, head};
use crate::backend::{Ask, part};
use crate::theme::*;
use crate::widgets::{card, field, grid, pick};
use crate::{Screen, State};
use psa_server::TeamStatus;
use rune::{El, TextEdit, Tx, col, row};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

#[derive(Deserialize)]
pub struct Computer {
    name: String,
    enrolled_at: String,
    last_seen: String,
    code_by: String,
}

#[derive(Deserialize)]
pub struct Agent {
    fingerprint: String,
    name: String,
    username: String,
    role_names: Vec<String>,
    active: bool,
    enrolled_at: String,
    last_seen: String,
    code_by: String,
}

#[derive(Deserialize)]
pub struct Role {
    id: i64,
    name: String,
}

#[derive(Deserialize)]
pub struct Roles {
    roles: Vec<Role>,
}

#[derive(Default)]
pub struct TeamPage {
    status: Option<TeamStatus>,
    computers: Option<Vec<Computer>>,
    agents: Option<Vec<Agent>>,
    roles: Vec<Role>,
    computer: TextEdit,
    agent: TextEdit,
    role: Option<i64>,
    /// The code just made, and for whom.
    computer_code: Option<(String, String)>,
    agent_code: Option<(String, String)>,
    /// When the lists were last asked for, while a code waits to be used.
    asked: Option<Instant>,
}

/// How often the lists are read while a code waits to be used.
const EVERY: Duration = Duration::from_secs(3);

fn manage(s: &State) -> bool {
    super::can(s, "action.manage_users")
}

fn page(s: &mut State) -> Option<&mut TeamPage> {
    (s.screen == Screen::Settings && s.settings.page == "team").then_some(&mut s.settings.team)
}

/// Whether there is anybody to list: this computer serves, or works on a team server.
fn served(t: &TeamStatus) -> bool {
    t.mode != "solo"
}

fn lists(s: &mut State) {
    if !manage(s) || !s.settings.team.status.as_ref().is_some_and(served) {
        return;
    }
    s.settings.team.asked = Some(Instant::now());
    let parts = vec![
        part("computers", json!({}), |t: &mut TeamPage, v: Vec<Computer>| t.computers = Some(v)),
        part("agents", json!({}), |t: &mut TeamPage, v: Vec<Agent>| t.agents = Some(v)),
        part("roles", json!({}), |t: &mut TeamPage, v: Roles| t.roles = v.roles),
    ];
    s.ask_parts(parts, page);
}

fn show(s: &mut State, status: TeamStatus) {
    let t = &mut s.settings.team;
    if !served(&status) {
        (t.computers, t.agents, t.computer_code, t.agent_code) = (None, None, None, None);
    }
    t.status = Some(status);
    lists(s);
}

/// Reads this computer's mode, then who may join.
pub fn load(s: &mut State) {
    s.ask("team_status", json!({}), |s, status: TeamStatus| {
        if page(s).is_some() {
            show(s, status);
        }
    });
}

/// A code is waiting to be used: show who joins with it, without leaving the page.
pub fn tick(s: &mut State, tx: &mut Tx) {
    let waiting = page(s).is_some_and(|t| t.computer_code.is_some() || t.agent_code.is_some());
    if !waiting {
        return;
    }
    tx.wake_after(EVERY);
    if s.settings.team.asked.is_none_or(|a| a.elapsed() >= EVERY) {
        lists(s);
    }
}

fn share(s: &mut State, on: bool, local_only: bool) {
    s.change("sharing_set", json!({ "on": on, "local_only": local_only }), |s, status: TeamStatus| {
        s.saving = false;
        show(s, status);
    });
}

fn make_computer_code(s: &mut State) {
    let name = s.settings.team.computer.text.trim().to_string();
    s.settings.team.computer_code = None;
    s.change("computer_code", json!({ "name": name.clone() }), move |s, code: String| {
        s.settings.team.computer_code = Some((name, code));
        lists(s);
    });
}

fn make_agent_code(s: &mut State) {
    let Some(role) = s.settings.team.role else {
        s.error = Some("Choose the agent's role: it decides what the agent may see.".to_string());
        return;
    };
    let name = s.settings.team.agent.text.trim().to_string();
    s.settings.team.agent_code = None;
    s.change("agent_code", json!({ "name": name.clone(), "roleId": role }), move |s, code: String| {
        s.settings.team.agent_code = Some((name, code));
        lists(s);
    });
}

fn remove(s: &mut State, cmd: &'static str, args: Value) {
    s.change(cmd, args, |s, _: Value| {
        s.saving = false;
        lists(s);
    });
}

fn mode(t: &TeamStatus) -> String {
    let first = t.addresses.first().map_or("", String::as_str);
    match (t.mode.as_str(), t.local_only) {
        ("sharing", true) => format!("Open to agents on this computer only, at {first}. No other computer can reach it."),
        ("sharing", false) => {
            let at = if t.addresses.is_empty() { "this computer's address".to_string() } else { t.addresses.join(", ") };
            format!("Shared with the team: other computers join at {at} with a code made here. Every request is checked here against the signed-in person's roles.")
        }
        ("team", _) => format!("Working on the team server at {first}. The data stays there; every request is checked there against your roles."),
        _ => "Working alone: the data file is on this computer and no other computer can reach it. PSA opens no network port.".to_string(),
    }
}

fn words(text: impl Into<String>, p: &Pal) -> El {
    t(text, BODY, p.ink).wrap()
}

fn hint(text: &str, p: &Pal) -> El {
    t(text, BODY, p.muted).wrap()
}

/// A fingerprint or code, which can be selected and copied.
fn copyable(label: &str, value: &str, p: &Pal) -> El {
    row().key(format!("copy-{label}")).gap(6.0).flex_wrap().items_center()
        .child(t(label, BODY, p.muted))
        .child(t(value, STRONG, p.ink).selectable(true))
}

fn this_computer(s: &State, team: &TeamStatus, p: &Pal) -> El {
    let manage = manage(s);
    let mut out = card("This computer", p).child(words(mode(team), p).key("mode"))
        .children(team.server_fingerprint.as_deref().map(|f| copyable("Server fingerprint:", f, p)))
        .children(team.problem.as_deref().map(|e| banner(e, true, p)));
    if manage && team.mode == "solo" {
        out = out
            .child(row().key("share-row").child(button("share", "Share this PSA with my team", true, p).on_press(|s: &mut State| share(s, true, false))))
            .child(hint("This computer then keeps the data for everyone and must stay on while others work. Windows may ask whether to allow PSA on the network.", p).key("share-hint"))
            .child(row().key("agents-row").child(button("share-local", "Let agents on this computer read it", false, p).on_press(|s: &mut State| share(s, true, true))))
            .child(hint("For programs such as Claude running here. Nothing is opened to the network. Agents work while PSA is open.", p).key("agents-hint"));
    }
    if manage && team.mode == "sharing" {
        let label = if team.local_only { "Stop agent access" } else { "Stop sharing" };
        out = out.child(row().key("stop-row").child(button("stop-sharing", label, false, p).on_press(|s: &mut State| share(s, false, false))));
    }
    out.child(copyable("This computer's fingerprint:", &team.device_fingerprint, p))
}

fn text(s: &str, p: &Pal) -> El {
    t(s, BODY, p.ink).wrap()
}

fn computers(page: &TeamPage, list: &[Computer], p: &Pal) -> El {
    let rows = list.iter().map(|c| {
        let name = c.name.clone();
        let gone = button(format!("remove-computer-{}", c.name), "Remove", false, p).label(format!("Remove {}", c.name))
            .on_press(move |s: &mut State| remove(s, "remove_computer", json!({ "name": name.clone() })));
        (format!("computer-{}", c.name), vec![text(&c.name, p), text(&c.enrolled_at, p), text(&c.last_seen, p), text(&c.code_by, p), row().child(gone)])
    }).collect();
    let name = field(&page.computer, "computer-name", "Computer name", "Front desk", p, |s: &mut State| &mut s.settings.team.computer, make_computer_code);
    card("Computers that may join", p)
        .child(hint("Each joins once with a code made here.", p))
        .child(grid(&[("Computer", 0.0), ("Joined", 140.0), ("Last seen", 140.0), ("Code made by", 120.0), ("", 70.0)], rows, p))
        .children(list.is_empty().then(|| hint("No computer has joined yet.", p).key("none")))
        .child(row().key("new-computer").gap(8.0).items_center()
            .child(t("New computer's name", SMALL, p.muted))
            .child(name.w(220.0))
            .child(button("computer-code", "Make a code", true, p).h(28.0).on_press(make_computer_code)))
        .children(page.computer_code.as_ref().map(|(who, code)| {
            col().key("join-code-made").w_full().gap(4.0).px(10.0).py(8.0).radius(5.0).fill(p.sel)
                .child(copyable(&format!("Code for {who}:"), code, p))
                .child(words("It works once, within 24 hours. On that computer: sign-in screen, Join a team server.", p))
        }))
}

fn agents(s: &State, address: &str, list: &[Agent], p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.team;
    let rows = list.iter().map(|a| {
        let fingerprint = a.fingerprint.clone();
        let gone = button(format!("remove-agent-{}", a.name), "Remove", false, p).label(format!("Remove {}", a.name))
            .on_press(move |s: &mut State| remove(s, "remove_agent", json!({ "fingerprint": fingerprint.clone() })));
        let role = if a.active { a.role_names.join(", ") } else { "Stopped: its user is deactivated".to_string() };
        let name = col().child(text(&a.name, p)).child(t(format!("user {}", a.username), SMALL, p.muted));
        (format!("agent-{}", a.name), vec![name, text(&role, p), text(&a.enrolled_at, p), text(&a.last_seen, p), text(&a.code_by, p), row().child(gone)])
    }).collect();
    let name = field(&page.agent, "agent-name", "Agent name", "Claude", p, |s: &mut State| &mut s.settings.team.agent, make_agent_code);
    let chosen = page.roles.iter().find(|r| Some(r.id) == page.role).map_or_else(|| "Choose a role".to_string(), |r| r.name.clone());
    let options = page.roles.iter().map(|r| (r.name.clone(), r.id)).collect();
    let role = pick(s, layer, "agent-role", "Agent role", chosen, options, p, |s: &mut State, id: i64| s.settings.team.role = Some(id));
    card("Agents", p)
        .child(hint("Programs such as Claude that read this PSA through the psa command line. An agent can only read, and sees what its role may see. What it reads goes to the company that runs its AI model.", p))
        .child(grid(&[("Agent", 0.0), ("Role", 140.0), ("Joined", 130.0), ("Last seen", 130.0), ("Code made by", 110.0), ("", 70.0)], rows, p))
        .children(list.is_empty().then(|| hint("No agent has access yet.", p).key("none")))
        .child(row().key("new-agent").gap(8.0).items_center().flex_wrap()
            .child(t("New agent's name", SMALL, p.muted))
            .child(name.w(180.0))
            .child(t("May see what this role sees", SMALL, p.muted))
            .child(role.w(170.0))
            .child(button("agent-code", "Make an agent code", true, p).h(28.0).on_press(make_agent_code)))
        .children(page.agent_code.as_ref().map(|(who, code)| {
            col().key("agent-code-made").w_full().gap(4.0).px(10.0).py(8.0).radius(5.0).fill(p.sel)
                .child(words(format!("Code for {who}, to be used once within 24 hours. On the computer where the agent runs:"), p))
                .child(t(format!("psa connect {address} {code}"), STRONG, p.ink).selectable(true).wrap())
        }))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = &s.settings.team;
    let out = col().key("team-server").w_full().max_w(900.0).gap(10.0).child(head("Team server", "Work alone, or keep the data here or on a server for the team.", p));
    let Some(team) = &page.status else {
        return out.child(t("Loading…", BODY, p.muted));
    };
    let manage = manage(s);
    let address = team.addresses.first().map_or("ADDRESS", String::as_str);
    out.child(this_computer(s, team, p))
        .children(page.computers.as_ref().filter(|_| manage && served(team) && !team.local_only).map(|list| computers(page, list, p)))
        .children(page.agents.as_ref().filter(|_| manage && served(team)).map(|list| agents(s, address, list, p, layer)))
}

/// Shared, with a computer's code made, for a picture: nothing listens.
pub fn scene(s: &mut Settings, ask: &Ask) -> Result<(), String> {
    let t = &mut s.team;
    t.status = Some(TeamStatus {
        mode: "sharing".into(),
        addresses: vec!["192.168.1.20:47320".into()],
        server_fingerprint: Some("3F2A 91C0 7B4D E655 0A1B 2C3D 4E5F 6071".into()),
        device_fingerprint: "9C1D 22AB 04FE 7710 B3A8 55C2 E901 6D4F".into(),
        ..Default::default()
    });
    let code: String = ask.get("computer_code", json!({ "name": "Front desk" }))?;
    t.computer_code = Some(("Front desk".into(), code));
    t.computers = Some(ask.get("computers", json!({}))?);
    t.agents = Some(ask.get("agents", json!({}))?);
    t.roles = ask.get::<Roles>("roles", json!({}))?.roles;
    Ok(())
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let t = &s.settings.team;
    // The name stays in its box once its code is made.
    let waiting = |typed: &TextEdit, made: &Option<(String, String)>| {
        let name = typed.text.trim();
        !name.is_empty() && made.as_ref().is_none_or(|m| m.0 != name)
    };
    waiting(&t.computer, &t.computer_code) || waiting(&t.agent, &t.agent_code)
}
