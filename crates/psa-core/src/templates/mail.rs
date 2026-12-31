//! Email templates (#78): the kinds, their placeholders, the default text of each (exactly what
//! the fixed code sent before templates existed) and the functions that fill them.

use super::engine::*;
use crate::billing::{fmt_money, Cents};
use serde::{Deserialize, Serialize};

/// The emails the PSA sends from a template. `Custom` stands for the company's own templates
/// that automations send (#76/#92); each has its own number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MailTemplateKind {
    Invoice,
    Quote,
    CreditNote,
    Reminder,
    Reply,
    Survey,
    Escalation,
    CreditExpiry,
    TicketWatch,
    Custom,
}

impl MailTemplateKind {
    pub const SYSTEM: [MailTemplateKind; 9] = [MailTemplateKind::Invoice, MailTemplateKind::Quote, MailTemplateKind::CreditNote, MailTemplateKind::Reminder, MailTemplateKind::Reply, MailTemplateKind::Survey, MailTemplateKind::Escalation, MailTemplateKind::CreditExpiry, MailTemplateKind::TicketWatch];
    pub fn key(self) -> &'static str {
        match self {
            MailTemplateKind::Invoice => "invoice",
            MailTemplateKind::Quote => "quote",
            MailTemplateKind::CreditNote => "credit_note",
            MailTemplateKind::Reminder => "reminder",
            MailTemplateKind::Reply => "reply",
            MailTemplateKind::Survey => "survey",
            MailTemplateKind::Escalation => "escalation",
            MailTemplateKind::CreditExpiry => "credit_expiry",
            MailTemplateKind::TicketWatch => "ticket_watch",
            MailTemplateKind::Custom => "custom",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            MailTemplateKind::Invoice => "Invoice email",
            MailTemplateKind::Quote => "Quote email",
            MailTemplateKind::CreditNote => "Credit note email",
            MailTemplateKind::Reminder => "Payment reminder email",
            MailTemplateKind::Reply => "Ticket reply email",
            MailTemplateKind::Survey => "Survey email",
            MailTemplateKind::Escalation => "SLA escalation email",
            MailTemplateKind::CreditExpiry => "Credit expiry reminder email",
            MailTemplateKind::TicketWatch => "Ticket watcher email",
            MailTemplateKind::Custom => "Automation email",
        }
    }
    pub fn about(self) -> &'static str {
        match self {
            MailTemplateKind::Invoice => "Sent with the invoice PDF: by Email invoice and by a recurring plan that emails.",
            MailTemplateKind::Quote => "Sent with the quote PDF when a quote is sent.",
            MailTemplateKind::CreditNote => "Sent with the credit note PDF.",
            MailTemplateKind::Reminder => "A reminder for an invoice not paid in full: by hand and by the server's payment reminders.",
            MailTemplateKind::Reply => "A public reply on a ticket, emailed to its contact. The reference stays in the subject so answers find the ticket.",
            MailTemplateKind::Survey => "Asked once a ticket is resolved. The score links must stay in the body.",
            MailTemplateKind::Escalation => "To a board's manager when a ticket's SLA clock reaches 70, 90 and 110 percent.",
            MailTemplateKind::TicketWatch => "To each person watching a ticket: one email per ticket listing what was added since the last one. Not sent to the person who made the update.",
            MailTemplateKind::CreditExpiry => "One reminder to the client some days before credit on account expires (Settings > Credits).",
            MailTemplateKind::Custom => "Sent by an automation's \"Send email from a template\" action.",
        }
    }
}

/// An email's subject and body, with placeholders.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MailTemplate {
    pub subject: String,
    pub body: String,
}

/// A rendered email and the placeholders that had no value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailRendered {
    pub subject: String,
    pub body: String,
    pub missing: Vec<String>,
}

pub const SUBJECT_MAX: usize = 200;
pub const BODY_MAX: usize = 20_000;

const COMPANY: Placeholder = ph("company", "Your company's name", "Example IT");
const CLIENT: Placeholder = ph("client", "The client's name", "Acme");
const GREETING: Placeholder = ph("greeting", "\"Hello <name>,\" with the person's name, or the client's when there is none", "Hello Pat Doe,");

