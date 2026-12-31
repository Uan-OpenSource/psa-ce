//! Accounting export (#27): account codes, export batches and their files (a generic CSV and
//! Nummly's list layouts). Rules, each tested here or in the store:
//! - A code is 1 to 20 letters, digits, dots and dashes (4000, 4000-10, SALES.01).
//! - Each service and charge item has an income code; five fixed codes: other lines, sales tax,
//!   receivable, payments received into, credit notes.
//! - A batch takes finalized invoices issued, credit notes issued and payments received in a
//!   range (optionally only records no earlier batch took) and keeps the codes it used.
//! - The CSV has one row per invoice line, per invoice's tax, per credit note and per payment;
//!   each row credits one account and debits another, so the file balances by construction, and
//!   its totals equal the batch's.
//! - Nummly can import contact and item lists (File > Import list), not invoices or payments:
//!   the Nummly files are the batch's customers and items in the headings Nummly guesses.

use crate::reports::csv_cell as csv_field;
use crate::{Cents, Id, Ts};
use serde::{Deserialize, Serialize};

/// What a code is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "snake_case")]
pub enum CodeFor {
    Service(Id),
    ChargeItem(Id),
    OtherLines,
    SalesTax,
    Receivable,
    PaymentsInto,
    CreditNotes,
}

impl CodeFor {
    pub const FIXED: [CodeFor; 5] = [CodeFor::OtherLines, CodeFor::SalesTax, CodeFor::Receivable, CodeFor::PaymentsInto, CodeFor::CreditNotes];
    pub fn key(self) -> String {
        match self {
            CodeFor::Service(i) => format!("service:{i}"),
            CodeFor::ChargeItem(i) => format!("item:{i}"),
            CodeFor::OtherLines => "other_lines".into(),
            CodeFor::SalesTax => "sales_tax".into(),
            CodeFor::Receivable => "receivable".into(),
            CodeFor::PaymentsInto => "payments_into".into(),
            CodeFor::CreditNotes => "credit_notes".into(),
        }
    }
    pub fn from_key(s: &str) -> Option<CodeFor> {
        if let Some(i) = s.strip_prefix("service:") {
            return i.parse().ok().map(CodeFor::Service);
        }
        if let Some(i) = s.strip_prefix("item:") {
            return i.parse().ok().map(CodeFor::ChargeItem);
        }
        CodeFor::FIXED.into_iter().find(|c| c.key() == s)
    }
    /// The fixed codes' names (services and items are named by themselves).
    pub fn fixed_label(self) -> &'static str {
        match self {
            CodeFor::OtherLines => "Other invoice lines",
            CodeFor::SalesTax => "Sales tax payable",
            CodeFor::Receivable => "Accounts receivable",
            CodeFor::PaymentsInto => "Payments received into",
            CodeFor::CreditNotes => "Credit notes (sales returns)",
            _ => "",
        }
    }
}

/// Checks a code; returns it trimmed. Blank clears.
pub fn account_code(s: &str) -> Result<String, String> {
    let t = s.trim();
    if t.chars().count() > 20 || !t.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
        return Err(format!("{t} is not an account code: use up to 20 letters, digits, dots and dashes, such as 4000 or 4000-10."));
    }
    Ok(t.to_string())
}

/// One code row for the screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CodeRow {
    pub key: String,
    /// "Service", "Charge item" or "Fixed".
    pub group: String,
    pub name: String,
    pub code: String,
    /// "Set by Skyler Finance, Dec 14 10:38" or empty.
    pub said: String,
    pub retired: bool,
}

/// A record a batch takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportDoc {
    Invoice,
    CreditNote,
    Payment,
}

impl ExportDoc {
    pub fn key(self) -> &'static str {
        match self {
            ExportDoc::Invoice => "invoice",
            ExportDoc::CreditNote => "credit_note",
            ExportDoc::Payment => "payment",
        }
    }
    pub fn from_key(s: &str) -> Option<ExportDoc> {
        [ExportDoc::Invoice, ExportDoc::CreditNote, ExportDoc::Payment].into_iter().find(|d| d.key() == s)
    }
}

