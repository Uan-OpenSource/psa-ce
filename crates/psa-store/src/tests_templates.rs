//! Templates (#78): saved with who and when, refused when wrong, reset to default, restored from
//! the history, the company's own emails, and a layout 59 file upgraded.

use super::*;

const NOW: Ts = 1_797_244_680;

fn setup() -> (Desk, Id) {
    let d = Desk::open_in_memory().unwrap();
    d.set_company(&Company { name: "Example IT".into(), ..Company::default() }).unwrap();
    let tech = d.add_tech("Avery").unwrap();
    (d, tech)
}

fn mail(subject: &str, body: &str) -> String {
    serde_json::to_string(&MailTemplate { subject: subject.into(), body: body.into() }).unwrap()
}

#[test]
fn an_unedited_template_is_its_default_and_an_edit_is_kept_with_who_and_when() {
    let (mut d, tech) = setup();
    let key = "mail.invoice";
    assert_eq!(d.mail_template(MailTemplateKind::Invoice).unwrap(), default_mail(MailTemplateKind::Invoice));
    assert!(d.template_history(key, 10).unwrap().is_empty());
    assert!(d.save_template(key, &mail("Bill {number}", "Pay {total} by {due_date}. {company}"), Some(tech), NOW).unwrap());
    assert_eq!(d.mail_template(MailTemplateKind::Invoice).unwrap().subject, "Bill {number}");
    let h = d.template_history(key, 10).unwrap();
    assert_eq!(h.len(), 1);
    assert_eq!((h[0].by_name.as_str(), h[0].at, h[0].note.as_str()), ("Avery", NOW, "Changed subject and body"));
    // The same content again is no change and adds no version.
    assert!(!d.save_template(key, &mail("Bill {number}", "Pay {total} by {due_date}. {company}"), Some(tech), NOW + 5).unwrap());
    assert_eq!(d.template_history(key, 10).unwrap().len(), 1);
    // Another template is untouched.
    assert_eq!(d.mail_template(MailTemplateKind::Quote).unwrap(), default_mail(MailTemplateKind::Quote));
}

#[test]
fn a_wrong_template_is_refused_and_nothing_is_kept() {
    let (mut d, tech) = setup();
    let e = d.save_template("mail.invoice", &mail("Bill {numbr}", "x"), Some(tech), NOW).unwrap_err();
    assert!(e.contains("{numbr} is not a placeholder"), "{e}");
    assert!(d.save_template("mail.survey", &mail("s", "no links"), Some(tech), NOW).unwrap_err().contains("score_links"));
    assert!(d.save_template("pdf.invoice", "{\"texts\":{\"footer_right\":\"{company}\"}}", Some(tech), NOW).unwrap_err().contains("not a placeholder"));
    assert!(d.save_template("pdf.nope", "{}", Some(tech), NOW).unwrap_err().contains("does not exist"));
    assert!(d.save_template("mail.custom.9", &mail("a", "b"), Some(tech), NOW).is_err(), "no such email template");
    assert!(d.edited_templates().unwrap().is_empty());
    assert!(d.template_history("mail.invoice", 10).unwrap().is_empty());
}

#[test]
fn reset_goes_back_to_the_default_and_is_recorded_and_the_history_can_restore() {
    let (mut d, tech) = setup();
    let pdf = "pdf.invoice";
    assert!(d.reset_template(pdf, Some(tech), NOW).unwrap_err().contains("already"));
    let mut t = PdfTemplate::default();
    t.layout = PdfLayout::Mirrored;
    t.texts.insert("title".into(), "TAX INVOICE".into());
    d.save_template(pdf, &serde_json::to_string(&t).unwrap(), Some(tech), NOW).unwrap();
    assert_eq!(d.pdf_template(PdfKind::Invoice).unwrap().layout, PdfLayout::Mirrored);
    d.reset_template(pdf, Some(tech), NOW + 60).unwrap();
    assert_eq!(d.pdf_template(PdfKind::Invoice).unwrap(), PdfTemplate::default());
    assert!(d.edited_templates().unwrap().is_empty(), "a reset template has no saved row");
    let h = d.template_history(pdf, 10).unwrap();
    assert_eq!(h.iter().map(|v| v.note.as_str()).collect::<Vec<_>>(), ["Reset to default", "Changed layout mirrored, title"]);
    // Restore the edit from the history: it is the current template again, as a new version.
    let back = h[1].id;
    d.restore_template_version(back, Some(tech), NOW + 120).unwrap();
    assert_eq!(d.pdf_template(PdfKind::Invoice).unwrap().layout, PdfLayout::Mirrored);
    let h = d.template_history(pdf, 10).unwrap();
    assert_eq!(h.len(), 3);
    assert!(h[0].note.starts_with("Restored the version of"), "{}", h[0].note);
    assert!(d.restore_template_version(h[0].id, Some(tech), NOW + 130).unwrap_err().contains("in force"));
    // The history can never be changed or deleted.
    assert!(d.conn.execute("DELETE FROM template_versions", []).is_err());
    assert!(d.conn.execute("UPDATE template_versions SET note='x'", []).is_err());
}

