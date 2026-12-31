//! Billing commands (#13-#22): thin wrappers over the desk. Amounts cross as cents and as
//! the core's own formatted text; typed amounts are read by the core's `parse_money`.

use super::*;

#[derive(Serialize)]
pub(crate) struct BillingChoices {
    pub(crate) service_kinds: Vec<Choice<ServiceKind>>,
    pub(crate) billing_methods: Vec<Choice<BillingMethod>>,
}

pub(crate) fn billing_choices(_s: &Ctx) -> R<BillingChoices> {
    Ok(BillingChoices {
        service_kinds: ServiceKind::ALL.iter().map(|x| Choice { key: *x, label: x.label() }).collect(),
        billing_methods: BillingMethod::ALL.iter().map(|x| Choice { key: *x, label: x.label() }).collect(),
    })
}

// ------------------------------------------------------------ services (#13)

#[derive(Serialize)]
pub(crate) struct ServiceView {
    pub(crate) service: Service,
    /// "$125.00 / hour".
    pub(crate) rate_text: String,
    /// "125.00" for the box.
    pub(crate) rate_input: String,
    pub(crate) kind_label: &'static str,
    pub(crate) method_label: &'static str,
    /// "hour", "month", "unit".
    pub(crate) per: &'static str,
}

pub(crate) fn service_view(s: Service) -> ServiceView {
    ServiceView {
        rate_text: fmt_rate(s.rate, s.method),
        rate_input: money_input(s.rate),
        kind_label: s.kind.label(),
        method_label: s.method.label(),
        per: s.method.per(),
        service: s,
    }
}

/// A service as the form sends it: the rate as typed.
#[derive(Deserialize)]
pub(crate) struct ServiceForm {
    id: Option<Id>,
    name: String,
    kind: ServiceKind,
    method: BillingMethod,
    rate: String,
    taxable: bool,
}

pub(crate) fn services(s: &Ctx) -> R<Vec<ServiceView>> {
    Ok(s.desk()?.services()?.into_iter().map(service_view).collect())
}

pub(crate) fn save_service(s: &Ctx, form: ServiceForm) -> R<Id> {
    validate_name("service", &form.name)?;
    let rate = parse_money(&form.rate).map_err(|x| format!("Rate: {x}"))?;
    let svc = Service { id: form.id.unwrap_or(0), name: form.name, kind: form.kind, method: form.method, rate, taxable: form.taxable, retired: false };
    s.require_save(form.id)?;
    let d = s.desk()?;
    match form.id {
        Some(id) => d.update_service(&svc).map(|_| id),
        None => d.add_service(&svc),
    }
}

pub(crate) fn set_service_retired(s: &Ctx, id: Id, retired: bool) -> R<()> {
    s.desk()?.set_service_retired(id, retired)
}

// ------------------------------------------------------------ contracts (#14)

#[derive(Serialize)]
pub(crate) struct ContractRowView {
    id: Id,
    client_id: Id,
    client_name: String,
    name: String,
    start: String,
    end: String,
    state: ContractState,
    state_label: &'static str,
    /// Fixed fees a month, "$540.00".
    monthly: String,
}

#[derive(Serialize)]
pub(crate) struct LineView {
    line: ContractLine,
    service_name: String,
    kind_label: &'static str,
    rate_input: String,
    quantity_input: String,
    /// "Onsite", "Any other work type", or empty for fixed lines.
    work_type_name: String,
    /// "$540.00 / month" or "$125.00 / hour".
    charge: String,
    /// A Managed nodes line's rate card as the form shows it (#67).
    node_rates: Vec<NodeRateForm>,
}

#[derive(Serialize)]
pub(crate) struct ContractView {
    contract: Contract,
    client_name: String,
    state_label: &'static str,
    monthly: String,
    lines: Vec<LineView>,
    /// Products billed monthly (#33).
    products: Vec<ContractProductView>,
    /// "Products $75.00 a month, cost $43.00, margin $32.00 (43%)", or empty.
    products_margin: String,
    /// Renewal terms (#35) and the sentence with the next date.
    renewal: RenewalTerms,
    renewal_text: String,
    renewal_kinds: Vec<Choice<RenewalKind>>,
}

