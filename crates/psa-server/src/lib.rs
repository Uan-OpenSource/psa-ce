//! The PSA server (#28): every command the screens can call, answered by name for one desktop
//! (`Server::call`). The desktop app runs one in-process on its own data file when working alone;
//! a team runs one on one computer (`psa-server`, or the app with sharing turned on) and the
//! desktops reach it over the network (`net`). Either way the same guard (`guard.rs`) checks every
//! request against the signed-in person's roles here, entries are stamped from the session kept
//! here, and sign-in tries are counted in the data file here. The screens never say who they are.

use psa_store::psa_core::*;
use psa_store::{now, Desk};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

pub use psa_store;

mod agents;
use agents::*;
pub mod devices;
pub mod guard;
pub mod host;
pub mod net;
mod auth;
use auth::*;
mod billing;
use billing::*;
mod invoices;
use invoices::*;
pub use invoices::PdfFile;
mod client_page;
use client_page::*;
mod dashboard;
use dashboard::*;
mod tickets;
use tickets::*;
mod workflow;
use workflow::*;
mod charges;
use charges::*;
mod updates;
use updates::*;
mod mail;
use mail::*;
mod recurring;
use recurring::*;
mod prepaid;
use prepaid::*;
mod credits;
use credits::*;
mod reminders;
use reminders::*;
mod glance;
use glance::*;
mod ticket_schedule;
use ticket_schedule::*;
mod checklists;
use checklists::*;
mod links;
use links::*;
mod timers;
use timers::*;
mod usage;
use usage::*;
mod nodes;
use nodes::*;
mod renewals;
use renewals::*;
mod escalations;
use escalations::*;
mod timesheets;
use timesheets::*;
mod reports;
use reports::*;
mod assets;
use assets::*;
mod asset_io;
use asset_io::*;
mod interactions;
use interactions::*;
mod accounting;
use accounting::*;
mod quotes;
use quotes::*;
mod schedule;
use schedule::*;
mod projects;
use projects::*;
mod automations;
mod doc_templates;
use doc_templates::*;
mod ticket_merge;
use ticket_merge::*;
mod ticket_teams;
use ticket_teams::*;
mod time_rules;
use time_rules::*;
mod cost_rates;
use cost_rates::*;
mod saved_views;
use saved_views::*;
mod prefs;
mod search;
use search::*;
use prefs::*;
use automations::*;
mod card;
use card::*;
pub(crate) mod integrations;
use integrations::*;
use integrations::action1;
use integrations::level::*;
use integrations::intake::*;
pub use integrations::level_hook;
#[cfg(test)]
mod tests_intake;
use integrations::action1::*;
#[cfg(test)]
mod tests_action1;
#[cfg(test)]
mod tests_level;
#[cfg(test)]
mod tests_create_client;
#[cfg(test)]
mod tests_nodes;
#[cfg(test)]
mod tests_asset_io;
#[cfg(test)]
mod tests_quotes;
#[cfg(test)]
mod tests_schedule;
#[cfg(test)]
mod tests_projects;
#[cfg(test)]
mod tests_automations;
#[cfg(test)]
mod tests_workflow;
#[cfg(test)]
mod tests_doc_templates;
#[cfg(test)]
mod tests_credit_expiry;
#[cfg(test)]
mod tests_merge;
#[cfg(test)]
mod tests_teams;
#[cfg(test)]
mod tests_assign_history;
#[cfg(test)]
mod tests_time_rules;
#[cfg(test)]
mod tests_cost_rates;
#[cfg(test)]
mod tests_saved_views;
#[cfg(test)]
mod tests_prefs;
#[cfg(test)]
mod tests_search;
#[cfg(test)]
mod tests_surveys;
#[cfg(test)]
mod tests_card;
#[cfg(test)]
mod tests_live;
#[cfg(test)]
mod tests_agents;
pub use reports::SavedFile;
#[cfg(test)]
mod tests;
#[cfg(test)]
pub(crate) use psa_standin::smtp as stub_smtp;

pub type R<T> = Result<T, String>;

pub(crate) fn lk<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

/// Local wall time, "2026-12-14 06:38". The core's fmt_utc is the fallback.
fn local(ts: Ts) -> String {
    use chrono::TimeZone;
    match chrono::Local.timestamp_opt(ts, 0).single() {
        Some(t) => t.format("%Y-%m-%d %H:%M").to_string(),
        None => fmt_utc(ts),
    }
}

/// Short local time for dense columns: "Dec 15 17:00" this year, "2025-07-27" before.
fn short_local(ts: Ts, now: Ts) -> String {
    use chrono::{Datelike, TimeZone};
    let l = chrono::Local;
    match (l.timestamp_opt(ts, 0).single(), l.timestamp_opt(now, 0).single()) {
        (Some(t), Some(n)) if t.year() == n.year() => t.format("%b %d %H:%M").to_string(),
        (Some(t), _) => t.format("%Y-%m-%d").to_string(),
        _ => fmt_utc(ts),
    }
}

