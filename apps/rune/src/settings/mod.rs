//! Settings: the pages grouped in a menu, with a search over page and field names. Only the pages
//! in `PAGES` are listed.

use crate::backend::{Ask, Part};
use crate::data::Me;
use crate::theme::*;
use crate::State;
use rune::{Cursor, El, Key, KeyEvent, ScrollSpec, TextEdit, Tx, col, row, text_input};
use serde::Deserialize;
use serde_json::{Value, json};

pub mod account;
pub mod asset_types;
pub mod automations;
pub mod boards;
pub mod calendars;
pub mod canned;
pub mod charge_items;
pub mod company;
pub mod connector;
pub mod contract_templates;
pub mod cost_rates;
pub mod credits;
pub mod dashboard;
pub mod doc_templates;
pub mod documents;
pub mod email;
pub mod integrations;
pub mod invoice_numbers;
pub mod node_types;
pub mod numbers;
pub mod policies;
pub mod priorities;
pub mod reminders;
pub mod roles;
pub mod services;
pub mod statuses;
pub mod surveys;
pub mod tax;
pub mod team;
pub mod teams;
pub mod ticket_templates;
pub mod time_rules;
pub mod users;
pub mod work_types;

struct Page {
    key: &'static str,
    group: &'static str,
    label: &'static str,
    /// The permission to open the page, or empty for everyone.
    see: &'static str,
    /// The permission to change it. Without it the page says so and its controls are dead; pages
    /// with an empty one decide for themselves.
    change: &'static str,
    /// What the search finds the page by, besides its name (from `settingsIndex.ts`).
    fields: &'static [&'static str],
}