/// A product on a contract (#33), as the form shows it.
#[derive(Serialize)]
pub(crate) struct ContractProductView {
    product: ContractProduct,
    name: String,
    form: ProductForm,
    /// "$90.00 / month".
    monthly: String,
    /// "Cost $50.00, margin 44%".
    margin: String,
}

/// A contract product as typed.
#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct ProductForm {
    id: Option<Id>,
    item_id: Id,
    description: String,
    quantity: String,
    price: String,
}

pub(crate) fn products_from_form(products: &[ProductForm]) -> R<Vec<ContractProduct>> {
    products
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let n = i + 1;
            Ok(ContractProduct {
                id: p.id.unwrap_or(0),
                item_id: p.item_id,
                description: p.description.clone(),
                quantity: parse_count(&p.quantity, "quantity", QUANTITY_MAX).map_err(|x| format!("Product {n}: {x}"))?,
                price: parse_money(&p.price).map_err(|x| format!("Product {n} price: {x}"))?,
                unit_cost: 0,
            })
        })
        .collect()
}

fn margin_text(m: &ProductMargin) -> String {
    format!("cost {}, margin {}{}", fmt_money(m.cost), fmt_money(m.margin), m.percent.map(|p| format!(" ({p}%)")).unwrap_or_default())
}

#[derive(Serialize, Deserialize)]
pub(crate) struct LineForm {
    id: Option<Id>,
    service_id: Id,
    description: String,
    /// A Managed nodes line (#67): the default rate for types with no rate of their own.
    rate: String,
    quantity: String,
    work_type_id: Option<Id>,
    /// A Managed nodes line's rate per node type (#67); absent from older screens: none.
    #[serde(default)]
    node_rates: Vec<NodeRateForm>,
    /// Count only nodes that checked in with the RMM (#67).
    #[serde(default)]
    checked_in_only: bool,
}

/// One rate of a rate card as typed: an empty rate means the type has no rate of its own.
#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct NodeRateForm {
    type_id: Id,
    rate: String,
}

pub(crate) fn node_rates_form(card: &NodeCard) -> Vec<NodeRateForm> {
    card.rates.iter().map(|r| NodeRateForm { type_id: r.type_id, rate: money_input(r.rate) }).collect()
}

fn node_card_from_form(l: &LineForm, n: usize) -> R<NodeCard> {
    let mut rates = vec![];
    for r in l.node_rates.iter().filter(|r| !r.rate.trim().is_empty()) {
        rates.push(NodeRate { type_id: r.type_id, rate: parse_money(&r.rate).map_err(|x| format!("Line {n} node rate: {x}"))? });
    }
    Ok(NodeCard { rates, checked_in_only: l.checked_in_only })
}

#[derive(Deserialize)]
pub(crate) struct ContractForm {
    id: Option<Id>,
    client_id: Id,
    name: String,
    start_on: String,
    /// Empty: no end date.
    end_on: String,
    lines: Vec<LineForm>,
    /// Products billed monthly (#33); absent from older screens: none.
    #[serde(default)]
    products: Vec<ProductForm>,
    /// Renewal terms (#35); absent: unchanged (a new contract: the defaults).
    #[serde(default)]
    renewal: Option<RenewalTerms>,
}

/// Lines as typed: rate and quantity read by the core, each refusal naming its line.
pub(crate) fn lines_from_form(lines: &[LineForm]) -> R<Vec<ContractLine>> {
    lines
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let n = i + 1;
            Ok(ContractLine {
                id: l.id.unwrap_or(0),
                service_id: l.service_id,
                kind: LineKind::Fixed,
                description: l.description.clone(),
                rate: parse_money(&l.rate).map_err(|x| format!("Line {n} rate: {x}"))?,
                // A saved usage line (#31) may show a latest count of 0.
                quantity: if l.id.is_some() && l.quantity.trim() == "0" { 0 } else { parse_count(&l.quantity, "quantity", QUANTITY_MAX).map_err(|x| format!("Line {n}: {x}"))? },
                work_type_id: l.work_type_id,
                nodes: node_card_from_form(l, n)?,
            })
        })
        .collect()
}

