//! What the client is billed by and what they have with us: billing schedule, tax and payment
//! terms, prepaid hours, credit, recurring invoices, usage counts and managed nodes. The forms
//! that change them are in `edit`.

use super::{Part, can, edit, part};
use crate::State;
use crate::theme::*;
use crate::widgets::{card, empty, grid, table};
use rune::{El, col};
use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize, Clone)]
pub struct Billing {
    pub summary: String,
    pub schedule: Schedule,
    pub frequencies: Vec<Frequency>,
    pub current: String,
    pub next: String,
}

#[derive(Deserialize, Clone)]
pub struct Schedule {
    pub frequency: String,
    pub day: u32,
    pub anchor_month: u32,
}

#[derive(Deserialize, Clone)]
pub struct Frequency {
    pub key: String,
    pub label: String,
}

#[derive(Deserialize, Clone)]
pub struct StatusChoice {
    pub key: i64,
    pub label: String,
}

#[derive(Deserialize, Clone)]
pub struct TaxRegion {
    #[serde(default)]
    pub retired: bool,
    pub id: i64,
    pub name: String,
}

#[derive(Deserialize, Clone)]
pub struct TaxRow {
    pub region: TaxRegion,
    pub rate_text: String,
}

#[derive(Deserialize, Clone)]
pub struct Terms {
    pub terms_days: Option<i64>,
    pub billing_email: String,
}

#[derive(Deserialize, Clone)]
pub struct TermsChoice {
    pub days: Option<i64>,
    pub label: String,
}

#[derive(Deserialize, Clone)]
pub struct TermsView {
    pub terms: Terms,
    pub choices: Vec<TermsChoice>,
    pub reminders_to: String,
}

#[derive(Deserialize, Clone)]
pub struct Month {
    pub month: String,
    pub bought: String,
    pub used: String,
    pub balance: String,
}

#[derive(Deserialize, Clone)]
pub struct Prepaid {
    pub balance: String,
    pub alert_text: String,
    pub statement: Vec<Month>,
}

#[derive(Deserialize, Clone)]
pub struct CreditEntry {
    pub id: i64,
    pub document: String,
    /// What is left of credit that was made, in cents, and the day it lasts until.
    #[serde(default)]
    pub left: i64,
    #[serde(default)]
    pub expires_on: Option<String>,
}

#[derive(Deserialize, Clone)]
pub struct CreditRow {
    pub entry: CreditEntry,
    pub date: String,
    pub what: String,
    pub amount: String,
    pub made: bool,
    pub left: String,
    pub expires: String,
    /// "", "soon", "lapsed" (the date has passed) or "expired" (written off).
    pub expiry_state: String,
    pub days_left: Option<i64>,
}

#[derive(Deserialize, Clone)]
pub struct Credit {
    pub balance: String,
    pub rows: Vec<CreditRow>,
    pub expired_total: String,
}

#[derive(Deserialize, Clone)]
pub struct Plan {
    pub enabled: bool,
    pub start_on: String,
    pub publish: bool,
    pub email_to: String,
    pub apply_credit: bool,
    pub prepaid_top_up_minutes: i64,
    pub charge_status_ids: Vec<i64>,
}

#[derive(Deserialize, Clone)]
pub struct RunRecord {
    pub notes: String,
}

#[derive(Deserialize, Clone)]
pub struct Run {
    pub run: RunRecord,
    pub period: String,
    pub ran: String,
    pub outcome_label: String,
    pub invoice: String,
    pub total: String,
    pub paid: String,
}

#[derive(Deserialize, Clone)]
pub struct Recurring {
    pub plan: Plan,
    pub runs: Vec<Run>,
    pub statuses: Vec<StatusChoice>,
}

#[derive(Deserialize, Clone)]
pub struct Count {
    pub units: i64,
    pub note: String,
}

#[derive(Deserialize, Clone)]
pub struct UsageCount {
    pub count: Count,
    pub month_text: String,
    pub source_label: String,
    pub by: String,
}

#[derive(Deserialize, Clone)]
pub struct UsageLine {
    pub line_id: i64,
    pub contract: String,
    pub description: String,
    pub rate_text: String,
    pub this_month_text: String,
    pub billed_to: String,
    pub next_month: String,
    pub counts: Vec<UsageCount>,
}

