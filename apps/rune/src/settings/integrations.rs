//! All integrations: a card for every connector the person may see, with its state, Test, Check
//! now and the way to its page, and the search, state filters and category over them.

use super::{Settings, head, open_connector, reload};
use crate::backend::{Part, part};
use crate::theme::*;
use crate::widgets::{card, empty, input_box, pick};
use crate::State;
use rune::{El, TextEdit, Tx, col, row, text_input};
use serde::Deserialize;
use serde_json::json;
use std::collections::BTreeMap;

/// The filters, as the server names them.
const FILTERS: [(&str, &str); 4] = [("all", "All"), ("connected", "Connected"), ("failing", "Failing"), ("available", "Available")];

#[derive(Deserialize, Clone)]
pub struct Card {
    pub id: String,
    pub name: String,
    pub category_label: String,
    pub description: String,
    pub state: String,
    pub state_label: String,
    pub sentence: String,
    pub last_success: String,
    pub enabled: bool,
    pub can_change: bool,
    pub can_run: bool,
    pub dry_run: bool,
    /// Runs on the server's schedule (Check now applies).
    pub scheduled: bool,
}

#[derive(Deserialize)]
pub struct Category {
    key: String,
    label: String,
    count: i64,
}

#[derive(Deserialize)]
pub struct Catalogue {
    pub cards: Vec<Card>,
    connected: i64,
    failing: i64,
    available: i64,
    total: i64,
    categories: Vec<Category>,
}

#[derive(Default)]
pub struct Integrations {
    view: Option<Catalogue>,
    search: TextEdit,
    filter: Option<&'static str>,
    category: Option<String>,
    /// What the last Test or Check now of a card said.
    notes: BTreeMap<String, String>,
}

pub fn parts(s: &State) -> Vec<Part<Settings>> {
    let f = &s.settings.integrations;
    let args = json!({ "text": f.search.text, "filter": f.filter.unwrap_or("all"), "category": f.category });
    vec![part("integrations", args, |s: &mut Settings, v: Catalogue| s.integrations.view = Some(v))]
}

/// Test or Check now from a card.
fn run(s: &mut State, cmd: &'static str, id: String, prefix: &'static str) {
    if s.saving {
        return;
    }
    s.settings.integrations.notes.remove(&id);
    s.change(cmd, json!({ "id": id }), move |s, said: String| {
        s.settings.integrations.notes.insert(id, format!("{prefix}{said}"));
    });
    // Asked for after the run, so the card shows how that went, refused or not.
    reload(s);
}

fn one(s: &State, c: &Card, p: &Pal) -> El {
    let id = c.id.clone();
    let colour = match c.state.as_str() {
        "failing" => p.bad,
        "connected" => p.good,
        _ => p.muted,
    };
    let set_up = c.state == "not_set_up";
    let to = id.clone();
    let open = button(format!("open-{id}"), if set_up && c.can_change { "Set up" } else { "Settings" }, true, p)
        .label(format!("{} settings", c.name))
        .on_press(move |s: &mut State| open_connector(s, to.clone()));
    let test = (c.can_run && !set_up).then(|| {
        let id = id.clone();
        button(format!("test-{id}"), "Test", false, p).label(format!("Test {}", c.name)).on_press(move |s: &mut State| run(s, "integration_test", id.clone(), ""))
    });
    let check = (c.can_run && c.scheduled && c.enabled && !set_up).then(|| {
        let id = id.clone();
        button(format!("check-{id}"), "Check now", false, p).label(format!("Check {} now", c.name)).on_press(move |s: &mut State| run(s, "integration_check_now", id.clone(), "Checked: "))
    });
    col().key(format!("integration-{id}")).w(0.0).grow(1.0).shrink().padding(10.0).gap(6.0).radius(6.0).fill(p.bg)
        .border(1.0, if c.state == "failing" { p.bad } else { p.line })
        .child(row().key("top").w_full().gap(8.0).items_center()
            .child(t(c.name.clone(), STRONG, p.ink))
            .child(t(c.category_label.clone(), SMALL, p.muted))
            .child(row().grow(1.0))
            .child(t(c.state_label.clone(), SMALL, colour)))
        .child(t(c.sentence.clone(), BODY, if c.state == "failing" { p.bad } else { p.ink }).wrap())
        .children((c.state == "failing" && !c.last_success.is_empty()).then(|| t(format!("Last success {}", c.last_success), SMALL, p.muted)))
        .children(s.settings.integrations.notes.get(&c.id).map(|n| col().key("card-note").w_full().child(t(n.clone(), BODY, p.accent).wrap())))
        .child(row().grow(1.0))
        .child(row().key("buttons").gap(8.0).child(open).children(test).children(check))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let f = &s.settings.integrations;
    let out = col().key("integrations").w_full().max_w(1000.0).gap(10.0).child(head("Integrations",
        "Outside services the PSA server connects to. Secrets stay on the server; each connector runs on its own schedule and waits longer between tries while its service is failing. Switched off, a connector never runs and keeps its settings.", p));
    let Some(v) = &f.view else { return out.child(t("Loading…", BODY, p.muted)) };
    let search = text_input(&f.search, BODY).key("integration-search").label("Search integrations".to_string()).color(p.ink).placeholder("Search integrations".to_string(), p.muted).single_line()
        .on_edit(|s: &mut State| &mut s.settings.integrations.search)
        .on_input_change(|s: &mut State, _: &mut Tx| reload(s))
        .on_submit(|s: &mut State, _: &mut Tx| reload(s));
    let now = f.filter.unwrap_or("all");
    let chips = FILTERS.into_iter().map(|(key, label)| {
        let count = match key {
            "connected" => v.connected,
            "failing" => v.failing,
            "available" => v.available,
            _ => v.total,
        };
        button(format!("filter-{key}"), &format!("{label} {count}"), key == now, p).on_press(move |s: &mut State| {
            s.settings.integrations.filter = Some(key);
            reload(s);
        })
    });
    let every = "Every category";
    let shown = v.categories.iter().find(|c| Some(&c.key) == f.category.as_ref()).map_or_else(|| every.to_string(), |c| format!("{} ({})", c.label, c.count));
    let options = std::iter::once((every.to_string(), None)).chain(v.categories.iter().map(|c| (format!("{} ({})", c.label, c.count), Some(c.key.clone())))).collect();
    let category = pick(s, layer, "integration-category", "Integration category", shown, options, p, |s, key: Option<String>| {
        s.settings.integrations.category = key;
        reload(s);
    }).w(180.0);
    let tools = row().key("tools").w_full().gap(8.0).items_center().child(input_box(search, p).key("box-integration-search").w(240.0)).children(chips).child(category);
    let cards = v.cards.chunks(2).map(|pair| {
        row().key(format!("cards-{}", pair[0].id)).w_full().gap(10.0).items_stretch()
            .children(pair.iter().map(|c| one(s, c, p)))
            .children((pair.len() == 1).then(|| col().key("gap").w(0.0).grow(1.0).shrink()))
    });
    out.child(card("Connectors", p)
        .child(t("Their state; open one to set it up.", BODY, p.muted))
        .child(tools)
        .children(v.cards.is_empty().then(|| empty("No integration matches.", p)))
        .children(cards))
}
