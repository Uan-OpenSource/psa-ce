//! One connector's page, drawn from what the server says about it: its status, the on/off switch,
//! its fields, Save, Test connection, Check now and Dry run, the outside service's groups and the
//! clients they go to, and its run log. A secret is never read back; its box only takes a new one.

use super::integrations::Card;
use super::{Settings, head, locked, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, checkbox, empty, field, grid, input_box, pick};
use crate::State;
use rune::{El, TextEdit, Tx, col, row, text_input};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub struct Choice {
    value: String,
    label: String,
}

#[derive(Deserialize)]
pub struct Field {
    key: String,
    label: String,
    kind: String,
    hint: String,
    required: bool,
    choices: Vec<Choice>,
    value: String,
    set: bool,
}

#[derive(Deserialize)]
pub struct Mapping {
    outside_id: String,
    outside_name: String,
    client_id: Option<i64>,
    detail: String,
    parent_id: Option<String>,
}

#[derive(Deserialize, Clone)]
pub struct ClientPick {
    id: i64,
    name: String,
}

#[derive(Deserialize)]
pub struct Run {
    at: String,
    kind_label: String,
    ok: bool,
    sentence: String,
    by: String,
}

#[derive(Deserialize)]
pub struct View {
    card: Card,
    fields: Vec<Field>,
    mapping_label: Option<String>,
    mappings: Vec<Mapping>,
    clients: Vec<ClientPick>,
    notes: Vec<String>,
    runs: Vec<Run>,
}

#[derive(Deserialize)]
pub struct PlanRow {
    outside_id: String,
    outside_name: String,
    action_label: String,
    client_name: String,
}

#[derive(Deserialize)]
pub struct Plan {
    rows: Vec<PlanRow>,
    create: i64,
    existing: i64,
    with_parent: i64,
}

/// The small form that makes a client from one group.
struct Creating {
    outside_id: String,
    name: TextEdit,
    phone: TextEdit,
    email: TextEdit,
    /// A client there is already with that name.
    suggest: Option<ClientPick>,
}

#[derive(Default)]
pub struct Connector {
    pub id: String,
    view: Option<View>,
    /// The boxes and choices hold what is stored; false makes the next answer fill them again.
    filled: bool,
    boxes: BTreeMap<String, TextEdit>,
    secrets: BTreeMap<String, TextEdit>,
    /// The ticks and drop-downs.
    values: BTreeMap<String, String>,
    creating: Option<Creating>,
    /// The preview of "Create clients for all unmapped", and whether sub-groups go with the group above.
    bulk: Option<(Plan, bool)>,
    show_runs: bool,
    /// Takes the typing of a box that has gone.
    lost: TextEdit,
}

fn fill(c: &mut Connector, v: View) {
    if !c.filled {
        (c.boxes, c.secrets, c.values) = Default::default();
        for f in &v.fields {
            match f.kind.as_str() {
                "secret" => {
                    c.secrets.insert(f.key.clone(), TextEdit::default());
                }
                "bool" | "choice" => {
                    c.values.insert(f.key.clone(), f.value.clone());
                }
                _ => {
                    c.boxes.insert(f.key.clone(), TextEdit::new(f.value.clone()));
                }
            }
        }
        c.filled = true;
    }
    c.view = Some(v);
}

pub fn parts(s: &State) -> Vec<Part<Settings>> {
    let id = s.settings.connector.id.clone();
    vec![part("integration", json!({ "id": id }), |s: &mut Settings, v: View| fill(&mut s.connector, v))]
}

/// Sends a change or a run, then reads the page again whether it is accepted or not: a failed Test
/// is in the run log too. What was typed stays.
fn act<T: serde::de::DeserializeOwned + 'static>(s: &mut State, cmd: &'static str, args: Value, done: impl FnOnce(&mut State, T) + Send + 'static) {
    if s.saving {
        return;
    }
    s.change(cmd, args, done);
    reload(s);
    super::connectors(s);
}