/// An invoice line as exported: what it bills (for its code), amount and tax.
#[derive(Debug, Clone, PartialEq)]
pub struct ExLine {
    pub description: String,
    pub code_for: CodeFor,
    pub item_name: String,
    pub amount: Cents,
    pub tax: Cents,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExInvoice {
    pub id: Id,
    pub number: String,
    pub client_id: Id,
    pub client: String,
    pub issued_on: String,
    pub lines: Vec<ExLine>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExCredit {
    pub id: Id,
    pub number: String,
    pub client_id: Id,
    pub client: String,
    pub invoice: String,
    pub issued_on: String,
    pub amount: Cents,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExPayment {
    pub id: Id,
    pub client_id: Id,
    pub client: String,
    pub received_on: String,
    pub amount: Cents,
    pub method: String,
    pub reference: String,
}

/// What a batch takes (or would take).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExportSet {
    pub invoices: Vec<ExInvoice>,
    pub credits: Vec<ExCredit>,
    pub payments: Vec<ExPayment>,
}

/// Counts and totals, recorded with a batch and shown in the preview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ExportTotals {
    pub invoices: i64,
    /// Before tax.
    pub invoiced: Cents,
    pub tax: Cents,
    pub credit_notes: i64,
    pub credited: Cents,
    pub payments: i64,
    pub received: Cents,
}

impl ExportSet {
    pub fn totals(&self) -> ExportTotals {
        let lines = self.invoices.iter().flat_map(|i| i.lines.iter());
        let (invoiced, tax) = lines.fold((0, 0), |(a, t), l| (a + l.amount, t + l.tax));
        ExportTotals {
            invoices: self.invoices.len() as i64,
            invoiced,
            tax,
            credit_notes: self.credits.len() as i64,
            credited: self.credits.iter().map(|c| c.amount).sum(),
            payments: self.payments.len() as i64,
            received: self.payments.iter().map(|p| p.amount).sum(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.invoices.is_empty() && self.credits.is_empty() && self.payments.is_empty()
    }

    /// The services and items the lines bill that have no code, by name (sorted, once each).
    pub fn missing_codes(&self, code: &dyn Fn(CodeFor) -> Option<String>) -> Vec<String> {
        let mut v: Vec<String> = vec![];
        for l in self.invoices.iter().flat_map(|i| i.lines.iter()) {
            if code(l.code_for).is_none_or(|c| c.is_empty()) {
                let n = match l.code_for {
                    CodeFor::OtherLines => CodeFor::OtherLines.fixed_label().to_string(),
                    _ => l.item_name.clone(),
                };
                if !v.contains(&n) {
                    v.push(n);
                }
            }
        }
        let mut fixed = vec![CodeFor::Receivable];
        if self.invoices.iter().flat_map(|i| i.lines.iter()).any(|l| l.tax != 0) {
            fixed.push(CodeFor::SalesTax);
        }
        if !self.payments.is_empty() {
            fixed.push(CodeFor::PaymentsInto);
        }
        if !self.credits.is_empty() {
            fixed.push(CodeFor::CreditNotes);
        }
        for f in fixed {
            if code(f).is_none_or(|c| c.is_empty()) {
                v.push(f.fixed_label().to_string());
            }
        }
        v.sort();
        v
    }
}

/// Money for a file: 1234.56, -5.00.
pub fn plain_money(c: Cents) -> String {
    let sign = if c < 0 { "-" } else { "" };
    format!("{sign}{}.{:02}", c.abs() / 100, c.abs() % 100)
}

/// One row of the generic CSV.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportRow {
    pub record: &'static str,
    pub date: String,
    pub number: String,
    pub client: String,
    pub description: String,
    /// The account credited.
    pub account: String,
    /// The account debited.
    pub debit: String,
    pub amount: Cents,
    pub reference: String,
}

pub const EXPORT_COLUMNS: [&str; 9] = ["Record", "Date", "Number", "Client", "Description", "Account", "Debit account", "Amount", "Reference"];

/// The generic CSV's rows, in the order: invoices (lines then tax), credit notes, payments.
pub fn export_rows(set: &ExportSet, code: &dyn Fn(CodeFor) -> String) -> Vec<ExportRow> {
    let ar = code(CodeFor::Receivable);
    let mut v = vec![];
    for i in &set.invoices {
        for l in &i.lines {
            v.push(ExportRow { record: "Invoice line", date: i.issued_on.clone(), number: i.number.clone(), client: i.client.clone(), description: l.description.clone(), account: code(l.code_for), debit: ar.clone(), amount: l.amount, reference: l.item_name.clone() });
        }
        let tax: Cents = i.lines.iter().map(|l| l.tax).sum();
        if tax != 0 {
            v.push(ExportRow { record: "Invoice tax", date: i.issued_on.clone(), number: i.number.clone(), client: i.client.clone(), description: "Sales tax".into(), account: code(CodeFor::SalesTax), debit: ar.clone(), amount: tax, reference: String::new() });
        }
    }
    for c in &set.credits {
        v.push(ExportRow { record: "Credit note", date: c.issued_on.clone(), number: c.number.clone(), client: c.client.clone(), description: c.reason.clone(), account: ar.clone(), debit: code(CodeFor::CreditNotes), amount: c.amount, reference: c.invoice.clone() });
    }
    for p in &set.payments {
        v.push(ExportRow { record: "Payment", date: p.received_on.clone(), number: format!("P-{}", p.id), client: p.client.clone(), description: p.method.clone(), account: ar.clone(), debit: code(CodeFor::PaymentsInto), amount: p.amount, reference: p.reference.clone() });
    }
    v
}

pub fn export_csv(rows: &[ExportRow]) -> String {
    let mut s = EXPORT_COLUMNS.join(",") + "\r\n";
    for r in rows {
        let cells = [r.record.to_string(), r.date.clone(), r.number.clone(), r.client.clone(), r.description.clone(), r.account.clone(), r.debit.clone(), plain_money(r.amount), r.reference.clone()];
        s.push_str(&cells.iter().map(|c| csv_field(c)).collect::<Vec<_>>().join(","));
        s.push_str("\r\n");
    }
    s
}

/// A client as a Nummly customer.
#[derive(Debug, Clone, PartialEq)]
pub struct NummlyCustomer {
    pub name: String,
    pub email: String,
    pub phone: String,
    pub terms_days: i64,
    pub notes: String,
}

/// Nummly's contact list headings (nummly-core import.rs header_names: name, customerorsupplier,
/// email, phone, terms, notes).
pub const NUMMLY_CUSTOMER_COLUMNS: [&str; 6] = ["Name", "Customer or supplier", "Email", "Phone", "Terms", "Notes"];

pub fn nummly_customers_csv(v: &[NummlyCustomer]) -> String {
    let mut s = NUMMLY_CUSTOMER_COLUMNS.join(",") + "\r\n";
    for c in v {
        let cells = [c.name.clone(), "Customer".into(), c.email.clone(), c.phone.clone(), format!("Net {}", c.terms_days), c.notes.clone()];
        s.push_str(&cells.iter().map(|c| csv_field(c)).collect::<Vec<_>>().join(","));
        s.push_str("\r\n");
    }
    s
}

/// A service or item as a Nummly item.
#[derive(Debug, Clone, PartialEq)]
pub struct NummlyItem {
    pub name: String,
    /// Services are Service; charge items of materials or products are Non-inventory part.
    pub service: bool,
    pub description: String,
    pub price: Cents,
    pub income_account: String,
}

/// Nummly's item list headings (nummly-core import.rs: item, type, description, price,
/// incomeaccount).
pub const NUMMLY_ITEM_COLUMNS: [&str; 5] = ["Item", "Type", "Description", "Price", "Income account"];

pub fn nummly_items_csv(v: &[NummlyItem]) -> String {
    let mut s = NUMMLY_ITEM_COLUMNS.join(",") + "\r\n";
    for i in v {
        let cells = [i.name.clone(), if i.service { "Service".into() } else { "Non-inventory part".into() }, i.description.clone(), plain_money(i.price), i.income_account.clone()];
        s.push_str(&cells.iter().map(|c| csv_field(c)).collect::<Vec<_>>().join(","));
        s.push_str("\r\n");
    }
    s
}

/// A batch in the history.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportBatch {
    pub id: Id,
    pub from: String,
    pub to: String,
    pub only_new: bool,
    pub made_at: Ts,
    pub made_by: Option<String>,
    pub totals: ExportTotals,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set() -> ExportSet {
        ExportSet {
            invoices: vec![ExInvoice {
                id: 1,
                number: "INV-00001".into(),
                client_id: 1,
                client: "Acme, Inc.".into(),
                issued_on: "2026-12-01".into(),
                lines: vec![
                    ExLine { description: "Managed workstations".into(), code_for: CodeFor::Service(1), item_name: "Managed workstation".into(), amount: 50_000, tax: 0 },
                    ExLine { description: "Cable".into(), code_for: CodeFor::ChargeItem(2), item_name: "Cable".into(), amount: 1_999, tax: 160 },
                ],
            }],
            credits: vec![ExCredit { id: 1, number: "CN-00001".into(), client_id: 1, client: "Acme, Inc.".into(), invoice: "INV-00001".into(), issued_on: "2026-12-02".into(), amount: 500, reason: "Goodwill".into() }],
            payments: vec![ExPayment { id: 7, client_id: 1, client: "Acme, Inc.".into(), received_on: "2026-12-05".into(), amount: 20_000, method: "Check".into(), reference: "1042".into() }],
        }
    }

