//! PSA drawn with Rune. Every request goes to the server (`Server::call`), so what
//! a person may do, and what is stored, is decided there.
//! `cargo run` opens the window on its own sample data; `-- --scene queue --snap q.png` draws a
//! screen with no window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod accounting;
mod assets;
mod backend;
mod clients;
mod contracts;
mod dashboard;
mod data;
mod edition;
mod files;
mod invoices;
mod leave;
mod lists;
mod logo;
mod mailto;
mod owed;
mod picker;
mod new_ticket;
mod projects;
mod quotes;
mod queue;
mod reports;
mod schedule;
mod settings;
mod shell;
mod signin;
mod team;
mod theme;
mod ticket;
mod timesheets;
mod topbar;
mod unsorted;
mod widgets;
#[cfg(test)]
mod ui_tests;

use rune::{App, AppSpec, Cx, El, KeyEvent, Tx, Waker};

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Screen {
    #[default]
    Dashboard,
    Queue,
    Schedule,
    Clients,
    Ticket,
    NewTicket,
    Assets,
    Projects,
    Timesheets,
    Invoices,
    Contracts,
    Quotes,
    Owed,
    Accounting,
    Reports,
    Settings,
    Unsorted,
}

#[derive(Default)]
pub struct State {
    pub backend: Option<backend::Backend>,
    pub me: Option<data::Me>,
    pub screen: Screen,
    pub light: bool,
    /// Follow the computer's light or dark setting.
    pub system_theme: bool,
    /// The last thing that went wrong, and the last thing done, until something else is tried.
    pub error: Option<String>,
    pub note: Option<String>,
    pub signin: signin::Form,
    /// Where the data is, and joining a team server.
    pub team: team::Team,
    pub queue: queue::Queue,
    /// Columns, sorting, saved views and row menus of the lists.
    pub views: lists::Views,
    pub schedule: schedule::Schedule,
    pub ticket: ticket::TicketPage,
    pub lists: ticket::Lists,
    pub clients: clients::Clients,
    pub assets: assets::Assets,
    pub projects: projects::Projects,
    pub timesheets: timesheets::Timesheets,
    pub invoices: invoices::Invoices,
    pub contracts: contracts::Contracts,
    pub quotes: quotes::Quotes,
    pub owed: owed::Owed,
    pub unsorted: unsorted::Unsorted,
    pub accounting: accounting::Accounting,
    pub reports: reports::Reports,
    pub dashboard: dashboard::Dashboard,
    pub settings: settings::Settings,
    pub files: files::Files,
    pub search: topbar::Search,
    /// The open calendar, while `menu` names it.
    pub calendar: Option<picker::Calendar>,
    pub new_ticket: new_ticket::Form,
    /// The work type last chosen, for the next timer or time entry.
    pub work_type: Option<i64>,
    /// Which drop-down is open.
    pub menu: Option<String>,
    /// Going somewhere that would drop unsaved changes, until the person says.
    pub leave: Option<leave::Leave>,
    /// A change has been sent and its answer is not back, so it is not sent twice.
    pub saving: bool,
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let p = theme::pal(if s.system_theme { !cx.system_dark() } else { s.light });
    match &s.me {
        None => team::signin_view(s, &p),
        Some(me) if s.signin.welcome => signin::welcome_view(s, me, &p),
        Some(me) => shell::view(s, me, &p, cx),
    }
}

fn setup(s: &mut State, waker: Waker) {
    // A scene brings its own data and starts nothing.
    if s.backend.is_none() && s.me.is_none() && s.team.status.is_none() {
        s.backend = Some(backend::Backend::open(waker));
        team::start(s);
        schedule::start(s);
        lists::start(s);
    }
}

fn key(s: &mut State, e: &KeyEvent, tx: &mut Tx) -> bool {
    shell::key(s, e, tx)
}

/// Closing the window asks too; the answer closes it.
fn close_requested(s: &mut State, _: &mut Tx) -> rune::CloseResponse {
    if !leave::unsaved(s) {
        return rune::CloseResponse::Close;
    }
    leave::ask(s, |_, tx| tx.close_window());
    rune::CloseResponse::Defer
}