static INVOICE: &[Placeholder] = &[
    COMPANY,
    CLIENT,
    ph_opt("contact", "The contact it goes to (empty when sent to an address that is no contact)", "Pat Doe"),
    GREETING,
    ph("number", "The invoice number", "INV-00042"),
    ph("total", "The invoice total", "$1,234.56"),
    ph("due_date", "The due date", "Jan 13, 2027"),
    ph_opt("pay_block", "The card payment line with a blank line before it; empty when no card payment link", "\n\nPay by card: https://pay.example.com/abc"),
];

static QUOTE: &[Placeholder] = &[
    ph("company", "Your company's name (\"us\" when none is set)", "Example IT"),
    ph_opt("contact", "The contact's first name", "Pat"),
    ph("greeting", "\"Hello <first name>,\" or \"Hello,\"", "Hello Pat,"),
    ph("reference", "The quote's reference", "Q-00007 v2"),
    ph("title", "The quote's subject", "Front desk refresh"),
    ph("valid_until", "The date the quote stops being valid", "Jan 13, 2027"),
    ph_opt("sums", "What it comes to, with a leading colon (one-off and monthly, with tax)", ": one-off $1,000.00 (with tax $100.00)"),
];

static CREDIT_NOTE: &[Placeholder] = &[
    COMPANY,
    CLIENT,
    ph_opt("contact", "The contact it goes to", "Pat Doe"),
    GREETING,
    ph("number", "The credit note number", "CN-00003"),
    ph("amount", "The amount credited", "$50.00"),
    ph("invoice_number", "The invoice it credits", "INV-00042"),
    ph("reason", "The reason given", "Billed twice"),
    ph("date", "The date issued", "Dec 14, 2026"),
];

static CREDIT_EXPIRY: &[Placeholder] = &[
    COMPANY,
    CLIENT,
    ph_opt("contact", "The contact it goes to", "Pat Doe"),
    GREETING,
    ph("amount", "What is left of the credit", "$50.00"),
    ph("expires", "The last day the credit can be used", "Dec 31, 2026"),
    ph("days_left", "Days until then", "14"),
    ph("reference", "The credit note or payment it came from", "CN-00003"),
];

static TICKET_WATCH: &[Placeholder] = &[
    COMPANY,
    ph("tech", "The watcher's name", "Pat Doe"),
    ph("reference", "The ticket's reference", "T-000123"),
    ph("title", "The ticket's title", "Printer is jammed"),
    CLIENT,
    ph("count", "How many updates", "2"),
    ph("updates", "One line per update", "- Avery added an internal note: Checked the tray"),
];

static REMINDER: &[Placeholder] = &[
    COMPANY,
    CLIENT,
    ph("number", "The invoice number", "INV-00042"),
    ph("balance", "What is still owed", "$50.00"),
    ph("due_date", "The due date", "Jan 13, 2027"),
    ph("due_phrase", "\"was due <date>\" or \"is due <date>\"", "was due Jan 13, 2027"),
];

static REPLY: &[Placeholder] = &[
    COMPANY,
    ph("reference", "The ticket's reference", "T-000123"),
    ph("title", "The ticket's title", "Printer jam"),
    ph("message", "The reply as typed", "Fixed it."),
    ph_opt("agent", "The person who replied", "Robin Tech"),
    ph("signature", "The person's name and the company, or the company alone", "Robin Tech\nExample IT"),
];

static SURVEY: &[Placeholder] = &[
    ph("company", "Your company's name (\"us\" when none is set)", "Example IT"),
    ph_opt("contact", "The contact's first name", "Pat"),
    ph("greeting", "\"Hello <first name>,\" or \"Hello,\"", "Hello Pat,"),
    ph("reference", "The ticket's reference", "T-004821"),
    ph("title", "The ticket's title", "Printer offline"),
    ph("score_links", "The five score links, one per line (keep this in the body)", "5 - Excellent: mailto:..."),
];

