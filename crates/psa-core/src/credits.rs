//! Credits (#34): credit notes against finalized invoices, credit on account, and applying it.
//! Storage and numbering live in the store; these are the rules, each tested below.
//!
//! - A credit note is issued against one finalized invoice of the client, for more than $0.00
//!   and at most what the invoice charged less the credit notes already issued against it. It has
//!   a reason, takes the next credit note number (its own gap-free sequence, default "CN-"), is
//!   dated today and never changes.
//! - The part of a credit note up to what the invoice still owes settles the invoice; the rest
//!   (the invoice was already paid) becomes credit on account for the client.
//! - A payment above what an invoice owes pays the invoice in full; the rest becomes credit on
//!   account.
//! - Credit on account is applied to a finalized invoice of the same client, at most the credit
//!   left and at most what the invoice owes. The balance never goes below zero.

use crate::{date_text, fmt_money, parse_date, Cents, Id, InvoiceState, InvoiceSummary, Ts, MONEY_MAX};
use serde::{Deserialize, Serialize};

pub const CREDIT_REASON_MAX: usize = 200;

/// A credit note as issued.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreditNote {
    pub id: Id,
    /// "CN-00001".
    pub number: String,
    pub client_id: Id,
    pub invoice_id: Id,
    pub issued_on: String,
    pub reason: String,
    pub amount: Cents,
    /// The part that settled the invoice; the rest went to credit on account.
    pub to_invoice: Cents,
}

/// What moved credit on account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreditKind {
    /// A payment above what its invoice owed.
    Overpayment,
    /// The part of a credit note the invoice did not need.
    CreditNote,
    /// Credit used on an invoice (a negative amount).
    Applied,
    /// A card refund took back the unused credit its payment had made (a negative amount, #75).
    Refund,
    /// A card refund reopened an invoice that credit had paid (no credit moves; `reopened` says
    /// how much, #75).
    RefundReopen,
    /// What was left of a credit when its expiry date passed (a negative amount, #83).
    Expired,
}

impl CreditKind {
    pub fn key(self) -> &'static str {
        match self {
            CreditKind::Overpayment => "overpayment",
            CreditKind::CreditNote => "credit_note",
            CreditKind::Applied => "applied",
            CreditKind::Refund => "refund",
            CreditKind::RefundReopen => "refund_reopen",
            CreditKind::Expired => "expired",
        }
    }
    pub fn from_key(s: &str) -> Option<CreditKind> {
        [CreditKind::Overpayment, CreditKind::CreditNote, CreditKind::Applied, CreditKind::Refund, CreditKind::RefundReopen, CreditKind::Expired].into_iter().find(|k| k.key() == s)
    }
    pub fn label(self) -> &'static str {
        match self {
            CreditKind::Overpayment => "Overpayment",
            CreditKind::CreditNote => "Credit note",
            CreditKind::Applied => "Applied to invoice",
            CreditKind::Refund => "Card refund took the credit back",
            CreditKind::RefundReopen => "Card refund reopened an invoice the credit had paid",
            CreditKind::Expired => "Expired",
        }
    }
}

/// How a card refund is shared out (#75): the money paid is first taken back from the client's
/// unused credit that the payment made; credit already spent reopens the invoices it paid (done
/// by the store, newest first); what is left reopens the invoice the payment paid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefundSplit {
    /// Unused credit taken back.
    pub credit_back: Cents,
    /// Credit already spent: reopens the invoices the credit paid.
    pub credit_spent: Cents,
    /// Reopens the invoice the payment paid.
    pub invoice: Cents,
}

/// `credit_left` is what the payment sent to credit and no refund has dealt with yet;
/// `balance` the client's credit now; `invoice_left` what the payment paid the invoice and no
/// refund has reopened yet.
pub fn split_refund(amount: Cents, credit_left: Cents, balance: Cents, invoice_left: Cents) -> RefundSplit {
    let credit = amount.min(credit_left.max(0));
    let credit_back = credit.min(balance.max(0));
    RefundSplit { credit_back, credit_spent: credit - credit_back, invoice: (amount - credit).min(invoice_left.max(0)).max(0) }
}

