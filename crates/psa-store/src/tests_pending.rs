//! Pending ticket charges on the invoice draft (#51).

use super::tests_charges::{fix, four_items, NOW};
use super::*;

fn company(d: &Desk) {
    d.set_company(&Company { name: "Example IT".into(), ..Company::default() }).unwrap();
}

fn on() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 14).unwrap()
}

#[test]
fn pending_charges_go_on_a_draft_one_by_one_or_all_and_come_back_when_removed() {
    let mut f = fix();
    let (labor, rush, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    company(d);
    d.log_time(f.t_bolt, f.tech, 60, None, "remote", Some(1), NOW - 86_400).unwrap();
    let entry: Id = d.conn.query_row("SELECT MAX(id) FROM time_entries", [], |r| r.get(0)).unwrap();
    let c1 = d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: labor, time_entry_id: Some(entry), ..Default::default() }, Some(f.tech), NOW).unwrap();
    let c2 = d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: trip, quantity: Some(1), ..Default::default() }, Some(f.tech), NOW).unwrap();
    let c3 = d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: rush, quantity: Some(30), ..Default::default() }, Some(f.tech), NOW).unwrap();
    d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: trip, quantity: Some(1), no_charge: true, ..Default::default() }, Some(f.tech), NOW).unwrap();
    let pending = d.pending_charges(f.bolt, &[], None).unwrap();
    assert_eq!(pending.iter().map(|p| p.charge.id).collect::<Vec<_>>(), vec![c1, c2, c3], "billable charges only");
    assert_eq!(pending[0].label(), format!("{} Laptop", d.reference(d.ticket(f.t_bolt).unwrap().number)));
    // A draft for Bolt (no contract): Generate takes every pending charge.
    let inv = d.generate_invoice(f.bolt, on(), NOW).unwrap();
    let lines = d.invoice(inv).unwrap().lines;
    assert_eq!(lines.iter().map(|l| l.amount).collect::<Vec<_>>(), vec![12_500, 8_500, 9_375]);
    assert!(lines[0].description.ends_with("Laptop: Labor"), "{}", lines[0].description);
    assert!(d.pending_charges(f.bolt, &[], None).unwrap().is_empty());
    assert_eq!(d.ticket_detail(f.t_bolt, None, NOW).unwrap().billing, BillingStatus::OnDraft);
    // Taking a line off puts its charge back; adding it again picks it individually.
    d.remove_invoice_line(inv, lines[1].id).unwrap();
    assert_eq!(d.pending_charges(f.bolt, &[], None).unwrap().iter().map(|p| p.charge.id).collect::<Vec<_>>(), vec![c2]);
    assert_eq!(d.add_charges_to_invoice(inv, &[c2]).unwrap(), 1);
    assert!(d.add_charges_to_invoice(inv, &[c2]).unwrap_err().contains("not pending"), "never twice");
    // Charge time is billed by the charge, not again as contract time.
    assert!(d.unbilled_time(f.bolt, NOW).unwrap().is_empty());
    // Another client's charge is refused, and the schema refuses it past the Desk too.
    let acme_trip = d.add_charge(&NewCharge { ticket_id: Some(f.t_acme), item_id: trip, quantity: Some(1), ..Default::default() }, Some(f.tech), NOW).unwrap();
    assert!(d.add_charges_to_invoice(inv, &[acme_trip]).unwrap_err().contains("not pending for this client"));
    assert!(d.add_charges_to_invoice(inv, &[]).unwrap_err().contains("Choose the charges"));
    // Finalized: the charges are invoiced and locked; deleting a draft frees them.
    d.finalize_invoice(inv, NOW).unwrap();
    assert_eq!(d.ticket_detail(f.t_bolt, None, NOW).unwrap().billing, BillingStatus::Invoiced);
    assert!(d.add_charges_to_invoice(inv, &[acme_trip]).unwrap_err().contains("finalized"));
    let acme = d.generate_invoice(f.acme, on(), NOW).unwrap();
    assert!(d.invoice(acme).unwrap().lines.iter().any(|l| l.description.ends_with("Trip charge")));
    d.delete_draft(acme).unwrap();
    assert_eq!(d.pending_charges(f.acme, &[], None).unwrap().len(), 1, "a deleted draft frees its charges");
}

#[test]
fn a_run_can_take_charges_by_ticket_status_and_work_done_by_the_period_end() {
    let mut f = fix();
    let (_, _, _, trip) = four_items(&f.d);
    let d = &mut f.d;
    company(d);
    d.add_charge(&NewCharge { ticket_id: Some(f.t_bolt), item_id: trip, quantity: Some(1), ..Default::default() }, Some(f.tech), NOW).unwrap();
    let t2 = d.create_ticket(&NewTicket { client_id: f.bolt, title: "Done".into(), ..Default::default() }, Some(f.tech), NOW).unwrap();
    d.move_status(t2, Status::Open, None, NOW).unwrap();
    d.move_status(t2, Status::Resolved, None, NOW).unwrap();
    let done = d.add_charge(&NewCharge { ticket_id: Some(t2), item_id: trip, quantity: Some(2), ..Default::default() }, Some(f.tech), NOW).unwrap();
    assert_eq!(d.pending_charges(f.bolt, &[Status::Resolved.builtin_id(), Status::Closed.builtin_id()], None).unwrap().iter().map(|p| p.charge.id).collect::<Vec<_>>(), vec![done]);
    assert!(d.pending_charges(f.bolt, &[], Some("2026-11-30")).unwrap().is_empty(), "work after the period's end waits");
    let inv = d.generate_invoice_with(f.bolt, on(), &[Status::Resolved.builtin_id(), Status::Closed.builtin_id()], NOW).unwrap();
    assert_eq!(d.invoice(inv).unwrap().lines.len(), 1, "only the resolved ticket's charge");
    assert_eq!(d.pending_charges(f.bolt, &[], None).unwrap().len(), 1, "the open ticket's charge still waits");
}
