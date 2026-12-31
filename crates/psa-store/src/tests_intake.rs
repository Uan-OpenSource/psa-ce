//! Email intake (#23): known contacts open tickets, replies thread by reference, unknown senders
//! wait in Unsorted, nothing twice, attachments kept, and the layout-42 upgrade.

use super::*;

const NOW: Ts = 1_797_244_680;

fn mail(from: &str, subject: &str, id: &str, body: &str) -> Vec<u8> {
    format!("From: {from}\r\nSubject: {subject}\r\nMessage-ID: <{id}>\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{body}\r\n").into_bytes()
}

fn take(d: &mut Desk, raw: &[u8], uid: i64) -> IntakeOutcome {
    let m = parse_mail(raw);
    let k = message_key(&m.message_id, raw);
    d.intake_take(&k, Some(uid), &m, NOW + uid).unwrap()
}

#[test]
fn settings_keep_the_password_here() {
    let mut d = Desk::open_in_memory().unwrap();
    let s = IntakeSettings { host: "imap.example.com".into(), username: "help@example.com".into(), enabled: true, ..Default::default() };
    assert!(d.set_intake_settings(&s, None).unwrap_err().contains("password"), "on needs a password");
    d.set_intake_settings(&s, Some("app-pass")).unwrap();
    assert_eq!(d.intake_password().unwrap(), "app-pass");
    d.intake_set_cursor(7, 40).unwrap();
    d.set_intake_settings(&IntakeSettings { poll_minutes: 5, ..s.clone() }, None).unwrap();
    let (got, set, _, v, u) = d.intake_settings().unwrap();
    assert_eq!((got.poll_minutes, set, v, u), (5, true, Some(7), Some(40)), "same mailbox: the place is kept");
    d.set_intake_settings(&IntakeSettings { folder: "Support".into(), ..s }, None).unwrap();
    assert_eq!(d.intake_settings().unwrap().4, None, "another folder starts afresh");
}

#[test]
fn mail_becomes_tickets_replies_or_unsorted_and_never_twice() {
    let mut d = Desk::open_in_memory().unwrap();
    let acme = d.add_client("Acme", "").unwrap();
    let other = d.add_client("Other", "").unwrap();
    let lee = d.add_contact(acme, "Lee Ito", "Lee@Acme.example", "").unwrap();
    d.add_contact(other, "Sam", "sam@shared.example", "").unwrap();
    d.add_contact(acme, "Sam", "sam@shared.example", "").unwrap();
    // A known contact: a ticket for their client, the contact set.
    let html = "From: \"Lee Ito\" <lee@acme.example>\r\nSubject: Printer offline\r\nMessage-ID: <m1@acme>\r\nContent-Type: multipart/mixed; boundary=B\r\n\r\n--B\r\nContent-Type: text/html\r\n\r\n<p>It is <b>offline</b></p><script>steal()</script><img src=\"https://t.example/p.gif\">\r\n--B\r\nContent-Type: image/png\r\nContent-Disposition: attachment; filename=\"screen.png\"\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw0KGgo=\r\n--B--\r\n";
    let IntakeOutcome::Ticket(t) = take(&mut d, html.as_bytes(), 1) else { panic!("a ticket") };
    let tk = d.ticket(t).unwrap();
    assert_eq!((tk.client_id, tk.contact_id, tk.title.as_str()), (acme, Some(lee), "Printer offline"));
    let notes: Vec<String> = d.conn.prepare("SELECT body FROM notes WHERE ticket_id=?1").unwrap().query_map([t], |r| r.get(0)).unwrap().map(|x| x.unwrap()).collect();
    let first = &notes[0];
    assert!(first.contains("It is offline") && !first.contains("steal") && first.contains("1 remote image in the email was not loaded") && first.contains("Attached: screen.png"), "{first}");
    let att = d.ticket_attachments(t).unwrap();
    assert_eq!((att.len(), att[0].filename.as_str(), att[0].size), (1, "screen.png", 8));
    assert_eq!(d.attachment(att[0].id).unwrap().2[..4], [0x89, b'P', b'N', b'G']);
    // The same message again (another UID, a copy in another folder): nothing.
    assert_eq!(take(&mut d, html.as_bytes(), 9), IntakeOutcome::Skipped("Imported before.".into()));
    // A reply with the reference: onto the ticket, the quoted history left out.
    let r = d.reference(tk.number);
    let reply = mail("lee@acme.example", &format!("RE: Printer offline [{r}]"), "m2@acme", "Fixed now, thanks.\r\n\r\nOn Mon, Help wrote:\r\n> old");
    assert_eq!(take(&mut d, &reply, 2), IntakeOutcome::Reply(t));
    let last: String = d.conn.query_row("SELECT body FROM notes WHERE ticket_id=?1 ORDER BY id DESC LIMIT 1", [t], |r| r.get(0)).unwrap();
    assert_eq!(last, "Fixed now, thanks.");
    // A reference from someone who is not that client's contact: Unsorted, not on the ticket.
    let spoof = mail("eve@evil.example", &format!("Re: [{r}]"), "m3@evil", "Please wire money");
    assert!(matches!(take(&mut d, &spoof, 3), IntakeOutcome::Unsorted(_)));
    // Unknown sender and an address two clients share: Unsorted with the reason.
    assert!(matches!(take(&mut d, &mail("new@person.example", "Hello", "m4@x", "Can you help?"), 4), IntakeOutcome::Unsorted(_)));
    assert!(matches!(take(&mut d, &mail("sam@shared.example", "Hi", "m5@x", "?"), 5), IntakeOutcome::Unsorted(_)));
    let u = d.unsorted_mail().unwrap();
    assert_eq!(u.len(), 3);
    assert!(u[0].why.contains("not a contact of that ticket's client") && u[1].why.contains("not a contact of any client") && u[2].why.contains("more than one client"), "{:?}", u.iter().map(|x| &x.why).collect::<Vec<_>>());
    // Automatic replies: never a ticket.
    let ooo = b"From: lee@acme.example\r\nSubject: Out of office\r\nAuto-Submitted: auto-replied\r\nMessage-ID: <m6@x>\r\n\r\nAway\r\n";
    assert!(matches!(take(&mut d, ooo, 6), IntakeOutcome::Skipped(_)));
    // Assign one Unsorted email to a client: a ticket; discard another.
    let t2 = d.assign_unsorted(u[1].id, other, None, NOW).unwrap();
    assert_eq!(d.ticket(t2).unwrap().client_id, other);
    assert!(d.assign_unsorted(u[1].id, other, None, NOW).unwrap_err().contains("no longer in Unsorted"));
    d.discard_unsorted(u[0].id, None, NOW).unwrap();
    assert_eq!(d.unsorted_count().unwrap(), 1);
    // A discarded message is still known: not imported again.
    assert_eq!(take(&mut d, &spoof, 30), IntakeOutcome::Skipped("Imported before.".into()));
}

#[test]
fn layout42_file_gets_email_intake() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..41] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=42;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout42-backup").exists());
    assert_eq!(d.intake_settings().unwrap().0, IntakeSettings::default());
    assert_eq!(d.unsorted_count().unwrap(), 0);
}