/// In menu order.
const PAGES: &[Page] = &[
    Page { key: "company", group: "Company", label: "Our company", see: "settings.view", change: "action.change_settings",
        fields: &["Company settings", "Payment instructions", "Payment terms days", "Billing time zone", "Logo", "Logo file", "How to pay", "Payment terms", "Company name", "Address", "Phone", "Email", "Tax number"] },
    Page { key: "dashboard", group: "Company", label: "Dashboard", see: "settings.view", change: "action.change_settings",
        fields: &["Long timers", "Long timer hours", "Linked tickets rule", "A parent waits for its children", "Dashboard settings", "Stale tickets", "Stale after days"] },
    Page { key: "documents", group: "Company", label: "Documents", see: "invoices.view", change: "",
        fields: &["Documents", "Documents folder"] },
    Page { key: "asset_types", group: "Company", label: "Asset types", see: "assets.view", change: "assets.edit",
        fields: &["Asset types settings", "Asset type list", "Asset type", "Asset type name", "Field name", "Field kind", "Name", "Fields"] },
    Page { key: "email", group: "Company", label: "Email", see: "settings.view", change: "action.change_settings",
        fields: &["Email settings", "Mail server", "Port", "Security", "User name", "Mail password", "From address", "From name", "Reply-to", "Send a test email", "Test address", "Send log", "Test"] },
    Page { key: "team", group: "Company", label: "Team server", see: "users.view", change: "",
        fields: &["Team", "This computer", "Sharing", "Computers that may join", "Computer name", "Make a code", "Agents", "Agent name", "Agent role", "Server fingerprint"] },
    Page { key: "account", group: "People", label: "My account", see: "", change: "",
        fields: &["My account settings", "Appearance", "My email", "My email address", "Change my password", "Current password", "My new password", "My new password again", "Theme", "New password", "New password again"] },
    Page { key: "users", group: "People", label: "Users", see: "users.view", change: "",
        fields: &["Users settings", "User", "User name", "User email", "New password", "New user name", "New username", "New user password", "New user email", "Roles"] },
    Page { key: "roles", group: "People", label: "Roles", see: "users.view", change: "",
        fields: &["Roles settings", "Role list", "Role", "Role name", "Permissions grid", "Integration permissions", "Actions"] },
    Page { key: "teams", group: "People", label: "Teams", see: "tickets.view", change: "",
        fields: &["Ticket team", "Watchers", "New team name"] },
    Page { key: "boards", group: "Tickets", label: "Boards", see: "settings.view", change: "action.change_settings",
        fields: &["Boards settings", "Boards", "New board name", "New board priority", "Board", "Board name", "Board priority", "Board SLA policy", "Categories", "New category name", "Parent category", "Add board", "Add category", "Board manager person", "Escalation email"] },
    Page { key: "statuses", group: "Tickets", label: "Statuses", see: "settings.view", change: "action.change_settings",
        fields: &["Statuses settings", "Statuses", "New status name", "New status colour", "New status kind", "New status pauses the SLA clock", "New status board", "Add status"] },
    Page { key: "priorities", group: "Tickets", label: "Priorities", see: "settings.view", change: "action.change_settings",
        fields: &["Priorities settings", "Priorities", "New priority name", "New priority colour", "New priority is like", "Level alert priorities", "Add priority", "Level alerts"] },
    Page { key: "numbers", group: "Tickets", label: "Ticket numbers", see: "settings.view", change: "action.change_settings",
        fields: &["Ticket numbers settings", "Prefix", "Minimum digits", "Next reference"] },
    Page { key: "calendars", group: "Tickets", label: "Business hours", see: "settings.view", change: "action.change_settings",
        fields: &["Business hours settings", "Calendars", "Calendar", "Calendar name", "Time zone", "Working hours", "Holidays", "Holiday date", "Try the calendar", "Try from", "Try to", "Business time", "Try it"] },
    Page { key: "policies", group: "Tickets", label: "SLA policies", see: "settings.view", change: "action.change_settings",
        fields: &["SLA policies settings", "Default SLA policy", "Policies", "Policy", "Policy name", "Policy calendar", "Targets", "Company default", "Clock pauses in"] },
    Page { key: "worktypes", group: "Tickets", label: "Work types", see: "settings.view", change: "action.change_settings",
        fields: &["Work types settings", "Work types", "New work type name", "New work type billable", "Add work type"] },
    Page { key: "canned", group: "Tickets", label: "Canned responses", see: "settings.view", change: "action.change_settings",
        fields: &["Canned responses settings", "Canned responses", "New canned name", "New canned text"] },
    Page { key: "ticket_templates", group: "Tickets", label: "Checklists and templates", see: "ticket_setup.view", change: "ticket_setup.edit",
        fields: &["Checklists and templates settings", "Checklist templates", "Checklist", "Checklist name", "Checklist items", "Ticket templates", "Ticket template", "Ticket template name", "Ticket template title", "Ticket template note", "Ticket template board", "Ticket template priority", "First note"] },
    Page { key: "time_rules", group: "Tickets", label: "Time rules", see: "settings.view", change: "action.manage_time_rules",
        fields: &["Time rules settings", "Time rules", "Work type", "Charge item", "New time rule", "Rule for", "Rule target", "Minimum time", "Round to", "Rounding direction", "Minimum per visit", "Note required", "Minimum time (min)", "Rounding", "Minimum per visit (min)"] },
    Page { key: "automations", group: "Tickets", label: "Automations", see: "automations.view", change: "automations.edit",
        fields: &["Automations", "Rules", "Rule editor", "Rule name", "Rule trigger", "Rule board", "Stop after this rule", "Rule on", "Dry run result", "Run log", "Days to keep the log", "Log rule", "Automation log", "Caught up", "If all of these hold", "Then, in this order"] },
    Page { key: "surveys", group: "Tickets", label: "Satisfaction surveys", see: "settings.view", change: "action.change_settings",
        fields: &["Survey settings", "Send surveys", "Survey throttle days", "Low score"] },
    Page { key: "cost_rates", group: "Billing", label: "Cost rates", see: "action.see_costs", change: "action.set_cost_rates",
        fields: &["Cost rates settings", "Cost rates", "New cost rate", "Cost rate person", "Cost rate from", "Cost per hour", "Person", "From", "Cost per hour ($)"] },
    Page { key: "services", group: "Billing", label: "Services", see: "contracts.view", change: "contracts.edit",
        fields: &["Services settings", "Services", "New service name", "New service kind", "New service method", "New service rate", "New service taxable", "Add service"] },
    Page { key: "chargeitems", group: "Billing", label: "Charge items", see: "charges.view", change: "contracts.edit",
        fields: &["Charge items settings", "Charge items", "New item name", "Add item"] },
    Page { key: "templates", group: "Billing", label: "Templates", see: "contracts.view", change: "contracts.edit",
        fields: &["Contract templates settings", "Templates", "Template", "Template name", "Name"] },
    Page { key: "doc_templates", group: "Billing", label: "Document templates", see: "templates.view", change: "templates.edit",
        fields: &["Document templates", "Templates", "New email template", "New email template name", "Template editor", "Subject", "Body", "Template problem", "Own email template", "Template name", "Preview", "Leave a value out", "Email preview", "Preview subject", "Preview with sample data", "Layout", "Table headings", "Table style", "Logo", "Show the logo", "Logo size", "Version history"] },
    Page { key: "tax", group: "Billing", label: "Tax rates", see: "contracts.view", change: "contracts.edit",
        fields: &["Tax settings", "Tax regions", "New region name", "New region rate", "Add region"] },
    Page { key: "invoicenumbers", group: "Billing", label: "Invoice numbers", see: "settings.view", change: "action.change_settings",
        fields: &["Invoice numbers settings", "Quote numbering", "Quote prefix", "Quote minimum digits", "Next quote number", "Quote valid days", "Next quote preview", "Quote numbers", "Next number"] },
    Page { key: "reminders", group: "Billing", label: "Payment reminders", see: "settings.view", change: "action.change_settings",
        fields: &["Payment reminders settings", "Reminder schedule", "Send reminders", "Reminder days"] },
    Page { key: "credits", group: "Billing", label: "Credits", see: "settings.view", change: "action.change_settings",
        fields: &["Credit settings", "Credit expiry settings", "Credit expires after days", "Credit reminder days"] },
    Page { key: "node_types", group: "Billing", label: "Node types", see: "nodes.view", change: "nodes.edit",
        fields: &["Node types settings", "Node type list", "New node type", "Mapping rules", "Rule source", "Device kind contains", "Rule node type", "Default node type", "Device kinds seen", "From the RMM"] },
    Page { key: "integrations", group: "Integrations", label: "All integrations", see: "", change: "", fields: &[] },
    // One connector's page: in the menu once for each connector the server lists.
    Page { key: CONNECTOR, group: "Integrations", label: "", see: "", change: "", fields: &[] },
];