/// One line of a client's credit on account.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreditEntry {
    pub id: Id,
    pub client_id: Id,
    pub at: Ts,
    pub on_date: String,
    pub kind: CreditKind,
    /// Positive in, negative out.
    pub amount: Cents,
    pub payment_id: Option<Id>,
    pub credit_note_id: Option<Id>,
    pub invoice_id: Option<Id>,
    /// "INV-00012" or "CN-00003": the document behind the line.
    pub document: String,
    /// For a refund that reopened an invoice the credit had paid: how much it reopened (#75).
    pub reopened: Cents,
    /// For a line that made credit: when it expires (#83), and what is left of it now.
    #[serde(default)]
    pub expires_on: Option<String>,
    #[serde(default)]
    pub left: Cents,
    /// For an Expired line: the credit line that lapsed.
    #[serde(default)]
    pub expired_credit_id: Option<Id>,
}

impl InvoiceSummary {
    /// What a finalized invoice still owes: total less payments and credits (never below zero).
    pub fn owed(&self) -> Cents {
        if self.state == InvoiceState::Finalized {
            (self.total - self.paid - self.credited).max(0)
        } else {
            0
        }
    }
}

/// Refusals for a credit note against `inv`, which already has `noted` in credit notes.
pub fn validate_credit_note(inv: &InvoiceSummary, noted: Cents, amount: Cents, reason: &str) -> Result<(), String> {
    if inv.state != InvoiceState::Finalized {
        return Err("A credit note is issued against a finalized invoice. Change the draft instead.".into());
    }
    if amount <= 0 {
        return Err("A credit note is more than $0.00.".into());
    }
    if amount > MONEY_MAX {
        return Err("That amount is too large.".into());
    }
    let left = inv.total - noted;
    if amount > left {
        let n = inv.number.clone().unwrap_or_default();
        return Err(if left <= 0 {
            format!("{n} is credited in full already.")
        } else {
            format!("That is more than {n} charged. At most {} can still be credited.", fmt_money(left))
        });
    }
    let r = reason.trim();
    if r.is_empty() {
        return Err("Give the reason for the credit (it is printed on the credit note).".into());
    }
    if r.chars().count() > CREDIT_REASON_MAX {
        return Err(format!("Keep the reason under {CREDIT_REASON_MAX} characters."));
    }
    Ok(())
}

/// How a credit of `amount` splits: the part that settles what the invoice owes, and the rest
/// that becomes credit on account.
pub fn split_credit(amount: Cents, owed: Cents) -> (Cents, Cents) {
    let to_invoice = amount.min(owed.max(0));
    (to_invoice, amount - to_invoice)
}

/// Refusals for applying `amount` of credit on account (`balance` left) to `inv`.
pub fn validate_apply_credit(inv: &InvoiceSummary, balance: Cents, amount: Cents) -> Result<(), String> {
    if inv.state != InvoiceState::Finalized {
        return Err("Credit is applied to a finalized invoice. Finalize the draft first.".into());
    }
    if amount <= 0 {
        return Err("Apply more than $0.00.".into());
    }
    if balance <= 0 {
        return Err(format!("{} has no credit on account.", inv.client));
    }
    if amount > balance {
        return Err(format!("{} has only {} of credit on account.", inv.client, fmt_money(balance)));
    }
    let owed = inv.owed();
    if owed <= 0 {
        return Err(format!("{} owes nothing.", inv.number.clone().unwrap_or_default()));
    }
    if amount > owed {
        return Err(format!("{} owes only {}.", inv.number.clone().unwrap_or_default(), fmt_money(owed)));
    }
    Ok(())
}

// ---------------------------------------------------------------- expiry (#83)

pub const CREDIT_EXPIRY_DAYS_MAX: i64 = 3650;
pub const CREDIT_REMIND_DAYS_MAX: i64 = 365;

/// The two numbers of Settings > Credits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditExpirySettings {
    /// New credit expires this many days after it is made; 0 = never.
    pub expire_days: i64,
    /// One reminder email this many days before a credit expires; 0 = none.
    pub remind_days: i64,
}

impl Default for CreditExpirySettings {
    fn default() -> Self {
        CreditExpirySettings { expire_days: 0, remind_days: 14 }
    }
}