pub(crate) fn work_type_name(types: &[WorkType], id: Option<Id>) -> String {
    match id {
        None => "Any other work type".into(),
        Some(w) => types.iter().find(|t| t.id == w).map(|t| t.name.clone()).unwrap_or_default(),
    }
}

pub(crate) fn line_view(l: ContractLine, services: &[Service], types: &[WorkType]) -> LineView {
    LineView {
        service_name: services.iter().find(|s| s.id == l.service_id).map(|s| s.name.clone()).unwrap_or_default(),
        kind_label: l.kind.label(),
        rate_input: money_input(l.rate),
        quantity_input: l.quantity.to_string(),
        work_type_name: if l.kind == LineKind::Hourly { work_type_name(types, l.work_type_id) } else { String::new() },
        charge: match l.kind {
            LineKind::Fixed => format!("{} / month", fmt_money(l.monthly())),
            LineKind::Hourly => format!("{} / hour", fmt_money(l.rate)),
            LineKind::Usage => format!("{} / unit / month, counted monthly", fmt_money(l.rate)),
            LineKind::Nodes => format!("Per node from assets, {} node types priced", l.nodes.rates.len()),
        },
        node_rates: node_rates_form(&l.nodes),
        line: l,
    }
}

fn client_name(d: &Desk, id: Id) -> String {
    d.client(id).map(|c| c.name).unwrap_or_default()
}

pub(crate) fn contracts(s: &Ctx, client_id: Option<Id>) -> R<Vec<ContractRowView>> {
    let d = s.desk()?;
    let today = d.today(now())?;
    let names: std::collections::HashMap<Id, String> = d.list_clients("")?.into_iter().map(|c| (c.id, c.name)).collect();
    Ok(d.contracts(client_id)?
        .into_iter()
        .map(|c| {
            let st = c.state(today);
            ContractRowView {
                id: c.id,
                client_id: c.client_id,
                client_name: names.get(&c.client_id).cloned().unwrap_or_default(),
                name: c.name.clone(),
                start: c.start_on.clone(),
                end: c.end_on.clone().unwrap_or_default(),
                state: st,
                state_label: st.label(),
                monthly: fmt_money(c.monthly()),
            }
        })
        .collect())
}

pub(crate) fn contract(s: &Ctx, id: Id) -> R<ContractView> {
    let d = s.desk()?;
    let c = d.contract(id)?;
    let (services, types) = (d.services()?, d.work_types()?);
    let st = c.state(d.today(now())?);
    let mut lines: Vec<LineView> = c.lines.iter().cloned().map(|l| line_view(l, &services, &types)).collect();
    // A usage line's quantity on the form is its latest count (#31); changing it records a count.
    for v in lines.iter_mut().filter(|v| v.line.kind == LineKind::Usage) {
        if let Some(n) = units_for_month(&d.usage_counts(v.line.id)?, "9999-12") {
            v.quantity_input = n.to_string();
        }
    }
    let items = d.charge_items()?;
    let ps = d.contract_products(c.id)?;
    let products: Vec<ContractProductView> = ps
        .iter()
        .map(|p| ContractProductView {
            name: items.iter().find(|i| i.id == p.item_id).map(|i| i.name.clone()).unwrap_or_default(),
            form: ProductForm { id: Some(p.id), item_id: p.item_id, description: p.description.clone(), quantity: p.quantity.to_string(), price: money_input(p.price) },
            monthly: format!("{} / month", fmt_money(p.monthly())),
            margin: margin_text(&product_margin(p.monthly(), p.monthly_cost())),
            product: p.clone(),
        })
        .collect();
    let products_margin = if ps.is_empty() {
        String::new()
    } else {
        let m = product_margin(ps.iter().map(|p| p.monthly()).sum(), ps.iter().map(|p| p.monthly_cost()).sum());
        format!("Products {} a month, {}", fmt_money(m.price), margin_text(&m))
    };
    let monthly = fmt_money(c.monthly() + ps.iter().map(|p| p.monthly()).sum::<Cents>());
    let renewal = d.renewal_terms(c.id)?;
    let renewal_text = renewal_sentence(&c, &renewal, d.today(now())?);
    let renewal_kinds = RenewalKind::ALL.iter().map(|k| Choice { key: *k, label: k.label() }).collect();
    Ok(ContractView { client_name: client_name(&d, c.client_id), state_label: st.label(), monthly, lines, products, products_margin, renewal, renewal_text, renewal_kinds, contract: c })
}

