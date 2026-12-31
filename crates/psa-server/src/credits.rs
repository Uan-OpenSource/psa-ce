//! Credits (#34): credit notes on an invoice, credit on account on the client page, applying it,
//! and the credit note numbering setting.

use super::*;

#[derive(Serialize)]
pub(crate) struct CreditNoteView {
    note: CreditNote,
    date: String,
    amount: String,
    /// "Settled $35.00 of the invoice; $15.00 to credit on account."
    effect: String,
}

#[derive(Serialize)]
pub(crate) struct InvoiceCreditsView {
    notes: Vec<CreditNoteView>,
    /// What can still be credited on this invoice ("$85.00"), and as typed ("85.00", "" for none).
    creditable: String,
    creditable_input: String,
    /// The client's credit on account and what of it this invoice can take now ("" for none).
    balance: String,
    apply_input: String,
    /// The number the next credit note takes.
    next_number: String,
    /// The date credit a note makes would expire on by the company's default ("" for none).
    default_expiry: String,
}

fn note_view(n: CreditNote) -> CreditNoteView {
    let rest = n.amount - n.to_invoice;
    let effect = match (n.to_invoice, rest) {
        (_, 0) => "Settled the invoice.".to_string(),
        (0, r) => format!("All {} to credit on account.", fmt_money(r)),
        (s, r) => format!("Settled {} of the invoice; {} to credit on account.", fmt_money(s), fmt_money(r)),
    };
    CreditNoteView { date: parse_date(&n.issued_on).map(fmt_date_short).unwrap_or_default(), amount: fmt_money(n.amount), effect, note: n }
}

pub(crate) fn invoice_credits(s: &Ctx, invoice_id: Id) -> R<InvoiceCreditsView> {
    let d = s.desk()?;
    let sum = d.invoice_summary(invoice_id)?;
    let notes = d.credit_notes(invoice_id)?;
    let left = if sum.state == InvoiceState::Finalized { (sum.total - notes.iter().map(|n| n.amount).sum::<Cents>()).max(0) } else { 0 };
    let balance = d.credit_available(sum.client_id, now())?;
    let can_apply = balance.min(sum.owed());
    let today = date_text(d.today(now())?);
    let default_expiry = default_credit_expiry(&today, d.credit_expiry_settings()?.expire_days).unwrap_or_default();
    Ok(InvoiceCreditsView {
        notes: notes.into_iter().map(note_view).collect(),
        creditable: fmt_money(left),
        creditable_input: if left > 0 { money_input(left) } else { String::new() },
        balance: fmt_money(balance),
        apply_input: if can_apply > 0 { money_input(can_apply) } else { String::new() },
        next_number: d.credit_numbering()?.next_ref(),
        default_expiry,
    })
}

pub(crate) fn issue_credit_note(s: &Ctx, invoice_id: Id, amount: String, reason: String, expires_on: Option<String>) -> R<String> {
    let amount = parse_money(&amount).map_err(|x| format!("Amount: {x}"))?;
    let by = s.user_id()?;
    // An empty box takes the company's default (Settings > Credits).
    let expires_on = expires_on.map(|x| x.trim().to_string()).filter(|x| !x.is_empty());
    let n = s.desk()?.issue_credit_note_expiring(invoice_id, amount, &reason, expires_on.as_deref(), Some(by), now())?;
    let v = note_view(n);
    Ok(format!("Credit note {} issued for {}. {}", v.note.number, v.amount, v.effect))
}

pub(crate) fn apply_credit(s: &Ctx, invoice_id: Id, amount: String) -> R<String> {
    let amount = parse_money(&amount).map_err(|x| format!("Amount: {x}"))?;
    let by = s.user_id()?;
    s.desk()?.apply_credit(invoice_id, amount, Some(by), now())?;
    Ok(format!("Applied {} of credit on account.", fmt_money(amount)))
}

