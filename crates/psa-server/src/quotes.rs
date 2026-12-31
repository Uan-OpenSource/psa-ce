//! Quotes (#41): the list, the editor's view, saving the newest draft, sending (email with the
//! PDF, or marked sent by hand), the client's answer recorded by staff, new versions, and
//! converting an accepted quote into a contract (its services) and a one-off draft invoice (the
//! rest). Converting also needs the target's own permission: Contracts: create for a contract,
//! Invoices: create for an invoice.

use crate::*;
use psa_store::NewMail;

#[derive(Serialize)]
pub(crate) struct QuoteRowView {
    id: Id,
    client_id: Id,
    client: String,
    reference: String,
    title: String,
    state: QuoteState,
    state_label: &'static str,
    valid_until: String,
    one_off: String,
    monthly: String,
    /// "Contract, invoice" once converted.
    became: String,
}

#[derive(Serialize)]
pub(crate) struct QuoteLineView {
    line: QuoteLine,
    kind_label: &'static str,
    quantity: String,
    price: String,
    amount: String,
    tax: String,
    /// Where the line went once used ("Project: Server migration", "Invoice (draft)"), else "".
    used: String,
}

/// What a quote made, with its undo.
#[derive(Serialize)]
pub(crate) struct QuoteLinkView {
    target: QuoteTarget,
    id: Id,
    /// "Project: Server migration", "Invoice INV-00007", "Invoice (draft)", "Contract: ...".
    label: String,
    /// Still untouched, so the conversion can be undone and its lines freed.
    may_undo: bool,
}

#[derive(Serialize)]
pub(crate) struct QuoteVersionView {
    id: Id,
    version: i64,
    reference: String,
    state: QuoteState,
    state_label: &'static str,
    valid_until: String,
    notes: String,
    lines: Vec<QuoteLineView>,
    one_off: String,
    one_off_tax: String,
    monthly: String,
    monthly_tax: String,
    /// Price minus cost on products and labour, for us only (never printed).
    margin: String,
    tax_label: String,
    /// "Sent Dec 14 10:38 by Avery Tech".
    sent: String,
    /// "Accepted by Pat Lee (PO 4471), recorded Dec 15 09:10 by Avery Tech".
    answer: String,
}

#[derive(Serialize)]
pub(crate) struct QuoteView {
    id: Id,
    client_id: Id,
    client: String,
    contact_id: Option<Id>,
    title: String,
    number: Option<String>,
    reference: String,
    state: QuoteState,
    state_label: &'static str,
    /// The newest version as the editor shows it.
    form: QuoteForm,
    /// Newest first.
    versions: Vec<QuoteVersionView>,
    may_edit: bool,
    may_send: bool,
    may_answer: bool,
    may_new_version: bool,
    may_discard: bool,
    contract_id: Option<Id>,
    project_id: Option<Id>,
    /// Everything it made (#73), with the undo while untouched.
    links: Vec<QuoteLinkView>,
    /// What converting can still make from the lines not used yet: "contract", "invoice", "project".
    may_convert: Vec<String>,
    /// What it quoted and what was billed of it, both before tax (#75: its one-off lines and the
    /// months its contract has billed; finalized invoices, contract, milestones, and the time and
    /// charges on its project's tickets); "" while nothing was converted.
    quoted: String,
    billed: String,
    /// Where the billed figure came from: "invoices $x, contract $y, ...", only the parts there are.
    billed_parts: String,
}

#[derive(Serialize)]
pub(crate) struct QuotePick {
    id: Id,
    name: String,
    kind: QuoteLineKind,
    /// "$899.00 each", "$125.00/h", "$45.00/mo".
    price: String,
    price_input: String,
    taxable: bool,
}

#[derive(Serialize)]
pub(crate) struct QuotePicks {
    items: Vec<QuotePick>,
    valid_days: i64,
}

#[derive(Serialize)]
pub(crate) struct QuoteNumberingView {
    numbering: QuoteNumbering,
    last_issued: i64,
    example: String,
}

fn kind_label(k: QuoteLineKind) -> &'static str {
    match k {
        QuoteLineKind::Product => "Product",
        QuoteLineKind::Labour => "Labour",
        QuoteLineKind::Service => "Service (monthly)",
        QuoteLineKind::Custom => "Other",
    }
}