static ESCALATION: &[Placeholder] = &[
    ph("reference", "The ticket's reference", "T-000123"),
    ph("title", "The ticket's title", "Printer jam"),
    ph("clock", "Which target: response or resolution", "response"),
    ph("percent", "The level reached", "70"),
    ph("used_percent", "How much of the target is used", "74"),
    ph("used_minutes", "Business minutes used", "133"),
    ph("target_minutes", "Business minutes in the target", "180"),
    ph("level", "1, 2 or 3", "1"),
];

static CUSTOM: &[Placeholder] = &[
    ph("company", "Your company's name", "Example IT"),
    ph("client", "The client's name", "Acme"),
    ph_opt("contact", "The contact's name", "Pat Doe"),
    ph("greeting", "\"Hello <first name>,\" or \"Hello,\"", "Hello Pat,"),
    ph("reference", "The ticket's reference (ticket rules)", "T-000123"),
    ph("title", "The ticket's title (ticket rules)", "Printer jam"),
    ph("status", "The ticket's status (ticket rules)", "Open"),
    ph("priority", "The ticket's priority (ticket rules)", "High"),
    ph_opt("assignee", "Who the ticket is assigned to (ticket rules)", "Robin Tech"),
    ph("number", "The invoice number (invoice rules)", "INV-00042"),
    ph("balance", "What the invoice still owes (invoice rules)", "$50.00"),
    ph("due_date", "The invoice's due date (invoice rules)", "Jan 13, 2027"),
    ph("days_late", "Days past the due date (invoice rules)", "12"),
];

pub fn mail_placeholders(kind: MailTemplateKind) -> &'static [Placeholder] {
    match kind {
        MailTemplateKind::Invoice => INVOICE,
        MailTemplateKind::Quote => QUOTE,
        MailTemplateKind::CreditNote => CREDIT_NOTE,
        MailTemplateKind::Reminder => REMINDER,
        MailTemplateKind::Reply => REPLY,
        MailTemplateKind::Survey => SURVEY,
        MailTemplateKind::Escalation => ESCALATION,
        MailTemplateKind::CreditExpiry => CREDIT_EXPIRY,
        MailTemplateKind::TicketWatch => TICKET_WATCH,
        MailTemplateKind::Custom => CUSTOM,
    }
}

/// What each email said before templates existed.
pub fn default_mail(kind: MailTemplateKind) -> MailTemplate {
    let (s, b) = match kind {
        MailTemplateKind::Invoice => ("Invoice {number} from {company}", "{greeting}\n\nPlease find invoice {number} for {total} attached, due {due_date}.{pay_block}\n\nThank you,\n{company}\n"),
        MailTemplateKind::Quote => ("Quote {reference} from {company}: {title}", "{greeting}\n\nPlease find our quote {reference} for {title} attached{sums}.\nIt is valid until {valid_until}. To accept it, reply to this email or call us quoting {reference}.\n\nThank you,\n{company}\n"),
        MailTemplateKind::CreditNote => ("Credit note {number} from {company}", "{greeting}\n\nPlease find credit note {number} for {amount} attached. It credits invoice {invoice_number}: {reason}.\n\nThank you,\n{company}\n"),
        MailTemplateKind::Reminder => ("Reminder: invoice {number} from {company}", "Hello,\n\nA friendly reminder that invoice {number} {due_phrase}; {balance} is still open. A copy is attached.\n\nIf you have already paid, thank you, and please ignore this email.\n\n{company}\n"),
        MailTemplateKind::Reply => ("[{reference}] {title}", "{message}\n\n{signature}\n"),
        MailTemplateKind::Survey => (
            "How did we do on {reference}?",
            "{greeting}\n\nWe have resolved {reference}: {title}.\nHow did we do? Click one score below; it opens an email to us, which you can send as it is or with a comment.\n\n{score_links}\nOr reply to this email with the subject \"Rating N [{reference}]\", N from 1 (very poor) to 5 (excellent).\n\nThank you,\n{company}\n",
        ),
        MailTemplateKind::Escalation => ("SLA {percent}%: {reference} {title} ({clock} target)", "{reference} {title} has used {used_percent}% of its {clock} target ({used_minutes} of {target_minutes} business minutes).\n\nLevel {level} of 3 (70%, 90%, 110%)."),
        MailTemplateKind::CreditExpiry => ("Your credit with {company} expires {expires}", "{greeting}\n\nYou have {amount} of credit with {company} (from {reference}) that can be used until {expires}, {days_left} days from now. After that day it expires and can no longer be applied to an invoice.\n\nThank you,\n{company}\n"),
        MailTemplateKind::TicketWatch => ("{reference} {title}: {count} update(s)", "{tech},\n\nYou are watching {reference} {title} ({client}). Since the last email:\n\n{updates}\n\nOpen the ticket in {company}'s PSA to see everything."),
        MailTemplateKind::Custom => ("A message from {company}", "{greeting}\n\n(Write your message here.)\n\nThank you,\n{company}\n"),
    };
    MailTemplate { subject: s.into(), body: b.into() }
}

