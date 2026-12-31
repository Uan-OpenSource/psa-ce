//! Card payments on the invoice page (#43): the Stripe link for the open balance and the card
//! payments taken through it, with Stripe's fee and any refunds.

use crate::*;

#[derive(Serialize)]
pub(crate) struct CardPaymentView {
    payment_id: Id,
    paid: String,
    amount: String,
    fee: String,
    net: String,
    reference: String,
    /// "Refunded $50.00 on Dec 15 (re_...)", one per refund.
    refunds: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct CardPanelView {
    /// Stripe is switched on and set up.
    ready: bool,
    link_url: String,
    link_amount: String,
    /// The link is for an older balance (a new one is made on the next email or by asking).
    link_stale: bool,
    may_link: bool,
    payments: Vec<CardPaymentView>,
}

pub(crate) fn invoice_card(s: &Ctx, invoice_id: Id) -> R<CardPanelView> {
    let ready = crate::integrations::stripe::ready(&s.srv);
    let d = s.desk()?;
    let sum = d.invoice_summary(invoice_id)?;
    let link = d.payment_link(invoice_id)?;
    let t = now();
    let payments = d
        .invoice_card_payments(invoice_id)?
        .into_iter()
        .map(|p| CardPaymentView {
            payment_id: p.payment_id,
            paid: short_local(p.paid_at, t),
            amount: fmt_money(p.amount),
            fee: fmt_money(p.fee),
            net: fmt_money(p.amount - p.fee),
            refunds: p.refunds.iter().zip(p.effects.iter()).map(|((id, a, at), fx)| refund_text(id, *a, *at, fx, t)).collect(),
            reference: p.payment_intent,
        })
        .collect();
    Ok(CardPanelView {
        ready,
        link_url: link.as_ref().map(|l| l.url.clone()).unwrap_or_default(),
        link_amount: link.as_ref().map(|l| fmt_money(l.amount)).unwrap_or_default(),
        link_stale: link.as_ref().is_some_and(|l| l.amount != sum.owed()),
        may_link: ready && sum.number.is_some() && sum.owed() > 0,
        payments,
    })
}

/// Makes (or keeps) the Stripe link for the invoice's open balance; returns its address.
pub(crate) fn make_payment_link(s: &Ctx, invoice_id: Id) -> R<String> {
    crate::integrations::stripe::ensure_link(&s.srv, invoice_id, now())
}

/// One refund in words (#72, #75): what it did to the invoice and to the client's credit.
fn refund_text(id: &str, amount: Cents, at: Ts, fx: &psa_store::RefundEffect, now: Ts) -> String {
    let mut parts = vec![];
    if fx.credit_back > 0 {
        parts.push(format!("{} of the client's unused credit taken back", fmt_money(fx.credit_back)));
    }
    if fx.other_invoices > 0 {
        parts.push(format!("{} reopened on invoices the credit had paid", fmt_money(fx.other_invoices)));
    }
    if fx.reopened > 0 {
        parts.push(format!("{} reopened on this invoice", fmt_money(fx.reopened)));
    }
    let what = if parts.is_empty() { String::new() } else { format!("; {}", parts.join("; ")) };
    format!("Refunded {} on {} ({id}){what}", fmt_money(amount), short_local(at, now))
}