const CONNECTOR: &str = "connector";

/// What the search finds a connector by, besides its name (from `settingsIndex.ts`).
const CONNECTOR_FIELDS: &[(&str, &[&str])] = &[
    ("level", &["API key", "API address", "Minutes between checks", "Resolve the ticket when Level resolves the alert", "Open tickets for alerts of at least", "Take Level webhooks", "Webhook address", "Webhook signing secret"]),
    ("action1", &["Client id", "Client secret", "Region", "Another address", "Minutes between checks"]),
    ("intake", &["Mail server", "Port", "Security", "Username", "Password or app password", "Folder", "Minutes between checks"]),
    ("stripe", &["API address", "Secret key", "Minutes between checks"]),
];

#[derive(Default)]
pub struct Settings {
    /// The page chosen; empty is My account.
    pub page: &'static str,
    pub query: TextEdit,
    pub company: company::Company,
    pub dashboard: dashboard::Dashboard,
    pub documents: documents::Documents,
    pub asset_types: asset_types::AssetTypes,
    pub email: email::Email,
    pub account: account::Account,
    pub users: users::Users,
    pub roles: roles::Roles,
    pub teams: teams::Teams,
    pub team: team::TeamPage,
    pub boards: boards::Boards,
    pub statuses: statuses::Statuses,
    pub priorities: priorities::Priorities,
    pub numbers: numbers::Numbers,
    pub calendars: calendars::Calendars,
    pub policies: policies::Policies,
    pub work_types: work_types::WorkTypes,
    pub canned: canned::Responses,
    pub ticket_templates: ticket_templates::TicketTemplates,
    pub time_rules: time_rules::TimeRules,
    pub automations: automations::Automations,
    pub surveys: surveys::Surveys,
    pub cost_rates: cost_rates::CostRates,
    pub services: services::Services,
    pub charge_items: charge_items::ChargeItems,
    pub contract_templates: contract_templates::Templates,
    pub doc_templates: doc_templates::DocTemplates,
    pub tax: tax::Tax,
    pub invoice_numbers: invoice_numbers::InvoiceNumbers,
    pub reminders: reminders::Reminders,
    pub credits: credits::Credits,
    pub node_types: node_types::NodeTypes,
    pub integrations: integrations::Integrations,
    pub connector: connector::Connector,
    /// The connectors the person may see, as (id, name), for the menu.
    connectors: Vec<(String, String)>,
}

fn can(s: &State, key: &str) -> bool {
    s.me.as_ref().is_some_and(|m| m.can(key))
}

fn may_open(s: &State, page: &Page) -> bool {
    page.see.is_empty() || can(s, page.see)
}

