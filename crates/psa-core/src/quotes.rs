//! Quotes (#41): what a client is offered before the work, with its lines priced from the
//! catalog, versions, a number of its own, expiry, and what an accepted quote becomes.
//!
//! Rules (each tested here or in the store):
//! 1. A quote is for one client (a contact for the email is optional), with a title, notes and a
//!    valid-until date (default: today plus the "valid for" days setting, 30).
//! 2. Lines: a **product** (a charge item sold by the unit: quantity x unit price, the unit cost
//!    copied for the margin), **labour** (a labour charge item: hours x the hourly rate, entered in
//!    minutes), a **service** from the catalog billed monthly (fixed fee or per unit: quantity x
//!    the monthly rate), or a **custom** line (description, quantity, unit price). Money in whole
//!    cents, USD. Tax as on invoices: each taxable line taxed at the client's region's rate.
//! 3. Totals: one-off (products, labour, custom) and monthly (services) are shown apart, each with
//!    its tax; the margin is price minus cost on the products and labour.
//! 4. **Versions.** Lines belong to a version. Only the newest version can change, and only while
//!    it is a draft. Sending freezes it. "New version" copies the newest one's lines into a new
//!    draft. Earlier versions stay readable as they were sent.
//! 5. **Number.** Its own prefix and counter ("Q-00012"), given when it is first sent, never reused;
//!    the version shows after it ("Q-00012 v2").
//! 6. **States:** draft, sent, accepted, declined; a sent quote past its valid-until date is
//!    **expired** (worked out from the date, never stored). An expired quote cannot be accepted
//!    until a new version is sent.
//! 7. **Accept or decline** is recorded by staff for now (who, when, the client's name and an
//!    optional note such as a PO number); only the newest version, only once it is sent.
//! 8. **Accepting creates nothing billable** (#73): it only records who, when and which version.
//!    From an accepted quote the user chooses, as separate actions, to make a **project** (the
//!    chosen one-off lines become its budget: a fixed fee from their total, or estimates per task
//!    for time and materials, chosen then; billed only through the project), a **contract** (the
//!    services, start date chosen) or a one-off **invoice** draft for chosen products, labour and
//!    custom lines. **Each line is used once**: a line taken into a project, contract or invoice
//!    cannot go anywhere else, and the quote shows where each went. A conversion is undone only
//!    while what it made is untouched (a draft invoice, a contract no invoice has billed, a
//!    planned project nobody has started), which frees its lines. The quote shows its links and
//!    what it quoted against what was billed.

use crate::billing::{fmt_money, line_tax, DESCRIPTION_MAX, MONEY_MAX, QUANTITY_MAX};
use crate::templates::{compose_quote, default_mail, MailTemplateKind};
use crate::{Cents, Id, Ts};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum QuoteLineKind {
    Product,
    Labour,
    Service,
    #[default]
    Custom,
}

impl QuoteLineKind {
    pub fn key(self) -> &'static str {
        match self {
            QuoteLineKind::Product => "product",
            QuoteLineKind::Labour => "labour",
            QuoteLineKind::Service => "service",
            QuoteLineKind::Custom => "custom",
        }
    }
    pub fn from_key(s: &str) -> QuoteLineKind {
        match s {
            "product" => QuoteLineKind::Product,
            "labour" => QuoteLineKind::Labour,
            "service" => QuoteLineKind::Service,
            _ => QuoteLineKind::Custom,
        }
    }
    /// Billed every month (services) rather than once.
    pub fn monthly(self) -> bool {
        self == QuoteLineKind::Service
    }
}

/// One line of a quote version.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct QuoteLine {
    /// 0 for one not saved yet.
    pub id: Id,
    pub kind: QuoteLineKind,
    /// The charge item (product, labour) or service it came from; None for custom lines.
    pub item_id: Option<Id>,
    pub description: String,
    /// Units for products, services and custom lines; minutes for labour.
    pub quantity: i64,
    /// Per unit (products, custom), per hour (labour), per month and unit (services).
    pub unit_price: Cents,
    /// What one unit (or hour) costs us, copied from the catalog when added.
    pub unit_cost: Cents,
    pub taxable: bool,
}

impl QuoteLine {
    pub fn kind(&self) -> QuoteLineKind {
        self.kind
    }
    /// The line's amount: labour bills its minutes at the hourly rate (rounded to the cent).
    pub fn amount(&self) -> Cents {
        match self.kind() {
            QuoteLineKind::Labour => (self.quantity * self.unit_price + 30) / 60,
            _ => self.quantity * self.unit_price,
        }
    }
    pub fn cost(&self) -> Cents {
        match self.kind() {
            QuoteLineKind::Labour => (self.quantity * self.unit_cost + 30) / 60,
            _ => self.quantity * self.unit_cost,
        }
    }
}