/// A `datetime-local` box's text ("2026-12-15T17:00") as local time, or the box's value for a time.
pub fn parse_local_input(text: &str) -> R<Ts> {
    use chrono::TimeZone;
    let t = text.trim();
    // Some web views draw the box as plain text; take a typed date alone as the end of that day.
    let naive = chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%dT%H:%M")
        .or_else(|_| chrono::NaiveDateTime::parse_from_str(t, "%Y-%m-%d %H:%M"))
        .or_else(|_| chrono::NaiveDate::parse_from_str(t, "%Y-%m-%d").map(|d| d.and_hms_opt(23, 59, 0).unwrap_or_default()))
        .map_err(|_| "Enter the date and time as 2026-12-15 17:00.".to_string())?;
    chrono::Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|t| t.timestamp())
        .ok_or_else(|| "That time does not exist here (the clocks change then). Choose another.".to_string())
}

fn input_local(ts: Ts) -> String {
    use chrono::TimeZone;
    chrono::Local.timestamp_opt(ts, 0).single().map(|t| t.format("%Y-%m-%dT%H:%M").to_string()).unwrap_or_default()
}

/// The queue's SLA cell: "Respond 2h 05m", "Resolve late 30m", or empty.
fn sla_cell(due: Option<Ts>, kind: Option<SlaKind>, now: Ts) -> String {
    match (due, kind) {
        (Some(d), Some(k)) => {
            let word = if k == SlaKind::Response { "Respond" } else { "Resolve" };
            format!("{word} {}", fmt_response(Some((d - now).div_euclid(60))))
        }
        _ => String::new(),
    }
}

/// One SLA clock in a sentence for the ticket screen.
fn clock_text(c: &SlaClock, now: Ts) -> String {
    match c.state {
        ClockState::Met => format!(
            "Met {}{}",
            c.met_at.map(local).unwrap_or_default(),
            if c.late { format!(", late ({} against {})", fmt_minutes(c.used_min), fmt_minutes(c.target_min)) } else { ", on time".into() }
        ),
        ClockState::Running => match c.due_at {
            Some(d) if d < now => format!("Late by {}, was due {}", fmt_minutes((now - d) / 60), local(d)),
            Some(d) => format!("{} left, due {}", fmt_minutes((d - now) / 60), local(d)),
            None => "Running, but the calendar has no working time ahead".into(),
        },
        ClockState::Paused if c.late => format!("Paused, {} over the target", fmt_minutes(c.used_min - c.target_min)),
        ClockState::Paused => format!("Paused, {} of business time left", fmt_minutes(c.target_min - c.used_min)),
    }
}

/// A fixed choice for a picker: the core's key (typed) and its label.
#[derive(Serialize)]
pub(crate) struct Choice<K> {
    pub(crate) key: K,
    pub(crate) label: &'static str,
}

/// A choice that is a row of the company's own list (a status or priority, #77): its id, the
/// name as it is now and its colour.
#[derive(Serialize)]
pub(crate) struct RowChoice {
    pub(crate) key: Id,
    pub(crate) label: String,
    pub(crate) colour: String,
}

// ------------------------------------------------------------ the server

/// The desktop app's own screens, when they call the server inside the app. A desktop on the
/// network can never use this id (`net` takes only 32 hex digits).
pub const LOCAL_CLIENT: &str = "local";
/// Answers kept per desktop for requests sent again after a lost connection.
const DONE_KEPT: usize = 64;
/// On the network, a sign-in unused this long ends (as in Nummly): a working day.
pub const IDLE_HOURS: u64 = 8;

/// One desktop: who is signed in there. Kept only on the server.
#[derive(Default)]
pub struct Session {
    user: Option<SignedIn>,
    /// The enrolled computer behind a network desktop: its name and certificate fingerprint.
    device: Option<(String, String)>,
    /// The device is an agent (#131): the user it works as, set by the server from its enrolment.
    agent: Option<devices::AgentUser>,
    /// Answers to requests that changed the data, by request id.
    done: VecDeque<(u64, R<Value>)>,
    last_used: Option<Instant>,
    idled_out: bool,
}

/// Someone changed the data: every other desktop refreshes.
#[derive(Clone, Debug)]
pub struct Event {
    pub seq: u64,
}

pub struct Server {
    desk: Mutex<Desk>,
    /// Where the data file is, as shown on the sign-in screen.
    pub data_dir: String,
    /// The server's own settings: its certificate and the enrolled computers.
    pub config: PathBuf,
    startup_note: Option<String>,
    sessions: Mutex<HashMap<String, Arc<Mutex<Session>>>>,
    subs: Mutex<Vec<(String, u64, mpsc::Sender<Event>)>>,
    serial: AtomicU64,
    seq: AtomicU64,
    /// True while serving the network: sign-ins left unused end after `idle_secs`.
    pub office: AtomicBool,
    pub idle_secs: AtomicU64,
    /// Tests only: lose the answer to every n-th change (0: never), as if the network dropped it.
    pub drop_every: AtomicU64,
    drop_count: AtomicU64,
    /// This server itself, for threads it starts later (Level's webhook receiver).
    me: std::sync::Weak<Server>,
    /// True while serving desktops over the network (a team server): only then may Level's
    /// webhook receiver listen (#24).
    pub serving: AtomicBool,
    /// A Level check is running (the schedule and Check now never run two at once).
    level_busy: AtomicBool,
    /// Something Level sent by webhook needs a check soon (a device not known yet).
    level_soon: AtomicBool,
    /// Level's webhook receiver while it listens.
    level_hook: Mutex<Option<level_hook::Hook>>,
    /// Action1's current token (#25), kept in memory only.
    action1_token: Mutex<action1::Action1Token>,
    action1_busy: AtomicBool,
    intake_busy: AtomicBool,
    /// The connectors (#70): the built-in ones, plus any a test adds.
    registry: Vec<Arc<dyn Connector>>,
}

