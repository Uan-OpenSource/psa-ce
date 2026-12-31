//! Invoice commands (#19, #20, #21): thin wrappers over the Desk; every number is formatted by
//! the core.

use super::*;

pub(crate) fn period_text(start: &str, last: &str) -> String {
    match (parse_date(start), parse_date(last)) {
        (Ok(s), Ok(l)) => fmt_period(&Period { start: s, end: l.succ_opt().unwrap_or(l) }),
        _ => format!("{start} \u{2013} {last}"),
    }
}

pub(crate) fn short_date(d: &Option<String>) -> String {
    d.as_deref().and_then(|x| parse_date(x).ok()).map(fmt_date_short).unwrap_or_default()
}

#[derive(Serialize)]
pub(crate) struct InvoiceRowView {
    summary: InvoiceSummary,
    /// The number, or "Draft".
    number: String,
    period: String,
    issued: String,
    due: String,
    total: String,
    /// What is still owed, "$0.00" when paid.
    balance: String,
    state_label: String,
}

pub(crate) fn row_view(s: InvoiceSummary) -> InvoiceRowView {
    InvoiceRowView {
        number: s.number.clone().unwrap_or_else(|| "Draft".into()),
        period: period_text(&s.period_start, &s.period_end),
        issued: short_date(&s.issued_on),
        due: short_date(&s.due_on),
        total: fmt_money(s.total),
        balance: fmt_money(s.owed()),
        state_label: if s.state == InvoiceState::Finalized && s.owed() == 0 {
            if s.paid == 0 { "Credited".into() } else { "Paid".into() }
        } else if s.paid > 0 || s.credited > 0 {
            "Part paid".into()
        } else {
            s.state.label().into()
        },
        summary: s,
    }
}

#[derive(Serialize)]
pub(crate) struct InvoiceLineView {
    line: InvoiceLine,
    quantity: String,
    unit_price: String,
    amount: String,
    tax: String,
}

#[derive(Serialize)]
pub(crate) struct BilledTimeView {
    line_id: Id,
    reference: String,
    title: String,
    date: String,
    hours: String,
}

#[derive(Serialize)]
pub(crate) struct InvoiceView {
    row: InvoiceRowView,
    invoice: Invoice,
    terms: String,
    tax_label: String,
    lines: Vec<InvoiceLineView>,
    subtotal: String,
    tax: String,
    total: String,
    time: Vec<BilledTimeView>,
    /// On a draft: the number finalizing would give it now ("INV-00058").
    next_number: Option<String>,
    /// Overdue reminders this invoice has had (#57), in sentences.
    reminders: Vec<String>,
    /// "Products $90.00: cost $50.00, margin $40.00 (44%)" when it has product lines (#33).
    product_margin: Option<String>,
    /// A one-off invoice made from a quote (#41): the quote's reference and id.
    quote: Option<String>,
    quote_id: Option<Id>,
    /// A fixed-fee project milestone's invoice (#39): "Project: phase".
    project: Option<String>,
}

pub(crate) fn invoice_view(d: &Desk, id: Id) -> R<InvoiceView> {
    let inv = d.invoice(id)?;
    let months = d.invoice_line_months(id)?;
    let lines = inv
        .lines
        .iter()
        .map(|l| InvoiceLineView {
            quantity: l.quantity_for(months.get(&l.id).copied().unwrap_or(1)),
            unit_price: l.price_text(),
            amount: fmt_money(l.amount),
            tax: fmt_money(l.tax),
            line: l.clone(),
        })
        .collect();
    let time = d
        .billed_time(id)?
        .into_iter()
        .map(|b| BilledTimeView {
            line_id: b.line_id,
            reference: b.reference,
            title: b.title,
            date: parse_date(&b.on).map(fmt_date_short).unwrap_or(b.on),
            hours: format!("{} h", fmt_hours(b.minutes)),
        })
        .collect();
    let terms = match (&inv.issued_on, &inv.due_on) {
        (Some(i), Some(du)) => match (parse_date(i), parse_date(du)) {
            (Ok(a), Ok(b)) => fmt_terms((b - a).num_days()),
            _ => String::new(),
        },
        _ => fmt_terms(d.terms_for(inv.client_id)?),
    };
    Ok(InvoiceView {
        row: row_view(d.invoice_summary(id)?),
        terms,
        tax_label: if inv.tax_region.is_empty() { "No tax".into() } else { format!("{} {}", inv.tax_region, fmt_percent(inv.tax_rate_ppm)) },
        lines,
        subtotal: fmt_money(inv.totals.subtotal),
        tax: fmt_money(inv.totals.tax),
        total: fmt_money(inv.totals.total),
        time,
        next_number: if inv.state == InvoiceState::Draft { Some(d.invoice_numbering()?.next_ref()) } else { None },
        reminders: reminders::reminder_lines(d, id)?,
        product_margin: d.invoice_product_margin(id)?.map(|m| format!("Products {}: cost {}, margin {}{}", fmt_money(m.price), fmt_money(m.cost), fmt_money(m.margin), m.percent.map(|p| format!(" ({p}%)")).unwrap_or_default())),
        quote: d.invoice_quote(id)?.map(|x| x.1),
        quote_id: d.invoice_quote(id)?.map(|x| x.0),
        project: d.invoice_project(id)?.map(|x| x.1),
        invoice: inv,
    })
}