pub fn validate_quote_line(l: &QuoteLine) -> Result<(), String> {
    let d = l.description.trim();
    if d.is_empty() {
        return Err("Each line needs a description.".into());
    }
    if d.chars().count() > DESCRIPTION_MAX {
        return Err(format!("Keep a line's description under {DESCRIPTION_MAX} characters."));
    }
    let max_q = if l.kind() == QuoteLineKind::Labour { QUANTITY_MAX * 60 } else { QUANTITY_MAX };
    if !(1..=max_q).contains(&l.quantity) {
        return Err(if l.kind() == QuoteLineKind::Labour { "Labour needs some time: at least 1 minute.".into() } else { format!("A quantity is from 1 to {QUANTITY_MAX}.") });
    }
    for (what, v) in [("price", l.unit_price), ("cost", l.unit_cost)] {
        if !(0..=MONEY_MAX).contains(&v) {
            return Err(format!("Keep the {what} between $0.00 and {}.", fmt_money(MONEY_MAX)));
        }
    }
    if l.kind() != QuoteLineKind::Custom && l.item_id.is_none() {
        return Err("A product, labour or service line comes from the catalog.".into());
    }
    Ok(())
}

/// A quote's sums, one-off and monthly apart.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct QuoteTotals {
    pub one_off: Cents,
    pub one_off_tax: Cents,
    pub monthly: Cents,
    pub monthly_tax: Cents,
    /// Price minus cost on products and labour.
    pub margin: Cents,
}

pub fn quote_totals(lines: &[QuoteLine], rate_ppm: Option<i64>) -> QuoteTotals {
    let mut t = QuoteTotals::default();
    for l in lines {
        let a = l.amount();
        let tax = line_tax(a, l.taxable, rate_ppm);
        if l.kind().monthly() {
            t.monthly += a;
            t.monthly_tax += tax;
        } else {
            t.one_off += a;
            t.one_off_tax += tax;
            if matches!(l.kind(), QuoteLineKind::Product | QuoteLineKind::Labour) {
                t.margin += a - l.cost();
            }
        }
    }
    t
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuoteState {
    Draft,
    Sent,
    Accepted,
    Declined,
    /// Sent and past its valid-until date (worked out, never stored).
    Expired,
}

impl QuoteState {
    pub fn key(self) -> &'static str {
        match self {
            QuoteState::Draft => "draft",
            QuoteState::Sent => "sent",
            QuoteState::Accepted => "accepted",
            QuoteState::Declined => "declined",
            QuoteState::Expired => "expired",
        }
    }
    pub fn from_key(s: &str) -> QuoteState {
        match s {
            "sent" => QuoteState::Sent,
            "accepted" => QuoteState::Accepted,
            "declined" => QuoteState::Declined,
            "expired" => QuoteState::Expired,
            _ => QuoteState::Draft,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            QuoteState::Draft => "Draft",
            QuoteState::Sent => "Sent",
            QuoteState::Accepted => "Accepted",
            QuoteState::Declined => "Declined",
            QuoteState::Expired => "Expired",
        }
    }
}

/// The default valid-until date: `days` after today.
pub fn quote_valid_until(today: NaiveDate, days: i64) -> NaiveDate {
    today + chrono::Duration::days(days)
}

/// The state shown: a stored "sent" past its valid-until date is expired.
pub fn quote_state(stored: QuoteState, valid_until: NaiveDate, today: NaiveDate) -> QuoteState {
    if stored == QuoteState::Sent && today > valid_until {
        QuoteState::Expired
    } else {
        stored
    }
}

