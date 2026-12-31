//! Money at a glance (#58): the invoice list's figures and the client page's money header.

use super::*;

#[derive(Serialize)]
pub(crate) struct GlanceFigure {
    set: InvoiceSet,
    label: &'static str,
    count: i64,
    amount: String,
}

/// Drafts, Open, Overdue and Paid in the last 30 days (one client or all); each opens its list.
pub(crate) fn invoice_glance(s: &Ctx, client_id: Option<Id>) -> R<Vec<GlanceFigure>> {
    let g = s.desk()?.invoice_glance(client_id, now())?;
    Ok([(InvoiceSet::Draft, g.draft), (InvoiceSet::Open, g.open), (InvoiceSet::Overdue, g.overdue), (InvoiceSet::Paid30, g.paid_30)]
        .into_iter()
        .map(|(set, c)| GlanceFigure { set, label: set.label(), count: c.count, amount: fmt_money(c.amount) })
        .collect())
}

#[derive(Serialize)]
pub(crate) struct ClientGlanceView {
    balance: String,
    /// "12.50 h", or None when the client has never had prepaid hours.
    prepaid: Option<String>,
    credit: String,
    invoiced: String,
    invoices: i64,
}

pub(crate) fn client_glance(s: &Ctx, client_id: Id) -> R<ClientGlanceView> {
    let g = s.desk()?.client_glance(client_id, now())?;
    Ok(ClientGlanceView {
        balance: fmt_money(g.balance),
        prepaid: g.prepaid_minutes.map(|m| format!("{} h", fmt_hours(m))),
        credit: fmt_money(g.credit),
        invoiced: fmt_money(g.invoiced),
        invoices: g.invoices,
    })
}