/// Whether a template may be saved: right size, well formed, only its own placeholders.
pub fn validate_mail(kind: MailTemplateKind, t: &MailTemplate) -> Result<(), String> {
    let allowed = mail_placeholders(kind);
    if t.subject.trim().is_empty() {
        return Err("The subject cannot be empty.".into());
    }
    if t.subject.contains('\n') || t.subject.contains('\r') {
        return Err("The subject is one line.".into());
    }
    if t.subject.chars().count() > SUBJECT_MAX {
        return Err(format!("The subject is at most {SUBJECT_MAX} characters."));
    }
    if t.body.trim().is_empty() {
        return Err("The body cannot be empty.".into());
    }
    if t.body.chars().count() > BODY_MAX {
        return Err(format!("The body is at most {BODY_MAX} characters."));
    }
    check_text(&t.subject, allowed, "The subject")?;
    check_text(&t.body, allowed, "The body")?;
    if kind == MailTemplateKind::Survey && !used_in(&t.body).iter().any(|n| n == "score_links") {
        return Err("The body: the survey email needs {score_links}, or nobody can answer it.".into());
    }
    Ok(())
}

/// Fills a template. `pay_block`, when the values carry a card payment line the body did not
/// place, goes at the end so the link is never lost to an edit.
pub fn render_mail(kind: MailTemplateKind, t: &MailTemplate, v: &Values) -> MailRendered {
    let allowed = mail_placeholders(kind);
    let s = render_text(&t.subject, v, allowed);
    let mut b = render_text(&t.body, v, allowed);
    if kind == MailTemplateKind::Invoice {
        if let Some(block) = v.get("pay_block").filter(|x| !x.is_empty()) {
            if !used_in(&t.body).iter().any(|n| n == "pay_block") {
                b.text = format!("{}{block}\n", b.text.trim_end());
            }
        }
    }
    let mut missing = s.missing;
    for m in b.missing {
        if !missing.contains(&m) {
            missing.push(m);
        }
    }
    MailRendered { subject: s.text, body: b.text, missing }
}

/// Example values for the preview: every placeholder with its documented example.
pub fn sample_values(kind: MailTemplateKind) -> Values {
    let mut v = Values::new();
    for p in mail_placeholders(kind) {
        v.set(p.name, p.example);
    }
    if kind == MailTemplateKind::Survey {
        v.set("score_links", crate::survey_score_links("help@example.com", "T-004821"));
    }
    v
}

// ------------------------------------------------------------ the values each email is made of

fn hello_full(contact: &str, client: &str) -> String {
    if contact.trim().is_empty() {
        format!("Hello {client},")
    } else {
        format!("Hello {},", contact.trim())
    }
}

fn hello_first(contact: &str) -> String {
    match contact.split_whitespace().next() {
        Some(first) => format!("Hello {first},"),
        None => "Hello,".to_string(),
    }
}

fn or_us(company: &str) -> String {
    if company.trim().is_empty() { "us".into() } else { company.trim().to_string() }
}