/// What may be done with a quote in this state (the server refuses the rest in a sentence).
pub fn quote_may(state: QuoteState, act: QuoteAct) -> Result<(), String> {
    use QuoteAct::*;
    use QuoteState::*;
    match (state, act) {
        (Draft, Edit | Send) => Ok(()),
        (Sent, Send) => Ok(()),
        // A client may still say no after the date has passed.
        (Sent | Expired, Decline) => Ok(()),
        (Sent, Accept) => Ok(()),
        (Sent | Expired | Declined, NewVersion) => Ok(()),
        (Accepted, Convert) => Ok(()),
        (Expired, Accept) => Err("This quote has expired. Send a new version with a new valid-until date before it is accepted.".into()),
        (Draft, Accept | Decline) => Err("Send the quote before recording the client's answer.".into()),
        (Accepted | Declined, Accept | Decline) => Err("The client's answer is already recorded.".into()),
        (_, Edit) => Err("Only a draft version can change. Make a new version to change a sent quote.".into()),
        (Accepted, NewVersion) => Err("An accepted quote keeps its accepted version.".into()),
        (Draft, NewVersion) => Err("The newest version is still a draft: change it instead.".into()),
        (_, Convert) => Err("Only an accepted quote is converted.".into()),
        (Accepted | Declined | Expired, Send) => Err("Make a new version to send this quote again.".into()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuoteAct {
    Edit,
    Send,
    Accept,
    Decline,
    NewVersion,
    Convert,
}

/// The quote numbering (#41): its own prefix and counter, like invoices.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuoteNumbering {
    pub prefix: String,
    pub digits: u32,
    pub next: i64,
    /// Days a new quote is valid for.
    pub valid_days: i64,
}

impl Default for QuoteNumbering {
    fn default() -> Self {
        QuoteNumbering { prefix: "Q-".into(), digits: 5, next: 1, valid_days: 30 }
    }
}

pub fn validate_quote_numbering(n: &QuoteNumbering) -> Result<(), String> {
    let p = n.prefix.trim();
    if p.chars().count() > 10 || p.chars().any(|c| c.is_whitespace()) {
        return Err("A quote prefix is at most 10 characters, without spaces.".into());
    }
    if !(1..=10).contains(&n.digits) {
        return Err("Quote numbers have 1 to 10 digits.".into());
    }
    if n.next < 1 {
        return Err("The next quote number is 1 or more.".into());
    }
    if !(1..=365).contains(&n.valid_days) {
        return Err("A quote is valid for 1 to 365 days.".into());
    }
    Ok(())
}

pub fn quote_number(n: &QuoteNumbering, value: i64) -> String {
    format!("{}{:0width$}", n.prefix.trim(), value, width = n.digits as usize)
}

/// "Q-00012 v2" (v1 shows the number alone); a draft never sent has no number yet.
pub fn quote_reference(number: Option<&str>, version: i64) -> String {
    match (number, version) {
        (Some(n), 1) => n.to_string(),
        (Some(n), v) => format!("{n} v{v}"),
        (None, v) if v > 1 => format!("Draft v{v}"),
        (None, _) => "Draft".into(),
    }
}

/// What an accepted quote became (#41).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuoteTarget {
    Contract,
    Invoice,
    Project,
}

/// Whether a quote has lines for a target: services for a contract, the rest for an invoice; a
/// project takes all of them.
pub fn quote_target_lines(lines: &[QuoteLine], target: QuoteTarget) -> Vec<&QuoteLine> {
    lines
        .iter()
        .filter(|l| match target {
            QuoteTarget::Contract => l.kind().monthly(),
            QuoteTarget::Invoice => !l.kind().monthly(),
            QuoteTarget::Project => true,
        })
        .collect()
}

/// Where a quote line went (#73).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuoteUse {
    pub line_id: Id,
    pub target: QuoteTarget,
    /// The project, contract or invoice that took it.
    pub target_id: Id,
}

/// The lines of a version not used yet that can go to `target` (services to a contract, the
/// rest to a project or invoice), in order. `chosen` empty takes them all; otherwise only the
/// chosen ids, and a chosen line that is used or cannot go there is an error sentence.
pub fn quote_pick_lines(lines: &[QuoteLine], uses: &[QuoteUse], target: QuoteTarget, chosen: &[Id]) -> Result<Vec<QuoteLine>, String> {
    let fits = |l: &QuoteLine| match target {
        QuoteTarget::Contract => l.kind().monthly(),
        _ => !l.kind().monthly(),
    };
    for id in chosen {
        let l = lines.iter().find(|l| l.id == *id).ok_or("A chosen line is not on the quote.")?;
        if let Some(u) = uses.iter().find(|u| u.line_id == *id) {
            return Err(format!("\"{}\" is already used by the quote's {}.", l.description, quote_target_word(u.target)));
        }
        if !fits(l) {
            return Err(format!("\"{}\" cannot go onto a {}.", l.description, quote_target_word(target)));
        }
    }
    Ok(lines.iter().filter(|l| fits(l) && !uses.iter().any(|u| u.line_id == l.id) && (chosen.is_empty() || chosen.contains(&l.id))).cloned().collect())
}

pub fn quote_target_word(t: QuoteTarget) -> &'static str {
    match t {
        QuoteTarget::Contract => "contract",
        QuoteTarget::Invoice => "invoice",
        QuoteTarget::Project => "project",
    }
}