/// The page shown: the chosen one while the role may see it, else My account.
fn current(s: &State) -> &'static Page {
    let account = PAGES.iter().find(|p| p.key == "account").unwrap_or(&PAGES[0]);
    PAGES.iter().find(|p| p.key == s.settings.page && may_open(s, p)).unwrap_or(account)
}

/// Whether the page shown may be changed.
pub fn may_change(s: &State) -> bool {
    let page = current(s);
    page.change.is_empty() || can(s, page.change)
}

/// A control the role may look at but not use.
pub fn locked(e: El, change: bool) -> El {
    if change { e } else { e.inert().opacity(0.55) }
}

/// What the page shown asks the server for.
fn parts(s: &State) -> Vec<Part<Settings>> {
    match current(s).key {
        "company" => company::parts(),
        "dashboard" => dashboard::parts(),
        "documents" => documents::parts(),
        "asset_types" => asset_types::parts(),
        "email" => email::parts(),
        "users" => users::parts(),
        "roles" => roles::parts(),
        "teams" => teams::parts(),
        "boards" => boards::parts(),
        "statuses" => statuses::parts(),
        "priorities" => priorities::parts(),
        "numbers" => numbers::parts(),
        "calendars" => calendars::parts(),
        "policies" => policies::parts(),
        "worktypes" => work_types::parts(),
        "canned" => canned::parts(),
        "ticket_templates" => ticket_templates::parts(),
        "time_rules" => time_rules::parts(),
        "automations" => automations::parts(),
        "surveys" => surveys::parts(),
        "cost_rates" => cost_rates::parts(),
        "services" => services::parts(),
        "chargeitems" => charge_items::parts(),
        "templates" => contract_templates::parts(),
        "doc_templates" => doc_templates::parts(),
        "tax" => tax::parts(),
        "invoicenumbers" => invoice_numbers::parts(),
        "reminders" => reminders::parts(),
        "credits" => credits::parts(),
        "node_types" => node_types::parts(),
        "integrations" => integrations::parts(s),
        CONNECTOR => connector::parts(s),
        _ => Vec::new(),
    }
}

/// Asks again for what the page shows.
pub fn reload(s: &mut State) {
    let key = current(s).key;
    let id = s.settings.connector.id.clone();
    let parts = parts(s);
    // An answer about another page, or another connector, is dropped.
    s.ask_parts(parts, move |s| (current(s).key == key && s.settings.connector.id == id).then_some(&mut s.settings));
    if key == "users" {
        crate::lists::load(s, crate::lists::Of::Users);
    }
    // Not the server's alone: what this computer's mode is comes first.
    if key == "team" {
        team::load(s);
    }
}

/// The page shown has something typed or chosen that is not saved.
pub fn unsaved(s: &State) -> bool {
    match current(s).key {
        "account" => account::unsaved(s),
        "company" => company::unsaved(s),
        "dashboard" => dashboard::unsaved(s),
        "asset_types" => asset_types::unsaved(s),
        "email" => email::unsaved(s),
        "team" => team::unsaved(s),
        "users" => users::unsaved(s),
        "roles" => roles::unsaved(s),
        "teams" => teams::unsaved(s),
        "boards" => boards::unsaved(s),
        "statuses" => statuses::unsaved(s),
        "priorities" => priorities::unsaved(s),
        "numbers" => numbers::unsaved(s),
        "calendars" => calendars::unsaved(s),
        "policies" => policies::unsaved(s),
        "worktypes" => work_types::unsaved(s),
        "canned" => canned::unsaved(s),
        "ticket_templates" => ticket_templates::unsaved(s),
        "time_rules" => time_rules::unsaved(s),
        "automations" => automations::unsaved(s),
        "surveys" => surveys::unsaved(s),
        "cost_rates" => cost_rates::unsaved(s),
        "services" => services::unsaved(s),
        "chargeitems" => charge_items::unsaved(s),
        "templates" => contract_templates::unsaved(s),
        "doc_templates" => doc_templates::unsaved(s),
        "tax" => tax::unsaved(s),
        "invoicenumbers" => invoice_numbers::unsaved(s),
        "reminders" => reminders::unsaved(s),
        "credits" => credits::unsaved(s),
        "node_types" => node_types::unsaved(s),
        CONNECTOR => connector::unsaved(s),
        // Documents saves at once; All integrations only searches.
        _ => false,
    }
}

