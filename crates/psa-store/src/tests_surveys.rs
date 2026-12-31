//! Satisfaction surveys (#42): asked on resolve with a throttle, answered through intake, a low
//! score opens a follow-up for the board manager, and the report.

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC
const DAY: Ts = 86_400;

struct F {
    d: Desk,
    acme: Id,
    pat: Id,
    robin: Id,
}

fn setup() -> F {
    let mut d = Desk::open_in_memory().unwrap();
    let acme = d.add_client("Acme", "555-0100").unwrap();
    let robin = d.add_tech("Robin Tech").unwrap();
    let pat = d.add_contact(acme, "Pat Lee", "pat@acme.example", "").unwrap();
    d.set_mail_settings(&MailSettings { host: "127.0.0.1".into(), port: 2525, security: MailSecurity::Plain, username: String::new(), from_address: "help@example.com".into(), from_name: "Example IT".into(), reply_to: String::new() }, None).unwrap();
    d.set_survey_settings(&SurveySettings { enabled: true, ..Default::default() }).unwrap();
    F { d, acme, pat, robin }
}

fn ticket(f: &mut F, title: &str, at: Ts) -> Id {
    f.d.create_ticket(&NewTicket { client_id: f.acme, contact_id: Some(f.pat), title: title.into(), assign: Assign::Tech(f.robin), ..Default::default() }, None, at).unwrap()
}

fn mail(n: i64, subject: &str, from: &str, text: &str) -> ParsedMail {
    ParsedMail { message_id: format!("<m{n}@x>"), from_addr: from.into(), from_name: "Pat".into(), subject: subject.into(), text: text.into(), ..Default::default() }
}

fn surveys_sent(d: &Desk) -> i64 {
    d.conn.query_row("SELECT COUNT(*) FROM mail_log WHERE kind='survey'", [], |r| r.get(0)).unwrap()
}