fn id_and_name(s: &State) -> Option<(String, String)> {
    let c = &s.settings.connector;
    c.view.as_ref().map(|v| (c.id.clone(), v.card.name.clone()))
}

fn may(s: &State) -> bool {
    s.settings.connector.view.as_ref().is_some_and(|v| v.card.can_change)
}

pub fn submit(s: &mut State) {
    let c = &s.settings.connector;
    let Some((id, name)) = id_and_name(s).filter(|_| may(s)) else { return };
    let mut values = c.values.clone();
    values.extend(c.boxes.iter().map(|(k, v)| (k.clone(), v.text.clone())));
    let secrets: BTreeMap<&String, &String> = c.secrets.iter().filter(|(_, v)| !v.text.is_empty()).map(|(k, v)| (k, &v.text)).collect();
    let args = json!({ "id": id, "values": values, "secrets": secrets });
    act(s, "save_integration", args, move |s, _: Value| {
        s.note = Some(format!("{name} settings saved."));
        s.settings.connector.filled = false;
        reload(s);
    });
}

fn switch(s: &mut State) {
    let Some(v) = &s.settings.connector.view else { return };
    let (id, name, on) = (s.settings.connector.id.clone(), v.card.name.clone(), !v.card.enabled);
    act(s, "set_integration_enabled", json!({ "id": id, "on": on }), move |s, _: Value| {
        s.note = Some(format!("{name} switched {}.", if on { "on" } else { "off" }));
    });
}

fn run(s: &mut State, cmd: &'static str, prefix: &'static str) {
    let id = s.settings.connector.id.clone();
    act(s, cmd, json!({ "id": id }), move |s, said: String| s.note = Some(format!("{prefix}{said}")));
}

fn map(s: &mut State, outside_id: String, outside_name: String, client: Option<i64>) {
    let id = s.settings.connector.id.clone();
    act(s, "set_integration_mapping", json!({ "id": id, "outsideId": outside_id, "clientId": client }), move |s, _: Value| {
        s.note = Some(format!("{outside_name}: saved."));
    });
}

// ------------------------------------------------------------ making clients from groups

/// Looks for a client there already is with the name typed.
fn suggest(s: &mut State) {
    let c = &mut s.settings.connector;
    let Some(form) = &mut c.creating else { return };
    form.suggest = None;
    let (id, name) = (c.id.clone(), form.name.text.clone());
    s.ask("integration_client_suggestion", json!({ "id": id, "name": name }), move |s, found: Option<ClientPick>| {
        if let Some(form) = s.settings.connector.creating.as_mut().filter(|f| f.name.text == name) {
            form.suggest = found;
        }
    });
}

fn create(s: &mut State, allow_duplicate: bool) {
    let c = &s.settings.connector;
    let Some(f) = &c.creating else { return };
    let args = json!({ "id": c.id, "outsideId": f.outside_id, "name": f.name.text, "phone": f.phone.text, "email": f.email.text, "allowDuplicate": allow_duplicate });
    act(s, "create_client_from_outside", args, |s, said: String| {
        s.settings.connector.creating = None;
        s.note = Some(said);
    });
}

fn submit_create(s: &mut State) {
    // With a client of that name there, Enter does not choose between the two.
    if s.settings.connector.creating.as_ref().is_some_and(|f| f.suggest.is_none()) {
        create(s, false);
    }
}

fn preview(s: &mut State, with_parent: bool) {
    let id = s.settings.connector.id.clone();
    s.error = None;
    s.note = None;
    s.ask("integration_create_clients_preview", json!({ "id": id, "withParent": with_parent }), move |s, plan: Plan| {
        if s.settings.connector.id == id {
            s.settings.connector.bulk = Some((plan, with_parent));
        }
    });
}

fn create_all(s: &mut State) {
    let c = &s.settings.connector;
    let Some((plan, with_parent)) = &c.bulk else { return };
    let args = json!({ "id": c.id, "withParent": with_parent, "expectCreate": plan.create, "expectExisting": plan.existing });
    act(s, "integration_create_clients", args, |s, said: String| {
        s.settings.connector.bulk = None;
        s.note = Some(said);
    });
}

