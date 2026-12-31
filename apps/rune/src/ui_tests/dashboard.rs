//! The dashboard, as avery: a figure opens the queue narrowed to it, a board's count opens it on
//! that board and priority, a draft figure opens the drafts, and a timer of someone else's is
//! stopped with its reason.

use super::Ui;
use super::shared::{column, first_numbered};

/// The running timers of a tech: (ticket, board, priority, entry), as the timer on the ticket page
/// is counted against them.
fn timed(ui: &Ui) -> Vec<Vec<String>> {
    ui.rows("SELECT t.assignee_id, t.board_id, t.priority_id, e.id FROM time_entries e JOIN tickets t ON t.id = e.ticket_id WHERE e.ended_at IS NULL AND e.tech_id = (SELECT id FROM techs WHERE username = 'avery')")
}

fn drafts(ui: &Ui) -> i64 {
    ui.one("SELECT count(*) FROM invoices WHERE state = 'draft'").and_then(|n| n.parse().ok()).unwrap_or(-1)
}

fn running(ui: &Ui) -> i64 {
    ui.one("SELECT count(*) FROM time_entries WHERE ended_at IS NULL AND tech_id = (SELECT id FROM techs WHERE username = 'skyler')").and_then(|n| n.parse().ok()).unwrap_or(-1)
}

/// Starts the timer of the first ticket the queue shows, from its page.
fn start_timer_on_first_ticket(ui: &mut Ui) {
    let ticket = first_numbered(ui, "t");
    ui.click(&ticket);
    ui.click("timer-start");
}

#[test]
fn the_dashboard_figures_open_their_lists_and_a_timer_is_stopped_with_its_reason() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Dashboard");

    ui.click("figure-new_unassigned");
    start_timer_on_first_ticket(&mut ui);
    let now = timed(&ui);
    ui.check("Unassigned opens the queue on unassigned tickets", now.len() == 1 && now[0][0] == "null", format!("{now:?}"));

    ui.click("nav-Dashboard");
    let board = ui.one("SELECT id FROM boards WHERE name = 'Alerts'").unwrap_or_default();
    let urgent = ui.one("SELECT id FROM ticket_priorities WHERE name = 'Urgent'").unwrap_or_default();
    ui.click(&format!("cell-{board}-{urgent}"));
    start_timer_on_first_ticket(&mut ui);
    let now = timed(&ui);
    ui.check("a count on a board opens the queue on that board and priority", now.len() == 1 && now[0][1..3] == [board.as_str(), urgent.as_str()], format!("{now:?} want {board} {urgent}"));

    ui.click("nav-Dashboard");
    let had = drafts(&ui);
    ui.click("figure-drafts");
    ui.click("delete-draft");
    ui.check("Drafts to finalize opens the draft invoices", drafts(&ui) == had - 1, format!("{had} -> {}", drafts(&ui)));

    ui.click("nav-Dashboard");
    ui.click("figure-overdue");

    ui.click("nav-Dashboard");
    let skyler_entry = ui.one("SELECT id FROM time_entries WHERE ended_at IS NULL AND tech_id = (SELECT id FROM techs WHERE username = 'skyler')").unwrap_or_default();
    ui.check("the sample data has a timer of someone else's running", running(&ui) == 1, running(&ui));
    ui.click(&format!("stop-{skyler_entry}"));

    ui.click("stop-timer");
    ui.check("stopping a timer without saying why is refused", running(&ui) == 1, running(&ui));

    ui.click("stop-why");
    ui.type_text("left overnight");
    ui.click("stop-timer");
    let stops = column(&ui, "SELECT note FROM timer_stops");
    ui.check("Stop timer stops it and keeps the reason", running(&ui) == 0 && stops == ["left overnight"], format!("{} {stops:?}", running(&ui)));
    ui.finish();
}
