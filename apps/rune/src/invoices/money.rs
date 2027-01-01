//! What happens to a finalized invoice: payments, card payments, reminders and credits.

use super::detail::{Page, View, act};
use super::can;
use crate::State;
use crate::files::{self, After};
use crate::backend::{self, Part};
use crate::mailto::{self, Recipient};
use crate::theme::*;
use crate::widgets::{carry, card, empty, field, grid, pick, right, table};
use rune::{El, TextEdit, col, row};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

#[derive(Deserialize, Clone)]
pub struct PaymentRecord {
    pub id: i64,
}

#[derive(Deserialize, Clone)]
pub struct Payment {
    pub payment: PaymentRecord,
    pub date: String,
    pub method: String,
    pub amount: String,
}

#[derive(Deserialize, Clone)]
pub struct Refund {
    pub date: String,
    pub method: String,
    pub amount: String,
}

#[derive(Deserialize, Clone)]
pub struct Method {
    pub key: String,
    pub label: String,
}

#[derive(Deserialize, Clone)]
pub struct Payments {
    pub payments: Vec<Payment>,
    pub paid: String,
    pub credited: String,
    pub refunded: String,
    pub refunds: Vec<Refund>,
    pub balance: String,
    /// The balance as the amount field takes it; "" when nothing is owed.
    pub balance_input: String,
    pub methods: Vec<Method>,
}

#[derive(Deserialize, Clone)]
pub struct NoteRecord {
    pub id: i64,
    pub number: String,
    pub reason: String,
}

#[derive(Deserialize, Clone)]
pub struct Note {
    pub note: NoteRecord,
    pub date: String,
    pub amount: String,
    pub effect: String,
}

#[derive(Deserialize, Clone)]
pub struct Credits {
    pub notes: Vec<Note>,
    pub creditable: String,
    pub creditable_input: String,
    pub balance: String,
    pub apply_input: String,
    pub next_number: String,
    pub default_expiry: String,
}

#[derive(Deserialize, Clone)]
pub struct CardPayment {
    pub paid: String,
    pub amount: String,
    pub fee: String,
    pub net: String,
    pub reference: String,
    pub refunds: Vec<String>,
}

#[derive(Deserialize, Clone)]
pub struct Card {
    may_link: bool,
    pub ready: bool,
    pub link_url: String,
    pub link_amount: String,
    pub link_stale: bool,
    pub payments: Vec<CardPayment>,
}

#[derive(Default)]
pub struct Money {
    pub payments: Option<Payments>,
    pub amount: TextEdit,
    pub on: TextEdit,
    pub method: Option<String>,
    pub reference: TextEdit,
    pub credits: Option<Credits>,
    pub credit_amount: TextEdit,
    pub credit_reason: TextEdit,
    pub credit_expiry: TextEdit,
    pub apply: TextEdit,
    card: Option<Card>,
    pub to: mailto::To,
}

fn part<T: DeserializeOwned>(cmd: &'static str, args: Value, put: impl FnOnce(&mut Page, T) + Send + 'static) -> Part<Page> {
    backend::part(cmd, args, put)
}

/// Puts the figure the server offers in a field nobody has changed: empty, or still holding what
/// was offered last. What has been typed stays.
fn offer(field: &mut TextEdit, last: Option<&str>, now: &str) {
    if field.text.is_empty() || Some(field.text.as_str()) == last {
        let mut new = TextEdit::new(now.to_string());
        carry(field, &mut new);
        *field = new;
    }
}

/// The amounts and the day offered are filled in as the invoice is read.
pub(super) fn parts(s: &State) -> Vec<Part<Page>> {
    let of = || json!({ "invoiceId": s.invoices.page.id });
    let mut out = vec![
        part("invoice_credits", of(), |p, v: Credits| {
            offer(&mut p.money.apply, p.money.credits.as_ref().map(|c| c.apply_input.as_str()), &v.apply_input);
            p.money.credits = Some(v);
        }),
        part("invoice_card", of(), |p, v| p.money.card = Some(v)),
    ];
    if can(s, "payments.view") {
        out.push(part("invoice_payments", of(), |p, v: Payments| {
            offer(&mut p.money.amount, p.money.payments.as_ref().map(|c| c.balance_input.as_str()), &v.balance_input);
            p.money.payments = Some(v);
        }));
        out.push(part("today", json!({}), |p, v: String| offer(&mut p.money.on, None, &v)));
    }
    if can(s, "invoices.edit") {
        out.push(part("invoice_recipients", of(), |p, v: Vec<Recipient>| p.money.to.offer(v)));
    }
    out
}

