//! What the ticket page and New ticket gained: the timer's preview and prepaid hours,
//! interactions, the survey, overdue invoices, escalations, Ctrl+Shift+Enter, a timer running
//! elsewhere, the queue's scroll and every client match.

use super::Ui;
use super::shared::{sign_in_again};
use rune::{Key, KeyEvent, Mods};

fn open(ui: &mut Ui, id: &str) {
    let id: i64 = id.parse().expect("a ticket id");
    ui.rt.update(move |s, _| crate::ticket::open(s, id));
    ui.settle();
}

/// A ticket that is open and not merged.
fn an_open_ticket(ui: &Ui) -> String {
    ui.one("SELECT t.id FROM tickets t WHERE t.status NOT IN ('resolved','closed') AND t.merged_into IS NULL ORDER BY t.id DESC LIMIT 1").expect("an open ticket")
}

fn typed(ui: &Ui, key: &str) -> String {
    ui.element(key).and_then(|e| e.text).unwrap_or_default()
}

fn someone_else_changed(ui: &mut Ui) {
    crate::team::refresh(&mut ui.rt.state);
    ui.settle();
}

fn ctrl_shift_enter(ui: &mut Ui) {
    ui.rt.key(KeyEvent { key: Key::Enter, mods: Mods { cmd: true, ctrl: true, shift: true, ..Mods::default() } });
    ui.settle();
}

#[test]
fn the_timer_is_previewed_and_followed_to_other_tickets() {
    let mut ui = Ui::start("avery");
    ui.write_data("DELETE FROM time_rules");
    ui.write_data("INSERT INTO time_rules (work_type_id, min_minutes, round_minutes, require_note) SELECT id, 60, 15, 0 FROM work_types WHERE retired = 0");
    let first = an_open_ticket(&ui);
    let second = ui.one(&format!("SELECT id FROM tickets WHERE id < {first} AND merged_into IS NULL ORDER BY id DESC LIMIT 1")).expect("another ticket");
    open(&mut ui, &first);
    if ui.has("timer-stop") {
        ui.click("timer-stop");
    }
    ui.check("no preview without a timer", !ui.has("timer-preview"), "");
    ui.click("timer-start");
    ui.check("a running timer shows what stopping it would bill", ui.has("timer-preview"), ui.keys("timer"));
    ui.check("and no chip on its own ticket", !ui.has("timer-elsewhere"), "");

    open(&mut ui, &second);
    ui.check("another ticket shows the timer in its header", ui.has("timer-elsewhere") && !ui.has("timer-preview"), ui.keys("timer"));
    ui.click("timer-elsewhere");
    ui.check("which opens the ticket it runs on", ui.rt.state.ticket.id.to_string() == first, ui.rt.state.ticket.id);
    open(&mut ui, &second);
    ui.click("timer-start");
    let said = ui.rt.state.note.clone().unwrap_or_default();
    ui.check("starting one here stops the other and says so", said.contains("was stopped") && !ui.has("timer-elsewhere"), said);
    ui.click("timer-stop");
    ui.check("a stopped timer has no preview", !ui.has("timer-preview"), "");
    ui.finish();
}