/// The invoice email's values. `pay_line` is the card payment line, when there is a link.
pub fn invoice_values(company: &str, client: &str, number: &str, total: Cents, due: &str, contact: &str, pay_line: Option<&str>) -> Values {
    Values::new()
        .with("company", company)
        .with("client", client)
        .with("contact", contact.trim())
        .with("greeting", hello_full(contact, client))
        .with("number", number)
        .with("total", fmt_money(total))
        .with("due_date", due)
        .with("pay_block", pay_line.map(|l| format!("\n\n{l}")).unwrap_or_default())
}

pub fn credit_note_values(company: &str, client: &str, contact: &str, number: &str, amount: Cents, invoice_number: &str, reason: &str, date: &str) -> Values {
    Values::new()
        .with("company", company)
        .with("client", client)
        .with("contact", contact.trim())
        .with("greeting", hello_full(contact, client))
        .with("number", number)
        .with("amount", fmt_money(amount))
        .with("invoice_number", invoice_number)
        .with("reason", reason.trim().trim_end_matches('.'))
        .with("date", date)
}

pub fn credit_expiry_values(company: &str, client: &str, contact: &str, amount: Cents, expires: &str, days_left: i64, reference: &str) -> Values {
    Values::new()
        .with("company", company)
        .with("client", client)
        .with("contact", contact.trim())
        .with("greeting", hello_full(contact, client))
        .with("amount", fmt_money(amount))
        .with("expires", expires)
        .with("days_left", days_left.to_string())
        .with("reference", reference)
}

pub fn ticket_watch_values(company: &str, tech: &str, reference: &str, title: &str, client: &str, count: usize, updates: &str) -> Values {
    Values::new()
        .with("company", company)
        .with("tech", tech)
        .with("reference", reference)
        .with("title", title)
        .with("client", client)
        .with("count", count.to_string())
        .with("updates", updates)
}

pub fn reminder_values(company: &str, client: &str, number: &str, balance: Cents, due: &str, overdue: bool) -> Values {
    Values::new()
        .with("company", company)
        .with("client", client)
        .with("number", number)
        .with("balance", fmt_money(balance))
        .with("due_date", due)
        .with("due_phrase", if overdue { format!("was due {due}") } else { format!("is due {due}") })
}

pub fn reply_values(company: &str, reference: &str, title: &str, message: &str, by: &str) -> Values {
    let sign = if by.trim().is_empty() { company.to_string() } else { format!("{}\n{company}", by.trim()) };
    Values::new().with("company", company).with("reference", reference).with("title", title).with("message", message.trim()).with("agent", by.trim()).with("signature", sign)
}

pub fn survey_values(company: &str, contact: &str, reference: &str, title: &str, reply_to: &str) -> Values {
    Values::new()
        .with("company", or_us(company))
        .with("contact", contact.split_whitespace().next().unwrap_or(""))
        .with("greeting", hello_first(contact))
        .with("reference", reference)
        .with("title", title)
        .with("score_links", crate::survey_score_links(reply_to, reference))
}

pub fn quote_values(company: &str, reference: &str, title: &str, t: &crate::QuoteTotals, valid_until: &str, contact: &str) -> Values {
    let mut sums = vec![];
    if t.one_off > 0 {
        sums.push(format!("one-off {} (with tax {})", fmt_money(t.one_off + t.one_off_tax), fmt_money(t.one_off_tax)));
    }
    if t.monthly > 0 {
        sums.push(format!("then {} a month (with tax {})", fmt_money(t.monthly + t.monthly_tax), fmt_money(t.monthly_tax)));
    }
    Values::new()
        .with("company", or_us(company))
        .with("contact", contact.split_whitespace().next().unwrap_or(""))
        .with("greeting", if contact.trim().is_empty() { "Hello,".to_string() } else { format!("Hello {},", contact.trim().split_whitespace().next().unwrap_or("")) })
        .with("reference", reference)
        .with("title", title)
        .with("valid_until", valid_until)
        .with("sums", if sums.is_empty() { String::new() } else { format!(": {}", sums.join(", ")) })
}