pub fn validate_credit_expiry_settings(s: &CreditExpirySettings) -> Result<(), String> {
    if !(0..=CREDIT_EXPIRY_DAYS_MAX).contains(&s.expire_days) {
        return Err(format!("Credit expires after 0 (never) to {CREDIT_EXPIRY_DAYS_MAX} days."));
    }
    if !(0..=CREDIT_REMIND_DAYS_MAX).contains(&s.remind_days) {
        return Err(format!("The reminder goes out 0 (none) to {CREDIT_REMIND_DAYS_MAX} days before."));
    }
    Ok(())
}

/// The expiry date a credit made on `on` gets from the company setting.
pub fn default_credit_expiry(on: &str, days: i64) -> Option<String> {
    if days <= 0 {
        return None;
    }
    parse_date(on).ok().map(|d| date_text(d + chrono::Duration::days(days)))
}

/// A date typed for a credit's expiry: a real date, today or later, within ten years.
pub fn validate_credit_expiry(text: &str, today: &str) -> Result<String, String> {
    let d = parse_date(text.trim()).map_err(|_| "Expiry date: use a date like 2027-03-31.".to_string())?;
    let t = parse_date(today)?;
    if d < t {
        return Err("A credit cannot expire in the past. Pick today or a later day.".into());
    }
    if d > t + chrono::Duration::days(3650) {
        return Err("A credit cannot expire more than ten years ahead.".into());
    }
    Ok(date_text(d))
}

/// One line of the history as the lot calculation needs it.
#[derive(Debug, Clone, PartialEq)]
pub struct LotLine {
    pub id: Id,
    pub at: Ts,
    pub kind: CreditKind,
    pub amount: Cents,
    pub payment_id: Option<Id>,
    pub expired_credit_id: Option<Id>,
}

/// One record of a credit's expiry date: set, changed (`Some`) or cleared (`None`).
#[derive(Debug, Clone, PartialEq)]
pub struct ExpiryChange {
    pub credit_id: Id,
    pub at: Ts,
    pub expires_on: Option<String>,
}

/// What one credit (an overpayment or the credit part of a credit note) made, and what of it is left.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CreditLot {
    pub id: Id,
    pub amount: Cents,
    pub left: Cents,
    pub expires_on: Option<String>,
    /// An Expired line has been written for it.
    pub expired: bool,
    pub payment_id: Option<Id>,
}

impl CreditLot {
    /// Its expiry date has passed on `today` (the credit is usable through its date).
    pub fn is_due(&self, today: &str) -> bool {
        !self.expired && self.left > 0 && self.expires_on.as_deref().is_some_and(|d| d < today)
    }
}

/// Works out what is left of each credit from the history. Credit is used (applied, or taken
/// back by a refund) from the credit that expires soonest, no expiry last, then the oldest; a
/// card refund takes from the credit its own payment made first. An Expired line empties the
/// credit it names. `changes` are the expiry records, oldest first: credit is used by the dates
/// the credits had when it was used (a date set later never moves credit that was already used),
/// and a credit's own date is its newest record.
pub fn credit_lots(lines: &[LotLine], changes: &[ExpiryChange]) -> Vec<CreditLot> {
    let date_at = |credit: Id, at: Ts| -> Option<String> { changes.iter().filter(|c| c.credit_id == credit && c.at <= at).last().and_then(|c| c.expires_on.clone()) };
    let mut sorted: Vec<&LotLine> = lines.iter().collect();
    sorted.sort_by_key(|l| l.id);
    let mut lots: Vec<CreditLot> = Vec::new();
    for l in sorted {
        match l.kind {
            CreditKind::Overpayment | CreditKind::CreditNote if l.amount > 0 => {
                lots.push(CreditLot { id: l.id, amount: l.amount, left: l.amount, expires_on: changes.iter().filter(|c| c.credit_id == l.id).last().and_then(|c| c.expires_on.clone()), expired: false, payment_id: if l.kind == CreditKind::Overpayment { l.payment_id } else { None } });
            }
            CreditKind::Applied | CreditKind::Refund if l.amount < 0 => {
                let mut need = -l.amount;
                if l.kind == CreditKind::Refund {
                    if let Some(lot) = lots.iter_mut().find(|x| !x.expired && x.payment_id.is_some() && x.payment_id == l.payment_id) {
                        let take = need.min(lot.left);
                        lot.left -= take;
                        need -= take;
                    }
                }
                let mut order: Vec<usize> = (0..lots.len()).filter(|&i| !lots[i].expired && lots[i].left > 0).collect();
                let key = |i: usize| {
                    let d = date_at(lots[i].id, l.at);
                    (d.is_none(), d, lots[i].id)
                };
                order.sort_by_key(|&i| key(i));
                for i in order {
                    if need == 0 {
                        break;
                    }
                    let take = need.min(lots[i].left);
                    lots[i].left -= take;
                    need -= take;
                }
            }
            CreditKind::Expired => {
                if let Some(c) = l.expired_credit_id {
                    if let Some(lot) = lots.iter_mut().find(|x| x.id == c) {
                        lot.left = 0;
                        lot.expired = true;
                    }
                }
            }
            _ => {}
        }
    }
    lots
}

