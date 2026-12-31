//! Outgoing email's settings and send log (#56).

use super::tests_charges::NOW;
use super::*;

fn settings() -> MailSettings {
    MailSettings { host: "127.0.0.1".into(), port: 2525, security: MailSecurity::Plain, username: String::new(), from_address: "billing@example.com".into(), from_name: "Example IT".into(), reply_to: String::new() }
}

#[test]
fn settings_keep_the_password_apart() {
    let mut d = Desk::open_in_memory().unwrap();
    let (s, has) = d.mail_settings().unwrap();
    assert!(!s.configured() && !has);
    assert!(d.queue_mail(&NewMail { to: "pat@example.com".into(), ..Default::default() }, None, NOW).unwrap_err().contains("not set up yet"));
    assert!(d.set_mail_settings(&MailSettings { username: "billing".into(), ..settings() }, None).unwrap_err().contains("password"));
    d.set_mail_settings(&MailSettings { username: "billing".into(), ..settings() }, Some("s3cret-test")).unwrap();
    assert_eq!(d.mail_settings().unwrap(), (MailSettings { username: "billing".into(), ..settings() }, true));
    d.set_mail_settings(&MailSettings { port: 2526, username: "billing".into(), ..settings() }, None).unwrap();
    assert_eq!(d.mail_password().unwrap(), "s3cret-test", "None keeps the password");
    d.set_mail_settings(&settings(), Some("")).unwrap();
    assert!(!d.mail_settings().unwrap().1);
}

#[test]
fn the_log_retries_a_failure_three_times_then_gives_up_and_keeps_what_was_sent() {
    let mut d = Desk::open_in_memory().unwrap();
    d.set_mail_settings(&settings(), None).unwrap();
    assert!(d.queue_mail(&NewMail { to: "pat".into(), ..Default::default() }, None, NOW).unwrap_err().contains("not an email address"));
    let a = d.queue_mail(&NewMail { kind: Some(MailKind::Test), to: "pat@example.com".into(), subject: "Hi".into(), body: "x".into(), ..Default::default() }, None, NOW).unwrap();
    let b = d.queue_mail(&NewMail { kind: Some(MailKind::Test), to: "kim@example.com".into(), subject: "Hi".into(), body: "x".into(), ..Default::default() }, None, NOW).unwrap();
    assert_eq!(d.due_mail(NOW).unwrap().iter().map(|m| m.id).collect::<Vec<_>>(), vec![a, b]);
    d.mail_sent(a, NOW).unwrap();
    let m = d.mail_failed(b, "The mail server could not be reached.", NOW).unwrap();
    assert_eq!((m.state, m.attempts, m.next_try_at), (MailState::Queued, 1, Some(NOW + 300)));
    assert!(d.due_mail(NOW + 299).unwrap().is_empty());
    d.mail_failed(b, "again", NOW + 300).unwrap();
    d.mail_failed(b, "again", NOW + 2_100).unwrap();
    let m = d.mail_failed(b, "Still no.", NOW + 9_300).unwrap();
    assert_eq!((m.state, m.attempts, m.next_try_at, m.error.as_str()), (MailState::Failed, 4, None, "Still no."));
    assert!(d.due_mail(NOW + 99_999).unwrap().is_empty());
    let log = d.mail_log(10).unwrap();
    assert_eq!(log.iter().map(|m| m.state).collect::<Vec<_>>(), vec![MailState::Failed, MailState::Sent]);
    assert!(d.conn.execute("DELETE FROM mail_log", []).is_err(), "the log is history");
    assert!(d.conn.execute("UPDATE mail_log SET state='queued' WHERE id=?1", [a]).is_err(), "a sent email stays sent");
    assert!(d.conn.execute("UPDATE mail_log SET body='other' WHERE id=?1", [b]).is_err(), "the text stays as written");
}

#[test]
fn sample_data_has_a_send_log_to_example_addresses() {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    let log = d.mail_log(100).unwrap();
    assert!(log.len() >= 5 && log.iter().all(|m| m.to.ends_with("example.com")), "{log:?}");
    assert!(log.iter().any(|m| m.state == MailState::Failed) && log.iter().any(|m| m.kind == MailKind::Invoice));
    assert!(d.due_mail(i64::MAX).unwrap().is_empty(), "nothing in the sample waits to be sent");
}