/// What a command sees: the server, this desktop's session, and the data file.
pub(crate) struct Ctx<'a> {
    srv: &'a Server,
    sess: &'a Mutex<Session>,
    pub(crate) data_dir: &'a String,
    pub(crate) startup_note: &'a Option<String>,
}

impl Ctx<'_> {
    pub(crate) fn desk(&self) -> R<MutexGuard<'_, Desk>> {
        self.srv.desk.lock().map_err(|_| "The data file is locked after an earlier failure. Restart the app.".to_string())
    }

    pub(crate) fn session_user(&self) -> Option<SignedIn> {
        lk(self.sess).user.clone()
    }

    pub(crate) fn set_session(&self, who: Option<SignedIn>) {
        let mut s = lk(self.sess);
        s.user = who;
        s.idled_out = false;
    }

    /// The signed-in person's id, for stamping entries.
    pub(crate) fn user_id(&self) -> R<Id> {
        self.session_user().map(|u| u.id).ok_or_else(|| "Nobody is signed in. Sign in first.".to_string())
    }

    pub(crate) fn me(&self) -> R<Option<Id>> {
        Ok(Some(self.user_id()?))
    }

    /// A contracts-area save: a new record needs "create", a change needs "edit".
    pub(crate) fn require_save(&self, id: Option<Id>) -> R<()> {
        self.access()?.require(Permission::Can(Area::Contracts, if id.is_some() { Verb::Edit } else { Verb::Create }))
    }

    /// What the signed-in person may do now, read from their roles (for every command; fails
    /// closed when nobody is signed in, the person was deactivated or roles cannot be read).
    pub(crate) fn access(&self) -> R<Access> {
        let id = self.user_id()?;
        let d = self.desk()?;
        d.current_user(id)?;
        d.access_of(id).map_err(|e| format!("Could not read your permissions, so this was refused ({e})."))
    }

    fn config(&self) -> &Path {
        &self.srv.config
    }
}

/// Arguments arrive as the screens name them: camelCase (`ticketId`).
fn arg<T: DeserializeOwned>(a: &Value, name: &str) -> R<T> {
    let mut camel = String::new();
    let mut up = false;
    for c in name.chars() {
        if c == '_' {
            up = true;
        } else if up {
            camel.push(c.to_ascii_uppercase());
            up = false;
        } else {
            camel.push(c);
        }
    }
    serde_json::from_value(a.get(&camel).cloned().unwrap_or(Value::Null)).map_err(|e| format!("internal error: the value for {camel} could not be read ({e})"))
}

fn to<T: Serialize>(r: R<T>) -> R<Value> {
    r.and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string()))
}

/// Every command and its arguments, in one list: `dispatch` answers exactly these and
/// `COMMANDS` names them, so the guard's test covers every command there is.
macro_rules! commands {
    ($($name:ident($($arg:ident),*)),* $(,)?) => {
        /// Every command the screens can call.
        pub const COMMANDS: &[&str] = &[$(stringify!($name)),*];

        fn dispatch(s: &Ctx, cmd: &str, a: &Value) -> R<Value> {
            match cmd {
                $(stringify!($name) => to($name(s $(, arg(a, stringify!($arg))?)*)),)*
                _ => Err(format!("internal error: there is no command {cmd}")),
            }
        }
    };
}

