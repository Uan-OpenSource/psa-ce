//! Outgoing email (#56): SMTP from the server, the send log, and the commands that send an
//! invoice, a reminder or a ticket reply. Sending runs on the server: a command queues the email
//! and tries it at once; a failure stays queued and the server's schedule (`Server::tick`) tries
//! it again (5 min, 30 min, 2 h), whether or not any desktop is open.

use super::*;
use lettre::message::{header::ContentType, Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::transport::smtp::client::{Tls, TlsParameters};
use lettre::{Address, Message, SmtpTransport, Transport};
use psa_store::NewMail;

/// One email out through the SMTP server. The error is a sentence for the send log.
pub(crate) fn smtp_send(s: &MailSettings, password: &str, m: &MailEntry, attachment: Option<(String, Vec<u8>)>) -> R<()> {
    let from_addr: Address = s.from_address.trim().parse().map_err(|_| format!("The from address {} is not an email address.", s.from_address))?;
    let to: Mailbox = m.to.trim().parse().map_err(|_| format!("{} is not an email address.", m.to))?;
    let from = Mailbox::new(if s.from_name.trim().is_empty() { None } else { Some(s.from_name.trim().to_string()) }, from_addr);
    let mut b = Message::builder().from(from).to(to).subject(m.subject.clone());
    if !s.reply_to.trim().is_empty() {
        b = b.reply_to(s.reply_to.trim().parse().map_err(|_| format!("The reply-to address {} is not an email address.", s.reply_to))?);
    }
    let msg = match attachment {
        Some((name, bytes)) => b.multipart(
            MultiPart::mixed()
                .singlepart(SinglePart::plain(m.body.clone()))
                .singlepart(Attachment::new(name).body(bytes, ContentType::parse("application/pdf").expect("a valid content type"))),
        ),
        None => b.header(ContentType::TEXT_PLAIN).body(m.body.clone()),
    }
    .map_err(|e| format!("The email could not be put together ({e})."))?;
    let host = s.host.trim().to_string();
    let tls = || TlsParameters::new(host.clone()).map_err(|e| format!("A secure connection to {host} could not be set up ({e})."));
    let mut t = SmtpTransport::builder_dangerous(host.clone()).port(s.port).timeout(Some(std::time::Duration::from_secs(20)));
    t = match s.security {
        MailSecurity::Plain => t,
        MailSecurity::StartTls => t.tls(Tls::Required(tls()?)),
        MailSecurity::Tls => t.tls(Tls::Wrapper(tls()?)),
    };
    if !s.username.trim().is_empty() {
        t = t.credentials(Credentials::new(s.username.trim().to_string(), password.to_string()));
    }
    t.build().send(&msg).map(|_| ()).map_err(|e| failure_sentence(s, &m.to, &e))
}

fn failure_sentence(s: &MailSettings, to: &str, e: &lettre::transport::smtp::Error) -> String {
    let at = format!("{}:{}", s.host.trim(), s.port);
    let said = e.to_string();
    if e.is_permanent() {
        let code = e.status().map(|c| c.to_string()).unwrap_or_default();
        if code.starts_with("535") || code.starts_with("530") {
            return format!("The mail server {at} refused the user name or password ({said}).");
        }
        return format!("The mail server {at} refused the email to {to} ({said}).");
    }
    if e.is_transient() {
        return format!("The mail server {at} asked to try later ({said}).");
    }
    if e.is_timeout() {
        return format!("The mail server {at} did not answer in time.");
    }
    if e.is_tls() {
        return format!("A secure connection to {at} could not be made; check the security setting ({said}).");
    }
    format!("The mail server {at} could not be reached ({said}).")
}

impl Server {
    /// The server's schedule, every half minute: the email whose time has come, and the
    /// recurring invoice runs (#52). Runs on its own thread from `Server::open`.
    pub fn start_schedule(self: &Arc<Self>) {
        let me = Arc::downgrade(self);
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(30));
            match me.upgrade() {
                Some(s) => s.tick(now()),
                None => return,
            }
        });
    }

    /// Everything due by `now` (tests call this with the time they want).
    pub fn tick(&self, now: Ts) {
        self.run_due(now);
        // Recurring tickets (#53) open on their day.
        self.open_recurring_tickets(now);
        // Contract renewal tickets (#35) a month before, the only place that opens them.
        self.open_renewal_tickets(now);
        // SLA escalations at 70/90/110% (#30).
        self.escalate(now);
        // Automations (#76): daily rules due, and anything queued by the work above.
        self.automations_tick(now);
        // Credit on account whose date has passed is written off, and credit about to expire
        // gets its one reminder (#83); both before everything queued is sent.
        self.credits_due(now);
        // Watchers get one digest per ticket for what was added since the last beat (#79).
        self.watchers_due(now);
        // Overdue reminders (#57) are queued, then sent with everything else due.
        self.remind_due(now);
        self.deliver_due(now);
        // Integrations (#70): every switched-on connector on its own interval (Level every 2
        // minutes, Action1 every hour, the support mailbox every 2 minutes by default), backing off
        // while one fails; and Level's webhook receiver on a team server when turned on.
        self.integrations_tick(now);
        self.level_hook_keep();
    }

    /// Sends queued email whose time has come. The desk is not held while talking to the mail
    /// server. Returns how many were sent.
    pub fn deliver_due(&self, now: Ts) -> usize {
        let due = match lk(&self.desk).due_mail(now) {
            Ok(d) => d,
            Err(_) => return 0,
        };
        due.iter().filter(|m| self.deliver(m.id, now).is_ok()).count()
    }

    /// One try at one queued email; the result goes in the log.
    pub(crate) fn deliver(&self, id: Id, now: Ts) -> R<()> {
        let (m, settings, password, attachment) = {
            let d = lk(&self.desk);
            let m = d.mail(id)?;
            if m.state != MailState::Queued {
                return Ok(());
            }
            let (settings, _) = d.mail_settings()?;
            let password = d.mail_password()?;
            let attachment = match (m.invoice_id, m.quote_version_id, m.credit_note_id) {
                // A credit note's email carries the credit note (#78).
                (_, _, Some(cn)) => Some(crate::credits::credit_note_pdf_bytes(&d, cn)?),
                (Some(inv), _, _) => Some(invoice_pdf_bytes(&d, inv)?),
                // A quote's email carries the version it sent (#41).
                (None, Some(v), _) => {
                    let (q, ver) = d.quote_version(v)?;
                    Some(crate::quotes::quote_pdf_bytes(&d, &q, &ver)?)
                }
                _ => None,
            };
            (m, settings, password, attachment)
        };
        let r = smtp_send(&settings, &password, &m, attachment);
        let mut d = lk(&self.desk);
        match r {
            Ok(()) => d.mail_sent(id, now),
            Err(why) => {
                d.mail_failed(id, &why, now)?;
                Err(why)
            }
        }
    }
}