/// The value of lines before tax: what a fixed fee is (one-off lines only, #75; tax is added
/// when the milestone is invoiced).
pub fn quote_lines_value(lines: &[QuoteLine]) -> Cents {
    quote_totals(lines, None).one_off
}

/// The part of `quote_lines_value` that is not taxable (#90), kept apart when a milestone is invoiced.
pub fn quote_lines_exempt_value(lines: &[QuoteLine]) -> Cents {
    let exempt: Vec<QuoteLine> = lines.iter().filter(|l| !l.taxable).cloned().collect();
    quote_lines_value(&exempt)
}

/// The same with the tax at `rate_ppm` on the taxable lines: what a fixed fee was before #75,
/// used to find the milestones an older file made with tax included.
pub fn quote_lines_value_with_tax(lines: &[QuoteLine], rate_ppm: Option<i64>) -> Cents {
    let t = quote_totals(lines, rate_ppm);
    t.one_off + t.one_off_tax
}

/// When an answer was recorded and by whom, for the screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuoteAnswer {
    pub accepted: bool,
    pub at: Ts,
    pub by: String,
    /// Who agreed or declined at the client.
    pub client_person: String,
    pub note: String,
}

// ---------------------------------------------------------------- records

/// One version of a quote, as kept.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QuoteVersion {
    pub id: Id,
    pub version: i64,
    /// As stored: draft, sent, accepted or declined (expiry is worked out by `quote_state`).
    pub state: QuoteState,
    pub valid_until: String,
    pub notes: String,
    /// The client's tax region and rate: today's for a draft, frozen when sent.
    pub tax_region: String,
    pub tax_rate_ppm: Option<i64>,
    pub lines: Vec<QuoteLine>,
    pub created_at: Ts,
    pub sent_at: Option<Ts>,
    pub sent_by: Option<Id>,
    pub answer: Option<QuoteAnswer>,
}

/// A quote and every version, oldest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Quote {
    pub id: Id,
    pub client_id: Id,
    pub contact_id: Option<Id>,
    pub title: String,
    /// Given when first sent.
    pub number: Option<String>,
    pub created_at: Ts,
    pub created_by: Option<Id>,
    /// What it became: at most one contract and one project (#41, #73).
    pub contract_id: Option<Id>,
    pub project_id: Option<Id>,
    /// Every one-off invoice made from it (#73: several, each for other lines), oldest first.
    pub invoice_ids: Vec<Id>,
    /// Where each used line went (#73), each line at most once.
    pub uses: Vec<QuoteUse>,
    pub versions: Vec<QuoteVersion>,
}

impl Quote {
    pub fn newest(&self) -> &QuoteVersion {
        self.versions.last().expect("a quote always has a version")
    }
    pub fn reference(&self) -> String {
        quote_reference(self.number.as_deref(), self.newest().version)
    }
}

// ---------------------------------------------------------------- what the editor sends

/// A line as the editor sends it: numbers as typed. A blank price takes the catalog's; a blank
/// description the catalog item's name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct QuoteLineForm {
    pub kind: QuoteLineKind,
    pub item_id: Option<Id>,
    pub description: String,
    /// Units; for labour, hours ("1.5", "1:30").
    pub quantity: String,
    pub unit_price: String,
    pub taxable: bool,
}

/// A quote's newest draft as the editor sends it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct QuoteForm {
    /// None: a new quote.
    pub id: Option<Id>,
    pub client_id: Id,
    pub contact_id: Option<Id>,
    pub title: String,
    /// "2027-01-14"; blank: today plus the valid-for days.
    pub valid_until: String,
    pub notes: String,
    pub lines: Vec<QuoteLineForm>,
}

pub const QUOTE_TITLE_MAX: usize = 120;
pub const QUOTE_NOTES_MAX: usize = 4000;
pub const QUOTE_LINES_MAX: usize = 200;

pub fn validate_quote_head(title: &str, notes: &str) -> Result<(), String> {
    let t = title.trim();
    if t.is_empty() {
        return Err("Give the quote a title, such as \"New laptops for the front desk\".".into());
    }
    if t.chars().count() > QUOTE_TITLE_MAX {
        return Err(format!("Keep the title under {QUOTE_TITLE_MAX} characters."));
    }
    if notes.chars().count() > QUOTE_NOTES_MAX {
        return Err(format!("Keep the notes under {QUOTE_NOTES_MAX} characters."));
    }
    Ok(())
}