fn who(d: &Desk, id: Option<Id>) -> String {
    id.and_then(|i| d.techs().ok()?.into_iter().find(|t| t.id == i).map(|t| t.name)).unwrap_or_default()
}

fn shown_state(d: &Desk, v: &QuoteVersion) -> R<QuoteState> {
    Ok(quote_state(v.state, parse_date(&v.valid_until)?, d.today(now())?))
}

/// "2027-01-13" as "Jan 13, 2027".
fn date_words(s: &str) -> String {
    parse_date(s).map(|d| d.format("%b %-d, %Y").to_string()).unwrap_or_else(|_| s.to_string())
}

fn target_label(d: &Desk, target: QuoteTarget, id: Id) -> String {
    match target {
        QuoteTarget::Project => format!("Project: {}", d.project(id).map(|p| p.name).unwrap_or_default()),
        QuoteTarget::Contract => format!("Contract: {}", d.contract(id).map(|c| c.name).unwrap_or_default()),
        QuoteTarget::Invoice => match d.invoice_summary(id).ok().and_then(|i| i.number) {
            Some(n) => format!("Invoice {n}"),
            None => "Invoice (draft)".to_string(),
        },
    }
}

fn used_label(d: &Desk, q: &Quote, line_id: Id) -> String {
    q.uses.iter().find(|u| u.line_id == line_id).map(|u| target_label(d, u.target, u.target_id)).unwrap_or_default()
}

fn version_view(d: &Desk, q: &Quote, v: &QuoteVersion) -> R<QuoteVersionView> {
    let st = shown_state(d, v)?;
    let t = quote_totals(&v.lines, v.tax_rate_ppm);
    let lines = v
        .lines
        .iter()
        .map(|l| QuoteLineView {
            kind_label: kind_label(l.kind),
            quantity: if l.kind == QuoteLineKind::Labour { format!("{} h", quote_hours_text(l.quantity)) } else { l.quantity.to_string() },
            price: match l.kind {
                QuoteLineKind::Labour => format!("{}/h", fmt_money(l.unit_price)),
                QuoteLineKind::Service => format!("{}/mo", fmt_money(l.unit_price)),
                _ => fmt_money(l.unit_price),
            },
            amount: fmt_money(l.amount()),
            tax: fmt_money(line_tax(l.amount(), l.taxable, v.tax_rate_ppm)),
            used: used_label(d, q, l.id),
            line: l.clone(),
        })
        .collect();
    let sent = match v.sent_at {
        Some(t) => format!("Sent {}{}", short_local(t, now()), match who(d, v.sent_by) { n if n.is_empty() => String::new(), n => format!(" by {n}") }),
        None => String::new(),
    };
    let answer = match &v.answer {
        Some(a) => format!(
            "{} by {}{}, recorded {}{}",
            if a.accepted { "Accepted" } else { "Declined" },
            a.client_person,
            if a.note.is_empty() { String::new() } else { format!(" ({})", a.note) },
            short_local(a.at, now()),
            match who(d, a.by.parse().ok()) { n if n.is_empty() => String::new(), n => format!(" by {n}") }
        ),
        None => String::new(),
    };
    Ok(QuoteVersionView {
        id: v.id,
        version: v.version,
        reference: quote_reference(q.number.as_deref(), v.version),
        state: st,
        state_label: st.label(),
        valid_until: v.valid_until.clone(),
        notes: v.notes.clone(),
        lines,
        one_off: fmt_money(t.one_off),
        one_off_tax: fmt_money(t.one_off_tax),
        monthly: fmt_money(t.monthly),
        monthly_tax: fmt_money(t.monthly_tax),
        margin: fmt_money(t.margin),
        tax_label: if v.tax_region.is_empty() { "No tax".into() } else { format!("{} {}", v.tax_region, fmt_percent(v.tax_rate_ppm.unwrap_or(0))) },
        sent,
        answer,
    })
}

fn row_view(d: &Desk, q: &Quote, client: String) -> R<QuoteRowView> {
    let v = q.newest();
    let st = shown_state(d, v)?;
    let t = quote_totals(&v.lines, v.tax_rate_ppm);
    let mut became = vec![];
    if q.contract_id.is_some() {
        became.push("Contract");
    }
    if !q.invoice_ids.is_empty() {
        became.push("Invoice");
    }
    if q.project_id.is_some() {
        became.push("Project");
    }
    Ok(QuoteRowView {
        id: q.id,
        client_id: q.client_id,
        client,
        reference: q.reference(),
        title: q.title.clone(),
        state: st,
        state_label: st.label(),
        valid_until: v.valid_until.clone(),
        one_off: if t.one_off > 0 { fmt_money(t.one_off + t.one_off_tax) } else { String::new() },
        monthly: if t.monthly > 0 { fmt_money(t.monthly + t.monthly_tax) } else { String::new() },
        became: became.join(", "),
    })
}

