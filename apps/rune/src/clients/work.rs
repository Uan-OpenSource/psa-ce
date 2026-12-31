//! What else is under the client, recurring tickets, projects, assets and patch state.

use super::{Part, can, part, recurring};
use crate::State;
use crate::theme::*;
use crate::widgets::{card, empty, grid, table};
use rune::{Cursor, El, col, row};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Clone)]
pub struct RecurringTicket {
    /// As the server holds it; a change sends it back with the fields the form edits.
    pub item: serde_json::Value,
    pub schedule: String,
    pub next: String,
    pub last: Option<String>,
    pub last_ticket_id: Option<i64>,
}

#[derive(Deserialize, Clone)]
pub struct RepeatChoice {
    pub key: String,
    pub label: String,
}

#[derive(Deserialize, Clone)]
pub struct RecurringTickets {
    pub items: Vec<RecurringTicket>,
    pub repeats: Vec<RepeatChoice>,
    pub weekdays: Vec<String>,
    pub today: String,
}

#[derive(Deserialize, Clone)]
pub struct Project {
    pub id: i64,
    pub name: String,
    pub status_label: String,
    pub billing_label: String,
    pub tasks_text: String,
    pub effort_text: String,
    pub due_on: String,
}

#[derive(Deserialize, Clone)]
pub struct AssetRecord {
    pub id: i64,
    pub name: String,
    pub serial: String,
}

#[derive(Deserialize, Clone)]
pub struct AssetValue {
    pub name: String,
    pub value: String,
}

#[derive(Deserialize, Clone)]
pub struct Asset {
    pub asset: AssetRecord,
    pub type_name: String,
    pub location: String,
    pub warranty_text: String,
    pub fields: Vec<AssetValue>,
    pub tickets: i64,
}

#[derive(Deserialize, Clone)]
pub struct Update {
    pub endpoint: String,
    pub update: String,
    pub version: String,
    pub released: String,
}

#[derive(Deserialize, Clone)]
pub struct Vuln {
    pub cve: String,
    pub score: String,
    pub software: String,
    pub endpoints: i64,
}

#[derive(Deserialize, Clone)]
pub struct Patch {
    pub linked: bool,
    pub endpoints: i64,
    pub checked: String,
    pub critical: Vec<Update>,
    pub other_missing: i64,
    pub vulns: Vec<Vuln>,
    pub problem: Option<String>,
}

#[derive(Default)]
pub struct Work {
    pub(super) recurring: Option<RecurringTickets>,
    projects: Option<Vec<Project>>,
    assets: Option<Vec<Asset>>,
    patch: Option<Patch>,
}

/// The questions this person's role allows.
pub(super) fn parts(s: &State) -> Vec<Part> {
    let id = s.clients.page.id;
    let of = || json!({ "clientId": id });
    let mut out = Vec::new();
    if can(s, "ticket_setup.view") {
        out.push(part("recurring_tickets", of(), |p, v| p.work.recurring = Some(v)));
    }
    if can(s, "projects.view") {
        out.push(part("projects", json!({ "clientId": id, "closed": true }), |p, v| p.work.projects = Some(v)));
    }
    if can(s, "assets.view") {
        out.push(part("client_assets", json!({ "clientId": id, "retired": false, "text": "" }), |p, v| p.work.assets = Some(v)));
    }
    if can(s, "patch.view") {
        out.push(part("client_patch", of(), |p, v| p.work.patch = Some(v)));
    }
    out
}