/// Hours typed for labour as whole minutes: "1.5", "0.25", "2", "1:30".
pub fn parse_quote_hours(text: &str) -> Result<i64, String> {
    let t = text.trim();
    let bad = || format!("Enter the hours as 1.5 or 1:30 (\"{t}\" is not a time).");
    let minutes = if let Some((h, m)) = t.split_once(':') {
        let h: i64 = h.trim().parse().map_err(|_| bad())?;
        let m: i64 = m.trim().parse().map_err(|_| bad())?;
        if !(0..60).contains(&m) || h < 0 {
            return Err(bad());
        }
        h * 60 + m
    } else {
        let (w, f) = t.split_once('.').unwrap_or((t, ""));
        if w.is_empty() && f.is_empty() || !w.chars().all(|c| c.is_ascii_digit()) || !f.chars().all(|c| c.is_ascii_digit()) || f.len() > 2 || w.len() > 6 {
            return Err(bad());
        }
        let w: i64 = if w.is_empty() { 0 } else { w.parse().map_err(|_| bad())? };
        let f: i64 = format!("{f:0<2}").parse().unwrap_or(0);
        w * 60 + (f * 60 + 50) / 100
    };
    if minutes < 1 {
        return Err("Labour needs some time: at least 1 minute.".into());
    }
    Ok(minutes)
}

/// Minutes as the hours box shows them: 90 -> "1.5", 20 -> "0.33".
pub fn quote_hours_text(minutes: i64) -> String {
    if minutes % 60 == 0 {
        return (minutes / 60).to_string();
    }
    let hundredths = (minutes * 100 + 30) / 60;
    let s = format!("{}.{:02}", hundredths / 100, hundredths % 100);
    s.trim_end_matches('0').to_string()
}

/// The lines of a form, priced from the catalog: products are charge items sold by the unit,
/// labour charge items sold by the hour, services fixed-fee or per-unit services (billed monthly).
/// Retired items cannot be added; the unit cost always comes from the catalog.
pub fn quote_lines_from_form(form: &[QuoteLineForm], items: &[crate::ChargeItem], services: &[crate::Service]) -> Result<Vec<QuoteLine>, String> {
    use crate::{parse_count, parse_money, BillingMethod, ChargeUnit};
    if form.len() > QUOTE_LINES_MAX {
        return Err(format!("A quote has at most {QUOTE_LINES_MAX} lines."));
    }
    let mut out = vec![];
    for (i, f) in form.iter().enumerate() {
        let n = i + 1;
        let at = |m: String| format!("Line {n}: {m}");
        let price = |default: Cents| -> Result<Cents, String> { if f.unit_price.trim().is_empty() { Ok(default) } else { parse_money(&f.unit_price).map_err(at) } };
        let line = match f.kind {
            QuoteLineKind::Product | QuoteLineKind::Labour => {
                let want = if f.kind == QuoteLineKind::Product { ChargeUnit::Each } else { ChargeUnit::Hour };
                let item = f.item_id.and_then(|id| items.iter().find(|x| x.id == id)).ok_or_else(|| at("choose an item from the catalog.".into()))?;
                if item.retired {
                    return Err(at(format!("{} is retired; choose another item.", item.name)));
                }
                if item.unit != want {
                    return Err(at(if want == ChargeUnit::Each { format!("{} is sold by the hour: add it as labour.", item.name) } else { format!("{} is sold by the unit: add it as a product.", item.name) }));
                }
                let quantity = if want == ChargeUnit::Hour { parse_quote_hours(&f.quantity).map_err(at)? } else { parse_count(&f.quantity, "quantity", QUANTITY_MAX).map_err(at)? };
                QuoteLine { id: 0, kind: f.kind, item_id: Some(item.id), description: if f.description.trim().is_empty() { item.name.clone() } else { f.description.trim().into() }, quantity, unit_price: price(item.price)?, unit_cost: item.cost, taxable: f.taxable }
            }
            QuoteLineKind::Service => {
                let s = f.item_id.and_then(|id| services.iter().find(|x| x.id == id)).ok_or_else(|| at("choose a service.".into()))?;
                if s.retired {
                    return Err(at(format!("{} is retired; choose another service.", s.name)));
                }
                if !matches!(s.method, BillingMethod::Fixed | BillingMethod::PerUnit) {
                    return Err(at(format!("{} is not billed as a monthly fee; quote its work as labour instead.", s.name)));
                }
                QuoteLine { id: 0, kind: f.kind, item_id: Some(s.id), description: if f.description.trim().is_empty() { s.name.clone() } else { f.description.trim().into() }, quantity: parse_count(&f.quantity, "quantity", QUANTITY_MAX).map_err(at)?, unit_price: price(s.rate)?, unit_cost: 0, taxable: f.taxable }
            }
            QuoteLineKind::Custom => QuoteLine { id: 0, kind: f.kind, item_id: None, description: f.description.trim().into(), quantity: parse_count(&f.quantity, "quantity", QUANTITY_MAX).map_err(at)?, unit_price: parse_money(&f.unit_price).map_err(at)?, unit_cost: 0, taxable: f.taxable },
        };
        validate_quote_line(&line).map_err(at)?;
        out.push(line);
    }
    Ok(out)
}