#[test]
fn a_ticket_shows_prepaid_hours_escalations_and_the_survey() {
    let mut ui = Ui::start("avery");
    let prepaid = ui.one("SELECT t.id FROM tickets t WHERE t.client_id IN (SELECT client_id FROM prepaid_ledger) AND t.merged_into IS NULL ORDER BY t.id LIMIT 1").expect("a prepaid client's ticket");
    open(&mut ui, &prepaid);
    ui.check("the client's prepaid hours are shown", ui.has("prepaid-balance"), ui.keys("prepaid"));

    let id = an_open_ticket(&ui);
    ui.write_data(&format!("INSERT INTO sla_escalations (ticket_id, clock, level, at) VALUES ({id}, 'resolution', 2, 1700000000) ON CONFLICT DO NOTHING"));
    let follow = ui.one(&format!("SELECT id FROM tickets WHERE id <> {id} ORDER BY id LIMIT 1")).expect("another ticket");
    let contact = ui.one("SELECT id FROM contacts ORDER BY id LIMIT 1").expect("a contact");
    ui.write_data(&format!("INSERT INTO surveys (ticket_id, contact_id, sent_at, rating, comment, answered_at, follow_up_ticket_id) SELECT {id}, {contact}, 1700000000, 1, 'zz slow', 1700000100, {follow} WHERE NOT EXISTS (SELECT 1 FROM surveys WHERE ticket_id = {id})"));
    open(&mut ui, &id);
    ui.check("the escalation is listed", ui.has("escalated"), "");
    ui.check("the survey is said", typed(&ui, "survey").contains("zz slow"), typed(&ui, "survey"));
    ui.click("follow-up");
    ui.check("Follow-up opens that ticket", ui.rt.state.ticket.id.to_string() == follow, ui.rt.state.ticket.id);
    ui.finish();
}

/// A ticket of a client with an unpaid invoice past its due date, as the sample data has them.
fn a_ticket_of_a_late_payer(ui: &Ui) -> String {
    ui.one("SELECT t.id FROM tickets t JOIN invoices i ON i.client_id = t.client_id WHERE i.state = 'finalized' AND i.due_on < date('now', 'localtime') AND i.id NOT IN (SELECT invoice_id FROM payment_allocations) AND t.merged_into IS NULL ORDER BY t.id LIMIT 1").expect("a late payer's ticket")
}

#[test]
fn overdue_invoices_show_on_their_clients_tickets_only() {
    let mut ui = Ui::start("avery");
    let late = a_ticket_of_a_late_payer(&ui);
    let clean = ui.one("SELECT t.id FROM tickets t WHERE t.client_id NOT IN (SELECT client_id FROM invoices) AND t.merged_into IS NULL ORDER BY t.id LIMIT 1");
    ui.write_data("INSERT INTO clients (name) VALUES ('zz never billed')");
    let clean = clean.unwrap_or_else(|| {
        ui.write_data(&format!("UPDATE tickets SET client_id = (SELECT id FROM clients WHERE name = 'zz never billed'), contact_id = NULL WHERE id = (SELECT max(id) FROM tickets WHERE id <> {late})"));
        ui.one("SELECT t.id FROM tickets t JOIN clients c ON c.id = t.client_id WHERE c.name = 'zz never billed'").expect("its ticket")
    });
    open(&mut ui, &late);
    ui.check("the late payer's ticket says so", ui.has("overdue-invoices"), &late);
    someone_else_changed(&mut ui);
    ui.check("and still does after a refresh", ui.has("overdue-invoices"), &late);
    open(&mut ui, &clean);
    ui.check("a client who owes nothing has no banner", !ui.has("overdue-invoices"), &clean);
    ui.finish();
}

#[test]
fn an_interaction_is_logged_on_a_ticket_and_kept_through_a_refresh() {
    let mut ui = Ui::start("avery");
    let id = an_open_ticket(&ui);
    open(&mut ui, &id);
    ui.click("log-interaction");
    ui.retype("li-subject", "zz rang about it");
    ui.retype("li-minutes", "7");
    ui.retype("log-note", "half a time note");
    ui.retype("note", "half an update");
    someone_else_changed(&mut ui);
    let kept = [typed(&ui, "li-subject"), typed(&ui, "li-minutes"), typed(&ui, "log-note"), typed(&ui, "note")];
    ui.check("a refresh keeps what is being typed", kept == ["zz rang about it", "7", "half a time note", "half an update"], &kept);
    ui.click("li-save");
    ui.expect("it is logged against the ticket", "SELECT ticket_id, kind, minutes FROM interactions WHERE subject = 'zz rang about it'", &[&[&id, "call", "7"]]);
    let row = ui.one("SELECT id FROM interactions WHERE subject = 'zz rang about it'").unwrap_or_default();
    ui.check("and listed, with the form shut", ui.has(&format!("interaction-{row}")) && !ui.has("li-subject"), ui.keys("interaction"));
    ui.finish();
}