commands! {
    auth_state(),
    sign_in(username, password),
    sign_out(),
    setup_first_admin(person, name, username, password),
    change_own_password(old, new),
    users(),
    add_user(name, username, password, role_ids, email),
    update_user(id, name, role_ids, email),
    set_own_email(email),
    set_user_active(id, active),
    set_user_password(id, password),
    roles(),
    save_role(id, name, permissions),
    delete_role(id),
    boot(),
    header(),
    list_tickets(query, sort, offset, limit),
    queue_columns(),
    set_queue_columns(columns),
    reset_queue_columns(),
    merge_targets(ticket_id, text),
    merge_preview(ticket_id, into_id),
    merge_ticket(ticket_id, into_id),
    cost_rates(),
    set_cost_rate(tech_id, from, rate),
    my_theme(),
    set_my_theme(theme),
    set_menu_collapsed(collapsed),
    report_favourites(),
    set_report_favourite(kind, on),
    search(text),
    saved_views(screen),
    save_view(screen, name, config, shared),
    update_view(id, config),
    set_view_pinned(id, pinned),
    set_view_shared(id, shared),
    delete_view(id),
    time_rules(),
    save_time_rule(rule),
    delete_time_rule(id),
    time_preview(ticket_id, minutes, work_type_id, charge_item_id, note),
    teams(),
    add_team(name),
    rename_team(id, name),
    set_team_retired(id, retired),
    set_team_members(id, members),
    set_ticket_team(ticket_id, team_id),
    watch_ticket(ticket_id, tech_id),
    unwatch_ticket(ticket_id, tech_id),
    ticket_detail(id),
    create_ticket(input),
    add_note(ticket_id, body, internal),
    add_client_reply(ticket_id, body),
    set_reply(ticket_id, reply),
    resolve_and_close(ticket_id, note),
    move_status(ticket_id, status_id),
    assign(ticket_id, assignee),
    set_priority(ticket_id, priority_id),
    start_timer(ticket_id, work_type_id),
    stop_timer(),
    log_time(ticket_id, minutes, billable, note, work_type_id),
    work_types(),
    add_work_type(name, billable),
    update_work_type(id, name, billable),
    set_work_type_retired(id, retired),
    list_clients(text),
    contacts(client_id),
    add_client(name, phone),
    add_contact(client_id, name, email, phone),
    update_client(client_id, name, phone),
    update_contact(contact_id, client_id, name, email, phone),
    boards(),
    add_board(name, default_priority_id, default_tech_id),
    update_board(id, name, default_priority_id, default_tech_id),
    workflow(),
    add_status(input),
    update_status(id, input),
    set_status_retired(id, retired, replacement_id),
    delete_status(id),
    move_status_row(id, delta),
    add_priority(input, like_id),
    update_priority(id, input),
    set_priority_retired(id, retired, replacement_id),
    delete_priority(id),
    move_priority_row(id, delta),
    level_priority_map(),
    set_level_priority_map(map),
    set_board_retired(id, retired),
    add_category(board_id, parent_id, name),
    rename_category(id, name),
    set_category_retired(id, retired),
    set_board(ticket_id, board_id, category_id),
    numbering(),
    preview_numbering(numbering),
    set_numbering(numbering),
    set_due(ticket_id, due),
    add_tag(ticket_id, tag),
    remove_tag(ticket_id, tag),
    tags(),
    calendars(),
    time_zones(),
    save_calendar(form),
    set_calendar_retired(id, retired),
    try_calendar(form, from, to),
    sla_policies(),
    save_policy(form),
    set_policy_retired(id, retired),
    set_default_policy(id),
    set_board_policy(board_id, policy_id),
    billing_choices(),
    services(),
    save_service(form),
    set_service_retired(id, retired),
    contracts(client_id),
    contract(id),
    save_contract(form),
    end_contract(id, end_on),
    unbilled(client_id),
    templates(),
    save_template(form),
    set_template_retired(id, retired),
    save_contract_as_template(contract_id, name),
    template_lines(template_id),
    billing_schedule(client_id),
    preview_schedule(schedule),
    set_billing_schedule(client_id, schedule),
    tax_regions(),
    save_tax_region(form),
    set_tax_region_retired(id, retired),
    client_tax_region(client_id),
    set_client_tax_region(client_id, region_id),
    company(),
    save_company(company),
    set_logo(bytes),
    invoices(client_id, state, set),
    invoice(id),
    generate_invoices(on),
    generate_invoice(client_id, on),
    remove_invoice_line(invoice_id, line_id),
    add_invoice_line(invoice_id, description, amount, taxable),
    set_invoice_line_text(invoice_id, line_id, text),
    delete_draft(invoice_id),
    finalize_invoice(invoice_id),
    invoice_numbering(),
    preview_invoice_numbering(numbering),
    set_invoice_numbering(numbering),
    today(),
    save_invoice_pdf(invoice_id),
    invoice_payments(invoice_id),
    record_payment(invoice_id, received_on, amount, method, reference),
    money_owed(),
    client_summary(client_id),
    save_location(location),
    set_client_notes(client_id, notes),
    dashboard(),
    dashboard_time(period),
    dashboard_unbilled(),
    dashboard_paid(),
    dashboard_mrr(),
    computers(),
    computer_code(name),
    remove_computer(name),
    agents(),
    agent_code(name, role_id),
    remove_agent(fingerprint),
    charge_items(),
    save_charge_item(form),
    set_charge_item_retired(id, retired),
    add_charge(ticket_id, form),
    remove_charge(charge_id),
    charge_uncharged(ticket_id, item_id),
    post_update(ticket_id, form),
    canned_responses(),
    save_canned_response(canned),
    set_canned_retired(id, retired),
    pending_charges(invoice_id),
    add_charges_to_invoice(invoice_id, charge_ids),
    mail_settings(),
    save_mail_settings(settings, password),
    send_test_mail(to),
    mail_log(),
    invoice_recipients(invoice_id),
    email_invoice(invoice_id, to),
    email_reminder(invoice_id, to),
    recurring_plan(client_id),
    save_recurring_plan(plan),
    prepaid(client_id),
    sell_prepaid(client_id, hours),
    invoice_credits(invoice_id),
    issue_credit_note(invoice_id, amount, reason, expires_on),
    apply_credit(invoice_id, amount),
    client_credit(client_id),
    credit_expiry_settings(),
    set_credit_expiry_settings(expire_days, remind_days),
    set_credit_expiry(credit_id, expires_on),
    credit_expiry_history(credit_id),
    credit_numbering(),
    preview_credit_numbering(numbering),
    set_credit_numbering(numbering),
    client_terms(client_id),
    set_client_terms(terms),
    reminder_settings(),
    save_reminder_settings(enabled, steps),
    client_overdue(client_id),
    dashboard_overdue(),
    invoice_glance(client_id),
    client_glance(client_id),
    dashboard_client_load(),
    stale_days(),
    set_stale_days(days),
    recurring_tickets(client_id),
    save_recurring_ticket(item),
    delete_recurring_ticket(id),
    recurring_ticket_runs(id),
    checklist_templates(),
    save_checklist_template(item),
    ticket_templates(),
    save_ticket_template(item),
    ticket_checklists(ticket_id),
    add_checklist(ticket_id, checklist_id),
    tick_item(item_id, done),
    create_ticket_with_checklists(input, checklists),
    ticket_links(ticket_id),
    link_ticket(ticket_id, other, as_parent),
    unlink_ticket(child_id),
    parent_waits(),
    set_parent_waits(on),
    active_timers(),
    stop_tech_timer(tech_id, note),
    long_timer_hours(),
    set_long_timer_hours(hours),
    client_usage(client_id),
    record_usage(line_id, month, units, note),
    node_settings(),
    set_node_type_billable(type_id, billable),
    save_node_rule(rule),
    remove_node_rule(id),
    set_node_default_type(type_id),
    apply_node_rules(),
    follow_rmm_type(asset_id),
    node_types(),
    client_nodes(client_id),
    record_node_count(line_id, type_id, month, units, note),
    invoice_nodes(invoice_id),
    add_invoice_product(invoice_id, item_id, quantity, price),
    dashboard_renewals(),
    sla_pause(),
    set_sla_pause(statuses),
    board_managers(),
    set_board_manager(board_id, manager_id, email),
    my_escalations(),
    mark_escalations_seen(),
    ticket_escalations(ticket_id),
    my_timesheet(day),
    submit_timesheet(day),
    timesheets_to_approve(),
    timesheet(id),
    approve_timesheet(id),
    return_timesheet(id, note),
    timesheet_periods(),
    set_timesheet_period(kind),
    dashboard_timesheets(),
    report(kind, from, to),
    save_report(kind, from, to, format),
    report_picks(),
    asset_types(),
    save_asset_type(item),
    client_assets(client_id, retired, text),
    save_asset(input),
    set_asset_retired(id, retired),
    upsert_asset(input),
    ticket_assets(ticket_id),
    asset_tickets(asset_id),
    link_asset(ticket_id, asset_id),
    unlink_asset(ticket_id, asset_id),
    asset_list(query, sort, offset, limit),
    asset_detail(id),
    asset_picks(),
    export_assets(query, sort),
    asset_import_template(),
    asset_import_preview(file_name, data, options),
    asset_import_confirm(file_name, data, options, expect),
    asset_import_batches(),
    undo_asset_import(batch_id),
    save_node_type(item),
    log_interaction(input),
    client_timeline(client_id, limit),
    ticket_interactions(ticket_id),
    account_codes(),
    set_account_code(key, code),
    export_preview(from, to, only_new),
    make_export_batch(from, to, only_new),
    export_batches(),
    save_export(batch_id, format),
    level_settings(),
    save_level_settings(settings, api_key, webhook_secret),
    level_test(),
    set_level_group_client(group_id, client_id),
    level_check_now(),
    action1_settings(),
    save_action1_settings(settings, client_secret),
    action1_test(),
    set_action1_org_client(org_id, client_id),
    action1_check_now(),
    client_patch(client_id),
    intake_settings(),
    save_intake_settings(settings, password),
    intake_test(),
    intake_check_now(),
    unsorted_mail(),
    assign_mail(id, client_id),
    discard_mail(id),
    ticket_attachments(ticket_id),
    save_attachment(id),
    integrations(text, filter, category),
    integration(id),
    save_integration(id, values, secrets),
    set_integration_enabled(id, on),
    set_integration_mapping(id, outside_id, client_id),
    integration_client_suggestion(id, name),
    create_client_from_outside(id, outside_id, name, phone, email, allow_duplicate),
    integration_create_clients_preview(id, with_parent),
    integration_create_clients(id, with_parent, expect_create, expect_existing),
    integration_test(id),
    integration_check_now(id),
    integration_dry_run(id),
    dashboard_integrations(),
    quotes(client_id),
    quote(id),
    quote_picks(),
    save_quote(form),
    quote_recipients(id),
    send_quote(id, to),
    record_quote_answer(id, accepted, client_person, note),
    new_quote_version(id),
    discard_quote_draft(id),
    convert_quote(id, target, start_on, line_ids, billing),
    undo_quote_conversion(id, target, target_id),
    save_quote_pdf(id, version),
    quote_numbering(),
    set_quote_numbering(numbering),
    dispatch_view(techs, from, days),
    save_schedule_entry(form),
    book_ticket(ticket_id, tech_id, start, minutes),
    remove_schedule_entry(id),
    set_tech_calendar(tech_id, calendar_id),
    my_schedule(),
    export_schedule_ics(tech_id),
    projects(client_id, closed),
    project(id),
    save_project(project),
    automations(),
    save_automation(rule),
    save_automation_settings(keep_days),
    set_automation_enabled(id, enabled),
    delete_automation(id),
    move_automation(id, earlier),
    automation_log(rule_id),
    automation_dry_run(rule),
    doc_templates(),
    doc_template(key),
    doc_template_preview(key, content, blank),
    save_doc_template(key, content),
    reset_doc_template(key),
    restore_doc_template_version(version_id),
    new_email_template(name),
    rename_email_template(key, name),
    delete_email_template(key),
    save_credit_note_pdf(credit_note_id),
    email_credit_note(credit_note_id, to),
    save_phase(form),
    delete_phase(id),
    save_task(form),
    set_task_status(id, status),
    delete_task(id),
    task_ticket(id),
    invoice_milestone(phase_id),
    project_templates(),
    save_project_as_template(id, name),
    delete_project_template(id),
    project_from_template(template_id, client_id, name, start_on),
    survey_settings(),
    set_survey_settings(settings),
    invoice_card(invoice_id),
    make_payment_link(invoice_id),
}