/// Lets go of what was typed on the page shown.
pub fn discard(s: &mut State) {
    let connectors = std::mem::take(&mut s.settings.connectors);
    let (page, id) = (s.settings.page, std::mem::take(&mut s.settings.connector.id));
    s.settings = Settings { page, connectors, ..Default::default() };
    s.settings.connector.id = id;
    s.settings.account.start(s.me.as_ref());
    s.error = None;
}

/// Opens a page afresh: what was typed on it before is gone.
fn open_page(s: &mut State, key: &'static str) {
    show(s, key, String::new());
}

fn show(s: &mut State, key: &'static str, connector: String) {
    let connectors = std::mem::take(&mut s.settings.connectors);
    s.settings = Settings { page: key, connectors, ..Default::default() };
    s.settings.connector.id = connector;
    s.error = None;
    s.note = None;
    s.menu = None;
    s.saving = false;
    s.settings.account.start(s.me.as_ref());
    reload(s);
    if key == "doc_templates" {
        doc_templates::opened(s);
    }
}

/// Coming to Settings from the side menu.
pub fn load(s: &mut State) {
    open_page(s, "account");
    connectors(s);
}

/// The Users page: where the first run sends the administrator.
pub fn open_users(s: &mut State) {
    open_page(s, "users");
}

pub fn open_connector(s: &mut State, id: String) {
    show(s, CONNECTOR, id);
}

/// Asks which connectors the menu lists, by name, so it keeps its order as their states change.
pub fn connectors(s: &mut State) {
    s.ask("integrations", json!({}), |s, v: integrations::Catalogue| s.settings.connectors = named(v));
}

fn named(v: integrations::Catalogue) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = v.cards.into_iter().map(|c| (c.id, c.name)).collect();
    out.sort_by_key(|c| c.1.to_lowercase());
    out
}

/// Sends a change from a page, says `said` when it is accepted and reads the page again.
pub fn save(s: &mut State, cmd: &'static str, args: Value, said: impl Into<String>) {
    let said = said.into();
    s.change(cmd, args, move |s, _: Value| {
        s.note = Some(said);
        reload(s);
    });
}

#[derive(Deserialize)]
struct Boot {
    me: Me,
}

/// Reads who is signed in again, after a change that may be about them.
pub fn refresh_me(s: &mut State) {
    s.ask("boot", json!({}), |s, boot: Boot| s.me = Some(boot.me));
}

/// Ctrl+S, on the pages that have one Save.
pub fn save_key(s: &mut State) {
    if current(s).key == CONNECTOR {
        connector::submit(s);
    }
    if current(s).key == "company" && may_change(s) {
        company::submit(s);
    }
}

pub fn scene(s: &mut State, ask: &Ask, key: &'static str) -> Result<(), String> {
    s.settings.page = key;
    s.settings.account.start(s.me.as_ref());
    s.settings.connectors = named(ask.get("integrations", json!({}))?);
    if key == "documents" {
        documents::scene(&mut s.settings);
    } else {
        let parts = parts(s);
        ask.fill(&mut s.settings, parts)?;
    }
    if key == "doc_templates" {
        doc_templates::scene(&mut s.settings, ask)?;
    }
    if key == "team" {
        team::scene(&mut s.settings, ask)?;
    }
    Ok(())
}

/// One connector's page with its run log open, for a picture.
pub fn scene_connector(s: &mut State, ask: &Ask, id: &str) -> Result<(), String> {
    s.settings.connector.id = id.to_string();
    scene(s, ask, CONNECTOR)?;
    connector::show_runs(&mut s.settings);
    Ok(())
}

/// The top of a page: its name and what it is for.
pub fn head(title: &str, subtitle: impl Into<String>, p: &Pal) -> El {
    col().key("page-head").w_full().gap(4.0).child(t(title, TITLE, p.ink)).child(t(subtitle, BODY, p.muted).wrap())
}

/// A control with its name to the left of it.
pub fn labelled(label: &str, control: El, p: &Pal) -> El {
    row().key(format!("row-{label}")).gap(8.0).items_center().child(row().w(150.0).min_w(150.0).child(t(label, SMALL, p.muted))).child(control)
}