fn projects(w: &Work, p: &Pal) -> Option<El> {
    let v = w.projects.as_ref()?;
    let word = |s: String| t(s, BODY, p.ink).wrap();
    let rows = v.iter().map(|x| {
        let id = x.id;
        let name = row().key("open").h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Open project {}", x.name))
            .child(cut(x.name.clone(), STRONG, p.accent))
            .on_press(move |s: &mut State| crate::projects::show(s, id));
        let cells = vec![name, word(x.status_label.clone()), word(x.billing_label.clone()), word(format!("{} · {}", x.tasks_text, x.effort_text)), word(x.due_on.clone())];
        (format!("project-{id}"), cells)
    }).collect();
    Some(card("Projects", p)
        .children(v.is_empty().then(|| empty("No projects for this client.", p)))
        .children((!v.is_empty()).then(|| grid(&[("Project", 0.0), ("Status", 90.0), ("Billing", 130.0), ("Progress", 240.0), ("Due", 90.0)], rows, p))))
}

fn assets(s: &State, w: &Work, p: &Pal) -> Option<El> {
    let v = w.assets.as_ref()?;
    let client = s.clients.page.id;
    let rows = v.iter().map(|a| {
        let id = a.asset.id;
        let details: Vec<String> = a.fields.iter().filter(|f| !f.value.is_empty()).map(|f| format!("{}: {}", f.name, f.value)).collect();
        let name = row().key(format!("client-asset-{id}")).h(22.0).items_center().cursor(Cursor::Pointer).focusable(true).role("button").label(format!("Open asset {}", a.asset.name))
            .child(cut(a.asset.name.clone(), STRONG, p.accent))
            .on_press(move |s: &mut State| crate::assets::show(s, client, id));
        let mut cells = vec![name];
        cells.extend([&a.type_name, &a.asset.serial, &a.location, &a.warranty_text, &details.join(" · "), &a.tickets.to_string()].map(|x| t(x.clone(), BODY, p.ink).wrap()));
        (format!("asset-{id}"), cells)
    }).collect();
    let add = can(s, "assets.create").then(|| {
        row().key("add").child(button("client-add-asset", "Add asset", false, p).h(28.0).on_press(move |s: &mut State| crate::assets::add_for(s, Some(client))))
    });
    Some(card("Assets", p)
        .children(v.is_empty().then(|| empty("No assets recorded for this client yet.", p)))
        .children((!v.is_empty()).then(|| {
            grid(&[("Name", 140.0), ("Type", 90.0), ("Serial", 110.0), ("Site", 90.0), ("Warranty", 170.0), ("Details", 0.0), ("Tickets", 46.0)], rows, p)
        }))
        .children(add))
}

fn patch(w: &Work, p: &Pal) -> Option<El> {
    let v = w.patch.as_ref().filter(|v| v.linked)?;
    let critical: Vec<Vec<String>> = v.critical.iter().map(|c| vec![c.endpoint.clone(), c.update.clone(), c.version.clone(), c.released.clone()]).collect();
    let vulns: Vec<Vec<String>> = v.vulns.iter().map(|x| vec![x.cve.clone(), x.score.clone(), x.software.clone(), x.endpoints.to_string()]).collect();
    let counts = format!("{} missing critical updates, {} open vulnerabilities, {} endpoints missing other updates", v.critical.len(), v.vulns.len(), v.other_missing);
    Some(card("Patch (Action1)", p)
        .child(empty(&format!("{} · {} endpoints", v.checked, v.endpoints), p).key("checked"))
        .children(v.problem.as_ref().map(|x| banner(x, true, p)))
        .child(col().key("counts").w_full().child(t(counts, BODY, p.ink).wrap()))
        .children((!critical.is_empty()).then(|| table(&[("Endpoint", 180.0), ("Update", 0.0), ("Version", 140.0), ("Released", 110.0)], critical, p).key("critical")))
        .children((!vulns.is_empty()).then(|| table(&[("CVE", 160.0), ("CVSS", 60.0), ("Software", 0.0), ("Endpoints", 80.0)], vulns, p).key("vulns"))))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> Vec<El> {
    let w = &s.clients.page.work;
    [recurring::view(s, w, p, layer), projects(w, p), assets(s, w, p), patch(w, p)].into_iter().flatten().collect()
}