/// The screens' test password for the throwaway sample people (`PSA_SAMPLE_PASSWORD`, set only by
/// scripts/check.py). Without it the sample people have no password and the first-run wizard
/// makes the first administrator. Never printed.
fn sample_password(d: &mut Desk) -> R<()> {
    match std::env::var("PSA_SAMPLE_PASSWORD") {
        Ok(p) if !p.is_empty() => d.set_sample_password(&p, now()),
        _ => Ok(()),
    }
}

/// Open (or create) the data file in `dir`. `sample`: a new, empty file gets the sample data.
/// If the file cannot be opened, a sentence saying so, with sample data in memory if `sample`;
/// otherwise (real data, #130) an empty desk that callers must not let anyone work in.
pub fn open_data(dir: &Path, sample: bool) -> (Desk, Option<String>) {
    let t0 = std::time::Instant::now();
    let opened = Desk::open_dir(dir).and_then(|mut d| {
        if sample && d.is_empty()? {
            d.seed_demo(5000, now())?;
            sample_password(&mut d)?;
            eprintln!("PSA_TIMING seeded_5000_ms={}", t0.elapsed().as_millis());
        }
        Ok(d)
    });
    match opened {
        Ok(d) => (d, None),
        Err(e) => {
            let mut d = Desk::open_in_memory().expect("in-memory database");
            if !sample {
                return (d, Some(format!("PSA could not open the data file in {} ({e}). Nothing in it was replaced. Close PSA, then try again.", dir.display())));
            }
            let _ = d.seed_demo(200, now());
            let _ = sample_password(&mut d);
            (d, Some(format!("Could not open the data file ({e}). Showing sample data in memory; nothing will be saved.")))
        }
    }
}