/// Invoices newest first: one client's or everyone's, one state, or a set a figure opens (#58).
pub(crate) fn invoices(s: &Ctx, client_id: Option<Id>, state: Option<InvoiceState>, set: Option<InvoiceSet>) -> R<Vec<InvoiceRowView>> {
    let d = s.desk()?;
    let list = match set {
        Some(x) => d.invoice_set(client_id, x, now())?,
        None => d.invoices(client_id, state)?,
    };
    Ok(list.into_iter().map(row_view).collect())
}

pub(crate) fn invoice(s: &Ctx, id: Id) -> R<InvoiceView> {
    invoice_view(&*s.desk()?, id)
}

/// Drafts for every contract client's period that `on` falls in; a sentence saying what was made.
pub(crate) fn generate_invoices(s: &Ctx, on: String) -> R<String> {
    let day = parse_date(&on)?;
    let rep = s.desk()?.generate_invoices(day, now())?;
    let n = rep.made.len();
    let mut out = match n {
        0 => "No new drafts.".to_string(),
        1 => "1 draft made.".to_string(),
        _ => format!("{n} drafts made."),
    };
    if rep.already > 0 {
        out += &format!(" {} already invoiced for that period.", rep.already);
    }
    if rep.nothing > 0 {
        out += &format!(" {} with nothing to bill.", rep.nothing);
    }
    Ok(out)
}

pub(crate) fn generate_invoice(s: &Ctx, client_id: Id, on: String) -> R<Id> {
    let day = parse_date(&on)?;
    s.desk()?.generate_invoice(client_id, day, now())
}

pub(crate) fn remove_invoice_line(s: &Ctx, invoice_id: Id, line_id: Id) -> R<()> {
    s.desk()?.remove_invoice_line(invoice_id, line_id)
}

/// A pending charge in the draft's panel (#51).
#[derive(Serialize)]
pub(crate) struct PendingChargeView {
    id: Id,
    ticket: String,
    title: String,
    status: String,
    item: String,
    quantity: String,
    amount: String,
    on: String,
}

#[derive(Serialize)]
pub(crate) struct PendingChargesView {
    rows: Vec<PendingChargeView>,
    /// "$462.50" over every row.
    total: String,
}

/// The invoice client's pending charges (any date: a late charge may still go on this draft).
pub(crate) fn pending_charges(s: &Ctx, invoice_id: Id) -> R<PendingChargesView> {
    let d = s.desk()?;
    let inv = d.invoice(invoice_id)?;
    let items = d.charge_items()?;
    let list = d.pending_charges(inv.client_id, &[], None)?;
    let status_names: HashMap<Id, String> = d.status_defs()?.into_iter().map(|s| (s.id, s.name)).collect();
    let total: Cents = list.iter().map(|p| p.charge.amount).sum();
    Ok(PendingChargesView {
        rows: list
            .into_iter()
            .map(|p| {
                let (ticket, title, status) = p.ticket.clone().map(|(r, t, st)| (r, t, status_names.get(&st).cloned().unwrap_or_default())).unwrap_or_default();
                PendingChargeView {
                    id: p.charge.id,
                    ticket,
                    title,
                    status,
                    item: items.iter().find(|i| i.id == p.charge.item_id).map(|i| i.name.clone()).unwrap_or_else(|| p.charge.description.clone()),
                    quantity: fmt_quantity(p.charge.unit, p.charge.quantity - p.charge.prepaid_minutes),
                    amount: fmt_money(p.charge.amount),
                    on: p.charge.on.clone(),
                }
            })
            .collect(),
        total: fmt_money(total),
    })
}