/// A box for several lines. `at` finds what it edits.
pub fn area(edit: &TextEdit, key: impl Into<String>, label: &str, lines: usize, p: &Pal, at: impl Fn(&mut State) -> &mut TextEdit + 'static) -> El {
    let key = key.into();
    let input = text_input(edit, BODY).key(key.clone()).label(label.to_string()).color(p.ink).w_full().min_h(18.0 * lines as f32).return_inserts_newline(true).on_edit(at);
    col().key(format!("box-{key}")).px(8.0).py(6.0).radius(5.0).fill(p.bg).border(1.0, p.line).child(rune::auto_grow(input, lines, 8))
}

/// Where a line of the menu leads.
#[derive(Clone)]
enum To {
    Page(&'static str),
    Connector(String),
}

struct Line {
    to: To,
    label: String,
    group: &'static str,
    fields: &'static [&'static str],
}

fn go(s: &mut State, to: To) {
    if unsaved(s) {
        return crate::leave::ask(s, move |s, _| go(s, to));
    }
    match to {
        To::Page(key) => open_page(s, key),
        To::Connector(id) => open_connector(s, id),
    }
}

/// The menu's lines, in order.
fn lines(s: &State) -> Vec<Line> {
    let listed = |p: &&Page| may_open(s, p) && p.key != CONNECTOR && (p.key != "integrations" || !s.settings.connectors.is_empty());
    let pages = PAGES.iter().filter(listed).map(|p| Line { to: To::Page(p.key), label: p.label.to_string(), group: p.group, fields: p.fields });
    let connectors = s.settings.connectors.iter().map(|(id, name)| {
        let fields = CONNECTOR_FIELDS.iter().find(|f| f.0 == id).map_or(&[][..], |f| f.1);
        Line { to: To::Connector(id.clone()), label: name.clone(), group: "Integrations", fields }
    });
    pages.chain(connectors).collect()
}

/// Pages that match what was typed, by their name first and then by a field on them.
fn hits(s: &State) -> Vec<(Line, Option<&'static str>)> {
    let q = s.settings.query.text.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<(Line, Option<&'static str>)> = lines(s).into_iter().filter_map(|p| {
        if p.label.to_lowercase().contains(&q) {
            Some((p, None))
        } else {
            p.fields.iter().find(|f| f.to_lowercase().contains(&q)).map(|f| (p, Some(*f)))
        }
    }).collect();
    out.sort_by_key(|(_, via)| via.is_some());
    out
}

fn item(s: &State, line: Line, detail: Option<String>, p: &Pal) -> El {
    let now = current(s).key;
    let (key, on) = match &line.to {
        To::Page(key) => (format!("set-{key}"), *key == now),
        To::Connector(id) => (format!("set-integration-{id}"), now == CONNECTOR && *id == s.settings.connector.id),
    };
    let tall = detail.is_some();
    let to = line.to;
    col().key(key).w_full().min_h(if tall { 38.0 } else { 26.0 }).px(8.0).py(2.0).justify_center().radius(5.0).fill(if on { p.fill } else { p.bg })
        .hover(p.ink.alpha(0.08)).cursor(Cursor::Pointer).focusable(true).role("button").label(line.label.clone())
        .child(t(line.label, BODY, if on { p.fill_ink } else { p.ink }))
        .children(detail.map(|d| cut(d, BODY, if on { p.fill_ink } else { p.muted })))
        .on_press(move |s: &mut State| go(s, to.clone()))
}

fn search_keys(s: &mut State, e: &KeyEvent, _: &mut Tx) -> bool {
    if e.key == Key::Escape && !s.settings.query.text.is_empty() {
        s.settings.query = Default::default();
        return true;
    }
    false
}