impl Server {
    pub fn new(desk: Desk, data_dir: String, config: PathBuf, startup_note: Option<String>) -> Arc<Server> {
        Server::with_connectors(desk, data_dir, config, startup_note, vec![])
    }

    /// A server with connectors beyond the built-in ones (#70; tests add one this way).
    pub(crate) fn with_connectors(desk: Desk, data_dir: String, config: PathBuf, startup_note: Option<String>, extra: Vec<Arc<dyn Connector>>) -> Arc<Server> {
        let mut registry = integrations::builtin();
        registry.extend(extra);
        let s = Arc::new_cyclic(|me| Server {
            desk: Mutex::new(desk),
            data_dir,
            config,
            startup_note,
            sessions: Default::default(),
            subs: Default::default(),
            serial: AtomicU64::new(1),
            seq: AtomicU64::new(1),
            office: AtomicBool::new(false),
            idle_secs: AtomicU64::new(IDLE_HOURS * 3600),
            drop_every: AtomicU64::new(0),
            drop_count: AtomicU64::new(0),
            me: me.clone(),
            serving: AtomicBool::new(false),
            level_busy: AtomicBool::new(false),
            level_soon: AtomicBool::new(false),
            level_hook: Mutex::new(None),
            action1_token: Mutex::new(None),
            action1_busy: AtomicBool::new(false),
            intake_busy: AtomicBool::new(false),
            registry,
        });
        s.register_connectors();
        s
    }

    /// The data file in `dir` (made, with sample data if `sample`, when there is none).
    pub fn open(dir: &Path, config: PathBuf, sample: bool) -> Arc<Server> {
        let (desk, note) = open_data(dir, sample);
        let s = Server::new(desk, dir.display().to_string(), config, note);
        // Email retries and recurring invoice runs happen on the server's own clock.
        s.start_schedule();
        s
    }

    /// Why the data file could not be opened, if it could not (then nothing is saved).
    pub fn startup_note(&self) -> Option<&str> {
        self.startup_note.as_deref()
    }