pub(crate) fn add_charges_to_invoice(s: &Ctx, invoice_id: Id, charge_ids: Vec<Id>) -> R<usize> {
    s.desk()?.add_charges_to_invoice(invoice_id, &charge_ids)
}

pub(crate) fn add_invoice_line(s: &Ctx, invoice_id: Id, description: String, amount: String, taxable: bool) -> R<Id> {
    if description.trim().is_empty() {
        return Err("Describe the line.".into());
    }
    let t = amount.trim();
    let (neg, body) = match t.strip_prefix('-') {
        Some(b) => (true, b),
        None => (false, t),
    };
    let cents = parse_money(body).map_err(|x| format!("Amount: {x}"))?;
    s.desk()?.add_invoice_line(invoice_id, &description, if neg { -cents } else { cents }, taxable)
}

/// Puts a product on a draft (#33): quantity and price as typed (empty price: the product's).
pub(crate) fn add_invoice_product(s: &Ctx, invoice_id: Id, item_id: Id, quantity: String, price: String) -> R<Id> {
    let q = parse_count(&quantity, "quantity", QUANTITY_MAX)?;
    let p = if price.trim().is_empty() { None } else { Some(parse_money(&price).map_err(|x| format!("Price: {x}"))?) };
    let by = s.me()?;
    s.desk()?.add_invoice_product(invoice_id, item_id, q, p, by, now())
}

pub(crate) fn set_invoice_line_text(s: &Ctx, invoice_id: Id, line_id: Id, text: String) -> R<()> {
    s.desk()?.set_invoice_line_text(invoice_id, line_id, &text)
}

pub(crate) fn delete_draft(s: &Ctx, invoice_id: Id) -> R<()> {
    s.desk()?.delete_draft(invoice_id)
}

pub(crate) fn finalize_invoice(s: &Ctx, invoice_id: Id) -> R<String> {
    let by = s.user_id()?;
    s.desk()?.finalize_invoice_by(invoice_id, Some(by), now())
}

pub(crate) fn today(s: &Ctx) -> R<String> {
    Ok(date_text(s.desk()?.today(now())?))
}

/// A finalized invoice as a PDF: the server makes it, the desktop saves it on its own computer
/// (`<data folder>/Printed/Invoices/<NUMBER>.pdf`) and opens it there (#20, #28).
#[derive(Serialize, Deserialize)]
pub struct PdfFile {
    /// The file name, from the invoice number.
    pub name: String,
    /// The PDF, base64.
    pub pdf: String,
}

pub(crate) fn save_invoice_pdf(s: &Ctx, invoice_id: Id) -> R<PdfFile> {
    let d = s.desk()?;
    let inv = d.invoice(invoice_id)?;
    let months = d.invoice_line_months(invoice_id)?;
    let sum = d.invoice_summary(invoice_id)?;
    let logo = d.logo()?.map(|(b, _)| b);
    let bytes = psa_pdf::invoice_pdf_styled(&inv, &months, sum.paid, sum.credited, logo.as_deref(), &d.pdf_template(PdfKind::Invoice)?, None)?;
    Ok(PdfFile { name: psa_pdf::invoice_file_name(&inv).unwrap_or_default(), pdf: base64(&bytes) })
}

// ------------------------------------------------------------ payments and ageing (#21)

#[derive(Serialize)]
pub(crate) struct PaymentView {
    payment: Payment,
    date: String,
    method: String,
    amount: String,
}

#[derive(Serialize)]
pub(crate) struct InvoicePaymentsView {
    payments: Vec<PaymentView>,
    paid: String,
    /// Credit notes and credit on account that settled part of it (#34), "" when none.
    credited: String,
    /// Card refunds that reopened the balance (#72), "" when none.
    refunded: String,
    /// Each such refund: "Dec 15 \u{b7} Card refund (re_...)" and its amount.
    refunds: Vec<RefundView>,
    balance: String,
    /// The balance as typed in the amount box ("236.56"), empty when paid.
    balance_input: String,
    methods: Vec<Choice<PaymentMethod>>,
}

#[derive(Serialize)]
pub(crate) struct RefundView {
    date: String,
    method: String,
    amount: String,
}

pub(crate) fn payment_view(p: Payment) -> PaymentView {
    PaymentView {
        date: parse_date(&p.received_on).map(fmt_date_short).unwrap_or_default(),
        method: if p.reference.is_empty() { p.method.label().to_string() } else { format!("{} \u{b7} {}", p.method.label(), p.reference) },
        amount: fmt_money(p.amount),
        payment: p,
    }
}