#[derive(Serialize)]
pub(crate) struct CreditRowView {
    entry: CreditEntry,
    date: String,
    what: String,
    amount: String,
    /// Credit that was made (not a use of it): what is left, and its expiry date as shown.
    made: bool,
    left: String,
    expires: String,
    /// "" (no date or used up), "soon" (inside the reminder window), "lapsed" (date passed, line
    /// not written yet), "expired" (the Expired line is written).
    expiry_state: String,
    /// Days until the last usable day (negative once passed), for a dated credit with credit left.
    days_left: Option<i64>,
}

#[derive(Serialize)]
pub(crate) struct ClientCreditView {
    /// What can be applied now (expired and lapsed credit left out).
    balance: String,
    balance_cents: Cents,
    rows: Vec<CreditRowView>,
    /// The credit that has expired, in all: "" when none.
    expired_total: String,
}

/// A client's credit on account: the balance and every line that moved it.
pub(crate) fn client_credit(s: &Ctx, client_id: Id) -> R<ClientCreditView> {
    let d = s.desk()?;
    d.client(client_id)?;
    let balance = d.credit_available(client_id, now())?;
    let today = date_text(d.today(now())?);
    let today_d = parse_date(&today)?;
    let remind = d.credit_expiry_settings()?.remind_days;
    let lots = d.credit_lots(client_id)?;
    let expired_total: Cents = d.credit_ledger(client_id)?.iter().filter(|e| e.kind == CreditKind::Expired).map(|e| -e.amount).sum();
    Ok(ClientCreditView {
        balance: fmt_money(balance),
        balance_cents: balance,
        expired_total: if expired_total > 0 { fmt_money(expired_total) } else { String::new() },
        rows: d
            .credit_ledger(client_id)?
            .into_iter()
            .map(|e| {
                let lot = lots.iter().find(|l| l.id == e.id);
                let made = lot.is_some();
                let (mut expires, mut state, mut days_left) = (String::new(), String::new(), None);
                if let Some(l) = lot {
                    if let Some(on) = l.expires_on.as_deref().and_then(|x| parse_date(x).ok()) {
                        expires = fmt_date_short(on);
                        let days = (on - today_d).num_days();
                        if l.expired {
                            state = "expired".into();
                        } else if l.left > 0 {
                            days_left = Some(days);
                            state = if l.is_due(&today) { "lapsed" } else if credit_reminder_due(l, &today, remind) { "soon" } else { "" }.into();
                        }
                    }
                }
                CreditRowView {
                    date: parse_date(&e.on_date).map(fmt_date_short).unwrap_or_default(),
                    what: if e.kind == CreditKind::RefundReopen { format!("{} ({} owed again)", e.kind.label(), fmt_money(e.reopened)) } else { e.kind.label().to_string() },
                    amount: if e.kind == CreditKind::RefundReopen { String::new() } else { fmt_money(e.amount) },
                    made,
                    left: if made { fmt_money(e.left) } else { String::new() },
                    expires,
                    expiry_state: state,
                    days_left,
                    entry: e,
                }
            })
            .collect(),
    })
}

#[derive(Serialize)]
pub(crate) struct CreditExpirySettingsView {
    settings: CreditExpirySettings,
    /// Email is set up (reminders cannot go without it).
    mail_ready: bool,
}

pub(crate) fn credit_expiry_settings(s: &Ctx) -> R<CreditExpirySettingsView> {
    let d = s.desk()?;
    Ok(CreditExpirySettingsView { settings: d.credit_expiry_settings()?, mail_ready: d.mail_settings()?.0.configured() })
}

pub(crate) fn set_credit_expiry_settings(s: &Ctx, expire_days: i64, remind_days: i64) -> R<()> {
    s.desk()?.set_credit_expiry_settings(&CreditExpirySettings { expire_days, remind_days })
}