#[test]
fn the_companys_own_emails_are_named_numbered_and_guarded_while_a_rule_sends_them() {
    let (mut d, tech) = setup();
    let key = d.new_custom_template("Chase a late invoice", Some(tech), NOW).unwrap();
    assert_eq!(key, "mail.custom.1");
    assert!(d.new_custom_template("chase a LATE invoice", Some(tech), NOW).unwrap_err().contains("already"));
    assert!(d.new_custom_template("  ", Some(tech), NOW).is_err());
    let second = d.new_custom_template("Welcome", Some(tech), NOW).unwrap();
    assert_eq!(second, "mail.custom.2");
    d.save_template(&key, &mail("Late: {number}", "{greeting}\nInvoice {number} is {days_late} days late."), Some(tech), NOW + 1).unwrap();
    assert_eq!(d.custom_mail_template(1).unwrap().0, "Chase a late invoice");
    d.rename_custom_template(&key, "Chase", Some(tech), NOW + 2).unwrap();
    assert_eq!(d.template_title(&key).unwrap(), "Chase");
    // Reset keeps the name.
    d.reset_template(&key, Some(tech), NOW + 3).unwrap();
    assert_eq!(d.custom_mail_template(1).unwrap(), ("Chase".to_string(), default_mail(MailTemplateKind::Custom)));
    // A rule that sends it blocks its deletion.
    let rule = Rule { id: 0, name: "Chase late".into(), enabled: true, trigger: Trigger::InvoiceOverdue, board_id: None, position: 0, stop_after: false, conditions: vec![], actions: vec![AutoAction::SendEmail("1".into())] };
    let rid = d.save_automation(&rule, NOW).unwrap();
    assert!(d.delete_custom_template(&key, Some(tech), NOW + 4).unwrap_err().contains("Chase late"));
    d.delete_automation(rid).unwrap();
    d.delete_custom_template(&key, Some(tech), NOW + 5).unwrap();
    assert!(d.custom_mail_template(1).is_err());
    assert!(d.template_history(&key, 20).unwrap().iter().any(|v| v.note == "Deleted"), "history stays");
    // A number is never used again.
    assert_eq!(d.new_custom_template("Again", Some(tech), NOW + 6).unwrap(), "mail.custom.3");
    assert!(d.delete_custom_template("mail.invoice", Some(tech), NOW).unwrap_err().contains("own email"));
}

#[test]
fn managers_and_finance_get_the_templates_permissions_and_technicians_do_not() {
    let d = Desk::open_in_memory().unwrap();
    let granted = |role: Id, p: &str| -> bool { d.conn.query_row("SELECT COUNT(*) FROM role_grants WHERE role_id=?1 AND permission=?2 AND granted=1", params![role, p], |r| r.get::<_, i64>(0)).unwrap() > 0 };
    assert!(granted(2, "templates.view") && granted(2, "templates.edit"));
    assert!(granted(4, "templates.view") && !granted(4, "templates.edit"));
    assert!(!granted(3, "templates.view"));
}

#[test]
fn a_layout_59_file_upgrades_with_a_backup_and_prints_the_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..58] {
            step(&tx).unwrap();
        }
        tx.execute_batch(
            "INSERT INTO mail_settings(id) VALUES (1) ON CONFLICT DO NOTHING;
             INSERT INTO mail_log(kind, to_address, subject, body, state, next_try_at, created_at) VALUES ('survey','a@example.com','How did we do','body','sent',NULL,5);
             PRAGMA user_version=59;",
        )
        .unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout59-backup").exists());
    // The old log row is as it was, and now a credit note or automation email can be logged.
    let m = d.mail_log(10).unwrap();
    assert_eq!((m.len(), m[0].kind, m[0].credit_note_id), (1, MailKind::Survey, None));
    assert_eq!(d.mail_template(MailTemplateKind::Reply).unwrap(), default_mail(MailTemplateKind::Reply));
    assert_eq!(d.pdf_template(PdfKind::CreditNote).unwrap(), PdfTemplate::default());
    d.conn.execute("INSERT INTO mail_log(kind, to_address, subject, body, created_at) VALUES ('credit_note','a@example.com','s','b',1), ('automation','a@example.com','s','b',1)", []).unwrap();
    assert!(d.conn.execute("INSERT INTO mail_log(kind, to_address, subject, body, created_at) VALUES ('nonsense','a@example.com','s','b',1)", []).is_err());
    // Managers (role 2) were given the new area on upgrade only if the role exists in that file.
    let tech = d.add_tech("Avery").unwrap();
    d.save_template("mail.reply", &mail("[{reference}] {title}", "{message}"), Some(tech), NOW).unwrap();
    assert_eq!(d.template_history("mail.reply", 5).unwrap().len(), 1);
}
