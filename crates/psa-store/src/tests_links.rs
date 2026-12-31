//! Linked tickets (#55).

use super::tests_charges::NOW;
use super::*;

fn three(d: &mut Desk) -> (Id, Id, Id) {
    let rows = d.list_tickets(&TicketFilter::default(), Sort::default(), 0, 3, NOW).unwrap().rows;
    (rows[0].id, rows[1].id, rows[2].id)
}

#[test]
fn links_show_both_ways_and_refuse_loops() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let me = Some(d.techs().unwrap()[0].id);
    let sample: i64 = d.conn.query_row("SELECT COUNT(*) FROM ticket_links", [], |r| r.get(0)).unwrap();
    assert_eq!(sample, 2, "the sample has a parent with two children");
    let (p, a, b) = three(&mut d);
    d.link_tickets(p, a, me, NOW).unwrap();
    d.link_tickets(p, b, me, NOW + 1).unwrap();
    let l = d.ticket_links(p).unwrap();
    assert_eq!(l.children.iter().map(|c| c.id).collect::<Vec<_>>().len(), 2);
    assert!(l.parent.is_none());
    assert_eq!(d.ticket_links(a).unwrap().parent.unwrap().id, p, "the child shows its parent");
    assert_eq!(l.children_done, "0 of 2 children finished");
    assert!(d.link_tickets(p, a, me, NOW).unwrap_err().contains("already linked"));
    assert!(d.link_tickets(a, a, me, NOW).unwrap_err().contains("own parent"));
    assert!(d.link_tickets(a, p, me, NOW).unwrap_err().contains("loop"), "p is above a");
    // Moving a child to another parent, then unlinking.
    d.link_tickets(a, b, me, NOW + 2).unwrap();
    assert_eq!(d.ticket_links(p).unwrap().children.len(), 1);
    assert_eq!(d.ticket_links(b).unwrap().parent.unwrap().id, a);
    assert!(d.link_tickets(b, p, me, NOW).unwrap_err().contains("loop"), "p > a > b");
    d.unlink_ticket(b, me, NOW + 3).unwrap();
    assert!(d.ticket_links(b).unwrap().parent.is_none());
    assert!(d.unlink_ticket(b, me, NOW + 4).unwrap_err().contains("no parent"));
    // History: link p-b, unlink p-b (moved), link a-b, unlink a-b.
    let h: Vec<(Id, bool)> = d.link_history(b).unwrap().iter().map(|x| (x.1, x.2)).collect();
    assert_eq!(h, vec![(p, true), (p, false), (a, true), (a, false)]);
    assert!(d.conn.execute("DELETE FROM ticket_link_log", []).is_err());
}

#[test]
fn with_the_rule_on_a_parent_waits_for_its_open_children() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let me = Some(d.techs().unwrap()[0].id);
    let (p, a, b) = three(&mut d);
    d.link_tickets(p, a, me, NOW).unwrap();
    d.link_tickets(p, b, me, NOW).unwrap();
    assert!(!d.parent_waits().unwrap(), "off by default");
    d.set_parent_waits(true).unwrap();
    let ra = d.reference(d.ticket(a).unwrap().number);
    let err = d.resolve_and_close(p, me, "All done", NOW + 10).unwrap_err();
    assert!(err.contains("2 open child tickets") && err.contains(&ra), "{err}");
    assert!(d.move_status(p, Status::Resolved, me, NOW + 10).is_err());
    d.resolve_and_close(a, me, "Done", NOW + 20).unwrap();
    let err = d.move_status(p, Status::Resolved, me, NOW + 30).unwrap_err();
    assert!(err.contains("an open child ticket"), "{err}");
    d.resolve_and_close(b, me, "Done", NOW + 40).unwrap();
    assert_eq!(d.ticket_links(p).unwrap().children_done, "2 of 2 children finished");
    d.resolve_and_close(p, me, "All done", NOW + 50).unwrap();
    // Off: no waiting.
    let (q, c, _) = three(&mut d);
    d.link_tickets(q, c, me, NOW).unwrap();
    d.set_parent_waits(false).unwrap();
    d.resolve_and_close(q, me, "Done", NOW + 60).unwrap();
}