    fn session(&self, client: &str) -> Arc<Mutex<Session>> {
        lk(&self.sessions).entry(client.to_string()).or_default().clone()
    }

    fn changes(&self) -> u64 {
        lk(&self.desk).changes()
    }

    /// Answer one command for one desktop. `req` is the desktop's request id: a request that
    /// changed the data, sent again with the same id, gets the first answer and is not done twice.
    pub fn call(&self, client: &str, req: Option<u64>, cmd: &str, args: &Value) -> R<Value> {
        let sess = self.session(client);
        let agent = lk(&sess).agent.clone();
        if let Some(a) = agent {
            return self.call_as_agent(&sess, &a, cmd, args);
        }
        let idled = {
            let mut s = lk(&sess);
            if self.idle(&s) {
                self.idle_out(&mut s);
            }
            s.last_used = Some(Instant::now());
            if let Some(id) = req {
                if let Some((_, r)) = s.done.iter().find(|(i, _)| *i == id) {
                    return r.clone();
                }
            }
            s.idled_out
        };
        let ctx = Ctx { srv: self, sess: &sess, data_dir: &self.data_dir, startup_note: &self.startup_note };
        let before = self.changes();
        let r = check(&ctx, cmd, args).and_then(|_| dispatch(&ctx, cmd, args));
        let r = match r {
            Err(e) if idled && e.contains("Sign in first") => Err(format!("You were signed out after {IDLE_HOURS} hours without use. Sign in again.")),
            r => r,
        };
        if self.changes() != before {
            // Automations (#76): what this command queued runs now, on the server.
            self.run_automations(now());
            if let Some(id) = req {
                let mut s = lk(&sess);
                s.done.push_back((id, r.clone()));
                if s.done.len() > DONE_KEPT {
                    s.done.pop_front();
                }
            }
            self.publish(client);
        }
        r
    }

    /// Whether the person signed in on `client` may do what `need` says (the desktop app's own
    /// commands that are not the server's, such as turning sharing on).
    pub fn require(&self, client: &str, need: guard::Need) -> R<()> {
        let sess = self.session(client);
        let ctx = Ctx { srv: self, sess: &sess, data_dir: &self.data_dir, startup_note: &self.startup_note };
        match need {
            guard::Need::Public => Ok(()),
            n => ctx.access().and_then(|a| guard::allowed(Some(&a), n)),
        }
    }

    /// Who is signed in on `client`, if anyone.
    pub fn signed_in(&self, client: &str) -> Option<SignedIn> {
        lk(&self.session(client)).user.clone()
    }

    /// Tests only: should the answer to this request be lost, as if the connection broke?
    pub fn drop_reply(&self, changed: bool) -> bool {
        let n = self.drop_every.load(Ordering::Relaxed);
        changed && n > 0 && self.drop_count.fetch_add(1, Ordering::Relaxed) % n == n - 1
    }

    /// The data's change counter (rises with every change, by anyone).
    pub fn seq(&self) -> u64 {
        self.seq.load(Ordering::Relaxed)
    }

    /// A network desktop's connection joins its session. A sign-in belongs to the computer that
    /// made it: the same client id from another computer's certificate is refused.
    pub fn bind_device(&self, client: &str, name: &str, fingerprint: &str) -> R<()> {
        let sess = self.session(client);
        let mut s = lk(&sess);
        match &s.device {
            Some((_, fp)) if fp != fingerprint => Err("This sign-in belongs to another computer.".into()),
            _ => {
                s.device = Some((name.to_string(), fingerprint.to_string()));
                Ok(())
            }
        }
    }

    /// This session is an agent's (#131): from here on it works as `user` and only reads.
    pub fn bind_agent(&self, client: &str, user: &devices::AgentUser) {
        let sess = self.session(client);
        let mut s = lk(&sess);
        s.user = None;
        s.agent = Some(user.clone());
    }

    fn idle(&self, s: &Session) -> bool {
        self.office.load(Ordering::Relaxed) && s.agent.is_none() && s.device.is_some() && s.user.is_some() && s.last_used.is_some_and(|t| t.elapsed() > Duration::from_secs(self.idle_secs.load(Ordering::Relaxed)))
    }

    fn idle_out(&self, s: &mut Session) {
        if let Some(u) = s.user.take() {
            let _ = lk(&self.desk).sign_out(u.id, now());
        }
        s.idled_out = true;
    }

    /// End network sign-ins left unused too long; forget desktops long gone. Runs every minute
    /// while the server serves the network, whether or not any desktop asks for anything.
    pub fn sweep_idle(&self) {
        let all: Vec<(String, Arc<Mutex<Session>>)> = lk(&self.sessions).iter().map(|(k, v)| (k.clone(), v.clone())).collect();
        let connected: std::collections::HashSet<String> = lk(&self.subs).iter().map(|(c, _, _)| c.clone()).collect();
        let mut gone = vec![];
        for (client, sess) in all {
            let mut s = lk(&sess);
            // An agent has no sign-in to keep: its session goes with its connection.
            if s.agent.is_some() {
                if !connected.contains(&client) {
                    gone.push(client);
                }
                continue;
            }
            if self.idle(&s) {
                // Kept until the next sweep, so the desktop is told why it was signed out.
                self.idle_out(&mut s);
                continue;
            }
            let stale = s.last_used.is_none_or(|t| t.elapsed() > Duration::from_secs(self.idle_secs.load(Ordering::Relaxed)));
            if client != LOCAL_CLIENT && s.user.is_none() && stale && !connected.contains(&client) {
                gone.push(client);
            }
        }
        let mut m = lk(&self.sessions);
        for c in gone {
            m.remove(&c);
        }
    }