// ------------------------------------------------------------ drawing

/// A field's name, its box, and what it is for under the box.
fn line(label: &str, control: El, hint: &str, p: &Pal) -> El {
    row().key(format!("row-{label}")).w_full().gap(10.0).items_start()
        .child(row().key("name").w(220.0).min_w(220.0).min_h(28.0).items_center().child(t(label, SMALL, p.muted).wrap()))
        .child(col().key("control").w(0.0).grow(1.0).shrink().gap(2.0).items_start()
            .child(control)
            .children((!hint.is_empty()).then(|| col().key("hint").w_full().child(t(hint, SMALL, p.muted).wrap()))))
}

fn one_field(s: &State, v: &View, f: &Field, p: &Pal, layer: &mut Vec<El>) -> El {
    let c = &s.settings.connector;
    let change = v.card.can_change;
    let label = format!("{} {}", v.card.name, f.label);
    let key = f.key.clone();
    let shown = if f.required { format!("{} *", f.label) } else { f.label.clone() };
    match f.kind.as_str() {
        "bool" => {
            let on = c.values.get(&f.key).is_some_and(|x| x == "true");
            let tick = checkbox(format!("int-{key}"), &label, &f.label, on, p, move |s: &mut State| {
                s.settings.connector.values.insert(key.clone(), (!on).to_string());
            });
            line("", locked(tick, change), &f.hint, p).key(format!("row-{}", f.key))
        }
        "choice" => {
            let now = c.values.get(&f.key).cloned().unwrap_or_default();
            let current = f.choices.iter().find(|x| x.value == now).map_or_else(|| now.clone(), |x| x.label.clone());
            let options = f.choices.iter().map(|x| (x.label.clone(), x.value.clone())).collect();
            let choose = pick(s, layer, format!("int-{key}"), &label, current, options, p, move |s, value: String| {
                s.settings.connector.values.insert(key.clone(), value);
            }).w(260.0);
            line(&shown, locked(choose, change), &f.hint, p)
        }
        "secret" => {
            let none = TextEdit::default();
            let placeholder = if f.set { "Set: kept on the server (type to replace)" } else { "Not set" };
            let input = text_input(c.secrets.get(&f.key).unwrap_or(&none), BODY).key(format!("int-{key}")).label(label).color(p.ink).placeholder(placeholder.to_string(), p.muted).single_line().secure()
                .on_edit(move |s: &mut State| {
                    let c = &mut s.settings.connector;
                    c.secrets.get_mut(&key).unwrap_or(&mut c.lost)
                })
                .on_submit(|s: &mut State, _: &mut Tx| submit(s));
            line(&shown, locked(input_box(input, p).key(format!("box-int-{}", f.key)).w(360.0), change), &f.hint, p)
        }
        kind => {
            let none = TextEdit::default();
            let width = if kind == "number" { 90.0 } else { 360.0 };
            let input = field(c.boxes.get(&f.key).unwrap_or(&none), format!("int-{key}"), &label, "", p, move |s: &mut State| {
                let c = &mut s.settings.connector;
                c.boxes.get_mut(&key).unwrap_or(&mut c.lost)
            }, submit).w(width);
            line(&shown, locked(input, change), &f.hint, p)
        }
    }
}