#[test]
fn ctrl_shift_enter_resolves_and_closes() {
    let mut ui = Ui::start("avery");
    let id = an_open_ticket(&ui);
    open(&mut ui, &id);
    ui.retype("note", "zz all done");
    ctrl_shift_enter(&mut ui);
    let status = ui.one(&format!("SELECT status FROM tickets WHERE id = {id}")).unwrap_or_default();
    ui.check("the ticket is closed", status == "closed", &status);
    ui.check("the note went with it and the box is empty", ui.number(&format!("SELECT count(*) FROM notes WHERE ticket_id = {id} AND body = 'zz all done'")) == 1 && typed(&ui, "note").is_empty(), typed(&ui, "note"));
    ui.finish();
}

#[test]
fn going_back_to_the_queue_keeps_the_place() {
    let mut ui = Ui::start("avery");
    // The server's beat opens a due recurring ticket, which would add a row above on a slow run.
    ui.write_data("UPDATE recurring_tickets SET enabled = 0");
    ui.click("nav-Queue");
    let rows: Vec<String> = ui.keys("t").into_iter().filter(|k| k[1..].parse::<u32>().is_ok()).collect();
    let far = rows.get(60).cloned().expect("a long queue");
    let seen = |ui: &Ui, key: &str| ui.element(key).is_some_and(|e| e.visible[3] > 0.0);
    ui.check("the row starts out of view", !seen(&ui, &far), "");
    ui.click(&far);
    for way in ["back", "Escape", "nav"] {
        match way {
            "back" => ui.click("back"),
            "Escape" => ui.press(Key::Escape),
            _ => ui.click("nav-Queue"),
        }
        ui.check(&format!("{way} comes back to the same place"), seen(&ui, &far), ui.element(&far).map(|e| e.rect));
        ui.click(&far);
    }
    ui.finish();
}

#[test]
fn every_matching_client_can_be_reached() {
    let mut ui = Ui::start("avery");
    for n in 10..22 {
        ui.write_data(&format!("INSERT INTO clients (name) VALUES ('zz match {n}')"));
    }
    ui.click("nav-Queue");
    ui.click("new-ticket");
    ui.type_text("zz match");
    let all: Vec<String> = ui.keys("client-").into_iter().filter(|k| k != "client-matches").collect();
    ui.check("all twelve are listed", all.len() == 12, &all);
    for _ in 0..15 {
        ui.press(Key::Down);
    }
    ui.press(Key::Enter);
    let chosen = ui.rt.state.new_ticket.client.as_ref().map(|c| c.name.clone());
    ui.check("the arrows reach the last", chosen.as_deref() == Some("zz match 21"), &chosen);
    ui.retype("nt-client", "zz match");
    ui.click(&all[10]);
    let chosen = ui.rt.state.new_ticket.client.as_ref().map(|c| c.name.clone());
    ui.check("and one far down can be pressed", chosen.as_deref() == Some("zz match 20"), &chosen);
    ui.finish();
}

#[test]
fn a_person_without_the_right_is_not_offered_the_log() {
    let mut ui = Ui::start("avery");
    let id = an_open_ticket(&ui);
    for who in ["jamie", "robin", "skyler"] {
        sign_in_again(&mut ui, who);
        open(&mut ui, &id);
        let me = ui.rt.state.me.clone().expect("signed in");
        let may_log = me.can("clients.view") && me.can("tickets.view") && me.can("clients.create");
        ui.check(&format!("{who}: Log interaction only with the right"), ui.has("log-interaction") == may_log, (may_log, &me.role_names));
    }
    ui.finish();
}