/// The invoice's PDF as attached: (file name, bytes).
pub(crate) fn invoice_pdf_bytes(d: &Desk, invoice_id: Id) -> R<(String, Vec<u8>)> {
    let inv = d.invoice(invoice_id)?;
    let months = d.invoice_line_months(invoice_id)?;
    let sum = d.invoice_summary(invoice_id)?;
    let logo = d.logo()?.map(|(b, _)| b);
    // A card payment link (#43) goes under the payment instructions.
    let pay_line = d.payment_link(invoice_id)?.filter(|l| l.amount == sum.owed()).map(|l| crate::integrations::stripe::pay_line(&l.url));
    let bytes = psa_pdf::invoice_pdf_styled(&inv, &months, sum.paid, sum.credited, logo.as_deref(), &d.pdf_template(PdfKind::Invoice)?, pay_line.as_deref())?;
    Ok((psa_pdf::invoice_file_name(&inv).unwrap_or_else(|| "invoice.pdf".into()), bytes))
}

/// Queues an email and tries it at once: the sentence says what happened.
pub(crate) fn queue_and_send(s: &Ctx, m: NewMail) -> R<String> {
    let by = s.me()?;
    let t = now();
    let to = m.to.trim().to_string();
    let id = s.desk()?.queue_mail(&m, by, t)?;
    match s.srv.deliver(id, t) {
        Ok(()) => Ok(format!("Sent to {to}.")),
        Err(why) => {
            let e = s.desk()?.mail(id)?;
            Err(match e.next_try_at {
                Some(next) => format!("Not sent yet: {why} It will be tried again at {}.", short_local(next, t)),
                None => format!("Not sent: {why}"),
            })
        }
    }
}

// ------------------------------------------------------------ commands