/// Credit that can be applied on `today`: what the lots hold, less credit whose date has passed.
pub fn credit_available(lots: &[CreditLot], today: &str) -> Cents {
    lots.iter().filter(|l| !l.expired && !l.is_due(today)).map(|l| l.left).sum()
}

/// Whether a credit's reminder is due on `today`: it has credit left, has not expired, and its
/// date is `remind_days` or fewer days away (0 = reminders off).
pub fn credit_reminder_due(lot: &CreditLot, today: &str, remind_days: i64) -> bool {
    if remind_days <= 0 || lot.expired || lot.left <= 0 {
        return false;
    }
    let (Some(on), Ok(t)) = (lot.expires_on.as_deref().and_then(|d| parse_date(d).ok()), parse_date(today)) else { return false };
    (0..=remind_days).contains(&(on - t).num_days())
}

/// The day an Expired line is dated: the day after the last usable day.
pub fn credit_lapse_day(expires_on: &str) -> Result<String, String> {
    Ok(date_text(parse_date(expires_on)? + chrono::Duration::days(1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(id: Id, kind: CreditKind, amount: Cents) -> LotLine {
        LotLine { id, at: id * 10, kind, amount, payment_id: None, expired_credit_id: None }
    }

    /// Dates the credits had from the start.
    fn dates(v: &[(Id, &str)]) -> Vec<ExpiryChange> {
        v.iter().map(|(i, d)| ExpiryChange { credit_id: *i, at: 0, expires_on: Some(d.to_string()) }).collect()
    }

    #[test]
    fn a_date_set_after_credit_was_used_does_not_move_what_was_used() {
        let lines = [line(1, CreditKind::CreditNote, 5_000), line(2, CreditKind::CreditNote, 3_000), line(3, CreditKind::Applied, -4_000)];
        // Credit 2 gets its date only after the $40.00 was applied (the oldest credit was used first).
        let late = [ExpiryChange { credit_id: 2, at: 500, expires_on: Some("2027-01-01".into()) }];
        let l = credit_lots(&lines, &late);
        assert_eq!((l[0].left, l[1].left, l[1].expires_on.as_deref()), (1_000, 3_000, Some("2027-01-01")));
        // A date cleared again is no date; the newest record wins.
        let cleared = [late[0].clone(), ExpiryChange { credit_id: 2, at: 600, expires_on: None }];
        assert_eq!(credit_lots(&lines, &cleared)[1].expires_on, None);
    }

    #[test]
    fn credit_is_used_from_the_credit_that_expires_soonest_then_the_oldest() {
        let lines = [line(1, CreditKind::CreditNote, 5_000), line(2, CreditKind::CreditNote, 3_000), line(3, CreditKind::CreditNote, 2_000), line(4, CreditKind::Applied, -4_000)];
        let l = credit_lots(&lines, &dates(&[]));
        assert_eq!(l.iter().map(|x| x.left).collect::<Vec<_>>(), vec![1_000, 3_000, 2_000], "no dates: the oldest first");
        let l = credit_lots(&lines, &dates(&[(2, "2027-02-01"), (3, "2027-01-01")]));
        assert_eq!(l.iter().map(|x| x.left).collect::<Vec<_>>(), vec![5_000, 1_000, 0], "credit 3 first, then 2, and 1 never");
        assert_eq!(credit_available(&l, "2026-12-16"), 6_000);
    }

    #[test]
    fn a_refund_takes_from_the_credit_its_own_payment_made_first() {
        let mut over = line(1, CreditKind::Overpayment, 4_000);
        over.payment_id = Some(9);
        let mut over2 = line(2, CreditKind::Overpayment, 4_000);
        over2.payment_id = Some(10);
        let mut refund = line(3, CreditKind::Refund, -1_500);
        refund.payment_id = Some(10);
        let l = credit_lots(&[over, over2, refund], &dates(&[(1, "2026-12-20")]));
        assert_eq!(l.iter().map(|x| x.left).collect::<Vec<_>>(), vec![4_000, 2_500], "not from the credit that expires first");
    }

    #[test]
    fn expired_and_due_credit_is_not_available_and_a_lapsed_credit_stays_empty() {
        let lines = [line(1, CreditKind::CreditNote, 5_000), line(2, CreditKind::CreditNote, 2_000)];
        let ex = dates(&[(1, "2026-12-15")]);
        let l = credit_lots(&lines, &ex);
        assert!(l[0].is_due("2026-12-16") && !l[0].is_due("2026-12-15"), "usable through its date");
        assert_eq!(credit_available(&l, "2026-12-15"), 7_000);
        assert_eq!(credit_available(&l, "2026-12-16"), 2_000, "before the beat wrote its line");
        let mut done = lines.to_vec();
        let mut x = line(3, CreditKind::Expired, -5_000);
        x.expired_credit_id = Some(1);
        done.push(x);
        let l = credit_lots(&done, &ex);
        assert!(l[0].expired && l[0].left == 0 && !l[0].is_due("2030-01-01"));
        assert_eq!(credit_available(&l, "2026-12-16"), 2_000);
        let used = [line(1, CreditKind::CreditNote, 1_000), line(2, CreditKind::Applied, -1_000)];
        assert!(!credit_lots(&used, &ex)[0].is_due("2027-01-01"), "used credit leaves nothing to lapse");
    }

    #[test]
    fn the_reminder_is_due_inside_the_window_only_for_credit_left_that_has_not_lapsed() {
        let lot = |left, on: &str, expired| CreditLot { id: 1, amount: 100, left, expires_on: Some(on.into()), expired, payment_id: None };
        assert!(credit_reminder_due(&lot(100, "2026-12-30", false), "2026-12-16", 14), "14 days away");
        assert!(!credit_reminder_due(&lot(100, "2026-12-31", false), "2026-12-16", 14), "15 days away");
        assert!(credit_reminder_due(&lot(100, "2026-12-16", false), "2026-12-16", 14), "the last day");
        assert!(!credit_reminder_due(&lot(100, "2026-12-15", false), "2026-12-16", 14), "already past");
        assert!(!credit_reminder_due(&lot(0, "2026-12-20", false), "2026-12-16", 14), "used up");
        assert!(!credit_reminder_due(&lot(100, "2026-12-20", true), "2026-12-16", 14));
        assert!(!credit_reminder_due(&lot(100, "2026-12-20", false), "2026-12-16", 0), "reminders off");
        assert!(!credit_reminder_due(&CreditLot { expires_on: None, ..lot(100, "x", false) }, "2026-12-16", 14));
    }

    #[test]
    fn expiry_dates_and_settings_are_checked() {
        assert_eq!(validate_credit_expiry(" 2026-12-16 ", "2026-12-16").unwrap(), "2026-12-16");
        assert!(validate_credit_expiry("2026-12-15", "2026-12-16").unwrap_err().contains("past"));
        assert!(validate_credit_expiry("soon", "2026-12-16").unwrap_err().contains("date"));
        assert!(validate_credit_expiry("2040-01-01", "2026-12-16").unwrap_err().contains("ten years"));
        assert_eq!(default_credit_expiry("2026-12-16", 30).as_deref(), Some("2027-01-15"));
        assert_eq!(default_credit_expiry("2026-12-16", 0), None);
        assert_eq!(credit_lapse_day("2026-12-31").unwrap(), "2027-01-01");
        assert!(validate_credit_expiry_settings(&CreditExpirySettings::default()).is_ok());
        assert!(validate_credit_expiry_settings(&CreditExpirySettings { expire_days: -1, remind_days: 1 }).is_err());
        assert!(validate_credit_expiry_settings(&CreditExpirySettings { expire_days: 1, remind_days: 366 }).is_err());
        assert_eq!(CreditKind::from_key("expired"), Some(CreditKind::Expired));
    }

    #[test]
    fn a_refund_takes_unused_credit_first_then_reopens_what_the_credit_paid_then_the_invoice() {
        // Payment $500: $400 paid the invoice, $100 went to credit.
        let s = |a, left, bal, inv| split_refund(a, left, bal, inv);
        assert_eq!(s(50_000, 10_000, 10_000, 40_000), RefundSplit { credit_back: 10_000, credit_spent: 0, invoice: 40_000 });
        assert_eq!(s(6_000, 10_000, 10_000, 40_000), RefundSplit { credit_back: 6_000, credit_spent: 0, invoice: 0 }, "a small refund comes out of the credit only");
        assert_eq!(s(50_000, 10_000, 0, 40_000), RefundSplit { credit_back: 0, credit_spent: 10_000, invoice: 40_000 }, "credit already spent");
        assert_eq!(s(50_000, 10_000, 2_500, 40_000), RefundSplit { credit_back: 2_500, credit_spent: 7_500, invoice: 40_000 });
        assert_eq!(s(7_000, 0, 0, 40_000), RefundSplit { credit_back: 0, credit_spent: 0, invoice: 7_000 }, "a payment that made no credit reopens the invoice");
    }

    fn inv(total: Cents, paid: Cents, credited: Cents) -> InvoiceSummary {
        InvoiceSummary {
            id: 1,
            client_id: 1,
            client: "Acme".into(),
            number: Some("INV-00001".into()),
            state: InvoiceState::Finalized,
            period_start: String::new(),
            period_end: String::new(),
            issued_on: Some("2026-12-01".into()),
            due_on: Some("2026-12-31".into()),
            total,
            paid,
            credited,
        }
    }

    #[test]
    fn credit_notes_are_limited_to_what_the_invoice_charged() {
        let i = inv(10_000, 0, 0);
        assert!(validate_credit_note(&i, 0, 10_000, "Wrong rate").is_ok(), "the whole invoice");
        assert!(validate_credit_note(&i, 4_000, 6_001, "x").unwrap_err().contains("At most $60.00"));
        assert!(validate_credit_note(&i, 10_000, 1, "x").unwrap_err().contains("credited in full"));
        assert!(validate_credit_note(&i, 0, 0, "x").unwrap_err().contains("more than $0.00"));
        assert!(validate_credit_note(&i, 0, 100, "  ").unwrap_err().contains("reason"));
        assert!(validate_credit_note(&i, 0, 100, &"x".repeat(201)).unwrap_err().contains("200"));
        let draft = InvoiceSummary { state: InvoiceState::Draft, ..i };
        assert!(validate_credit_note(&draft, 0, 100, "x").unwrap_err().contains("finalized"));
    }

    #[test]
    fn a_credit_settles_what_is_owed_and_the_rest_is_credit_on_account() {
        assert_eq!(split_credit(3_000, 10_000), (3_000, 0), "open invoice");
        assert_eq!(split_credit(3_000, 1_000), (1_000, 2_000), "part paid");
        assert_eq!(split_credit(3_000, 0), (0, 3_000), "paid in full");
        assert_eq!(inv(10_000, 6_000, 3_000).owed(), 1_000);
        assert_eq!(inv(10_000, 10_000, 3_000).owed(), 0, "never below zero");
        assert_eq!(InvoiceSummary { state: InvoiceState::Draft, ..inv(10_000, 0, 0) }.owed(), 0, "drafts owe nothing");
    }

    #[test]
    fn credit_is_applied_up_to_the_balance_and_what_is_owed() {
        let i = inv(10_000, 6_000, 0);
        assert!(validate_apply_credit(&i, 5_000, 4_000).is_ok());
        assert!(validate_apply_credit(&i, 5_000, 4_001).unwrap_err().contains("owes only $40.00"));
        assert!(validate_apply_credit(&i, 3_000, 3_001).unwrap_err().contains("only $30.00 of credit"));
        assert!(validate_apply_credit(&i, 0, 1).unwrap_err().contains("no credit on account"));
        assert!(validate_apply_credit(&inv(10_000, 10_000, 0), 5_000, 1).unwrap_err().contains("owes nothing"));
        assert!(validate_apply_credit(&i, 5_000, 0).unwrap_err().contains("more than $0.00"));
        assert_eq!(CreditKind::from_key("applied"), Some(CreditKind::Applied));
    }
}