fn connection(s: &State, v: &View, p: &Pal, layer: &mut Vec<El>) -> El {
    let c = &v.card;
    let failing = c.state == "failing";
    let status = col().key("status").w_full().px(10.0).py(6.0).radius(5.0).border(1.0, if failing { p.bad } else { p.line }).fill(p.bg)
        .child(t(c.sentence.clone(), BODY, if failing { p.bad } else { p.ink }).wrap());
    let notes = v.notes.iter().enumerate().map(|(i, n)| col().key(format!("note-{i}")).w_full().child(t(n.clone(), SMALL, p.muted).wrap()));
    let runs = |key: &str, label: &str, cmd: &'static str, prefix: &'static str, off: bool| {
        locked(button(key.to_string(), label, false, p).h(28.0).on_press(move |s: &mut State| run(s, cmd, prefix)), !off)
    };
    let buttons = row().key("buttons").gap(8.0).items_center().pl(230.0)
        .children(c.can_change.then(|| button("save-integration", "Save", true, p).h(28.0).label(format!("Save {} settings", c.name)).on_press(submit)))
        .children(c.can_run.then(|| runs("integration-test", "Test connection", "integration_test", "", false)))
        .children((c.can_run && c.scheduled).then(|| runs("integration-check", "Check now", "integration_check_now", "Checked: ", !c.enabled)))
        .children((c.can_run && c.dry_run).then(|| runs("integration-dry", "Dry run", "integration_dry_run", "", !c.enabled)));
    card("Connection", p)
        .child(t("What the server signs in with. Secrets stay on the server.", BODY, p.muted))
        .child(status)
        .children(notes)
        .children(v.fields.iter().map(|f| one_field(s, v, f, p, layer)))
        .child(buttons)
}

fn bulk_card(v: &View, plan: &Plan, with_parent: bool, p: &Pal) -> El {
    let mut said = format!("{} client{} will be created", plan.create, if plan.create == 1 { "" } else { "s" });
    if plan.existing > 0 {
        said += &format!(", {} mapped to a client that already exists", plan.existing);
    }
    if plan.with_parent > 0 {
        said += &format!(", {} with the group above", if plan.with_parent == 1 { "1 sub-group goes".to_string() } else { format!("{} sub-groups go", plan.with_parent) });
    }
    said += ". Nothing is saved until you confirm.";
    let nested = v.mappings.iter().any(|m| m.parent_id.is_some()).then(|| {
        row().key("nested").child(checkbox("sub-groups", "Sub-groups use the group above's client", "Sub-groups use the group above's client", with_parent, p, move |s: &mut State| preview(s, !with_parent)))
    });
    let rows = plan.rows.iter().map(|r| {
        let word = |w: &str| cut(w.to_string(), BODY, p.ink);
        (format!("plan-{}", r.outside_id), vec![word(&r.outside_name), word(&r.action_label), word(&r.client_name)])
    }).collect();
    col().key("bulk").w_full().padding(8.0).gap(6.0).radius(5.0).fill(p.bg).border(1.0, p.line)
        .child(col().key("said").w_full().child(t(said, BODY, p.ink).wrap()))
        .children(nested)
        .child(grid(&[("Group", 0.0), ("What happens", 220.0), ("Client", 260.0)], rows, p))
        .child(row().key("bulk-buttons").gap(8.0)
            .child(button("create-them", "Create them", true, p).on_press(create_all))
            .child(button("cancel-bulk", "Cancel", false, p).label("Cancel creating clients".to_string()).on_press(|s: &mut State| s.settings.connector.bulk = None)))
}

