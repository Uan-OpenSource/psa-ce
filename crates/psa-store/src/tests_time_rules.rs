//! Labour-type time requirements (#84): the rules saved per work type or charge item, applied by
//! every way of logging time, shown by the preview before saving, and a layout 65 file upgraded.

use super::tests_charges::{fix, four_items, DAY, NOW};
use super::*;

const REMOTE: Id = 1;
const ONSITE: Id = 2;

fn rule_wt(wt: Id) -> TimeRule {
    TimeRule { work_type_id: Some(wt), ..Default::default() }
}

fn entry(d: &Desk, id: Id) -> (i64, Option<i64>) {
    d.conn.query_row("SELECT (ended_at-started_at)/60, actual_minutes FROM time_entries WHERE id=?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap()
}

fn last_entry(d: &Desk) -> Id {
    d.conn.query_row("SELECT MAX(id) FROM time_entries", [], |r| r.get(0)).unwrap()
}

#[test]
fn rules_are_saved_one_per_work_type_and_charge_item_and_checked() {
    let mut f = fix();
    let (labor, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    let id = d.save_time_rule(&TimeRule { min_minutes: 15, ..rule_wt(REMOTE) }).unwrap();
    let again = d.save_time_rule(&TimeRule { min_minutes: 30, round_minutes: 15, ..rule_wt(REMOTE) }).unwrap();
    assert_eq!(id, again, "the work type's rule is changed, not doubled");
    let item = d.save_time_rule(&TimeRule { work_type_id: None, charge_item_id: Some(labor), min_visit_minutes: 60, ..Default::default() }).unwrap();
    assert_ne!(item, id);
    let rules = d.time_rules().unwrap();
    assert_eq!(rules.len(), 2);
    assert_eq!((rules[0].work_type_id, rules[0].min_minutes, rules[0].round_minutes), (Some(REMOTE), 30, 15));
    assert!(d.save_time_rule(&rule_wt(ONSITE)).unwrap_err().contains("at least one requirement"));
    assert!(d.save_time_rule(&TimeRule { min_minutes: 5, ..rule_wt(99) }).unwrap_err().contains("work type does not exist"));
    assert!(d.save_time_rule(&TimeRule { work_type_id: None, charge_item_id: Some(trip), min_minutes: 5, ..Default::default() }).unwrap_err().contains("charged by the hour"));
    assert!(d.save_time_rule(&TimeRule { work_type_id: None, charge_item_id: Some(999), min_minutes: 5, ..Default::default() }).unwrap_err().contains("does not exist"));
    assert!(d.conn.execute("INSERT INTO time_rules(work_type_id, charge_item_id, min_minutes) VALUES (2, 1, 5)", []).is_err(), "the schema refuses a rule for both");
    d.delete_time_rule(id).unwrap();
    assert_eq!(d.time_rules().unwrap().len(), 1);
    assert!(d.delete_time_rule(id).unwrap_err().contains("does not exist"));
}

#[test]
fn logged_time_is_rounded_raised_to_the_minimums_and_keeps_what_was_worked() {
    let mut f = fix();
    let (tech, t, t2) = (f.tech, f.t_acme, f.t_bolt);
    let d = &mut f.d;
    d.save_time_rule(&TimeRule { round_minutes: 15, min_minutes: 30, min_visit_minutes: 60, ..rule_wt(ONSITE) }).unwrap();
    // The first entry of the visit: 20 worked -> 15-minute steps -> 30 -> minimum for a visit 60.
    d.log_time(t, tech, 20, None, "", Some(ONSITE), NOW).unwrap();
    assert_eq!(entry(d, last_entry(d)), (60, Some(20)));
    // Later the same day: only rounded and the minimum time.
    d.log_time(t, tech, 7, None, "", Some(ONSITE), NOW + 600).unwrap();
    assert_eq!(entry(d, last_entry(d)), (30, Some(7)));
    d.log_time(t, tech, 45, None, "", Some(ONSITE), NOW + 1200).unwrap();
    assert_eq!(entry(d, last_entry(d)), (45, None), "nothing changed: nothing kept");
    // Another ticket, and another day, are other visits.
    d.log_time(t2, tech, 20, None, "", Some(ONSITE), NOW + 1300).unwrap();
    assert_eq!(entry(d, last_entry(d)).0, 60);
    d.log_time(t, tech, 20, None, "", Some(ONSITE), NOW + DAY).unwrap();
    assert_eq!(entry(d, last_entry(d)).0, 60);
    // A work type with no rule is untouched.
    d.log_time(t, tech, 7, None, "", Some(REMOTE), NOW + 1400).unwrap();
    assert_eq!(entry(d, last_entry(d)), (7, None));
    // The ticket's minutes, the timeline and the report read the billed minutes.
    let det = d.ticket_detail(t, None, NOW + 2 * DAY).unwrap();
    assert_eq!(det.minutes_logged, 60 + 30 + 45 + 60 + 7);
    let (a, b) = (parse_date("2026-12-14").unwrap(), parse_date("2026-12-15").unwrap());
    let total: i64 = d.report_time(a, b, NOW + 2 * DAY).unwrap().iter().filter(|x| x.reference == det.reference).map(|x| x.minutes).sum();
    assert_eq!(total, det.minutes_logged);
}

#[test]
fn rounding_to_the_nearest_step_can_go_down() {
    let mut f = fix();
    let (tech, t) = (f.tech, f.t_acme);
    let d = &mut f.d;
    d.save_time_rule(&TimeRule { round_minutes: 15, round_up: false, ..rule_wt(REMOTE) }).unwrap();
    d.log_time(t, tech, 22, None, "", Some(REMOTE), NOW).unwrap();
    assert_eq!(entry(d, last_entry(d)), (15, Some(22)));
    d.log_time(t, tech, 23, None, "", Some(REMOTE), NOW + 60).unwrap();
    assert_eq!(entry(d, last_entry(d)), (30, Some(23)));
}

#[test]
fn a_required_note_stops_the_save_and_the_message_names_the_work_type() {
    let mut f = fix();
    let (tech, t) = (f.tech, f.t_acme);
    let d = &mut f.d;
    d.save_time_rule(&TimeRule { require_note: true, ..rule_wt(ONSITE) }).unwrap();
    let before: i64 = d.conn.query_row("SELECT COUNT(*) FROM time_entries", [], |r| r.get(0)).unwrap();
    assert_eq!(d.log_time(t, tech, 30, None, "  ", Some(ONSITE), NOW).unwrap_err(), "Onsite time needs a note: say what was done.");
    assert_eq!(d.conn.query_row("SELECT COUNT(*) FROM time_entries", [], |r| r.get::<_, i64>(0)).unwrap(), before, "nothing was saved");
    d.log_time(t, tech, 30, None, "Swapped the switch", Some(ONSITE), NOW).unwrap();
    d.log_time(t, tech, 30, None, "", Some(REMOTE), NOW).unwrap();
    // The update's own text is its note.
    let p = d.post_update(&NewUpdate { ticket_id: t, body: "Fixed the cabling".into(), kind: UpdateKind::Update, visibility: UpdateVisibility::Internal, minutes: Some(10), use_timer: false, work_type_id: Some(ONSITE), billable: None, charge_item_id: None }, Some(tech), NOW + 60).unwrap();
    assert_eq!(p.minutes, 10);
}

#[test]
fn a_timer_is_rounded_when_stopped_and_a_note_is_asked_for_then() {
    let mut f = fix();
    let (tech, t) = (f.tech, f.t_acme);
    let d = &mut f.d;
    d.save_time_rule(&TimeRule { round_minutes: 15, require_note: true, min_minutes: 30, ..rule_wt(ONSITE) }).unwrap();
    d.start_timer(t, tech, Some(ONSITE), NOW).unwrap();
    assert!(d.stop_timer(tech, NOW + 20 * 60, None, None).unwrap_err().contains("needs a note"));
    assert!(d.running_timer(tech).unwrap().is_some(), "still running");
    let e = d.stop_timer(tech, NOW + 20 * 60, Some("Replaced the fan"), None).unwrap();
    assert_eq!((e.ended_at.unwrap() - e.started_at) / 60, 30);
    assert_eq!(entry(d, e.id), (30, Some(20)));
    assert_eq!(e.ended_at, Some(NOW + 20 * 60), "it ended when it was stopped; the start moved");
    // Starting another timer stops the old one: the rule applies there too, and says so.
    d.start_timer(t, tech, Some(ONSITE), NOW + 3600).unwrap();
    assert!(d.start_timer(f_other(d), tech, Some(REMOTE), NOW + 3700).unwrap_err().contains("needs a note"));
}

fn f_other(d: &Desk) -> Id {
    d.conn.query_row("SELECT id FROM tickets WHERE id <> (SELECT ticket_id FROM time_entries WHERE ended_at IS NULL) ORDER BY id LIMIT 1", [], |r| r.get(0)).unwrap()
}

#[test]
fn another_persons_stop_does_not_need_the_note_the_tech_would_have_written() {
    let mut f = fix();
    let (tech, t) = (f.tech, f.t_acme);
    let boss = f.d.add_tech("Jamie").unwrap();
    let d = &mut f.d;
    d.save_time_rule(&TimeRule { require_note: true, round_minutes: 15, ..rule_wt(ONSITE) }).unwrap();
    d.start_timer(t, tech, Some(ONSITE), NOW).unwrap();
    let e = d.stop_timer_for(tech, Some(boss), "Left running overnight", NOW + 10 * 60).unwrap();
    assert_eq!(entry(d, e.id), (15, Some(10)));
}

#[test]
fn an_update_with_time_and_a_charge_item_uses_the_items_rule_over_the_work_types() {
    let mut f = fix();
    let (labor, _, _, _) = four_items(&f.d);
    let (tech, t) = (f.tech, f.t_bolt);
    let d = &mut f.d;
    d.save_time_rule(&TimeRule { round_minutes: 15, ..rule_wt(REMOTE) }).unwrap();
    d.save_time_rule(&TimeRule { work_type_id: None, charge_item_id: Some(labor), min_minutes: 45, ..Default::default() }).unwrap();
    let up = |minutes, item| NewUpdate { ticket_id: t, body: "Looked at it".into(), kind: UpdateKind::Update, visibility: UpdateVisibility::Internal, minutes: Some(minutes), use_timer: false, work_type_id: Some(REMOTE), billable: None, charge_item_id: item };
    let plain = d.post_update(&up(10, None), Some(tech), NOW).unwrap();
    assert_eq!(plain.minutes, 15, "the work type's rounding");
    let charged = d.post_update(&up(10, Some(labor)), Some(tech), NOW + 60).unwrap();
    assert_eq!(charged.minutes, 45, "minimum 45 from the labour item, rounding 15 from the work type");
    assert_eq!(entry(&d, charged.time_entry_id.unwrap()), (45, Some(10)));
    let c = d.charge(charged.charge_id.unwrap()).unwrap();
    assert_eq!((c.quantity, c.amount), (45, 9_375), "the charge bills the 45 minutes the entry holds");
}

#[test]
fn the_preview_is_what_saving_does() {
    let mut f = fix();
    let (tech, t) = (f.tech, f.t_acme);
    let d = &mut f.d;
    d.save_time_rule(&TimeRule { round_minutes: 15, min_visit_minutes: 60, require_note: true, ..rule_wt(ONSITE) }).unwrap();
    let p = d.time_preview(t, tech, Some(20), Some(ONSITE), None, "", NOW).unwrap();
    assert_eq!((p.worked, p.billed, p.has_rule, p.note_required), (20, 60, true, true));
    assert_eq!(p.note_problem.as_deref(), Some("Onsite time needs a note: say what was done."));
    assert!(p.summary.starts_with("20 minutes worked, 60 billed."), "{}", p.summary);
    assert!(d.time_preview(t, tech, Some(20), Some(ONSITE), None, "Done", NOW).unwrap().note_problem.is_none());
    d.log_time(t, tech, 20, None, "Done", Some(ONSITE), NOW).unwrap();
    assert_eq!(entry(d, last_entry(d)).0, p.billed);
    // Now the visit already has time: the preview says 30 (only rounded).
    let p2 = d.time_preview(t, tech, Some(20), Some(ONSITE), None, "x", NOW + 60).unwrap();
    assert_eq!(p2.billed, 30);
    // A work type with no rule says so; a running timer is previewed as if stopped now.
    assert_eq!(d.time_preview(t, tech, Some(20), Some(REMOTE), None, "", NOW).unwrap().summary, "No time rule applies.");
    d.start_timer(t, tech, Some(ONSITE), NOW + 7200).unwrap();
    let p3 = d.time_preview(t, tech, None, None, None, "x", NOW + 7200 + 16 * 60).unwrap();
    assert_eq!((p3.worked, p3.billed), (16, 30));
    let e = d.stop_timer(tech, NOW + 7200 + 16 * 60, Some("x"), None).unwrap();
    assert_eq!(entry(d, e.id).0, 30);
}

#[test]
fn a_layout_65_file_upgrades_with_a_backup_and_old_time_is_left_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..64] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "INSERT INTO clients(id, name) VALUES (1, 'Acme');
             INSERT INTO techs(id, name, username) VALUES (1, 'Avery', 'avery');
             INSERT INTO tickets(id, number, client_id, title, status, priority, prio_rank, created_at, updated_at, status_id, priority_id) VALUES (1, 1, 1, 'Printer', 'open', 'normal', -3, 1000, 1000, 2, 2);
             INSERT INTO time_entries(ticket_id, tech_id, started_at, ended_at, billable, note, work_type_id) VALUES (1, 1, 1000, 1000 + 7 * 60, 1, 'call', 2);
             PRAGMA user_version=65;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout65-backup").exists());
    let old = rusqlite::Connection::open(dir.path().join("psa.db.layout65-backup")).unwrap();
    assert_eq!(old.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 65);
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    assert!(d.time_rules().unwrap().is_empty(), "no rules until someone sets them");
    assert_eq!(entry(&d, 1), (7, None));
    let has = |role: Id| -> bool { d.conn.query_row("SELECT COUNT(*) FROM role_grants WHERE role_id=?1 AND permission='action.manage_time_rules'", [role], |r| r.get::<_, i64>(0)).unwrap() == 1 };
    assert!(has(2) && !has(3) && !has(4), "Manager only (Admin holds everything)");
    d.save_time_rule(&TimeRule { round_minutes: 15, ..rule_wt(2) }).unwrap();
    d.log_time(1, 1, 7, None, "", Some(2), 9000).unwrap();
    assert_eq!(entry(&d, last_entry(&d)), (15, Some(7)));
    assert_eq!(entry(&d, 1), (7, None), "time saved before is never re-rounded");
}

#[test]
fn the_sample_has_time_rules_on_a_work_type() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(60, NOW).unwrap();
    let rules = d.time_rules().unwrap();
    assert!(rules.iter().any(|r| r.work_type_id.is_some() && r.require_note && r.round_minutes > 0), "{rules:?}");
}