#[allow(clippy::too_many_arguments)]
pub fn escalation_values(reference: &str, title: &str, clock: &str, percent: i64, used_percent: i64, used_min: i64, target_min: i64, level: i64) -> Values {
    Values::new()
        .with("reference", reference)
        .with("title", title)
        .with("clock", clock)
        .with("percent", percent.to_string())
        .with("used_percent", used_percent.to_string())
        .with("used_minutes", used_min.to_string())
        .with("target_minutes", target_min.to_string())
        .with("level", level.to_string())
}

/// Facts an automation email may use. What does not apply is left out (it prints empty).
#[derive(Debug, Clone, Default)]
pub struct CustomFacts {
    pub company: String,
    pub client: String,
    pub contact: String,
    pub reference: String,
    pub title: String,
    pub status: String,
    pub priority: String,
    pub assignee: String,
    pub number: String,
    pub balance: String,
    pub due_date: String,
    pub days_late: String,
}

pub fn custom_values(f: &CustomFacts) -> Values {
    Values::new()
        .with("company", f.company.as_str())
        .with("client", f.client.as_str())
        .with("contact", f.contact.as_str())
        .with("greeting", hello_first(&f.contact))
        .with("reference", f.reference.as_str())
        .with("title", f.title.as_str())
        .with("status", f.status.as_str())
        .with("priority", f.priority.as_str())
        .with("assignee", f.assignee.as_str())
        .with("number", f.number.as_str())
        .with("balance", f.balance.as_str())
        .with("due_date", f.due_date.as_str())
        .with("days_late", f.days_late.as_str())
}

// ------------------------------------------------------------ the emails, composed

#[allow(clippy::too_many_arguments)]
pub fn compose_invoice(t: &MailTemplate, company: &str, client: &str, number: &str, total: Cents, due: &str, contact: &str, pay_line: Option<&str>) -> MailRendered {
    render_mail(MailTemplateKind::Invoice, t, &invoice_values(company, client, number, total, due, contact, pay_line))
}

#[allow(clippy::too_many_arguments)]
pub fn compose_credit_note(t: &MailTemplate, company: &str, client: &str, contact: &str, number: &str, amount: Cents, invoice_number: &str, reason: &str, date: &str) -> MailRendered {
    render_mail(MailTemplateKind::CreditNote, t, &credit_note_values(company, client, contact, number, amount, invoice_number, reason, date))
}

pub fn compose_credit_expiry(t: &MailTemplate, company: &str, client: &str, contact: &str, amount: Cents, expires: &str, days_left: i64, reference: &str) -> MailRendered {
    render_mail(MailTemplateKind::CreditExpiry, t, &credit_expiry_values(company, client, contact, amount, expires, days_left, reference))
}

pub fn compose_ticket_watch(t: &MailTemplate, company: &str, tech: &str, reference: &str, title: &str, client: &str, count: usize, updates: &str) -> MailRendered {
    render_mail(MailTemplateKind::TicketWatch, t, &ticket_watch_values(company, tech, reference, title, client, count, updates))
}

pub fn compose_reminder(t: &MailTemplate, company: &str, client: &str, number: &str, balance: Cents, due: &str, overdue: bool) -> MailRendered {
    render_mail(MailTemplateKind::Reminder, t, &reminder_values(company, client, number, balance, due, overdue))
}

pub fn compose_reply(t: &MailTemplate, company: &str, reference: &str, title: &str, message: &str, by: &str) -> MailRendered {
    render_mail(MailTemplateKind::Reply, t, &reply_values(company, reference, title, message, by))
}

pub fn compose_survey(t: &MailTemplate, company: &str, contact: &str, reference: &str, title: &str, reply_to: &str) -> MailRendered {
    render_mail(MailTemplateKind::Survey, t, &survey_values(company, contact, reference, title, reply_to))
}

pub fn compose_quote(t: &MailTemplate, company: &str, reference: &str, title: &str, totals: &crate::QuoteTotals, valid_until: &str, contact: &str) -> MailRendered {
    render_mail(MailTemplateKind::Quote, t, &quote_values(company, reference, title, totals, valid_until, contact))
}
