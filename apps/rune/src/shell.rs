//! The frame: side menu on the left, the open screen on the right.

use crate::data::Me;
use crate::theme::*;
use crate::{Screen, State};
use rune::{Cursor, Cx, El, Key, KeyEvent, Tx, col, row};

pub fn open(s: &mut State, screen: Screen) {
    s.queue.restore |= screen == Screen::Queue && s.screen != Screen::Queue;
    let from = s.screen;
    s.screen = screen;
    s.error = None;
    s.note = None;
    s.menu = None;
    s.saving = false;
    crate::unsorted::count(s);
    match screen {
        Screen::Dashboard => crate::dashboard::load(s),
        Screen::Queue => crate::queue::load(s),
        Screen::Schedule => crate::schedule::open(s),
        Screen::Clients => {
            if matches!(from, Screen::Ticket | Screen::NewTicket) {
                crate::clients::came_back(s);
            }
            crate::clients::load(s);
        }
        Screen::Ticket => crate::ticket::load(s),
        Screen::NewTicket => crate::new_ticket::load(s),
        Screen::Assets => crate::assets::load(s),
        Screen::Projects => crate::projects::load(s),
        Screen::Timesheets => crate::timesheets::load(s),
        Screen::Invoices => crate::invoices::load(s),
        Screen::Contracts => crate::contracts::load(s),
        Screen::Quotes => crate::quotes::load(s),
        Screen::Owed => crate::owed::load(s),
        Screen::Accounting => crate::accounting::load(s),
        Screen::Reports => crate::reports::load(s),
        Screen::Settings => crate::settings::load(s),
        Screen::Unsorted => crate::unsorted::load(s),
    }
}

/// Keys no control took. Escape shuts a drop-down, the schedule's entry form or a client form, else leaves the ticket or the new ticket form;
/// N starts a ticket.
pub fn key(s: &mut State, e: &KeyEvent, tx: &mut Tx) -> bool {
    // Nothing below the question, or the page after the first run, takes keys.
    if s.leave.is_some() {
        return true;
    }
    let Some(me) = s.me.as_ref().filter(|_| !s.signin.welcome) else { return false };
    if matches!(&e.key, Key::Text(t) if t.eq_ignore_ascii_case("n")) && !tx.text_focused() && s.screen != Screen::NewTicket && me.can("tickets.create") {
        crate::leave::then(s, tx, |s, tx| {
            if s.screen == Screen::Clients && crate::clients::selected(s).is_some() {
                crate::clients::new_ticket(s, tx);
            } else {
                crate::new_ticket::open(s, tx);
            }
        });
        return true;
    }
    if e.is_command('k') {
        tx.focus_when_shown("global-search", false);
        return true;
    }
    if e.is_command('s') && s.screen == Screen::Contracts {
        crate::contracts::editor::save(s);
        return true;
    }
    if e.is_command('s') && s.screen == Screen::Settings {
        crate::settings::save_key(s);
        return true;
    }
    if e.is_command('s') && s.screen == Screen::Quotes {
        crate::quotes::detail::save(s);
        return true;
    }
    if s.screen == Screen::Invoices && !tx.text_focused() {
        let by = match &e.key {
            Key::Down => 1,
            Key::Up => -1,
            Key::Text(t) if t == "j" => 1,
            Key::Text(t) if t == "k" => -1,
            _ => 0,
        };
        if by != 0 {
            crate::invoices::step(s, by, tx);
            return true;
        }
    }
    if e.key != Key::Escape {
        return false;
    }
    if s.menu.take().is_some() {
        return true;
    }
    if !tx.text_focused() && s.screen == Screen::Schedule && s.schedule.form.take().is_some() {
        return true;
    }
    if !tx.text_focused() && s.screen == Screen::Clients && s.clients.form.take().is_some() {
        s.error = None;
        return true;
    }
    if !tx.text_focused() && s.screen == Screen::Assets && crate::assets::escape(s) {
        return true;
    }
    if !tx.text_focused() && s.screen == Screen::Projects && crate::projects::escape(s) {
        return true;
    }
    if !tx.text_focused() && matches!(s.screen, Screen::Ticket | Screen::NewTicket) {
        open(s, if s.screen == Screen::Ticket { s.ticket.back } else { s.new_ticket.back });
        return true;
    }
    false
}

fn item(label: &str, screen: Screen, now: Screen, p: &Pal) -> El {
    named(label, label, screen, now, p)
}

/// `item` whose words differ from its name (the key and what a screen reader hears).
fn named(label: &str, words: &str, screen: Screen, now: Screen, p: &Pal) -> El {
    let on = screen == now;
    row().key(format!("nav-{label}")).h(28.0).px(10.0).items_center().radius(5.0).fill(if on { p.fill } else { p.panel })
        .hover(p.ink.alpha(0.08)).cursor(Cursor::Pointer).focusable(true).role("button").label(label.to_string())
        .child(cut(words.to_string(), if on { STRONG } else { BODY }, if on { p.fill_ink } else { p.ink }))
        .on_press(move |s: &mut State, tx: &mut Tx| crate::leave::then(s, tx, move |s, _| open(s, screen)))
}