pub(crate) fn invoice_payments(s: &Ctx, invoice_id: Id) -> R<InvoicePaymentsView> {
    let d = s.desk()?;
    let sum = d.invoice_summary(invoice_id)?;
    let owed = sum.owed();
    let t = now();
    let refunds = d.invoice_refunds(invoice_id)?;
    let refunded: Cents = refunds.iter().map(|r| r.1).sum();
    Ok(InvoicePaymentsView {
        refunded: if refunded > 0 { fmt_money(refunded) } else { String::new() },
        refunds: refunds.into_iter().map(|(id, a, at)| RefundView { date: short_local(at, t), method: format!("Card refund \u{b7} Stripe {id}"), amount: format!("-{}", fmt_money(a)) }).collect(),
        payments: d.invoice_payments(invoice_id)?.into_iter().map(payment_view).collect(),
        paid: fmt_money(sum.paid),
        credited: if sum.credited > 0 { fmt_money(sum.credited) } else { String::new() },
        balance: fmt_money(owed),
        balance_input: if owed > 0 { money_input(owed) } else { String::new() },
        methods: PaymentMethod::ALL.iter().map(|m| Choice { key: *m, label: m.label() }).collect(),
    })
}

/// Records a payment; the sentence says when part of it became credit on account (#34).
pub(crate) fn record_payment(s: &Ctx, invoice_id: Id, received_on: String, amount: String, method: PaymentMethod, reference: String) -> R<String> {
    let amount = parse_money(&amount).map_err(|x| format!("Amount: {x}"))?;
    let on = parse_date(&received_on)?;
    let by = s.user_id()?;
    let mut d = s.desk()?;
    let owed = d.invoice_summary(invoice_id)?.owed();
    d.record_payment_by(invoice_id, on, amount, method, &reference, Some(by), now())?;
    let (_, rest) = split_credit(amount, owed);
    Ok(if rest > 0 { format!("Payment recorded. The invoice is paid; {} more than it owed is credit on account.", fmt_money(rest)) } else { "Payment recorded.".into() })
}

#[derive(Serialize)]
pub(crate) struct AgeingRow {
    client_id: Id,
    client: String,
    current: String,
    days_1_30: String,
    days_31_60: String,
    over_60: String,
    total: String,
}

#[derive(Serialize)]
pub(crate) struct AgeingView {
    rows: Vec<AgeingRow>,
    sum: AgeingRow,
    today: String,
}

pub(crate) fn ageing_row(client_id: Id, client: String, a: &Ageing) -> AgeingRow {
    let m = |c: Cents| if c == 0 { String::new() } else { fmt_money(c) };
    AgeingRow { client_id, client, current: m(a.current), days_1_30: m(a.days_1_30), days_31_60: m(a.days_31_60), over_60: m(a.over_60), total: fmt_money(a.total) }
}

pub(crate) fn money_owed(s: &Ctx) -> R<AgeingView> {
    let d = s.desk()?;
    let (rows, sum) = d.ageing_by_client(now())?;
    Ok(AgeingView {
        rows: rows.iter().map(|(id, name, a)| ageing_row(*id, name.clone(), a)).collect(),
        sum: ageing_row(0, "All clients".into(), &sum),
        today: fmt_date_short(d.today(now())?),
    })
}

#[derive(Serialize)]
pub(crate) struct InvoiceNumberingView {
    numbering: InvoiceNumbering,
    /// The highest number already given, 0 when none.
    last_issued: i64,
    /// The next finalized invoice's number in this numbering.
    next_ref: String,
}

impl InvoiceNumberingView {
    pub(crate) fn new(numbering: InvoiceNumbering, last_issued: i64) -> InvoiceNumberingView {
        InvoiceNumberingView { next_ref: numbering.next_ref(), last_issued, numbering }
    }
}

pub(crate) fn invoice_numbering(s: &Ctx) -> R<InvoiceNumberingView> {
    let d = s.desk()?;
    let numbering = d.invoice_numbering()?;
    Ok(InvoiceNumberingView::new(numbering, d.last_invoice_number()?))
}

/// The core's verdict on an invoice numbering while it is typed: the next number, or the refusal.
pub(crate) fn preview_invoice_numbering(s: &Ctx, numbering: InvoiceNumbering) -> R<String> {
    validate_invoice_numbering(&numbering, s.desk()?.last_invoice_number()?)?;
    Ok(numbering.next_ref())
}

pub(crate) fn set_invoice_numbering(s: &Ctx, numbering: InvoiceNumbering) -> R<()> {
    s.desk()?.set_invoice_numbering(&numbering)
}