fn create_form(f: &Creating, p: &Pal) -> El {
    fn form(s: &mut State) -> (Option<&mut Creating>, &mut TextEdit) {
        (s.settings.connector.creating.as_mut(), &mut s.settings.connector.lost)
    }
    let name = text_input(&f.name, BODY).key("new-client-name").label("New client name".to_string()).color(p.ink).single_line()
        .on_edit(|s: &mut State| match form(s) {
            (Some(f), _) => &mut f.name,
            (None, lost) => lost,
        })
        .on_input_change(|s: &mut State, _: &mut Tx| suggest(s))
        .on_submit(|s: &mut State, _: &mut Tx| submit_create(s));
    let phone = field(&f.phone, "new-client-phone", "New client phone", "", p, |s: &mut State| match form(s) {
        (Some(f), _) => &mut f.phone,
        (None, lost) => lost,
    }, submit_create).w(140.0);
    let email = field(&f.email, "new-client-email", "New client email", "", p, |s: &mut State| match form(s) {
        (Some(f), _) => &mut f.email,
        (None, lost) => lost,
    }, submit_create).w(200.0);
    let named = |label: &str, control: El| col().key(format!("new-{label}")).gap(2.0).child(t(label, SMALL, p.muted)).child(control);
    let cancel = button("cancel-create", "Cancel", false, p).label("Cancel creating a client".to_string()).h(28.0).on_press(|s: &mut State| s.settings.connector.creating = None);
    let buttons = match &f.suggest {
        Some(found) => {
            let (id, client, name) = (f.outside_id.clone(), found.id, found.name.clone());
            row().key("suggestion").gap(8.0).items_center()
                .child(t(format!("A client called {name} already exists."), BODY, p.ink))
                .child(button("map-existing", &format!("Map to {name}"), true, p).h(28.0).on_press(move |s: &mut State| {
                    let (id, name) = (id.clone(), name.clone());
                    act(s, "set_integration_mapping", json!({ "id": s.settings.connector.id, "outsideId": id, "clientId": client }), move |s, _: Value| {
                        s.settings.connector.creating = None;
                        s.note = Some(format!("Mapped to {name}."));
                    });
                }))
                .child(button("create-anyway", "Create anyway", false, p).h(28.0).on_press(|s: &mut State| create(s, true)))
        }
        None => row().key("plain").gap(8.0).child(button("create-client", "Create client", true, p).h(28.0).label("Create the client".to_string()).on_press(submit_create)),
    };
    col().key("creating").w_full().padding(8.0).gap(6.0).radius(5.0).fill(p.bg).border(1.0, p.line)
        .child(row().key("new-fields").gap(8.0).items_end()
            .child(named("Client name", input_box(name, p).key("box-new-client-name").w(280.0)))
            .child(named("Phone (optional)", phone))
            .child(named("Email (optional)", email)))
        .child(row().key("new-buttons").gap(8.0).items_center().child(buttons).child(cancel))
}

fn mappings(s: &State, v: &View, label: &str, p: &Pal, layer: &mut Vec<El>) -> El {
    let c = &s.settings.connector;
    let change = v.card.can_change;
    let may_create = change && super::can(s, "clients.create");
    let all = (may_create && v.mappings.iter().any(|m| m.client_id.is_none())).then(|| {
        row().key("all-row").child(button("create-all", "Create clients for all unmapped", false, p).h(28.0).on_press(|s: &mut State| preview(s, true)))
    });
    let none = "No client";
    let rows = v.mappings.iter().map(|m| {
        let (id, name) = (m.outside_id.clone(), m.outside_name.clone());
        let current = m.client_id.and_then(|id| v.clients.iter().find(|c| c.id == id)).map_or_else(|| none.to_string(), |c| c.name.clone());
        let options = std::iter::once((none.to_string(), None)).chain(v.clients.iter().map(|c| (c.name.clone(), Some(c.id)))).collect();
        let choose = pick(s, layer, format!("map-{id}"), &format!("Client for {name}"), current, options, p, move |s, client: Option<i64>| {
            map(s, id.clone(), name.clone(), client);
        }).w(240.0);
        let make = (may_create && m.client_id.is_none()).then(|| {
            let (id, name) = (m.outside_id.clone(), m.outside_name.clone());
            button(format!("create-for-{id}"), "Create client", false, p).label(format!("Create client for {name}")).on_press(move |s: &mut State| {
                s.settings.connector.creating = Some(Creating { outside_id: id.clone(), name: TextEdit::new(name.clone()), phone: TextEdit::default(), email: TextEdit::default(), suggest: None });
                suggest(s);
            })
        });
        let goes = row().key("goes").w_full().gap(8.0).items_center()
            .child(col().key("detail").w(0.0).grow(1.0).shrink().child(t(m.detail.clone(), BODY, p.muted).wrap()))
            .children(make);
        (format!("mapping-{}", m.outside_id), vec![t(m.outside_name.clone(), BODY, p.ink).wrap(), locked(choose, change), goes])
    }).collect();
    card(&format!("{label}s and their clients"), p)
        .child(t("A choice saves at once.", BODY, p.muted))
        .children(all)
        .children(c.bulk.as_ref().map(|(plan, with_parent)| bulk_card(v, plan, *with_parent, p)))
        // Above the list, so it is in sight however long the list is.
        .children(c.creating.as_ref().map(|f| create_form(f, p)))
        .children(v.mappings.is_empty().then(|| empty("None yet: Check now lists them.", p)))
        .children((!v.mappings.is_empty()).then(|| grid(&[(label, 240.0), ("Client", 240.0), ("Goes to", 0.0)], rows, p)))
}