/// The form a saved line shows in the editor.
pub fn quote_line_form(l: &QuoteLine) -> QuoteLineForm {
    QuoteLineForm {
        kind: l.kind,
        item_id: l.item_id,
        description: l.description.clone(),
        quantity: if l.kind == QuoteLineKind::Labour { quote_hours_text(l.quantity) } else { l.quantity.to_string() },
        unit_price: crate::money_input(l.unit_price),
        taxable: l.taxable,
    }
}

/// The contract lines an accepted quote's services become: fixed services a monthly fee times
/// the quantity, per-unit services a usage line starting at the quoted count.
pub fn quote_contract_lines(lines: &[QuoteLine], services: &[crate::Service]) -> Result<Vec<crate::ContractLine>, String> {
    let mut out = vec![];
    for l in quote_target_lines(lines, QuoteTarget::Contract) {
        let s = l.item_id.and_then(|id| services.iter().find(|x| x.id == id)).ok_or("A quoted service is no longer in the catalog.")?;
        out.push(crate::ContractLine {
            id: 0,
            service_id: s.id,
            kind: crate::LineKind::for_method(s.method),
            description: l.description.clone(),
            rate: l.unit_price,
            quantity: l.quantity,
            work_type_id: None,
            nodes: Default::default(),
        });
    }
    Ok(out)
}

/// The invoice lines an accepted quote's one-off lines become (labour as hourly lines at the
/// quoted rate, the rest as typed lines with their quantity), taxed at `rate_ppm`.
pub fn quote_invoice_lines(lines: &[QuoteLine], rate_ppm: Option<i64>) -> Vec<crate::InvoiceLine> {
    quote_target_lines(lines, QuoteTarget::Invoice)
        .into_iter()
        .map(|l| {
            let amount = l.amount();
            crate::InvoiceLine {
                id: 0,
                kind: if l.kind == QuoteLineKind::Labour { crate::InvoiceLineKind::Hourly } else { crate::InvoiceLineKind::Manual },
                description: l.description.clone(),
                contract_line_id: None,
                quantity: l.quantity,
                unit_price: l.unit_price,
                amount,
                taxable: l.taxable,
                tax: line_tax(amount, l.taxable, rate_ppm),
            }
        })
        .collect()
}