#[derive(Deserialize, Clone)]
pub struct NodeBill {
    pub type_name: String,
    pub assets: i64,
    pub units: i64,
}

#[derive(Deserialize, Clone)]
pub struct NodeBillRow {
    pub bill: NodeBill,
    pub rate_text: String,
    pub amount_text: String,
    pub typed_text: String,
}

#[derive(Deserialize, Clone)]
pub struct NodeChange {
    pub type_name: String,
    pub before: i64,
    pub now: i64,
    pub added: Vec<String>,
    pub removed: Vec<String>,
}

#[derive(Deserialize, Clone)]
pub struct NodeType {
    pub id: i64,
    pub name: String,
}

#[derive(Deserialize, Clone)]
pub struct Units {
    pub units: i64,
    pub note: String,
}

#[derive(Deserialize, Clone)]
pub struct TypedCount {
    pub count: Units,
    pub type_name: String,
    pub month_text: String,
    pub by: String,
    pub when: String,
}

#[derive(Deserialize, Clone)]
pub struct NodeLine {
    pub line_id: i64,
    pub contract: String,
    pub description: String,
    pub default_text: String,
    pub month_text: String,
    pub total: String,
    pub counted_text: String,
    pub billed_to: String,
    pub bills: Vec<NodeBillRow>,
    pub changes: Vec<NodeChange>,
    pub next_month: String,
    /// Node types a count can be typed for.
    pub types: Vec<NodeType>,
    /// The typed counts, newest first.
    pub counts: Vec<TypedCount>,
}

#[derive(Default)]
pub struct Money {
    pub(super) billing: Option<Billing>,
    pub(super) regions: Vec<TaxRow>,
    pub(super) region: Option<Option<i64>>,
    pub(super) terms: Option<TermsView>,
    /// Answered with nothing when no hours were ever bought.
    pub(super) prepaid: Option<Option<Prepaid>>,
    pub(super) credit: Option<Credit>,
    pub(super) recurring: Option<Recurring>,
    pub(super) usage: Vec<UsageLine>,
    pub(super) nodes: Vec<NodeLine>,
}

/// The questions this person's role allows.
pub(super) fn parts(s: &State) -> Vec<Part> {
    let of = || json!({ "clientId": s.clients.page.id });
    let mut out = vec![part("prepaid", of(), |p, v| p.money.prepaid = Some(v))];
    if can(s, "contracts.view") {
        out.push(part("billing_schedule", of(), |p, v| p.money.billing = Some(v)));
        out.push(part("tax_regions", json!({}), |p, v| p.money.regions = v));
        out.push(part("client_tax_region", of(), |p, v| p.money.region = Some(v)));
        out.push(part("client_terms", of(), |p, v| p.money.terms = Some(v)));
        out.push(part("client_usage", of(), |p, v| p.money.usage = v));
    }
    if can(s, "nodes.view") {
        out.push(part("client_nodes", of(), |p, v| p.money.nodes = v));
    }
    if can(s, "invoices.view") {
        out.push(part("recurring_plan", of(), |p, v| p.money.recurring = Some(v)));
    }
    if can(s, "payments.view") {
        out.push(part("client_credit", of(), |p, v| p.money.credit = Some(v)));
    }
    out
}

fn words(text: impl Into<String>, p: &Pal) -> El {
    t(text, BODY, p.ink).wrap()
}

fn billing(s: &State, m: &Money, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    let b = m.billing.as_ref()?;
    let tax = m.region.map(|chosen| {
        let region = m.regions.iter().find(|r| Some(r.region.id) == chosen);
        region.map(|r| format!("Tax: {} ({})", r.region.name, r.rate_text)).unwrap_or_else(|| "Tax: none".into())
    });
    let terms = m.terms.as_ref().map(|v| {
        let label = v.choices.iter().find(|c| c.days == v.terms.terms_days).map(|c| c.label.clone()).unwrap_or_default();
        let email = if v.terms.billing_email.is_empty() { "none" } else { &v.terms.billing_email };
        col().key("terms").w_full().gap(4.0)
            .child(words(format!("Payment terms: {label}"), p))
            .child(words(format!("Billing email: {email}"), p))
            .child(empty(&v.reminders_to, p))
    });
    Some(card("Billing", p)
        .child(words(b.summary.clone(), p).key("summary"))
        .child(words(format!("This period {}; next {}", b.current, b.next), p).key("periods"))
        .children(tax.map(|x| words(x, p).key("tax")))
        .children(terms)
        .children(edit::billing(s, m, p, layer)))
}