#[derive(Serialize)]
pub(crate) struct MailSettingsView {
    settings: MailSettings,
    password_set: bool,
    securities: Vec<Choice<MailSecurity>>,
}

pub(crate) fn mail_settings(s: &Ctx) -> R<MailSettingsView> {
    let (settings, password_set) = s.desk()?.mail_settings()?;
    Ok(MailSettingsView {
        settings,
        password_set,
        securities: [MailSecurity::StartTls, MailSecurity::Tls, MailSecurity::Plain].iter().map(|k| Choice { key: *k, label: k.label() }).collect(),
    })
}

/// `password`: None keeps the one kept; "" clears it.
pub(crate) fn save_mail_settings(s: &Ctx, settings: MailSettings, password: Option<String>) -> R<()> {
    s.desk()?.set_mail_settings(&settings, password.as_deref())
}

pub(crate) fn send_test_mail(s: &Ctx, to: String) -> R<String> {
    let company = s.desk()?.company()?.name;
    queue_and_send(
        s,
        NewMail {
            kind: Some(MailKind::Test),
            to,
            subject: format!("Test email from {}", if company.is_empty() { "PSA" } else { &company }),
            body: "This is a test of the PSA's outgoing email settings. Nothing else to do.\n".into(),
            ..Default::default()
        },
    )
}

#[derive(Serialize)]
pub(crate) struct MailLogRow {
    entry: MailEntry,
    kind_label: &'static str,
    when: String,
    /// "Sent", "Waiting to try again at 14:35", "Failed after 4 tries".
    state_text: String,
}

pub(crate) fn mail_log(s: &Ctx) -> R<Vec<MailLogRow>> {
    let t = now();
    Ok(s
        .desk()?
        .mail_log(300)?
        .into_iter()
        .map(|m| MailLogRow {
            kind_label: m.kind.label(),
            when: short_local(m.sent_at.unwrap_or(m.created_at), t),
            state_text: match m.state {
                MailState::Sent => "Sent".into(),
                MailState::Queued => match m.next_try_at {
                    Some(n) if m.attempts > 0 => format!("Waiting to try again at {}", short_local(n, t)),
                    _ => "Waiting to send".into(),
                },
                MailState::Failed => format!("Failed after {} tries", m.attempts),
            },
            entry: m,
        })
        .collect())
}

/// Who an invoice email may go to: the client's contacts with an address.
#[derive(Serialize)]
pub(crate) struct Recipient {
    pub(crate) name: String,
    pub(crate) email: String,
}

pub(crate) fn invoice_recipients(s: &Ctx, invoice_id: Id) -> R<Vec<Recipient>> {
    let d = s.desk()?;
    let inv = d.invoice(invoice_id)?;
    Ok(d.contacts(inv.client_id)?.into_iter().filter(|c| validate_address(&c.email).is_ok()).map(|c| Recipient { name: c.name, email: c.email }).collect())
}

fn finalized(inv: &Invoice) -> R<()> {
    if inv.state != InvoiceState::Finalized {
        return Err("Finalize the invoice before emailing it; a draft can still change.".into());
    }
    Ok(())
}

pub(crate) fn email_invoice(s: &Ctx, invoice_id: Id, to: String) -> R<String> {
    // A card payment link for the open balance when Stripe is on (#43); the email goes either way.
    let link = if crate::integrations::stripe::ready(&s.srv) { crate::integrations::stripe::ensure_link(&s.srv, invoice_id, now()).ok() } else { None };
    let m = {
        let d = s.desk()?;
        let inv = d.invoice(invoice_id)?;
        finalized(&inv)?;
        let sum = d.invoice_summary(invoice_id)?;
        let company = d.company()?.name;
        let client = d.client(inv.client_id)?.name;
        let contact = d.contacts(inv.client_id)?.into_iter().find(|c| c.email.trim().eq_ignore_ascii_case(to.trim())).map(|c| c.name).unwrap_or_default();
        let due = inv.due_on.as_deref().map(fmt_date_text).unwrap_or_default();
        let pay_line = link.as_deref().map(crate::integrations::stripe::pay_line);
        let out = compose_invoice(&d.mail_template(MailTemplateKind::Invoice)?, &company, &client, inv.number.as_deref().unwrap_or(""), sum.total, &due, &contact, pay_line.as_deref());
        let (subject, body) = (out.subject, out.body);
        NewMail { kind: Some(MailKind::Invoice), to, subject, body, invoice_id: Some(invoice_id), ticket_id: None, quote_version_id: None, credit_note_id: None }
    };
    queue_and_send(s, m)
}