    fn codes(c: CodeFor) -> Option<String> {
        Some(
            match c {
                CodeFor::Service(_) => "4000",
                CodeFor::ChargeItem(_) => "4100",
                CodeFor::OtherLines => "4900",
                CodeFor::SalesTax => "2200",
                CodeFor::Receivable => "1200",
                CodeFor::PaymentsInto => "1010",
                CodeFor::CreditNotes => "4950",
            }
            .to_string(),
        )
    }

    #[test]
    fn codes_are_short_and_plain() {
        assert_eq!(account_code(" 4000-10 ").unwrap(), "4000-10");
        assert_eq!(account_code("").unwrap(), "");
        assert!(account_code("4000 Sales").unwrap_err().contains("not an account code"));
        assert!(account_code(&"1".repeat(21)).is_err());
        for c in [CodeFor::Service(3), CodeFor::ChargeItem(4), CodeFor::SalesTax] {
            assert_eq!(CodeFor::from_key(&c.key()), Some(c));
        }
    }

    #[test]
    fn missing_codes_are_named() {
        let s = set();
        assert!(s.missing_codes(&codes).is_empty());
        let none = |c: CodeFor| if matches!(c, CodeFor::ChargeItem(_) | CodeFor::PaymentsInto) { None } else { codes(c) };
        assert_eq!(s.missing_codes(&none), vec!["Cable".to_string(), "Payments received into".to_string()]);
    }