/// Turns light to dark and back, and keeps the choice with the person.
fn theme_button(p: &Pal) -> El {
    let light = p.light;
    button("theme", if light { "Dark theme" } else { "Light theme" }, false, p)
        .on_press(move |s: &mut State| crate::settings::account::choose_theme(s, if light { "uan-dark" } else { "uan-light" }))
}

pub fn view(s: &State, me: &Me, p: &Pal, cx: &mut Cx<State>) -> El {
    // A ticket keeps the screen it was opened from lit.
    let lit = match s.screen {
        Screen::Ticket => s.ticket.back,
        Screen::NewTicket => s.new_ticket.back,
        other => other,
    };
    let menu = col().key("menu-bar").w(150.0).min_w(150.0).h_full().padding(6.0).gap(2.0).fill(p.panel).border_sides([0.0, 1.0, 0.0, 0.0], p.line)
        .child(row().h(32.0).px(10.0).items_center().child(crate::logo::lockup(18.0, p.light)))
        .child(crate::topbar::view(s, p))
        .child(item("Dashboard", Screen::Dashboard, lit, p))
        .child(item("Queue", Screen::Queue, lit, p))
        .child(item("Schedule", Screen::Schedule, lit, p))
        .children(crate::unsorted::waiting(s).map(|words| named("Unsorted mail", &words, Screen::Unsorted, lit, p)))
        .children(me.can("projects.view").then(|| item("Projects", Screen::Projects, lit, p)))
        .children(me.can("time.view").then(|| item("Timesheets", Screen::Timesheets, lit, p)))
        .children(me.can("clients.view").then(|| item("Clients", Screen::Clients, lit, p)))
        .children(me.can("assets.view").then(|| item("Assets", Screen::Assets, lit, p)))
        .children(me.can("quotes.view").then(|| item("Quotes", Screen::Quotes, lit, p)))
        .children(me.can("contracts.view").then(|| item("Contracts", Screen::Contracts, lit, p)))
        .children(me.can("invoices.view").then(|| item("Invoices", Screen::Invoices, lit, p)))
        .children(me.can("payments.view").then(|| item("Money owed", Screen::Owed, lit, p)))
        .children(me.can("action.export_accounts").then(|| item("Accounting", Screen::Accounting, lit, p)))
        .children(me.can("reports.view").then(|| item("Reports", Screen::Reports, lit, p)))
        .child(item("Settings", Screen::Settings, lit, p))
        .child(col().grow(1.0))
        .child(row().px(10.0).h(26.0).items_center().child(cut(me.user.name.clone(), BODY, p.muted)))
        .child(theme_button(p))
        .child(crate::topbar::sign_out_button(p));
    // Drop-down lists, drawn over everything.
    let mut layer = Vec::new();
    let page = match s.screen {
        Screen::Dashboard => crate::dashboard::view(s, p),
        Screen::Queue => crate::queue::view(s, p),
        Screen::Schedule => crate::schedule::view(s, p, &mut layer, cx),
        Screen::Clients => crate::clients::view(s, p, &mut layer),
        Screen::Ticket => crate::ticket::view(s, p, &mut layer),
        Screen::NewTicket => crate::new_ticket::view(s, p, &mut layer),
        Screen::Assets => crate::assets::view(s, p, &mut layer),
        Screen::Projects => crate::projects::view(s, p, &mut layer),
        Screen::Timesheets => crate::timesheets::view(s, p, &mut layer),
        Screen::Invoices => crate::invoices::view(s, p, &mut layer),
        Screen::Contracts => crate::contracts::view(s, p, &mut layer),
        Screen::Quotes => crate::quotes::view(s, p, &mut layer),
        Screen::Owed => crate::owed::view(s, p),
        Screen::Unsorted => crate::unsorted::view(s, p, &mut layer),
        Screen::Accounting => crate::accounting::view(s, p),
        Screen::Reports => crate::reports::view(s, p),
        Screen::Settings => crate::settings::view(s, p, &mut layer),
    };
    crate::topbar::popups(s, p, &mut layer);
    crate::picker::popup(s, p, &mut layer);
    crate::leave::popup(s, p, &mut layer);
    // Each screen has its own name, so none takes on the state of the one before it.
    let page = col().key(format!("screen-{}", s.screen as u8)).w_full().h_full().child(page);
    row().w_full().h_full().fill(p.bg).child(menu).child(col().key("page").w(0.0).grow(1.0).shrink().h_full().child(page)).children(layer)
}