    /// A desktop closing: its sign-in ends now.
    pub fn sign_out_client(&self, client: &str) {
        let sess = self.session(client);
        let mut s = lk(&sess);
        if let Some(u) = s.user.take() {
            let _ = lk(&self.desk).sign_out(u.id, now());
        }
    }

    pub fn subscribe(&self, client: &str, tx: mpsc::Sender<Event>) -> u64 {
        let n = self.serial.fetch_add(1, Ordering::Relaxed);
        lk(&self.subs).push((client.to_string(), n, tx));
        n
    }

    pub fn unsubscribe(&self, serial: u64) {
        lk(&self.subs).retain(|(_, n, _)| *n != serial);
    }

    fn publish(&self, from: &str) {
        let e = Event { seq: self.seq.fetch_add(1, Ordering::Relaxed) + 1 };
        lk(&self.subs).retain(|(client, _, tx)| client == from || tx.send(e.clone()).is_ok());
    }
}

/// The guard, before every command (fail closed: a command with no class is refused). A
/// connector's own commands (#70) name it in their `id` argument: its permission is checked here,
/// for a connector the registry knows.
fn check(ctx: &Ctx, cmd: &str, args: &Value) -> R<()> {
    match guard::need(cmd) {
        None => Err(format!("internal error: the command {cmd} has no permission class and was refused")),
        Some(guard::Need::Public) => Ok(()),
        Some(guard::Need::Integration(v)) => {
            let a = ctx.access()?;
            let id: String = arg(args, "id").map_err(|_| "internal error: an integration command needs the integration's id".to_string())?;
            let c = ctx.srv.connector(&id)?;
            a.require(Permission::Integration(c.info().id, v))
        }
        Some(n) => ctx.access().and_then(|a| guard::allowed(Some(&a), n)),
    }
}

// ------------------------------------------------------------ computers (#28)

/// An enrolled computer, for Settings > Team server.
#[derive(Serialize)]
pub(crate) struct ComputerView {
    name: String,
    enrolled_at: String,
    last_seen: String,
    code_by: String,
}

pub(crate) fn computers(s: &Ctx) -> R<Vec<ComputerView>> {
    Ok(devices::list(s.config())
        .into_iter()
        .filter(|d| d.agent.is_none())
        .map(|d| ComputerView { name: d.name, enrolled_at: d.enrolled_at, last_seen: d.last_seen.unwrap_or_default(), code_by: d.code_by })
        .collect())
}

/// A one-time code for a computer to join, working for 24 hours.
pub(crate) fn computer_code(s: &Ctx, name: String) -> R<String> {
    let by = s.session_user().map(|u| u.name).unwrap_or_default();
    devices::new_code(s.config(), &name, &by)
}

/// Remove a computer: it cannot connect any more, and is cut off at its next request.
pub(crate) fn remove_computer(s: &Ctx, name: String) -> R<()> {
    devices::remove_named(s.config(), &name).map(|_| ())
}

/// How this desktop works, for the sign-in screen and Settings > Team server (filled in by the
/// desktop app).
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct TeamStatus {
    /// "solo": this computer's own file; "sharing": this computer's file, shared with the team;
    /// "team": a team server's file.
    pub mode: String,
    /// The team server's address (team), or the addresses others use (sharing).
    pub addresses: Vec<String>,
    /// The fingerprint of the team server (team) or of this computer's server (sharing).
    pub server_fingerprint: Option<String>,
    /// This computer's fingerprint.
    pub device_fingerprint: String,
    /// Why the team server is not reached now, or why the chosen one was not used.
    pub problem: Option<String>,
    /// Sharing with this computer only (#131): agents here can reach it, the network cannot.
    #[serde(default)]
    pub local_only: bool,
}

pub fn base64_of(bytes: &[u8]) -> String {
    base64(bytes)
}

/// The bytes of base64 text (the PDFs the server sends).
pub fn unbase64(text: &str) -> R<Vec<u8>> {
    fn val(c: u8) -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    }
    let t: Vec<u8> = text.bytes().filter(|c| !c.is_ascii_whitespace()).collect();
    let t: &[u8] = &t[..t.iter().rposition(|&c| c != b'=').map_or(0, |i| i + 1)];
    let mut out = Vec::with_capacity(t.len() * 3 / 4);
    for chunk in t.chunks(4) {
        let mut n = 0u32;
        for (i, &c) in chunk.iter().enumerate() {
            n |= val(c).ok_or("internal error: the file did not arrive whole")? << (18 - 6 * i);
        }
        let bytes = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&bytes[..chunk.len().saturating_sub(1)]);
    }
    Ok(out)
}