    #[test]
    fn the_csv_rows_equal_the_totals_and_name_both_accounts() {
        let s = set();
        let rows = export_rows(&s, &|c| codes(c).unwrap());
        assert_eq!(rows.iter().map(|r| r.record).collect::<Vec<_>>(), vec!["Invoice line", "Invoice line", "Invoice tax", "Credit note", "Payment"]);
        let t = s.totals();
        let sum = |rec: &str| rows.iter().filter(|r| r.record == rec).map(|r| r.amount).sum::<Cents>();
        assert_eq!((sum("Invoice line"), sum("Invoice tax"), sum("Credit note"), sum("Payment")), (t.invoiced, t.tax, t.credited, t.received));
        assert_eq!((rows[0].account.as_str(), rows[0].debit.as_str()), ("4000", "1200"));
        assert_eq!((rows[3].account.as_str(), rows[3].debit.as_str()), ("1200", "4950"));
        let csv = export_csv(&rows);
        assert!(csv.starts_with("Record,Date,Number,Client,Description,Account,Debit account,Amount,Reference\r\n"));
        assert!(csv.contains("Invoice line,2026-12-01,INV-00001,\"Acme, Inc.\",Managed workstations,4000,1200,500.00,Managed workstation\r\n"));
        assert!(csv.contains(",19.99,"));
    }

    #[test]
    fn nummly_files_use_the_headings_nummly_guesses() {
        let c = nummly_customers_csv(&[NummlyCustomer { name: "Acme, Inc.".into(), email: "ap@acme.example".into(), phone: "555-0100".into(), terms_days: 30, notes: String::new() }]);
        assert_eq!(c, "Name,Customer or supplier,Email,Phone,Terms,Notes\r\n\"Acme, Inc.\",Customer,ap@acme.example,555-0100,Net 30,\r\n");
        let i = nummly_items_csv(&[NummlyItem { name: "Cable".into(), service: false, description: "Cat6 cable".into(), price: 1_999, income_account: "4100".into() }]);
        assert_eq!(i, "Item,Type,Description,Price,Income account\r\nCable,Non-inventory part,Cat6 cable,19.99,4100\r\n");
        assert_eq!(plain_money(-5), "-0.05");
    }
}