fn prepaid(s: &State, m: &Money, p: &Pal) -> Option<El> {
    let v = m.prepaid.as_ref()?;
    let Some(v) = v else {
        return Some(card("Prepaid hours", p).child(empty("None bought yet.", p)).children(edit::sell(s, p)));
    };
    let months = v.statement.iter().map(|r| vec![r.month.clone(), r.bought.clone(), r.used.clone(), r.balance.clone()]).collect();
    Some(card("Prepaid hours", p)
        .child(t(v.balance.clone(), STRONG, p.ink).key("balance"))
        .children((!v.alert_text.is_empty()).then(|| banner(&v.alert_text, false, p)))
        .children(edit::sell(s, p))
        .child(table(&[("Month", 0.0), ("Bought", 120.0), ("Used", 120.0), ("Balance", 120.0)], months, p)))
}

/// How long a dated credit still has, or that it is over.
fn expiry_note(r: &CreditRow) -> Option<String> {
    if r.expires.is_empty() {
        return None;
    }
    match (r.expiry_state.as_str(), r.days_left) {
        ("expired", _) => Some("Expired".into()),
        ("lapsed", _) => Some("Expired (written off at the next check)".into()),
        (_, Some(0)) => Some("Expires today (last day)".into()),
        (_, Some(1)) => Some("Expires in 1 day".into()),
        (_, Some(n)) => Some(format!("Expires in {n} days")),
        _ => None,
    }
}

fn credit_row(s: &State, r: &CreditRow, p: &Pal) -> (String, Vec<El>) {
    let mut left = if r.made { format!("Left {}", r.left) } else { String::new() };
    if r.made && !r.expires.is_empty() {
        left = format!("{left}, until {}", r.expires);
    }
    let last = col().w_full().gap(2.0)
        .child(words(left, p))
        .children(expiry_note(r).map(|x| t(x, if r.expiry_state.is_empty() { BODY } else { STRONG }, p.ink).key("expires-in").wrap()))
        .children(edit::expiry_buttons(s, r, p));
    let cells = [r.date.clone(), r.what.clone(), r.entry.document.clone(), r.amount.clone()];
    (format!("credit-{}", r.entry.id), cells.into_iter().map(|x| words(x, p)).chain([last]).collect())
}

fn credit(s: &State, m: &Money, p: &Pal) -> Option<El> {
    let v = m.credit.as_ref()?;
    let none = v.rows.is_empty();
    let expired = (!v.expired_total.is_empty()).then(|| empty(&format!("{} has expired.", v.expired_total), p).key("expired"));
    let rows = v.rows.iter().map(|r| credit_row(s, r, p)).collect();
    Some(card("Credit on account", p)
        .child(t(v.balance.clone(), STRONG, p.ink).key("balance"))
        .children(expired)
        .children(none.then(|| empty("No credit yet. Overpayments and credit notes on paid invoices land here.", p)))
        .children((!none).then(|| grid(&[("Date", 100.0), ("What", 0.0), ("Document", 110.0), ("Amount", 90.0), ("", 220.0)], rows, p)))
        .children(edit::expiry_form(s, p)))
}

fn recurring(s: &State, m: &Money, p: &Pal) -> Option<El> {
    let v = m.recurring.as_ref()?;
    let plan = &v.plan;
    let yes = |b: bool| if b { "yes" } else { "no" };
    let settings = plan.enabled.then(|| {
        let email = if plan.email_to.is_empty() { "nobody" } else { &plan.email_to };
        words(
            format!("From {}. Finalizes: {}. Emails: {email}. Applies credit: {}. Prepaid top-up: {} hours each run.", plan.start_on, yes(plan.publish), yes(plan.apply_credit), plan.prepaid_top_up_minutes as f64 / 60.0),
            p,
        )
        .key("settings")
    });
    let runs: Vec<Vec<String>> = v.runs.iter().map(|r| vec![r.period.clone(), r.ran.clone(), r.outcome_label.clone(), r.invoice.clone(), r.total.clone(), r.paid.clone(), r.run.notes.clone()]).collect();
    let none = runs.is_empty();
    Some(card("Recurring invoices", p)
        .child(words(if plan.enabled { "On: the server makes each period's invoice when the period starts." } else { "Off" }, p).key("state"))
        .children(settings)
        .children(edit::recurring_plan(s, m, p))
        .children(none.then(|| empty("No runs yet.", p)))
        .children((!none).then(|| table(&[("Period", 190.0), ("Ran", 90.0), ("Result", 100.0), ("Invoice", 80.0), ("Total", 70.0), ("Paid", 100.0), ("Notes", 0.0)], runs, p))))
}