fn history(s: &State, v: &View, p: &Pal) -> El {
    let open = s.settings.connector.show_runs;
    let count = if v.runs.len() == 50 { "last 50".to_string() } else { v.runs.len().to_string() };
    let toggle = button("run-log", &format!("{} Run log ({count}; kept 90 days)", if open { "▾" } else { "▸" }), false, p)
        .label(format!("{} run log", v.card.name))
        .on_press(|s: &mut State| s.settings.connector.show_runs = !s.settings.connector.show_runs);
    let rows = v.runs.iter().enumerate().map(|(i, r)| {
        let word = |w: &str| cut(w.to_string(), BODY, p.ink);
        (format!("run-{i}"), vec![word(&r.at), word(&r.kind_label), word(&r.by), t(r.sentence.clone(), BODY, if r.ok { p.ink } else { p.bad }).wrap()])
    }).collect();
    card("History", p)
        .child(t("What the connector did.", BODY, p.muted))
        .child(row().key("log-row").child(toggle))
        .children(open.then(|| grid(&[("When", 120.0), ("Run", 90.0), ("By", 120.0), ("Outcome", 0.0)], rows, p)))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let out = col().key("connector").w_full().max_w(900.0).gap(10.0);
    let Some(v) = &s.settings.connector.view else { return out.child(t("Loading…", BODY, p.muted)) };
    let c = &v.card;
    let colour = match c.state.as_str() {
        "failing" => p.bad,
        "connected" => p.good,
        _ => p.muted,
    };
    let on = checkbox("switched-on", &format!("{} switched on", c.name), "Switched on", c.enabled, p, switch);
    let top = row().key("chips").gap(12.0).items_center()
        .child(t(c.state_label.clone(), STRONG, colour))
        .child(t(c.category_label.clone(), BODY, p.muted))
        .child(locked(on, c.can_change));
    out.child(head(&c.name, c.description.clone(), p))
        .child(top)
        .children((!c.can_change).then(|| banner("Your role can look at this but not change it.", false, p).key("read-only")))
        .child(connection(s, v, p, layer))
        .children(v.mapping_label.as_deref().map(|label| mappings(s, v, label, p, layer)))
        .child(history(s, v, p))
}

pub fn show_runs(s: &mut Settings) {
    s.connector.show_runs = true;
}

/// Typed here and not saved: leaving the page would drop it.
pub fn unsaved(s: &State) -> bool {
    let c = &s.settings.connector;
    let Some(v) = &c.view else { return false };
    let field = |f: &Field| match f.kind.as_str() {
        "secret" => c.secrets.get(&f.key).is_some_and(|e| !e.text.is_empty()),
        "bool" => c.values.get(&f.key).is_some_and(|x| (x == "true") != (f.value == "true")),
        "choice" => c.values.get(&f.key).is_some_and(|x| *x != f.value),
        _ => c.boxes.get(&f.key).is_some_and(|e| e.text != f.value),
    };
    // The small form for a client starts with the group's name; anything else was typed.
    let creating = c.creating.as_ref().is_some_and(|f| !f.phone.text.is_empty() || !f.email.text.is_empty());
    v.fields.iter().any(field) || creating
}