fn method(m: &Money) -> String {
    m.method.clone().unwrap_or_else(|| "ach".into())
}

fn record(s: &mut State) {
    let m = &s.invoices.page.money;
    let id = s.invoices.page.id;
    let args = json!({ "invoiceId": id, "receivedOn": m.on.text.clone(), "amount": m.amount.text.clone(), "method": method(m), "reference": m.reference.text.clone() });
    act(s, "record_payment", args, sentence, move |s| {
        if s.invoices.page.id == id {
            let m = &mut s.invoices.page.money;
            (m.amount, m.reference) = Default::default();
        }
    });
}

fn sentence(v: Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn issue(s: &mut State) {
    let m = &s.invoices.page.money;
    let id = s.invoices.page.id;
    let args = json!({ "invoiceId": id, "amount": m.credit_amount.text.clone(), "reason": m.credit_reason.text.clone(), "expiresOn": m.credit_expiry.text.clone() });
    act(s, "issue_credit_note", args, sentence, move |s| {
        if s.invoices.page.id == id {
            let m = &mut s.invoices.page.money;
            (m.credit_amount, m.credit_reason, m.credit_expiry) = Default::default();
        }
    });
}

fn apply(s: &mut State) {
    let args = json!({ "invoiceId": s.invoices.page.id, "amount": s.invoices.page.money.apply.text.clone() });
    let id = s.invoices.page.id;
    act(s, "apply_credit", args, sentence, move |s| {
        if s.invoices.page.id == id {
            (s.invoices.page.money.apply, s.invoices.page.money.amount) = Default::default();
        }
    });
}

/// Sends the email `cmd` makes to the typed address; `id` names what it is about.
fn email(s: &mut State, cmd: &'static str, key: &'static str, id: i64) {
    let Some(to) = s.invoices.page.money.to.typed() else {
        s.note = None;
        s.error = Some("Type the email address to send it to.".to_string());
        return;
    };
    let mut args = json!({ "to": to });
    args[key] = json!(id);
    act(s, cmd, args, sentence, |_| {});
}

/// The invoice and, while something is owed, a reminder for it.
fn emails(s: &State, v: &View, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    if !can(s, "invoices.edit") {
        return None;
    }
    let m = &s.invoices.page.money;
    let id = v.invoice.id;
    let owed = m.payments.as_ref().is_none_or(|x| !x.balance_input.is_empty());
    let to = mailto::line(s, layer, "invoice", &m.to, |s| &mut s.invoices.page.money.to, p);
    let buttons = row().key("email-buttons").w_full().gap(8.0).items_center()
        .child(button("email-invoice", "Email invoice", false, p).h(28.0).on_press(move |s: &mut State| email(s, "email_invoice", "invoiceId", id)))
        .children(owed.then(|| button("email-reminder", "Send reminder", false, p).h(28.0).on_press(move |s: &mut State| email(s, "email_reminder", "invoiceId", id))));
    Some(card("Email", p).child(to).child(buttons))
}

fn said(label: &str, value: &str, f: rune::TextStyle, p: &Pal) -> El {
    row().key(format!("said-{label}")).gap(4.0).child(t(label, BODY, p.muted)).child(t(value, f, p.ink))
}

fn payments(s: &State, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    let m = &s.invoices.page.money;
    let v = m.payments.as_ref()?;
    let mut sums = row().key("sums").w_full().gap(16.0).flex_wrap().child(said("Paid", &v.paid, BODY, p));
    if !v.credited.is_empty() {
        sums = sums.child(said("Credited", &v.credited, BODY, p));
    }
    if !v.refunded.is_empty() {
        sums = sums.child(said("Refunded", &v.refunded, BODY, p));
    }
    sums = sums.child(said("Balance due", &v.balance, STRONG, p));
    let rows: Vec<(String, Vec<El>)> = v.payments.iter()
        .map(|x| (format!("payment-{}", x.payment.id), (&x.date, &x.method, &x.amount)))
        .chain(v.refunds.iter().enumerate().map(|(i, x)| (format!("refund-{i}"), (&x.date, &x.method, &x.amount))))
        .map(|(key, (date, method, amount))| (key, vec![t(date.clone(), BODY, p.ink), t(method.clone(), BODY, p.ink), right(t(amount.clone(), BODY, p.ink))]))
        .collect();
    let list = (!rows.is_empty()).then(|| grid(&[("Date", 110.0), ("How", 0.0), (">Amount", 100.0)], rows, p));
    let form = (!v.balance_input.is_empty() && can(s, "action.record_payment")).then(|| {
        let current = v.methods.iter().find(|x| x.key == method(m)).map(|x| x.label.clone()).unwrap_or_default();
        let options = v.methods.iter().map(|x| (x.label.clone(), x.key.clone())).collect();
        let how = pick(s, layer, "pay-method", "Payment method", current, options, p, |s, v| s.invoices.page.money.method = Some(v));
        col().key("record").w_full().gap(6.0)
            .child(row().key("record-fields").w_full().gap(8.0).items_center()
                .child(field(&m.amount, "pay-amount", "Payment amount", "0.00", p, |s: &mut State| &mut s.invoices.page.money.amount, record).w(100.0))
                .child(crate::picker::beside(field(&m.on, "pay-on", "Payment date", "2027-01-15", p, |s: &mut State| &mut s.invoices.page.money.on, record).w(110.0), "pay-on", &m.on.text, p, |s: &mut State| &mut s.invoices.page.money.on))
                .child(how.w(130.0))
                .child(field(&m.reference, "pay-ref", "Payment reference", "Check no. or reference", p, |s: &mut State| &mut s.invoices.page.money.reference, record).w(0.0).grow(1.0).shrink())
                .child(button("record-payment", "Record payment", true, p).h(28.0).on_press(record)))
            .child(empty("More than the balance pays it in full; the rest becomes credit on account.", p))
    });
    Some(card("Payments", p).child(sums).children(list).children(form))
}

/// Makes the Stripe link for what is still owed; the server keeps one that still fits.
fn make_link(s: &mut State) {
    let args = json!({ "invoiceId": s.invoices.page.id });
    act(s, "make_payment_link", args, |_| "Payment link made.".to_string(), |_| {});
}

fn card_payments(s: &State, p: &Pal) -> Option<El> {
    let m = &s.invoices.page.money;
    let v = m.card.as_ref().filter(|v| v.ready || !v.payments.is_empty() || !v.link_url.is_empty())?;
    let link = (!v.link_url.is_empty()).then(|| {
        let stale = if v.link_stale { " (for an older balance)" } else { "" };
        t(format!("Payment link for {}: {}{stale}", v.link_amount, v.link_url), BODY, p.ink).key("link").wrap().selectable(true)
    });
    let rows: Vec<Vec<String>> = v.payments.iter().map(|x| {
        let refunds = if x.refunds.is_empty() { "None".to_string() } else { x.refunds.join("; ") };
        vec![x.paid.clone(), x.amount.clone(), x.fee.clone(), x.net.clone(), x.reference.clone(), refunds]
    }).collect();
    let list = (!rows.is_empty()).then(|| table(&[("Paid", 90.0), ("Amount", 80.0), ("Stripe fee", 70.0), ("Net", 80.0), ("Stripe payment", 130.0), ("Refunds", 0.0)], rows, p));
    let may = v.may_link && can(s, "invoices.edit") && (v.link_url.is_empty() || v.link_stale);
    let none = (v.may_link && v.link_url.is_empty()).then(|| empty("No payment link yet. One is made when the invoice is emailed, or now.", p).key("no-link"));
    let make = may.then(|| row().key("make").child(button("make-link", "Make payment link", false, p).h(28.0).on_press(make_link)));
    Some(card("Card payments (Stripe)", p).children(link).children(none).children(make).children(list))
}

/// Saves the credit note's PDF and opens it. `invoice` is the one whose page shows the note.
fn credit_pdf(note: i64, invoice: i64, p: &Pal) -> El {
    button(format!("cn-pdf-{note}"), "PDF", false, p).h(22.0).label("Credit note PDF".to_string()).help("Save the credit note as a PDF and open it")
        .on_press(move |s: &mut State| files::save(s, "save_credit_note_pdf", json!({ "creditNoteId": note }), format!("invoice:{invoice}"), After::Open))
}

fn credits(s: &State, p: &Pal) -> Option<El> {
    let v_invoice = s.invoices.selected.unwrap_or_default();
    let m = &s.invoices.page.money;
    let v = m.credits.as_ref()?;
    let sums = row().key("sums").w_full().gap(16.0).flex_wrap()
        .child(said("Client's credit on account", &v.balance, BODY, p))
        .child(said("Can still be credited", &v.creditable, BODY, p));
    let rows: Vec<(String, Vec<El>)> = v.notes.iter().map(|n| {
        let word = |x: &str| t(x, BODY, p.ink).wrap();
        let note = n.note.id;
        let send = can(s, "invoices.edit").then(|| {
            button(format!("cn-email-{note}"), "Email", false, p).h(22.0).label(format!("Email credit note {}", n.note.number)).help("Email the credit note with its PDF to the address above")
                .on_press(move |s: &mut State| email(s, "email_credit_note", "creditNoteId", note))
        });
        let buttons = row().gap(4.0).child(credit_pdf(note, v_invoice, p)).children(send);
        (format!("note-{note}"), vec![word(&n.note.number), word(&n.date), word(&n.note.reason), t(n.effect.clone(), BODY, p.muted).wrap(), right(word(&n.amount)), buttons])
    }).collect();
    let list = (!rows.is_empty()).then(|| grid(&[("Number", 90.0), ("Date", 90.0), ("Reason", 0.0), ("Effect", 180.0), (">Amount", 80.0), ("", 108.0)], rows, p));
    let may_issue = can(s, "action.issue_credit_notes") && !v.creditable_input.is_empty();
    let issue_form = may_issue.then(|| {
        let expiry = if v.default_expiry.is_empty() { "Expiry optional".to_string() } else { format!("Expires {} unless set", v.default_expiry) };
        col().key("issue").w_full().gap(6.0)
            .child(row().key("issue-fields").w_full().gap(8.0).items_center()
                .child(field(&m.credit_amount, "cn-amount", "Credit amount", &v.creditable_input, p, |s: &mut State| &mut s.invoices.page.money.credit_amount, issue).w(100.0))
                .child(field(&m.credit_reason, "cn-reason", "Credit reason", "Reason (printed on the credit note)", p, |s: &mut State| &mut s.invoices.page.money.credit_reason, issue).w(0.0).grow(1.0).shrink())
                .child(crate::picker::beside(field(&m.credit_expiry, "cn-expiry", "Credit expiry date", "Expiry date", p, |s: &mut State| &mut s.invoices.page.money.credit_expiry, issue).w(110.0), "cn-expiry", &m.credit_expiry.text, p, |s: &mut State| &mut s.invoices.page.money.credit_expiry))
                .child(button("issue-note", "Issue credit note", false, p).h(28.0).on_press(issue)))
            .child(empty(&format!("{expiry}. It takes number {}; a credit note never changes. It settles what the invoice still owes first; the rest becomes the client's credit on account.", v.next_number), p))
    });
    let apply_form = (can(s, "action.record_payment") && !v.apply_input.is_empty()).then(|| {
        row().key("apply").w_full().gap(8.0).items_center()
            .child(t("Apply credit", BODY, p.muted))
            .child(field(&m.apply, "cr-apply", "Credit to apply", "0.00", p, |s: &mut State| &mut s.invoices.page.money.apply, apply).w(100.0))
            .child(button("apply-credit", "Apply credit on account", false, p).h(28.0).on_press(apply))
    });
    Some(card("Credits", p).child(sums).children(list).children(issue_form).children(apply_form))
}

pub(super) fn view(s: &State, v: &View, p: &Pal, layer: &mut Vec<El>) -> Vec<El> {
    let reminders = (!v.reminders.is_empty()).then(|| {
        card("Overdue reminders", p).children(v.reminders.iter().enumerate().map(|(i, r)| t(r.clone(), BODY, p.ink).key(format!("reminder-{i}")).wrap()))
    });
    [emails(s, v, p, layer), payments(s, p, layer), card_payments(s, p), reminders, credits(s, p)].into_iter().flatten().collect()
}