pub(crate) fn email_reminder(s: &Ctx, invoice_id: Id, to: String) -> R<String> {
    let m = {
        let d = s.desk()?;
        let inv = d.invoice(invoice_id)?;
        finalized(&inv)?;
        let sum = d.invoice_summary(invoice_id)?;
        let balance = sum.owed();
        if balance <= 0 {
            return Err("This invoice is paid; there is nothing to remind about.".into());
        }
        let company = d.company()?.name;
        let due = inv.due_on.clone().unwrap_or_default();
        let overdue = !due.is_empty() && due < d.today(now())?.format("%Y-%m-%d").to_string();
        let client = d.client(inv.client_id)?.name;
        let out = compose_reminder(&d.mail_template(MailTemplateKind::Reminder)?, &company, &client, inv.number.as_deref().unwrap_or(""), balance, &fmt_date_text(&due), overdue);
        let (subject, body) = (out.subject, out.body);
        NewMail { kind: Some(MailKind::Reminder), to, subject, body, invoice_id: Some(invoice_id), ticket_id: None, quote_version_id: None, credit_note_id: None }
    };
    queue_and_send(s, m)
}

/// The ticket reply email for a public update (#49 composer): to the ticket's contact.
pub(crate) fn email_reply(s: &Ctx, ticket_id: Id, body: &str) -> R<String> {
    let m = {
        let d = s.desk()?;
        let t = d.ticket(ticket_id)?;
        let contact = t.contact_id.and_then(|c| d.contacts(t.client_id).ok()?.into_iter().find(|x| x.id == c));
        let to = match contact {
            Some(c) if validate_address(&c.email).is_ok() => c.email,
            _ => return Err("The update was added, but the ticket has no contact with an email address to send it to.".into()),
        };
        let company = d.company()?.name;
        let by = s.me()?.and_then(|id| d.techs().ok()?.into_iter().find(|x| x.id == id).map(|x| x.name)).unwrap_or_default();
        let out = compose_reply(&d.mail_template(MailTemplateKind::Reply)?, &company, &d.reference(t.number), &t.title, body, &by);
        let (subject, body) = (out.subject, out.body);
        NewMail { kind: Some(MailKind::Reply), to, subject, body, invoice_id: None, ticket_id: Some(ticket_id), quote_version_id: None, credit_note_id: None }
    };
    queue_and_send(s, m)
}

/// "2027-01-13" as "Jan 13, 2027".
fn fmt_date_text(s: &str) -> String {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").map(|d| d.format("%b %-d, %Y").to_string()).unwrap_or_else(|_| s.to_string())
}

/// Satisfaction surveys (#42): on or off, the throttle and the low-score line.
pub(crate) fn survey_settings(s: &Ctx) -> R<SurveySettings> {
    s.desk()?.survey_settings()
}

pub(crate) fn set_survey_settings(s: &Ctx, settings: SurveySettings) -> R<()> {
    s.desk()?.set_survey_settings(&settings)
}

/// The credit note's email: the template's words, the credit note's PDF attached (#78).
pub(crate) fn email_credit_note(s: &Ctx, credit_note_id: Id, to: String) -> R<String> {
    let m = {
        let d = s.desk()?;
        let cn = d.credit_note(credit_note_id)?;
        let inv = d.invoice(cn.invoice_id)?;
        let company = d.company()?.name;
        let client = d.client(cn.client_id)?.name;
        let contact = d.contacts(cn.client_id)?.into_iter().find(|c| c.email.trim().eq_ignore_ascii_case(to.trim())).map(|c| c.name).unwrap_or_default();
        let out = compose_credit_note(&d.mail_template(MailTemplateKind::CreditNote)?, &company, &client, &contact, &cn.number, cn.amount, inv.number.as_deref().unwrap_or(""), &cn.reason, &fmt_date_text(&cn.issued_on));
        NewMail { kind: Some(MailKind::CreditNote), to, subject: out.subject, body: out.body, invoice_id: None, ticket_id: None, quote_version_id: None, credit_note_id: Some(credit_note_id) }
    };
    queue_and_send(s, m)
}
