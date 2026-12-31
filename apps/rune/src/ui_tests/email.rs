//! Email from the Invoices and Quotes screens, to a stand-in mail server on this computer. No real
//! server is ever set: the sample data has none, and the one typed here is 127.0.0.1.

use super::Ui;
use super::shared::{first_key, shows_key};
use psa_standin::smtp::StubSmtp;
use std::sync::atomic::Ordering;

/// Sends the app's email to the stand-in, through Settings > Email.
fn mail_to(ui: &mut Ui, smtp: &StubSmtp) {
    ui.settings("email");
    ui.retype("mail-host", "127.0.0.1");
    ui.retype("mail-port", &smtp.port.to_string());
    // StartTls, Tls, Plain.
    ui.choose("security", 2);
    ui.retype("mail-from", "billing@example.com");
    ui.click("save-mail");
    let got = ui.rows("SELECT host FROM mail_settings");
    assert!(got == [["127.0.0.1"]], "the stand-in was not set as the mail server");
}

/// The newest entry of the send log: (kind, to, state).
fn logged(ui: &Ui) -> Vec<String> {
    ui.rows("SELECT kind, to_address, state FROM mail_log ORDER BY id DESC LIMIT 1").into_iter().next().unwrap_or_default()
}

#[test]
fn an_invoice_a_reminder_and_a_credit_note_are_emailed() {
    let smtp = StubSmtp::start();
    let mut ui = Ui::start("avery");
    mail_to(&mut ui, &smtp);
    ui.click("nav-Invoices");
    ui.click("figure-open");

    let offered = ui.element("to-invoice").and_then(|e| e.text).unwrap_or_default();
    ui.check("a contact's address is offered", offered.ends_with("example.com"), &offered);

    ui.retype("to-invoice", "ap@client.example.com");
    ui.click("email-invoice");
    let msg = smtp.last();
    ui.check("Email invoice sends the invoice with its PDF", smtp.count() == 1 && msg.contains("To: ap@client.example.com") && msg.contains("Subject: Invoice") && msg.contains("application/pdf"), msg.lines().take(12).collect::<Vec<_>>());
    ui.check("and says so", ui.shows("Sent to ap@client.example.com."), "note");

    ui.click("email-reminder");
    let got = logged(&ui);
    ui.check("Send reminder sends one", smtp.count() == 2 && got == ["reminder", "ap@client.example.com", "sent"], &got);

    ui.retype("cn-amount", "5.00");
    ui.retype("cn-reason", "goodwill");
    ui.click("issue-note");
    let send = first_key(&ui, "cn-email-");
    ui.click(&send);
    let got = logged(&ui);
    ui.check("the credit note's Email sends it with its PDF", smtp.count() == 3 && got == ["credit_note", "ap@client.example.com", "sent"] && smtp.last().contains("application/pdf"), &got);

    // Picking a contact fills the box.
    ui.retype("to-invoice", "");
    ui.press(rune::Key::Backspace);
    ui.click("email-invoice");
    ui.check("an empty box sends nothing", smtp.count() == 3 && ui.refused(), smtp.count());
    ui.choose("who-invoice", 0);
    let picked = ui.element("to-invoice").and_then(|e| e.text).unwrap_or_default();
    ui.check("picking a contact fills the box", picked == offered, &picked);

    // A refusal by the mail server is shown, and the mail waits in the log.
    smtp.refuse.store(true, Ordering::SeqCst);
    ui.click("email-invoice");
    let got = logged(&ui);
    ui.check("a refused address is said and kept to try again", ui.refused() && got[2] == "queued" && smtp.count() == 3, &got);
    ui.finish();
}

#[test]
fn a_quote_is_emailed() {
    let smtp = StubSmtp::start();
    let mut ui = Ui::start("avery");
    mail_to(&mut ui, &smtp);
    ui.click("nav-Quotes");
    ui.click("new-quote");
    ui.type_text("mailed quote");
    ui.click("pick-qt-item-0");
    ui.click("opt-0");
    ui.click("qt-save");

    ui.retype("to-quote", "");
    ui.press(rune::Key::Backspace);
    ui.click("qt-email");
    let state = "SELECT v.state FROM quote_versions v JOIN quotes q ON q.id = v.quote_id WHERE q.title = 'mailed quote'";
    let now = ui.rows(state);
    ui.check("with no address nothing is sent or marked", smtp.count() == 0 && now == [["draft"]], &now);

    ui.retype("to-quote", "buyer@client.example.com");
    ui.click("qt-email");
    let now = ui.rows(state);
    let msg = smtp.last();
    ui.check("Email the quote sends it with its PDF and marks it sent", smtp.count() == 1 && msg.contains("To: buyer@client.example.com") && msg.contains("application/pdf") && now == [["sent"]], &now);
    ui.click("qt-email");
    ui.check("a sent quote can be emailed again", smtp.count() == 2 && !shows_key(&ui, "qt-mark-sent"), smtp.count());
    ui.finish();
}