fn poll(s: &mut State, _: f64, tx: &mut Tx) -> bool {
    let replies = s.backend.as_mut().map(|b| b.take()).unwrap_or_default();
    let mut changed = !replies.is_empty();
    for r in replies {
        backend::apply(s, r);
    }
    if s.backend.as_ref().is_some_and(|b| b.take_changed()) {
        team::refresh(s);
        changed = true;
    }
    files::poll(s, tx);
    // A list a figure opened is below the fold.
    if s.dashboard.list.is_some() && std::mem::take(&mut s.dashboard.reveal) {
        tx.scroll_into_view("dash-list");
    }
    settings::team::tick(s, tx);
    clients::tick(s, tx);
    ticket::tick(s, tx) || changed
}

fn main() {
    // The window and taskbar icon: the exe's own on Windows, the image elsewhere.
    #[cfg(windows)]
    rune::set_app_icon_resource(1);
    #[cfg(not(windows))]
    let _ = rune::set_app_icon(include_bytes!("../assets/psa-icon-256.png").as_slice());
    app().run();
}

/// The app as `main` runs it, and as the tests drive it with no window.
fn app() -> App<State> {
    App::new(AppSpec::<State> {
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(key),
        scenes: &[
            ("signin", team::scene_signin),
            ("signin-join", team::scene_join),
            ("signin-team", team::scene_team),
            ("team-unreached", team::scene_unreached),
            ("dashboard", |s| backend::scene_as(s, "avery", Screen::Dashboard, dashboard::scene)),
            ("dashboard-tech", |s| backend::scene(s, Screen::Dashboard, dashboard::scene)),
            ("dashboard-list", |s| backend::scene_as(s, "avery", Screen::Dashboard, dashboard::scene_list)),
            ("queue", |s| backend::scene(s, Screen::Queue, queue::scene)),
            ("search", |s| backend::scene_as(s, "avery", Screen::Queue, topbar::scene)),
            ("calendar", |s| backend::scene_as(s, "skyler", Screen::Accounting, picker::scene)),
            ("schedule", |s| backend::scene(s, Screen::Schedule, schedule::scene)),
            ("schedule-entry", |s| backend::scene(s, Screen::Schedule, schedule::scene_entry)),
            ("schedule-people", |s| {
                s.schedule.mode = schedule::Mode::People;
                backend::scene(s, Screen::Schedule, schedule::scene)
            }),
            ("schedule-week", |s| {
                s.schedule.mode = schedule::Mode::Week;
                backend::scene(s, Screen::Schedule, schedule::scene)
            }),
            ("schedule-table", |s| {
                s.schedule.set_layout(schedule::Layout::Table);
                backend::scene(s, Screen::Schedule, schedule::scene)
            }),
            ("schedule-drawer", |s| {
                s.schedule.set_layout(schedule::Layout::Drawer);
                s.schedule.hidden = false;
                backend::scene(s, Screen::Schedule, schedule::scene)
            }),
            ("clients", |s| backend::scene(s, Screen::Clients, clients::scene)),
            // As an administrator, who also sees the money.
            ("clients-edit", |s| backend::scene_as(s, "avery", Screen::Clients, clients::scene_edit)),
            ("clients-admin", |s| backend::scene_as(s, "avery", Screen::Clients, clients::scene)),
            ("assets", |s| backend::scene(s, Screen::Assets, assets::scene)),
            ("assets-open", |s| backend::scene(s, Screen::Assets, assets::scene_open)),
            ("assets-import", |s| backend::scene_as(s, "avery", Screen::Assets, assets::scene_import)),
            ("assets-edit", |s| backend::scene(s, Screen::Assets, assets::scene_edit)),
            // As an administrator, who may also add projects.
            ("projects", |s| backend::scene_as(s, "avery", Screen::Projects, projects::scene)),
            ("projects-task", |s| backend::scene_as(s, "avery", Screen::Projects, projects::scene_task)),
            ("timesheets", |s| backend::scene(s, Screen::Timesheets, timesheets::scene)),
            // As a manager, who approves them.
            ("timesheets-approve", |s| backend::scene_as(s, "jamie", Screen::Timesheets, timesheets::scene_approve)),
            // As an administrator, who sees the money.
            ("invoices", |s| backend::scene_as(s, "avery", Screen::Invoices, invoices::scene)),
            ("invoices-draft", |s| backend::scene_as(s, "avery", Screen::Invoices, invoices::scene_draft)),
            ("contracts", |s| backend::scene_as(s, "avery", Screen::Contracts, contracts::scene)),
            ("contracts-edit", |s| backend::scene_as(s, "avery", Screen::Contracts, contracts::scene_edit)),
            ("quotes", |s| backend::scene_as(s, "avery", Screen::Quotes, quotes::scene)),
            ("quotes-accepted", |s| backend::scene_as(s, "avery", Screen::Quotes, quotes::scene_accepted)),
            ("owed", |s| backend::scene_as(s, "avery", Screen::Owed, owed::scene)),
            // As finance, who export to accounting.
            ("accounting", |s| backend::scene_as(s, "skyler", Screen::Accounting, accounting::scene)),
            ("accounting-codes", |s| backend::scene_as(s, "skyler", Screen::Accounting, accounting::scene_codes)),
            ("reports", |s| backend::scene_as(s, "avery", Screen::Reports, reports::scene)),
            ("reports-tickets", |s| backend::scene_as(s, "avery", Screen::Reports, reports::scene_tickets)),
            ("reports-revenue", |s| backend::scene_as(s, "avery", Screen::Reports, reports::scene_revenue)),
            ("unsorted", |s| backend::scene(s, Screen::Unsorted, unsorted::scene)),
            // As an administrator, who may merge.
            ("ticket-merge", |s| backend::scene_as(s, "avery", Screen::Ticket, ticket::scene_merge)),
            ("ticket-charges", |s| backend::scene_as(s, "avery", Screen::Ticket, ticket::scene_charges)),
            ("ticket", |s| backend::scene(s, Screen::Ticket, ticket::scene)),
            ("settings-account", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "account"))),
            ("settings-company", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "company"))),
            ("settings-dashboard", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "dashboard"))),
            ("settings-team", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "team"))),
            ("settings-documents", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "documents"))),
            ("settings-email", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "email"))),
            ("settings-asset-types", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| {
                settings::scene(s, a, "asset_types")?;
                settings::asset_types::choose_first(s);
                Ok(())
            })),
            ("settings-users", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| {
                settings::scene(s, a, "users")?;
                settings::users::choose_first(s);
                Ok(())
            })),
            ("settings-roles", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "roles"))),
            ("settings-teams", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "teams"))),
            ("settings-boards", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "boards"))),
            ("settings-statuses", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "statuses"))),
            ("settings-priorities", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "priorities"))),
            ("settings-numbers", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "numbers"))),
            ("settings-calendars", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "calendars"))),
            ("settings-policies", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "policies"))),
            ("settings-worktypes", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "worktypes"))),
            ("settings-canned", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "canned"))),
            ("settings-ticket-templates", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "ticket_templates"))),
            ("settings-time-rules", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "time_rules"))),
            ("settings-automations", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "automations"))),
            ("settings-surveys", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "surveys"))),
            ("settings-cost-rates", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "cost_rates"))),
            ("settings-services", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "services"))),
            ("settings-charge-items", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "chargeitems"))),
            ("settings-contract-templates", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "templates"))),
            ("settings-doc-templates", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "doc_templates"))),
            ("settings-tax", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "tax"))),
            ("settings-invoice-numbers", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "invoicenumbers"))),
            ("settings-reminders", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "reminders"))),
            ("settings-credits", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "credits"))),
            ("settings-node-types", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "node_types"))),
            ("settings-integrations", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene(s, a, "integrations"))),
            ("settings-level", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene_connector(s, a, "level"))),
            ("settings-action1", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene_connector(s, a, "action1"))),
            ("settings-intake", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene_connector(s, a, "intake"))),
            ("settings-stripe", |s| backend::scene_as(s, "avery", Screen::Settings, |s, a| settings::scene_connector(s, a, "stripe"))),
            ("new-ticket", |s| backend::scene(s, Screen::NewTicket, new_ticket::scene)),
        ],
        ..AppSpec::new(edition::TITLE, (1440.0, 900.0), State::default, view)
    })
    // Maximized, so it fits any screen: 1440x900 is wider than many at 150% scaling.
    .maximized(true)
    .on_close_request(close_requested)
    // On a team server: sign out there before the app goes, waiting a moment at most.
    .on_quit_cleanup(std::time::Duration::from_secs(3), |s, cleanup, _| {
        let host = s.backend.as_ref().and_then(|b| b.host());
        std::thread::spawn(move || {
            if let Some(h) = host {
                h.close();
            }
            cleanup.finish();
        });
    })
}