#[test]
fn resolving_asks_once_with_mailto_links_and_the_throttle_holds() {
    let mut f = setup();
    let a = ticket(&mut f, "Printer offline", NOW - DAY);
    f.d.move_status(a, Status::Open, None, NOW - DAY).unwrap();
    f.d.move_status(a, Status::Resolved, None, NOW).unwrap();
    assert_eq!(surveys_sent(&f.d), 1);
    let (to, subject, body): (String, String, String) = f.d.conn.query_row("SELECT to_address, subject, body FROM mail_log WHERE kind='survey'", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    let r = f.d.reference(f.d.ticket(a).unwrap().number);
    assert_eq!((to.as_str(), subject), ("pat@acme.example", format!("How did we do on {r}?")));
    assert!(body.contains(&format!("mailto:help@example.com?subject=Rating%205%20%5B{r}%5D")), "{body}");
    // Reopened and resolved again: not asked twice.
    f.d.move_status(a, Status::Open, None, NOW + 60).unwrap();
    f.d.move_status(a, Status::Resolved, None, NOW + 120).unwrap();
    assert_eq!(surveys_sent(&f.d), 1);
    // Another ticket for Pat within 14 days: not asked (throttle); after it, asked.
    let b = ticket(&mut f, "Mouse", NOW);
    f.d.resolve_and_close(b, None, "Replaced the mouse.", NOW + 5 * DAY).unwrap();
    assert_eq!(surveys_sent(&f.d), 1);
    let c = ticket(&mut f, "Keyboard", NOW);
    f.d.resolve_and_close(c, None, "Replaced the keyboard.", NOW + 15 * DAY).unwrap();
    assert_eq!(surveys_sent(&f.d), 2, "resolve and close asks too, once the throttle has passed");
    // Switched off: nobody is asked.
    f.d.set_survey_settings(&SurveySettings { enabled: false, ..Default::default() }).unwrap();
    let e = ticket(&mut f, "Monitor", NOW);
    f.d.resolve_and_close(e, None, "Done.", NOW + 40 * DAY).unwrap();
    assert_eq!(surveys_sent(&f.d), 2);
}

#[test]
fn a_rating_reply_is_recorded_once_and_a_low_score_opens_a_follow_up_for_the_board_manager() {
    let mut f = setup();
    let jamie = f.d.add_tech("Jamie Tech").unwrap();
    let a = ticket(&mut f, "Printer offline", NOW - DAY);
    let board = f.d.ticket(a).unwrap().board_id;
    f.d.conn.execute("INSERT INTO board_managers(board_id, manager_id) VALUES (?1,?2) ON CONFLICT(board_id) DO UPDATE SET manager_id=excluded.manager_id", params![board, jamie]).unwrap();
    f.d.move_status(a, Status::Resolved, None, NOW).unwrap();
    let r = f.d.reference(f.d.ticket(a).unwrap().number);
    let notes_before: i64 = f.d.conn.query_row("SELECT COUNT(*) FROM notes WHERE ticket_id=?1", [a], |x| x.get(0)).unwrap();
    // From someone who is not the client's contact: not a rating.
    let out = f.d.intake_take("k0", None, &mail(0, &survey_subject(1, &r), "stranger@else.example", ""), NOW + 60).unwrap();
    assert!(!matches!(out, IntakeOutcome::Rating(..)));
    let out = f.d.intake_take("k1", None, &mail(1, &format!("Re: {}", survey_subject(2, &r)), "pat@acme.example", "It took three days.\n\nOn Mon, Example IT wrote:\n> How did we do"), NOW + 120).unwrap();
    assert_eq!(out, IntakeOutcome::Rating(a, true));
    let sv = f.d.ticket_survey(a).unwrap().unwrap();
    assert_eq!((sv.rating, sv.comment.as_str()), (Some(2), "It took three days."));
    let notes_after: i64 = f.d.conn.query_row("SELECT COUNT(*) FROM notes WHERE ticket_id=?1", [a], |x| x.get(0)).unwrap();
    assert_eq!(notes_before, notes_after, "a rating is not a reply note");
    let fu = f.d.ticket(sv.follow_up_ticket_id.unwrap()).unwrap();
    assert_eq!((fu.assignee_id, fu.client_id, fu.priority_id), (Some(jamie), f.acme, Priority::High.builtin_id()));
    assert!(fu.title.starts_with(&format!("Low rating 2/5 on {r}")), "{}", fu.title);
    // A second answer is logged and ignored.
    let out = f.d.intake_take("k2", None, &mail(2, &survey_subject(5, &r), "pat@acme.example", ""), NOW + 180).unwrap();
    assert_eq!(out, IntakeOutcome::Rating(a, false));
    assert_eq!(f.d.ticket_survey(a).unwrap().unwrap().rating, Some(2));
    assert!(f.d.conn.execute("UPDATE surveys SET rating=5", []).is_err(), "the first answer stays");
    // The report.
    let today = f.d.today(NOW).unwrap();
    let rows = f.d.report_surveys(today, today).unwrap();
    assert_eq!((rows.len(), rows[0].rating, rows[0].ticket.tech.as_str()), (1, Some(2), "Robin Tech"));
}

#[test]
fn no_email_no_contact_or_no_mail_settings_means_no_survey() {
    let mut f = setup();
    let t = f.d.create_ticket(&NewTicket { client_id: f.acme, contact_id: None, title: "No contact".into(), ..Default::default() }, None, NOW).unwrap();
    f.d.move_status(t, Status::Resolved, None, NOW).unwrap();
    assert_eq!(surveys_sent(&f.d), 0);
    assert!(f.d.set_survey_settings(&SurveySettings { enabled: true, throttle_days: 0, low_score: 2 }).is_err());
}

#[test]
fn layout49_file_gets_surveys_off_and_the_new_kinds() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..48] {
            step(&tx).unwrap();
        }
        tx.execute_batch("PRAGMA user_version=49;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout49-backup").exists());
    assert_eq!(d.survey_settings().unwrap(), SurveySettings::default());
    assert!(!SurveySettings::default().enabled, "off until switched on");
    d.conn.execute("INSERT INTO mail_log(kind, to_address, subject, body, created_at) VALUES ('survey','a@b.c','s','b',0)", []).unwrap();
    d.conn.execute("INSERT INTO intake_messages(message_key, received_at, outcome) VALUES ('k', 0, 'rating')", []).unwrap();
}