/// The email a quote goes out with (its PDF attached): subject and body.
pub fn quote_mail(company: &str, reference: &str, title: &str, t: &QuoteTotals, valid_until: &str, contact: &str) -> (String, String) {
    let r = compose_quote(&default_mail(MailTemplateKind::Quote), company, reference, title, t, valid_until, contact);
    (r.subject, r.body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_quote_email_names_the_sums() {
        let t = QuoteTotals { one_off: 100_000, one_off_tax: 10_000, monthly: 9_000, monthly_tax: 900, margin: 0 };
        let (s, b) = quote_mail("Example IT", "Q-00001", "Laptops", &t, "Jan 13, 2027", "Pat Lee");
        assert_eq!(s, "Quote Q-00001 from Example IT: Laptops");
        assert!(b.starts_with("Hello Pat,") && b.contains("one-off $1,100.00 (with tax $100.00), then $99.00 a month") && b.contains("valid until Jan 13, 2027"), "{b}");
    }

    fn items() -> Vec<crate::ChargeItem> {
        use crate::{ChargeCategory, ChargeItem, ChargeUnit};
        vec![
            ChargeItem { id: 1, name: "Laptop".into(), category: ChargeCategory::Hardware, unit: ChargeUnit::Each, cost: 70_000, price: 89_900, taxable: true, contract_covers: false, draws_prepaid: false, retired: false },
            ChargeItem { id: 2, name: "Labor".into(), category: ChargeCategory::Labor, unit: ChargeUnit::Hour, cost: 4_000, price: 12_500, taxable: false, contract_covers: true, draws_prepaid: false, retired: false },
            ChargeItem { id: 3, name: "Old".into(), category: ChargeCategory::Hardware, unit: ChargeUnit::Each, cost: 1, price: 2, taxable: false, contract_covers: false, draws_prepaid: false, retired: true },
        ]
    }
    fn services() -> Vec<crate::Service> {
        use crate::{BillingMethod, Service, ServiceKind};
        vec![
            Service { id: 1, name: "Managed seat".into(), kind: ServiceKind::ManagedServices, method: BillingMethod::Fixed, rate: 4_500, taxable: true, retired: false },
            Service { id: 2, name: "Hourly".into(), kind: ServiceKind::HourlySupport, method: BillingMethod::Hourly, rate: 12_500, taxable: false, retired: false },
        ]
    }
    fn f(kind: QuoteLineKind, item: Option<Id>, q: &str, p: &str) -> QuoteLineForm {
        QuoteLineForm { kind, item_id: item, description: String::new(), quantity: q.into(), unit_price: p.into(), taxable: false }
    }

    #[test]
    fn hours_read_and_print() {
        assert_eq!(parse_quote_hours("1.5"), Ok(90));
        assert_eq!(parse_quote_hours("1:30"), Ok(90));
        assert_eq!(parse_quote_hours("0.25"), Ok(15));
        assert_eq!(parse_quote_hours("2"), Ok(120));
        assert!(parse_quote_hours("0").is_err());
        assert!(parse_quote_hours("abc").is_err());
        assert!(parse_quote_hours("1:75").is_err());
        assert_eq!(quote_hours_text(90), "1.5");
        assert_eq!(quote_hours_text(120), "2");
        assert_eq!(quote_hours_text(20), "0.33");
    }

    #[test]
    fn form_lines_are_priced_from_the_catalog() {
        let ls = quote_lines_from_form(&[f(QuoteLineKind::Product, Some(1), "3", ""), f(QuoteLineKind::Labour, Some(2), "1.5", "150"), f(QuoteLineKind::Service, Some(1), "5", ""), QuoteLineForm { description: "Cabling".into(), ..f(QuoteLineKind::Custom, None, "1", "250") }], &items(), &services()).unwrap();
        assert_eq!((ls[0].description.as_str(), ls[0].unit_price, ls[0].unit_cost, ls[0].quantity), ("Laptop", 89_900, 70_000, 3));
        assert_eq!((ls[1].quantity, ls[1].unit_price, ls[1].unit_cost), (90, 15_000, 4_000), "a typed price wins; cost always from the catalog");
        assert_eq!((ls[2].unit_price, ls[2].quantity), (4_500, 5));
        assert_eq!(ls[3].amount(), 25_000);
        let e = quote_lines_from_form(&[f(QuoteLineKind::Product, Some(2), "1", "")], &items(), &services()).unwrap_err();
        assert!(e.starts_with("Line 1:") && e.contains("add it as labour"), "{e}");
        assert!(quote_lines_from_form(&[f(QuoteLineKind::Product, Some(3), "1", "")], &items(), &services()).unwrap_err().contains("retired"));
        assert!(quote_lines_from_form(&[f(QuoteLineKind::Service, Some(2), "1", "")], &items(), &services()).unwrap_err().contains("labour instead"));
        assert!(quote_lines_from_form(&[f(QuoteLineKind::Custom, None, "1", "")], &items(), &services()).is_err(), "a custom line needs a price");
    }

    #[test]
    fn conversions_take_their_own_lines() {
        let ls = quote_lines_from_form(&[f(QuoteLineKind::Product, Some(1), "2", ""), f(QuoteLineKind::Labour, Some(2), "1.5", ""), f(QuoteLineKind::Service, Some(1), "5", "40")], &items(), &services()).unwrap();
        let c = quote_contract_lines(&ls, &services()).unwrap();
        assert_eq!(c.len(), 1);
        assert_eq!((c[0].kind, c[0].rate, c[0].quantity, c[0].monthly()), (crate::LineKind::Fixed, 4_000, 5, 20_000));
        let inv = quote_invoice_lines(&ls, Some(100_000));
        assert_eq!(inv.len(), 2);
        assert_eq!((inv[0].kind, inv[0].quantity, inv[0].amount), (crate::InvoiceLineKind::Manual, 2, 179_800));
        assert_eq!((inv[1].kind, inv[1].quantity, inv[1].amount, inv[1].price_text()), (crate::InvoiceLineKind::Hourly, 90, 18_750, "$125.00/h".to_string()));
        assert_eq!(inv[0].tax, 0, "the form's taxable box is what counts");
        assert_eq!(crate::totals(&inv).subtotal, 179_800 + 18_750);
    }

    fn line(kind: QuoteLineKind, q: i64, price: Cents, cost: Cents, taxable: bool) -> QuoteLine {
        QuoteLine { id: 0, kind, item_id: (kind != QuoteLineKind::Custom).then_some(1), description: "x".into(), quantity: q, unit_price: price, unit_cost: cost, taxable }
    }

    #[test]
    fn totals_keep_one_off_and_monthly_apart_with_tax_and_margin() {
        let lines = vec![
            line(QuoteLineKind::Product, 3, 89_900, 70_000, true),  // 3 laptops
            line(QuoteLineKind::Labour, 90, 12_500, 4_000, false),  // 1h30 at $125/h
            line(QuoteLineKind::Service, 3, 4_500, 0, true),        // 3 seats a month
            line(QuoteLineKind::Custom, 1, 5_000, 0, false),
        ];
        let t = quote_totals(&lines, Some(125_000)); // 12.5%
        assert_eq!(t.one_off, 269_700 + 18_750 + 5_000);
        assert_eq!(t.one_off_tax, 33_713, "12.5% of the laptops, rounded half up");
        assert_eq!((t.monthly, t.monthly_tax), (13_500, 1_688));
        assert_eq!(t.margin, (269_700 - 210_000) + (18_750 - 6_000));
        assert_eq!(quote_totals(&lines, None).one_off_tax, 0, "no region, no tax");
    }

    #[test]
    fn lines_are_checked() {
        assert!(validate_quote_line(&line(QuoteLineKind::Product, 1, 100, 50, false)).is_ok());
        assert!(validate_quote_line(&line(QuoteLineKind::Product, 0, 100, 50, false)).unwrap_err().contains("quantity"));
        assert!(validate_quote_line(&line(QuoteLineKind::Labour, 0, 100, 50, false)).unwrap_err().contains("at least 1 minute"));
        assert!(validate_quote_line(&QuoteLine { item_id: None, ..line(QuoteLineKind::Service, 1, 1, 0, false) }).unwrap_err().contains("catalog"));
        assert!(validate_quote_line(&QuoteLine { description: " ".into(), ..line(QuoteLineKind::Custom, 1, 1, 0, false) }).is_err());
        assert!(validate_quote_line(&line(QuoteLineKind::Custom, 1, -1, 0, false)).is_err());
    }

    #[test]
    fn states_expiry_and_what_each_allows() {
        let d = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        assert_eq!(quote_state(QuoteState::Sent, d("2026-12-31"), d("2026-12-31")), QuoteState::Sent, "valid through its last day");
        assert_eq!(quote_state(QuoteState::Sent, d("2026-12-31"), d("2027-01-01")), QuoteState::Expired);
        assert_eq!(quote_state(QuoteState::Accepted, d("2026-12-31"), d("2027-06-01")), QuoteState::Accepted, "an answer never expires");
        assert!(quote_may(QuoteState::Draft, QuoteAct::Edit).is_ok());
        assert!(quote_may(QuoteState::Sent, QuoteAct::Edit).unwrap_err().contains("new version"));
        assert!(quote_may(QuoteState::Draft, QuoteAct::Accept).unwrap_err().contains("Send the quote"));
        assert!(quote_may(QuoteState::Expired, QuoteAct::Accept).unwrap_err().contains("expired"));
        assert!(quote_may(QuoteState::Expired, QuoteAct::NewVersion).is_ok());
        assert!(quote_may(QuoteState::Accepted, QuoteAct::Convert).is_ok());
        assert!(quote_may(QuoteState::Sent, QuoteAct::Convert).is_err());
        assert!(quote_may(QuoteState::Accepted, QuoteAct::Decline).is_err());
    }

    #[test]
    fn numbering_and_references() {
        let n = QuoteNumbering::default();
        assert_eq!(quote_number(&n, 12), "Q-00012");
        assert_eq!(quote_reference(Some("Q-00012"), 1), "Q-00012");
        assert_eq!(quote_reference(Some("Q-00012"), 2), "Q-00012 v2");
        assert_eq!(quote_reference(None, 1), "Draft");
        assert!(validate_quote_numbering(&QuoteNumbering { prefix: "Q -".into(), ..n.clone() }).is_err());
        assert!(validate_quote_numbering(&QuoteNumbering { valid_days: 0, ..n }).is_err());
    }

    #[test]
    fn targets_split_the_lines() {
        let lines = vec![line(QuoteLineKind::Product, 1, 1, 0, false), line(QuoteLineKind::Service, 1, 1, 0, false), line(QuoteLineKind::Labour, 60, 1, 0, false)];
        assert_eq!(quote_target_lines(&lines, QuoteTarget::Contract).len(), 1);
        assert_eq!(quote_target_lines(&lines, QuoteTarget::Invoice).len(), 2);
        assert_eq!(quote_target_lines(&lines, QuoteTarget::Project).len(), 3);
    }
}