pub(crate) fn save_contract(s: &Ctx, form: ContractForm) -> R<Id> {
    let mut c = Contract {
        id: form.id.unwrap_or(0),
        client_id: form.client_id,
        name: form.name.clone(),
        start_on: form.start_on.clone(),
        end_on: Some(form.end_on.trim().to_string()).filter(|x| !x.is_empty()),
        currency: CURRENCY.into(),
        lines: vec![],
    };
    validate_contract_head(&c)?;
    c.lines = lines_from_form(&form.lines)?;
    let products = products_from_form(&form.products)?;
    s.require_save(form.id)?;
    let mut d = s.desk()?;
    // Products are checked before anything is saved (#33).
    d.check_contract_products(form.id, &products)?;
    if let Some(r) = &form.renewal {
        validate_renewal(r)?;
    }
    let id = match form.id {
        Some(id) => d.update_contract(&c).map(|_| id),
        None => d.add_contract(&c, now()),
    }?;
    d.set_contract_products(id, &products)?;
    if let Some(r) = &form.renewal {
        d.set_renewal_terms(id, r)?;
    }
    Ok(id)
}

pub(crate) fn end_contract(s: &Ctx, id: Id, end_on: String) -> R<()> {
    s.desk()?.end_contract(id, &end_on)
}

#[derive(Serialize)]
pub(crate) struct UnbilledRow {
    time: UnbilledTime,
    date: String,
    work_type: String,
    hours: String,
    /// "Managed care › Remote support", or "Not covered by a contract".
    bills_to: String,
    amount: String,
}

#[derive(Serialize)]
pub(crate) struct UnbilledView {
    rows: Vec<UnbilledRow>,
    covered_hours: String,
    covered_amount: String,
    uncovered_hours: String,
}

/// The client's billable time not on an invoice yet, up to now, and where each piece bills.
pub(crate) fn unbilled(s: &Ctx, client_id: Id) -> R<UnbilledView> {
    let d = s.desk()?;
    let rows = d.unbilled_time(client_id, now())?;
    let contracts = d.contracts(Some(client_id))?;
    let types = d.work_types()?;
    let bills_to = |l: &Option<LineRef>| match l {
        None => "Not covered by a contract".to_string(),
        Some(r) => {
            let c = contracts.iter().find(|c| c.id == r.contract_id);
            let line = c.and_then(|c| c.lines.iter().find(|x| x.id == r.line_id)).map(|x| x.description.clone()).unwrap_or_default();
            format!("{} \u{203A} {line}", c.map(|c| c.name.clone()).unwrap_or_default())
        }
    };
    let covered: Vec<&UnbilledTime> = rows.iter().filter(|r| r.line.is_some()).collect();
    Ok(UnbilledView {
        covered_hours: fmt_hours(covered.iter().map(|r| r.minutes).sum()),
        covered_amount: fmt_money(covered.iter().map(|r| r.amount).sum()),
        uncovered_hours: fmt_hours(rows.iter().filter(|r| r.line.is_none()).map(|r| r.minutes).sum()),
        rows: rows
            .iter()
            .map(|r| UnbilledRow {
                date: parse_date(&r.on).map(fmt_date_short).unwrap_or_default(),
                work_type: r.work_type_id.map(|w| work_type_name(&types, Some(w))).unwrap_or_else(|| "No type".into()),
                hours: fmt_hours(r.minutes),
                bills_to: bills_to(&r.line),
                amount: if r.line.is_some() { fmt_money(r.amount) } else { String::new() },
                time: r.clone(),
            })
            .collect(),
    })
}