pub(crate) fn quotes(s: &Ctx, client_id: Option<Id>) -> R<Vec<QuoteRowView>> {
    let d = s.desk()?;
    d.quotes(client_id)?.into_iter().map(|r| row_view(&d, &r.quote, r.client)).collect()
}

pub(crate) fn quote(s: &Ctx, id: Id) -> R<QuoteView> {
    let d = s.desk()?;
    quote_view(&d, id)
}

fn quote_view(d: &Desk, id: Id) -> R<QuoteView> {
    let q = d.quote(id)?;
    let v = q.newest();
    let st = shown_state(d, v)?;
    let ok = |a| quote_may(st, a).is_ok();
    let mut may_convert = vec![];
    if st == QuoteState::Accepted {
        let free = |t| quote_pick_lines(&v.lines, &q.uses, t, &[]).map(|l| !l.is_empty()).unwrap_or(false);
        if q.contract_id.is_none() && free(QuoteTarget::Contract) {
            may_convert.push("contract".to_string());
        }
        if free(QuoteTarget::Invoice) {
            may_convert.push("invoice".to_string());
        }
        if q.project_id.is_none() && free(QuoteTarget::Project) {
            may_convert.push("project".to_string());
        }
    }
    let mut links = vec![];
    if let Some(c) = q.contract_id {
        let untouched = d.conversion_untouched(QuoteTarget::Contract, c);
        links.push(QuoteLinkView { target: QuoteTarget::Contract, id: c, label: target_label(d, QuoteTarget::Contract, c), may_undo: untouched });
    }
    if let Some(p) = q.project_id {
        links.push(QuoteLinkView { target: QuoteTarget::Project, id: p, label: target_label(d, QuoteTarget::Project, p), may_undo: d.conversion_untouched(QuoteTarget::Project, p) });
    }
    for i in &q.invoice_ids {
        let draft = d.invoice_summary(*i).map(|s| s.number.is_none()).unwrap_or(false);
        links.push(QuoteLinkView { target: QuoteTarget::Invoice, id: *i, label: target_label(d, QuoteTarget::Invoice, *i), may_undo: draft });
    }
    let (quoted, billed) = if links.is_empty() { (String::new(), String::new()) } else { d.quote_quoted_billed(id).map(|(a, b)| (fmt_money(a), fmt_money(b)))? };
    let billed_parts = if links.is_empty() {
        String::new()
    } else {
        let b = d.quote_billed_parts(id)?;
        [("invoices", b.invoices), ("contract", b.contract), ("project milestones", b.milestones), ("project time", b.time), ("project charges", b.charges)]
            .iter()
            .filter(|(_, c)| *c > 0)
            .map(|(w, c)| format!("{w} {}", fmt_money(*c)))
            .collect::<Vec<_>>()
            .join(", ")
    };
    Ok(QuoteView {
        id: q.id,
        client_id: q.client_id,
        client: d.client(q.client_id)?.name,
        contact_id: q.contact_id,
        title: q.title.clone(),
        number: q.number.clone(),
        reference: q.reference(),
        state: st,
        state_label: st.label(),
        form: QuoteForm { id: Some(q.id), client_id: q.client_id, contact_id: q.contact_id, title: q.title.clone(), valid_until: v.valid_until.clone(), notes: v.notes.clone(), lines: v.lines.iter().map(quote_line_form).collect() },
        versions: q.versions.iter().rev().map(|x| version_view(d, &q, x)).collect::<R<Vec<_>>>()?,
        may_edit: ok(QuoteAct::Edit),
        may_send: ok(QuoteAct::Send),
        may_answer: ok(QuoteAct::Accept) || ok(QuoteAct::Decline),
        may_new_version: ok(QuoteAct::NewVersion),
        may_discard: v.state == QuoteState::Draft,
        contract_id: q.contract_id,
        project_id: q.project_id,
        links,
        may_convert,
        quoted,
        billed,
        billed_parts,
    })
}