/// Sets, changes or (an empty date) clears the expiry date of one credit.
pub(crate) fn set_credit_expiry(s: &Ctx, credit_id: Id, expires_on: String) -> R<String> {
    let by = s.user_id()?;
    let on = expires_on.trim().to_string();
    s.desk()?.set_credit_expiry(credit_id, if on.is_empty() { None } else { Some(&on) }, Some(by), now())?;
    Ok(if on.is_empty() { "The credit no longer expires.".to_string() } else { format!("The credit expires after {}.", parse_date(&on).map(fmt_date_short).unwrap_or(on)) })
}

#[derive(Serialize)]
pub(crate) struct CreditExpiryChangeView {
    /// "Dec 31, 2026", or "No expiry".
    date: String,
    who: String,
    at: Ts,
}

/// Every change of one credit's date, newest first, and the reminder sent for it.
#[derive(Serialize)]
pub(crate) struct CreditExpiryHistoryView {
    changes: Vec<CreditExpiryChangeView>,
    /// "Sent to ... ", "Not sent: ...", or "" when none was due yet.
    reminder: String,
}

pub(crate) fn credit_expiry_history(s: &Ctx, credit_id: Id) -> R<CreditExpiryHistoryView> {
    let d = s.desk()?;
    let mut changes: Vec<CreditExpiryChangeView> = d
        .credit_expiry_history(credit_id)?
        .into_iter()
        .map(|c| CreditExpiryChangeView { date: c.expires_on.as_deref().and_then(|x| parse_date(x).ok()).map(fmt_date_short).unwrap_or_else(|| "No expiry".into()), who: if c.by_name.is_empty() { "the system".into() } else { c.by_name }, at: c.at })
        .collect();
    changes.reverse();
    let reminder = d.credit_expiry_reminder(credit_id)?.map(|(_, _, note)| note).unwrap_or_default();
    Ok(CreditExpiryHistoryView { changes, reminder })
}

impl Server {
    /// The beat's credit work: expiry lines for credit whose date has passed (days missed while
    /// the server was down are caught up in the same run, once), then the reminders due, which
    /// `deliver_due` sends right after. Returns the lines written.
    pub fn credits_due(&self, now: Ts) -> usize {
        let (lines, mails) = {
            let mut d = lk(&self.desk);
            (d.expire_credits_due(now).unwrap_or(0), d.run_credit_expiry_reminders(now).unwrap_or(0))
        };
        if lines + mails > 0 {
            self.publish("");
        }
        lines
    }
}

pub(crate) fn credit_numbering(s: &Ctx) -> R<InvoiceNumberingView> {
    let d = s.desk()?;
    let numbering = d.credit_numbering()?;
    Ok(InvoiceNumberingView::new(numbering, d.last_credit_number()?))
}

pub(crate) fn preview_credit_numbering(s: &Ctx, numbering: InvoiceNumbering) -> R<String> {
    validate_document_numbering(&numbering, s.desk()?.last_credit_number()?, "credit note")?;
    Ok(numbering.next_ref())
}

pub(crate) fn set_credit_numbering(s: &Ctx, numbering: InvoiceNumbering) -> R<()> {
    s.desk()?.set_credit_numbering(&numbering)
}

/// The credit note as a PDF through the company's template, saved by the desktop in its
/// documents folder's Credit notes (#78).
pub(crate) fn save_credit_note_pdf(s: &Ctx, credit_note_id: Id) -> R<SavedFile> {
    let d = s.desk()?;
    let (name, bytes) = credit_note_pdf_bytes(&d, credit_note_id)?;
    Ok(SavedFile { folder: "Credit notes".into(), name, data: base64(&bytes) })
}

pub(crate) fn credit_note_pdf_bytes(d: &Desk, credit_note_id: Id) -> R<(String, Vec<u8>)> {
    let cn = d.credit_note(credit_note_id)?;
    let inv = d.invoice(cn.invoice_id)?;
    let logo = d.logo()?.map(|(b, _)| b);
    let bytes = psa_pdf::credit_note_pdf(&cn, &inv, logo.as_deref(), &d.pdf_template(PdfKind::CreditNote)?)?;
    Ok((psa_pdf::credit_note_file_name(&cn), bytes))
}