fn usage(s: &State, m: &Money, p: &Pal) -> Option<El> {
    if m.usage.is_empty() {
        return None;
    }
    let lines = m.usage.iter().map(|l| {
        let counts = l.counts.iter().map(|c| vec![c.month_text.clone(), c.count.units.to_string(), c.source_label.clone(), c.count.note.clone(), c.by.clone()]).collect();
        col().key(format!("usage-{}", l.line_id)).w_full().gap(4.0)
            .child(t(format!("{}  ·  {}  ·  {}", l.description, l.contract, l.rate_text), STRONG, p.ink).wrap())
            .child(words(format!("{} {}", l.this_month_text, l.billed_to), p))
            .child(table(&[("From", 120.0), ("Count", 70.0), ("How", 110.0), ("Note", 0.0), ("By", 110.0)], counts, p))
            .children(edit::usage(s, l.line_id, &l.next_month, p))
    });
    Some(card("Usage counts", p).children(lines))
}

fn nodes(s: &State, m: &Money, p: &Pal, layer: &mut Vec<El>) -> Option<El> {
    if m.nodes.is_empty() {
        return None;
    }
    let lines = m.nodes.iter().map(|l| {
        let bills = l.bills.iter().map(|b| vec![b.bill.type_name.clone(), b.bill.assets.to_string(), b.bill.units.to_string(), b.rate_text.clone(), b.amount_text.clone(), b.typed_text.clone()]).collect();
        let changes = l.changes.iter().enumerate().map(|(i, c)| {
            let mut text = format!("{} {} → {}", c.type_name, c.before, c.now);
            if !c.added.is_empty() {
                text = format!("{text}. Added: {}", c.added.join(", "));
            }
            if !c.removed.is_empty() {
                text = format!("{text}. Removed: {}", c.removed.join(", "));
            }
            words(text, p).key(format!("change-{i}"))
        });
        col().key(format!("nodes-{}", l.line_id)).w_full().gap(4.0)
            .child(t(format!("{}  ·  {}  ·  {}  ·  {}", l.description, l.contract, l.month_text, l.total), STRONG, p.ink).wrap())
            .child(words(format!("{} {}", l.default_text, l.billed_to), p))
            .child(empty(&l.counted_text, p))
            .child(table(&[("Node type", 160.0), ("Assets", 60.0), ("Billed", 60.0), ("Rate", 90.0), ("Amount", 90.0), ("Note", 0.0)], bills, p))
            .child(col().key("changes").w_full().gap(2.0).children(changes))
            .children(edit::node_count(s, l, p, layer))
            .children((!l.counts.is_empty()).then(|| {
                let typed = l.counts.iter().map(|c| vec![c.month_text.clone(), c.type_name.clone(), c.count.units.to_string(), c.count.note.clone(), c.by.clone(), c.when.clone()]).collect();
                col().key("typed").w_full().gap(2.0)
                    .child(t("Typed counts", SMALL, p.muted))
                    .child(table(&[("Month", 120.0), ("Node type", 130.0), ("Count", 60.0), ("Note", 0.0), ("By", 110.0), ("When", 90.0)], typed, p))
            }))
    });
    Some(card("Managed nodes", p).children(lines))
}

pub fn view(s: &State, p: &Pal, layer: &mut Vec<El>) -> Vec<El> {
    let m = &s.clients.page.money;
    [billing(s, m, p, layer), prepaid(s, m, p), credit(s, m, p), recurring(s, m, p), usage(s, m, p), nodes(s, m, p, layer)].into_iter().flatten().collect()
}