/// What a line can be quoted from: products and labour from the charge catalog, monthly
/// services (fixed fee or per unit), all active.
pub(crate) fn quote_picks(s: &Ctx) -> R<QuotePicks> {
    let d = s.desk()?;
    let mut items: Vec<QuotePick> = d
        .charge_items()?
        .into_iter()
        .filter(|i| !i.retired)
        .map(|i| {
            let labour = i.unit == ChargeUnit::Hour;
            QuotePick { id: i.id, name: i.name, kind: if labour { QuoteLineKind::Labour } else { QuoteLineKind::Product }, price: if labour { format!("{}/h", fmt_money(i.price)) } else { format!("{} each", fmt_money(i.price)) }, price_input: money_input(i.price), taxable: i.taxable }
        })
        .collect();
    items.extend(d.services()?.into_iter().filter(|x| !x.retired && matches!(x.method, BillingMethod::Fixed | BillingMethod::PerUnit)).map(|x| QuotePick {
        id: x.id,
        name: x.name,
        kind: QuoteLineKind::Service,
        price: format!("{}/mo", fmt_money(x.rate)),
        price_input: money_input(x.rate),
        taxable: x.taxable,
    }));
    Ok(QuotePicks { items, valid_days: d.quote_numbering()?.valid_days })
}

/// A new quote needs Quotes: create; changing a draft Quotes: edit.
pub(crate) fn save_quote(s: &Ctx, form: QuoteForm) -> R<Id> {
    s.access()?.require(Permission::Can(Area::Quotes, if form.id.is_some() { Verb::Edit } else { Verb::Create }))?;
    let by = s.me()?;
    s.desk()?.save_quote(&form, by, now())
}

pub(crate) fn quote_recipients(s: &Ctx, id: Id) -> R<Vec<Recipient>> {
    let d = s.desk()?;
    let q = d.quote(id)?;
    let mut out: Vec<Recipient> = d.contacts(q.client_id)?.into_iter().filter(|c| validate_address(&c.email).is_ok()).map(|c| Recipient { name: c.name, email: c.email }).collect();
    // The quote's own contact first.
    if let Some(c) = q.contact_id.and_then(|c| d.contacts(q.client_id).ok()?.into_iter().find(|x| x.id == c)) {
        out.sort_by_key(|r| r.email != c.email);
    }
    Ok(out)
}

/// Sends the newest version: marks it sent (numbering the quote the first time), then emails it
/// with its PDF to `to`. An empty `to` only marks it sent (handed over another way).
pub(crate) fn send_quote(s: &Ctx, id: Id, to: String) -> R<String> {
    let by = s.me()?;
    let to = to.trim().to_string();
    if !to.is_empty() {
        validate_address(&to)?;
        let (settings, _) = s.desk()?.mail_settings()?;
        if !settings.configured() {
            return Err("Email is not set up yet. An administrator sets the mail server in Settings > Email. You can mark the quote sent instead.".into());
        }
    }
    let (m, reference) = {
        let mut d = s.desk()?;
        let v = d.mark_quote_sent(id, by, now())?;
        let q = d.quote(id)?;
        let reference = quote_reference(q.number.as_deref(), v.version);
        if to.is_empty() {
            return Ok(format!("{reference} is marked sent."));
        }
        let company = d.company()?.name;
        let contact = d.contacts(q.client_id)?.into_iter().find(|c| c.email.trim().eq_ignore_ascii_case(&to)).map(|c| c.name).unwrap_or_default();
        let out = compose_quote(&d.mail_template(MailTemplateKind::Quote)?, &company, &reference, &q.title, &quote_totals(&v.lines, v.tax_rate_ppm), &date_words(&v.valid_until), &contact);
        let (subject, body) = (out.subject, out.body);
        (NewMail { kind: Some(MailKind::Quote), to, subject, body, quote_version_id: Some(v.id), ..Default::default() }, reference)
    };
    queue_and_send(s, m).map(|r| format!("{reference}: {r}"))
}

pub(crate) fn record_quote_answer(s: &Ctx, id: Id, accepted: bool, client_person: String, note: String) -> R<String> {
    let by = s.me()?;
    let mut d = s.desk()?;
    d.record_quote_answer(id, accepted, &client_person, &note, by, now())?;
    Ok(format!("{} recorded as {}.", d.quote(id)?.reference(), if accepted { "accepted" } else { "declined" }))
}

