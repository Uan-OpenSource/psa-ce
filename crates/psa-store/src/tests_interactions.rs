//! Interactions (#38) and the client's timeline.

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC

fn call(client: Id) -> InteractionInput {
    InteractionInput { client_id: client, contact_id: None, ticket_id: None, kind: InteractionKind::Call, direction: Some(InteractionDirection::Outbound), subject: "Quote for new laptops".into(), details: String::new(), at: None, minutes: Some(12) }
}

fn nt(client: Id, title: &str) -> NewTicket {
    NewTicket { client_id: client, contact_id: None, title: title.into(), priority_id: None, assign: Assign::default(), description: String::new(), board_id: None, category_id: None }
}

#[test]
fn an_interaction_needs_the_clients_own_contact_and_ticket_and_is_history() {
    let mut d = Desk::open_in_memory().unwrap();
    let a = d.add_client("Acme", "555-0100").unwrap();
    let b = d.add_client("Brightline", "555-0101").unwrap();
    let robin = d.add_tech("Robin").unwrap();
    let pat = d.add_contact(a, "Pat Example", "pat@example.com", "").unwrap();
    let other = d.add_contact(b, "Kim Other", "", "").unwrap();
    let t = d.create_ticket(&nt(a, "Laptops"), None, NOW).unwrap();
    let tb = d.create_ticket(&nt(b, "Theirs"), None, NOW).unwrap();
    assert!(d.log_interaction(&InteractionInput { contact_id: Some(other), ..call(a) }, Some(robin), NOW).unwrap_err().contains("contact is not one of this client's"));
    assert!(d.log_interaction(&InteractionInput { ticket_id: Some(tb), ..call(a) }, Some(robin), NOW).unwrap_err().contains("another client's"));
    assert!(d.log_interaction(&InteractionInput { direction: None, ..call(a) }, Some(robin), NOW).is_err());
    let id = d.log_interaction(&InteractionInput { contact_id: Some(pat), ticket_id: Some(t), ..call(a) }, Some(robin), NOW).unwrap();
    let i = d.interaction(id).unwrap();
    assert_eq!((i.contact.as_deref(), i.by.as_deref(), i.at, i.minutes), (Some("Pat Example"), Some("Robin"), NOW, Some(12)));
    assert_eq!(i.reference.as_deref(), Some(d.reference(d.ticket(t).unwrap().number).as_str()));
    assert_eq!(d.ticket_interactions(t).unwrap().len(), 1);
    // A note keeps no minutes even if a screen sent some... it is refused instead.
    assert!(d.log_interaction(&InteractionInput { kind: InteractionKind::Note, direction: None, minutes: Some(5), ..call(a) }, None, NOW).is_err());
    assert!(d.conn.execute("UPDATE interactions SET subject='changed'", []).is_err());
    assert!(d.conn.execute("DELETE FROM interactions", []).is_err());
}

#[test]
fn the_timeline_merges_interactions_tickets_and_money_newest_first() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    // The client with the most invoices.
    let client: Id = d.conn.query_row("SELECT client_id FROM invoices WHERE state='finalized' GROUP BY client_id ORDER BY COUNT(*) DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    d.log_interaction(&InteractionInput { at: Some(NOW - 60), ..call(client) }, Some(1), NOW).unwrap();
    let all = TimelineParts { tickets: true, invoices: true, payments: true };
    let (v, more) = d.client_timeline(client, all, None, 100_000).unwrap();
    assert!(!more);
    assert!(v.windows(2).all(|w| w[0].at >= w[1].at), "newest first");
    let count = |k: ClientEventKind| v.iter().filter(|e| e.kind == k).count() as i64;
    let q = |sql: &str| -> i64 { d.conn.query_row(sql, [client], |r| r.get(0)).unwrap() };
    assert_eq!(count(ClientEventKind::Interaction), q("SELECT COUNT(*) FROM interactions WHERE client_id=?1"));
    assert_eq!(count(ClientEventKind::TicketOpened), q("SELECT COUNT(*) FROM tickets WHERE client_id=?1"));
    assert_eq!(count(ClientEventKind::TicketFinished), q("SELECT COUNT(*) FROM status_changes s JOIN tickets t ON t.id=s.ticket_id WHERE t.client_id=?1 AND s.to_status IN ('resolved','closed')"));
    assert_eq!(count(ClientEventKind::Invoice), q("SELECT COUNT(*) FROM invoices WHERE client_id=?1 AND state='finalized'"));
    assert_eq!(count(ClientEventKind::Payment), q("SELECT COUNT(*) FROM payments WHERE client_id=?1"));
    assert_eq!(count(ClientEventKind::CreditNote), q("SELECT COUNT(*) FROM credit_notes WHERE client_id=?1"));
    let invoiced: Cents = v.iter().filter(|e| e.kind == ClientEventKind::Invoice).map(|e| e.amount.unwrap()).sum();
    assert_eq!(invoiced, q("SELECT COALESCE(SUM(l.amount + l.tax), 0) FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE i.client_id=?1 AND i.state='finalized'"));
    // The first 10 are the newest 10 of the whole list, and there is more (Show more asks for more).
    let (first, more) = d.client_timeline(client, all, None, 10).unwrap();
    assert!(more);
    assert_eq!(first, v[..10].to_vec());
    // Without money: no invoices, payments or credit notes.
    let (nm, _) = d.client_timeline(client, TimelineParts { tickets: true, invoices: false, payments: false }, None, 100_000).unwrap();
    assert!(nm.iter().all(|e| e.kind.group() != "money"));
    let (nt_, _) = d.client_timeline(client, TimelineParts { tickets: false, invoices: true, payments: true }, None, 100_000).unwrap();
    assert!(nt_.iter().all(|e| e.kind.group() != "tickets"));
}

#[test]
fn the_sample_has_interactions() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let n: i64 = d.conn.query_row("SELECT COUNT(*) FROM interactions", [], |r| r.get(0)).unwrap();
    let on_ticket: i64 = d.conn.query_row("SELECT COUNT(*) FROM interactions WHERE ticket_id IS NOT NULL", [], |r| r.get(0)).unwrap();
    assert!(n >= 5 && on_ticket >= 1, "{n} {on_ticket}");
}

#[test]
fn layout38_file_gets_interactions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..37] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=38;").unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout38-backup").exists());
    let c = d.add_client("Acme", "").unwrap();
    d.log_interaction(&call(c), None, NOW).unwrap();
    assert_eq!(d.client_interactions(c).unwrap().len(), 1);
}