// ------------------------------------------------------------ contract templates (#15)

#[derive(Serialize)]
pub(crate) struct TemplateView {
    template: ContractTemplate,
    lines: Vec<LineView>,
    monthly: String,
}

#[derive(Deserialize)]
pub(crate) struct TemplateForm {
    id: Option<Id>,
    name: String,
    lines: Vec<LineForm>,
}

pub(crate) fn templates(s: &Ctx) -> R<Vec<TemplateView>> {
    let d = s.desk()?;
    let (services, types) = (d.services()?, d.work_types()?);
    Ok(d.templates()?
        .into_iter()
        .map(|t| TemplateView {
            monthly: fmt_money(t.lines.iter().map(ContractLine::monthly).sum()),
            lines: t.lines.iter().cloned().map(|l| line_view(l, &services, &types)).collect(),
            template: t,
        })
        .collect())
}

pub(crate) fn save_template(s: &Ctx, form: TemplateForm) -> R<Id> {
    validate_name("template", &form.name)?;
    let t = ContractTemplate { id: form.id.unwrap_or(0), name: form.name.clone(), lines: lines_from_form(&form.lines)?, retired: false };
    s.require_save(form.id)?;
    let mut d = s.desk()?;
    match form.id {
        Some(id) => d.update_template(&t).map(|_| id),
        None => d.add_template(&t),
    }
}

pub(crate) fn set_template_retired(s: &Ctx, id: Id, retired: bool) -> R<()> {
    s.desk()?.set_template_retired(id, retired)
}

pub(crate) fn save_contract_as_template(s: &Ctx, contract_id: Id, name: String) -> R<Id> {
    s.desk()?.save_contract_as_template(contract_id, &name)
}

/// A template's lines as new, unsaved lines for the contract form (the core's copy).
pub(crate) fn template_lines(s: &Ctx, template_id: Id) -> R<Vec<LineForm>> {
    let t = s.desk()?.template(template_id)?;
    Ok(lines_from_template(&t)
        .into_iter()
        .map(|l| LineForm {
            id: None,
            service_id: l.service_id,
            description: l.description,
            rate: money_input(l.rate),
            quantity: l.quantity.to_string(),
            work_type_id: l.work_type_id,
            node_rates: node_rates_form(&l.nodes),
            checked_in_only: l.nodes.checked_in_only,
        })
        .collect())
}

// ------------------------------------------------------------ billing cycles (#16)

#[derive(Serialize)]
pub(crate) struct ScheduleView {
    schedule: BillingSchedule,
    /// "Monthly on the 1st", "Quarterly on the 31st (or the month's last day) from February".
    summary: String,
    previous: String,
    current: String,
    next: String,
    frequencies: Vec<Choice<Frequency>>,
}