pub(crate) fn new_quote_version(s: &Ctx, id: Id) -> R<i64> {
    s.desk()?.new_quote_version(id, now())
}

pub(crate) fn discard_quote_draft(s: &Ctx, id: Id) -> R<bool> {
    s.desk()?.discard_quote_draft(id)
}

/// `target`: "contract" (with `start_on`; the quote's unused services), "invoice" (the chosen
/// unused one-off lines `line_ids`, empty for all) or "project" (the same lines; `billing` is
/// "fixed_fee" or "time_and_materials"). Returns the new record's id. Accepting a quote makes
/// none of these (#73); each is its own action.
pub(crate) fn convert_quote(s: &Ctx, id: Id, target: String, start_on: String, line_ids: Vec<Id>, billing: String) -> R<Id> {
    let a = s.access()?;
    match target.as_str() {
        "contract" => {
            a.require(Permission::Can(Area::Contracts, Verb::Create))?;
            s.desk()?.quote_to_contract(id, &start_on, now())
        }
        "invoice" => {
            a.require(Permission::Can(Area::Invoices, Verb::Create))?;
            s.desk()?.quote_to_invoice(id, &line_ids, now())
        }
        "project" => {
            a.require(Permission::Can(Area::Projects, Verb::Create))?;
            let by = s.me()?;
            let billing = match billing.as_str() {
                "fixed_fee" => ProjectBilling::FixedFee,
                "time_and_materials" => ProjectBilling::TimeAndMaterials,
                _ => return Err("Choose how the project is billed: a fixed fee or time and materials.".into()),
            };
            s.desk()?.quote_to_project(id, &line_ids, billing, by, now())
        }
        _ => Err(format!("internal error: there is no conversion to {target}")),
    }
}

/// Undoes one conversion of the quote while what it made is untouched; the lines are free again.
pub(crate) fn undo_quote_conversion(s: &Ctx, id: Id, target: String, target_id: Id) -> R<()> {
    let target = match target.as_str() {
        "contract" => QuoteTarget::Contract,
        "invoice" => QuoteTarget::Invoice,
        "project" => QuoteTarget::Project,
        _ => return Err(format!("internal error: there is no conversion to {target}")),
    };
    let a = s.access()?;
    a.require(Permission::Can(match target { QuoteTarget::Contract => Area::Contracts, QuoteTarget::Invoice => Area::Invoices, QuoteTarget::Project => Area::Projects }, Verb::Create))?;
    s.desk()?.undo_quote_conversion(id, target, target_id)
}

/// The version as a PDF, saved by the desktop in its documents folder's Quotes.
pub(crate) fn save_quote_pdf(s: &Ctx, id: Id, version: Option<i64>) -> R<SavedFile> {
    let d = s.desk()?;
    let q = d.quote(id)?;
    let v = match version {
        Some(n) => q.versions.iter().find(|v| v.version == n).ok_or("That version does not exist.")?,
        None => q.newest(),
    };
    let (name, bytes) = quote_pdf_bytes(&d, &q, v)?;
    Ok(SavedFile { folder: "Quotes".into(), name, data: base64(&bytes) })
}

pub(crate) fn quote_pdf_bytes(d: &Desk, q: &Quote, v: &QuoteVersion) -> R<(String, Vec<u8>)> {
    let company = d.company()?;
    let client = d.client(q.client_id)?.name;
    let contact = q.contact_id.and_then(|c| d.contacts(q.client_id).ok()?.into_iter().find(|x| x.id == c)).map(|c| c.name).unwrap_or_default();
    let logo = d.logo()?.map(|(b, _)| b);
    let bytes = psa_pdf::quote_pdf_styled(q, v, &psa_pdf::QuoteParties { company: &company, client: &client, contact: &contact }, logo.as_deref(), &d.pdf_template(PdfKind::Quote)?)?;
    Ok((psa_pdf::quote_file_name(q, v), bytes))
}

pub(crate) fn quote_numbering(s: &Ctx) -> R<QuoteNumberingView> {
    let d = s.desk()?;
    let n = d.quote_numbering()?;
    Ok(QuoteNumberingView { example: quote_number(&n, n.next), last_issued: d.last_quote_number()?, numbering: n })
}

pub(crate) fn set_quote_numbering(s: &Ctx, numbering: QuoteNumbering) -> R<()> {
    s.desk()?.set_quote_numbering(&numbering)
}