fn menu(s: &State, p: &Pal) -> El {
    let search = text_input(&s.settings.query, BODY).key("settings-search").label("Search settings".to_string()).color(p.ink).placeholder("Search settings".to_string(), p.muted).single_line()
        .on_edit(|s: &mut State| &mut s.settings.query)
        .on_input_key(search_keys)
        .on_submit(|s: &mut State, _: &mut Tx| {
            if let Some((line, _)) = hits(s).into_iter().next() {
                go(s, line.to);
            }
        });
    let list = col().key("set-list").w_full().px(8.0).pb(8.0).gap(1.0);
    let list = if s.settings.query.text.trim().is_empty() {
        let mut out = list;
        let mut group = "";
        for line in lines(s) {
            if line.group != group {
                group = line.group;
                out = out.child(row().key(format!("group-{group}")).px(8.0).h(24.0).min_h(24.0).items_end().child(t(group.to_uppercase(), SMALL, p.muted)));
            }
            out = out.child(item(s, line, None, p));
        }
        out
    } else {
        let found = hits(s);
        let none = found.is_empty().then(|| row().key("none").px(8.0).child(t("No settings page has that.", BODY, p.muted).wrap()));
        list.children(found.into_iter().map(|(line, via)| {
            let detail = via.map_or_else(|| line.group.to_string(), |f| format!("{f} · {}", line.group));
            item(s, line, Some(detail), p)
        })).children(none)
    };
    col().key("settings-menu").w(190.0).min_w(190.0).h_full().gap(4.0).border_sides([0.0, 1.0, 0.0, 0.0], p.line)
        .child(row().key("search-row").w_full().padding(8.0).child(row().w_full().h(28.0).px(8.0).items_center().radius(5.0).fill(p.panel).border(1.0, p.line).child(search.w(0.0).grow(1.0).shrink())))
        .child(col().key("set-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default()).child(list))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> El {
    let page = current(s);
    let change = may_change(s);
    let body = match page.key {
        "company" => company::view(s, p, layer),
        "dashboard" => dashboard::view(s, p),
        "documents" => documents::view(s, p),
        "asset_types" => asset_types::view(s, p, layer),
        "email" => email::view(s, p, layer),
        "users" => users::view(s, p, layer),
        "roles" => roles::view(s, p),
        "teams" => teams::view(s, p),
        "team" => team::view(s, p, layer),
        "boards" => boards::view(s, p, layer),
        "statuses" => statuses::view(s, p, layer),
        "priorities" => priorities::view(s, p, layer),
        "numbers" => numbers::view(s, p),
        "calendars" => calendars::view(s, p),
        "policies" => policies::view(s, p, layer),
        "worktypes" => work_types::view(s, p),
        "canned" => canned::view(s, p),
        "ticket_templates" => ticket_templates::view(s, p, layer),
        "time_rules" => time_rules::view(s, p, layer),
        "automations" => automations::view(s, p, layer),
        "surveys" => surveys::view(s, p, layer),
        "cost_rates" => cost_rates::view(s, p, layer),
        "services" => services::view(s, p, layer),
        "chargeitems" => charge_items::view(s, p, layer),
        "templates" => contract_templates::view(s, p, layer),
        "doc_templates" => doc_templates::view(s, p, layer),
        "tax" => tax::view(s, p),
        "invoicenumbers" => invoice_numbers::view(s, p),
        "reminders" => reminders::view(s, p),
        "credits" => credits::view(s, p),
        "node_types" => node_types::view(s, p, layer),
        "integrations" => integrations::view(s, p, layer),
        CONNECTOR => connector::view(s, p, layer),
        _ => account::view(s, p, layer),
    };
    let right = col().key("settings-page").w(0.0).grow(1.0).shrink().h_full()
        .child(col().key(format!("settings-scroll-{}{}", page.key, s.settings.connector.id)).w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec::default())
            .child(col().w_full().padding(12.0).gap(10.0)
                .children((!change).then(|| banner("Your role can look at this but not change it.", false, p).key("read-only")))
                .child(body)))
        // Below the page, so a message never moves what was just pressed.
        .children(s.error.as_deref().map(|e| banner(e, true, p)))
        .children(s.note.as_deref().map(|n| banner(n, false, p)));
    row().key("settings").w_full().h_full().child(menu(s, p)).child(right)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #129: the search finds every page of the menu, by its name and by each thing it lists.
    #[test]
    fn every_settings_page_is_found_by_the_search() {
        let permissions = PAGES.iter().filter(|p| !p.see.is_empty()).map(|p| p.see.to_string()).collect();
        let mut s = State { me: Some(Me { permissions, ..Default::default() }), ..Default::default() };
        s.settings.connectors = CONNECTOR_FIELDS.iter().map(|c| (c.0.to_string(), c.0.to_string())).collect();
        let listed = lines(&s);
        assert_eq!(listed.len(), PAGES.len() - 1 + CONNECTOR_FIELDS.len(), "a page is not in the menu");
        for line in listed {
            let words: Vec<&str> = std::iter::once(line.label.as_str()).chain(line.fields.iter().copied()).collect();
            for word in words {
                s.settings.query = TextEdit::new(word.to_string());
                assert!(hits(&s).iter().any(|(found, _)| found.label == line.label), "{word:?} does not find {}", line.label);
            }
        }
    }
}