fn ordinal(n: u32) -> String {
    let suffix = match (n % 10, n % 100) {
        (1, x) if x != 11 => "st",
        (2, x) if x != 12 => "nd",
        (3, x) if x != 13 => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

pub(crate) fn schedule_view(s: BillingSchedule, today: NaiveDate) -> ScheduleView {
    const MONTH: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let cur = period_containing(&s, today);
    let day = if s.day > 28 { format!("the {} (or the month's last day)", ordinal(s.day)) } else { format!("the {}", ordinal(s.day)) };
    let from = if s.frequency == Frequency::Monthly { String::new() } else { format!(" from {}", MONTH[(s.anchor_month.clamp(1, 12) - 1) as usize]) };
    ScheduleView {
        summary: format!("{} on {day}{from}", s.frequency.label()),
        previous: fmt_period(&previous_period(&s, &cur)),
        current: fmt_period(&cur),
        next: fmt_period(&next_period(&s, &cur)),
        frequencies: Frequency::ALL.iter().map(|f| Choice { key: *f, label: f.label() }).collect(),
        schedule: s,
    }
}

pub(crate) fn billing_schedule(s: &Ctx, client_id: Id) -> R<ScheduleView> {
    let d = s.desk()?;
    Ok(schedule_view(d.billing_schedule(client_id)?, d.today(now())?))
}

/// The periods a schedule would give, while the form is being changed (the core's answer).
pub(crate) fn preview_schedule(s: &Ctx, schedule: BillingSchedule) -> R<ScheduleView> {
    validate_schedule(&schedule)?;
    Ok(schedule_view(schedule, s.desk()?.today(now())?))
}

pub(crate) fn set_billing_schedule(s: &Ctx, client_id: Id, schedule: BillingSchedule) -> R<()> {
    s.desk()?.set_billing_schedule(client_id, &schedule)
}

// ------------------------------------------------------------ tax (#17)

#[derive(Serialize)]
pub(crate) struct TaxRegionView {
    region: TaxRegion,
    /// "8.875" for the box.
    rate_input: String,
    /// "8.875%".
    rate_text: String,
}

#[derive(Deserialize)]
pub(crate) struct TaxRegionForm {
    id: Option<Id>,
    name: String,
    rate: String,
}

pub(crate) fn region_view(r: TaxRegion) -> TaxRegionView {
    let text = fmt_percent(r.rate_ppm);
    TaxRegionView { rate_input: text.trim_end_matches('%').to_string(), rate_text: text, region: r }
}

pub(crate) fn tax_regions(s: &Ctx) -> R<Vec<TaxRegionView>> {
    Ok(s.desk()?.tax_regions()?.into_iter().map(region_view).collect())
}

pub(crate) fn save_tax_region(s: &Ctx, form: TaxRegionForm) -> R<Id> {
    validate_name("tax region", &form.name)?;
    let rate_ppm = parse_percent(&form.rate).map_err(|x| format!("Rate: {x}"))?;
    let r = TaxRegion { id: form.id.unwrap_or(0), name: form.name, rate_ppm, retired: false };
    s.require_save(form.id)?;
    let d = s.desk()?;
    match form.id {
        Some(id) => d.update_tax_region(&r).map(|_| id),
        None => d.add_tax_region(&r),
    }
}

pub(crate) fn set_tax_region_retired(s: &Ctx, id: Id, retired: bool) -> R<()> {
    s.desk()?.set_tax_region_retired(id, retired)
}

pub(crate) fn client_tax_region(s: &Ctx, client_id: Id) -> R<Option<Id>> {
    Ok(s.desk()?.client_tax_region(client_id)?.map(|r| r.id))
}

pub(crate) fn set_client_tax_region(s: &Ctx, client_id: Id, region_id: Option<Id>) -> R<()> {
    s.desk()?.set_client_tax_region(client_id, region_id)
}

// ------------------------------------------------------------ our company (#18)

#[derive(Serialize)]
pub(crate) struct CompanyView {
    company: Company,
    terms_text: String,
    /// "data:image/png;base64,..." for the preview, or None.
    logo: Option<String>,
}

pub(crate) fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

pub(crate) fn company(s: &Ctx) -> R<CompanyView> {
    let d = s.desk()?;
    let c = d.company()?;
    Ok(CompanyView {
        terms_text: fmt_terms(c.terms_days),
        logo: d.logo()?.map(|(b, k)| format!("data:image/{k};base64,{}", base64(&b))),
        company: c,
    })
}

pub(crate) fn save_company(s: &Ctx, company: Company) -> R<()> {
    s.desk()?.set_company(&company)
}

/// The logo file's bytes from the file picker, or None to remove it.
pub(crate) fn set_logo(s: &Ctx, bytes: Option<Vec<u8>>) -> R<()> {
    s.desk()?.set_logo(bytes.as_deref())
}

#[cfg(test)]
mod company_tests {
    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(super::base64(b""), "");
        assert_eq!(super::base64(b"f"), "Zg==");
        assert_eq!(super::base64(b"fo"), "Zm8=");
        assert_eq!(super::base64(b"foo"), "Zm9v");
        assert_eq!(super::base64(b"foobar"), "Zm9vYmFy");
    }
}
