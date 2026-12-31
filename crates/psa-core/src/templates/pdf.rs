//! PDF templates (#78): the look and wording of the invoice, quote and credit note PDFs. The
//! figures and lines are never templated; only the layout choice, the logo, the words, the footer
//! and the payment text. A default template prints exactly what the fixed code printed before.

use super::engine::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PdfKind {
    Invoice,
    Quote,
    CreditNote,
}

impl PdfKind {
    pub const ALL: [PdfKind; 3] = [PdfKind::Invoice, PdfKind::Quote, PdfKind::CreditNote];
    pub fn key(self) -> &'static str {
        match self {
            PdfKind::Invoice => "invoice",
            PdfKind::Quote => "quote",
            PdfKind::CreditNote => "credit_note",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            PdfKind::Invoice => "Invoice PDF",
            PdfKind::Quote => "Quote PDF",
            PdfKind::CreditNote => "Credit note PDF",
        }
    }
}

/// Where the company block and the document's title go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum PdfLayout {
    /// Company (and logo) on the left, the title on the right.
    #[default]
    Classic,
    /// The title on the left, the company (and logo) on the right.
    Mirrored,
    /// Company and logo centred, the title in one line under them.
    Centered,
}

impl PdfLayout {
    pub const ALL: [PdfLayout; 3] = [PdfLayout::Classic, PdfLayout::Mirrored, PdfLayout::Centered];
    pub fn key(self) -> &'static str {
        match self {
            PdfLayout::Classic => "classic",
            PdfLayout::Mirrored => "mirrored",
            PdfLayout::Centered => "centered",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            PdfLayout::Classic => "Classic: company left, title right",
            PdfLayout::Mirrored => "Mirrored: title left, company right",
            PdfLayout::Centered => "Centered: company and title in the middle",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TableStyle {
    /// A grey band behind the column headings.
    #[default]
    Shaded,
    /// Rules only.
    Plain,
}

impl TableStyle {
    pub const ALL: [TableStyle; 2] = [TableStyle::Shaded, TableStyle::Plain];
    pub fn key(self) -> &'static str {
        match self {
            TableStyle::Shaded => "shaded",
            TableStyle::Plain => "plain",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            TableStyle::Shaded => "Shaded headings",
            TableStyle::Plain => "Plain headings with a rule",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LogoSize {
    Small,
    #[default]
    Normal,
    Large,
}

impl LogoSize {
    pub const ALL: [LogoSize; 3] = [LogoSize::Small, LogoSize::Normal, LogoSize::Large];
    pub fn key(self) -> &'static str {
        match self {
            LogoSize::Small => "small",
            LogoSize::Normal => "normal",
            LogoSize::Large => "large",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            LogoSize::Small => "Small",
            LogoSize::Normal => "Normal",
            LogoSize::Large => "Large",
        }
    }
    /// The box the logo fits in, in points (width, height).
    pub fn fit(self) -> (f32, f32) {
        match self {
            LogoSize::Small => (80.0, 36.0),
            LogoSize::Normal => (120.0, 56.0),
            LogoSize::Large => (160.0, 76.0),
        }
    }
}

/// One editable text of a PDF template.
#[derive(Debug, Clone, Copy)]
pub struct PdfField {
    pub key: &'static str,
    pub label: &'static str,
    pub default: &'static str,
    /// Several lines.
    pub multiline: bool,
    /// May be left empty (otherwise an empty text prints the default).
    pub optional: bool,
    pub placeholders: &'static [Placeholder],
}

const NONE: &[Placeholder] = &[];
const COMPANY: Placeholder = ph("company", "Your company's name", "Example IT");

static FOOTER_LEFT_PH: &[Placeholder] = &[COMPANY, ph("number", "The document's number", "INV-00042"), ph_opt("client", "The client's name", "Acme")];
static FOOTER_RIGHT_PH: &[Placeholder] = &[ph("page", "This page's number", "1"), ph("pages", "How many pages in all", "2")];
static CONTINUED_PH: &[Placeholder] = &[COMPANY, ph("number", "The document's number", "INV-00042")];
static TAX_LINE_PH: &[Placeholder] = &[ph("region", "The tax region", "New York City"), ph("rate", "The tax rate", "8.875%")];
static PAY_PH: &[Placeholder] = &[COMPANY, ph("number", "The invoice number", "INV-00042"), ph("total", "The invoice total", "$1,234.56"), ph("balance", "What is still owed", "$1,234.56"), ph("due_date", "The due date", "January 13, 2027")];
static ACCEPT_PH: &[Placeholder] = &[COMPANY, ph("reference", "The quote's reference", "Q-00007 v2"), ph("valid_until", "The date the quote stops being valid", "January 13, 2027")];
static CLOSING_PH: &[Placeholder] = &[COMPANY, ph("number", "The credit note number", "CN-00003"), ph("amount", "The amount credited", "$50.00"), ph("invoice_number", "The invoice it credits", "INV-00042")];

const fn f(key: &'static str, label: &'static str, default: &'static str) -> PdfField {
    PdfField { key, label, default, multiline: false, optional: false, placeholders: NONE }
}

const FOOTER_LEFT: PdfField = PdfField { placeholders: FOOTER_LEFT_PH, optional: true, ..f("footer_left", "Footer, left", "{company} \u{b7} {number}") };
const FOOTER_RIGHT: PdfField = PdfField { placeholders: FOOTER_RIGHT_PH, optional: true, ..f("footer_right", "Footer, right", "Page {page} of {pages}") };

static INVOICE_FIELDS: &[PdfField] = &[
    f("title", "Title", "INVOICE"),
    f("bill_to", "Bill to heading", "BILL TO"),
    f("invoice_date", "Invoice date label", "Invoice date"),
    f("terms", "Terms label", "Terms"),
    f("due_date", "Due date label", "Due date"),
    f("period", "Period label", "Period"),
    f("description", "Description heading", "Description"),
    f("quantity", "Quantity heading", "Quantity"),
    f("price", "Price heading", "Price"),
    f("amount", "Amount heading", "Amount"),
    f("tax", "Tax heading and label", "Tax"),
    PdfField { placeholders: TAX_LINE_PH, ..f("tax_line", "Tax line with a region", "Tax ({region} {rate})") },
    f("subtotal", "Subtotal label", "Subtotal"),
    f("total", "Total label", "Total"),
    f("paid", "Paid label", "Paid"),
    f("credited", "Credited label", "Credited"),
    f("balance_due", "Balance due label", "Balance due"),
    f("how_to_pay", "How to pay heading", "HOW TO PAY"),
    PdfField { multiline: true, optional: true, placeholders: PAY_PH, ..f("payment_instructions", "Payment instructions (empty: the text in Settings > Company)", "") },
    PdfField { placeholders: CONTINUED_PH, ..f("continued", "Heading on following pages", "{company} \u{2013} invoice {number} (continued)") },
    FOOTER_LEFT,
    FOOTER_RIGHT,
];

static QUOTE_FIELDS: &[PdfField] = &[
    f("title", "Title", "QUOTE"),
    f("prepared_for", "Prepared for heading", "PREPARED FOR"),
    f("quote_date", "Quote date label", "Quote date"),
    f("valid_until", "Valid until label", "Valid until"),
    f("subject", "Subject label", "Subject"),
    f("one_off", "One-off heading", "ONE-OFF"),
    f("monthly", "Monthly services heading", "MONTHLY SERVICES"),
    f("description", "Description heading", "Description"),
    f("quantity", "Quantity heading", "Quantity"),
    f("price", "Price heading", "Price"),
    f("amount", "Amount heading", "Amount"),
    f("per_month", "Monthly amount heading", "Per month"),
    f("tax", "Tax heading and label", "Tax"),
    PdfField { placeholders: TAX_LINE_PH, ..f("tax_line", "Tax line with a region", "Tax ({region} {rate})") },
    f("subtotal", "Subtotal label", "Subtotal"),
    f("total_one_off", "One-off total label", "Total one-off"),
    f("total_monthly", "Monthly total label", "Total per month"),
    f("notes", "Notes heading", "NOTES"),
    f("to_accept", "How to accept heading", "TO ACCEPT"),
    PdfField { multiline: true, placeholders: ACCEPT_PH, ..f("accept_text", "How to accept text", "Reply to this email or call us quoting {reference} before {valid_until}. Prices are in US dollars.") },
    PdfField { placeholders: CONTINUED_PH, ..f("continued", "Heading on following pages", "{company} \u{2013} quote {number} (continued)") },
    FOOTER_LEFT,
    FOOTER_RIGHT,
];

static CREDIT_FIELDS: &[PdfField] = &[
    f("title", "Title", "CREDIT NOTE"),
    f("credited_to", "Credited to heading", "CREDITED TO"),
    f("credit_date", "Date label", "Credit note date"),
    f("against", "Invoice label", "Against invoice"),
    f("reason", "Reason label", "Reason"),
    f("description", "Description heading", "Description"),
    f("amount", "Amount heading", "Amount"),
    f("credit_total", "Credit total label", "Credit total"),
    f("to_invoice", "Settled on the invoice label", "Settled on the invoice"),
    f("to_account", "Added to credit on account label", "Added to credit on account"),
    PdfField { multiline: true, optional: true, placeholders: CLOSING_PH, ..f("closing_text", "Closing text", "") },
    FOOTER_LEFT,
    FOOTER_RIGHT,
];

pub fn pdf_fields(kind: PdfKind) -> &'static [PdfField] {
    match kind {
        PdfKind::Invoice => INVOICE_FIELDS,
        PdfKind::Quote => QUOTE_FIELDS,
        PdfKind::CreditNote => CREDIT_FIELDS,
    }
}

/// A PDF template as kept: the choices and the texts that differ from the default.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PdfTemplate {
    #[serde(default)]
    pub layout: PdfLayout,
    #[serde(default)]
    pub table_style: TableStyle,
    #[serde(default = "yes")]
    pub show_logo: bool,
    #[serde(default)]
    pub logo_size: LogoSize,
    /// Field key to text. A key left out prints its default.
    #[serde(default)]
    pub texts: BTreeMap<String, String>,
}

fn yes() -> bool {
    true
}

impl Default for PdfTemplate {
    /// Today's look and words: every text is its default.
    fn default() -> Self {
        PdfTemplate { layout: PdfLayout::Classic, table_style: TableStyle::Shaded, show_logo: true, logo_size: LogoSize::Normal, texts: BTreeMap::new() }
    }
}

impl PdfTemplate {
    /// One text: the template's, or the default when it has none (or is empty where it may not be).
    pub fn text(&self, kind: PdfKind, key: &str) -> String {
        let field = pdf_fields(kind).iter().find(|f| f.key == key);
        match (self.texts.get(key), field) {
            (Some(t), Some(f)) if !(t.trim().is_empty() && !f.optional) => t.clone(),
            (_, Some(f)) => f.default.to_string(),
            (Some(t), None) => t.clone(),
            (None, None) => String::new(),
        }
    }

    /// One text with its placeholders filled.
    pub fn render(&self, kind: PdfKind, key: &str, v: &Values) -> Rendered {
        let allowed = pdf_fields(kind).iter().find(|f| f.key == key).map(|f| f.placeholders).unwrap_or(NONE);
        render_text(&self.text(kind, key), v, allowed)
    }
}

pub const PDF_TEXT_MAX: usize = 120;
pub const PDF_LONG_TEXT_MAX: usize = 2_000;

/// Whether a template may be saved.
pub fn validate_pdf(kind: PdfKind, t: &PdfTemplate) -> Result<(), String> {
    let fields = pdf_fields(kind);
    for (k, v) in &t.texts {
        let Some(field) = fields.iter().find(|f| f.key == k) else {
            return Err(format!("\"{k}\" is not part of the {} template.", kind.label().to_lowercase()));
        };
        let what = field.label.to_string();
        if v.trim().is_empty() && !field.optional {
            return Err(format!("{what} cannot be empty (reset it to use the default)."));
        }
        let max = if field.multiline { PDF_LONG_TEXT_MAX } else { PDF_TEXT_MAX };
        if v.chars().count() > max {
            return Err(format!("{what} is at most {max} characters."));
        }
        if !field.multiline && (v.contains('\n') || v.contains('\r')) {
            return Err(format!("{what} is one line."));
        }
        check_text(v, field.placeholders, &what)?;
    }
    Ok(())
}

/// Example values for the placeholders of every field of a kind (the preview and the tests).
pub fn pdf_sample_values(kind: PdfKind) -> Values {
    let mut v = Values::new();
    for f in pdf_fields(kind) {
        for p in f.placeholders {
            if v.get(p.name).is_none() {
                v.set(p.name, p.example);
            }
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_template_prints_each_default_text() {
        let t = PdfTemplate::default();
        assert_eq!(t.text(PdfKind::Invoice, "title"), "INVOICE");
        assert_eq!(t.text(PdfKind::Invoice, "payment_instructions"), "");
        let v = Values::new().with("company", "Example IT").with("number", "INV-00001");
        assert_eq!(t.render(PdfKind::Invoice, "footer_left", &v).text, "Example IT \u{b7} INV-00001");
        assert!(validate_pdf(PdfKind::Invoice, &t).is_ok());
    }

    #[test]
    fn a_text_is_checked_against_its_own_placeholders() {
        let mut t = PdfTemplate::default();
        t.texts.insert("footer_right".into(), "{page}/{pages} {company}".into());
        assert!(validate_pdf(PdfKind::Invoice, &t).unwrap_err().contains("{company} is not a placeholder"));
        t.texts.insert("footer_right".into(), "{page}/{pages}".into());
        t.texts.insert("title".into(), "TAX INVOICE".into());
        assert!(validate_pdf(PdfKind::Invoice, &t).is_ok());
        t.texts.insert("title".into(), "{number}".into());
        assert!(validate_pdf(PdfKind::Invoice, &t).unwrap_err().contains("Title: {number}"));
        t.texts.insert("title".into(), "  ".into());
        assert!(validate_pdf(PdfKind::Invoice, &t).unwrap_err().contains("cannot be empty"));
        t.texts.remove("title");
        t.texts.insert("nonsense".into(), "x".into());
        assert!(validate_pdf(PdfKind::Invoice, &t).unwrap_err().contains("not part of"));
    }

    #[test]
    fn every_kind_lists_unique_fields_and_defaults_that_pass() {
        for kind in PdfKind::ALL {
            let fields = pdf_fields(kind);
            for f in fields {
                assert_eq!(fields.iter().filter(|g| g.key == f.key).count(), 1, "{} twice", f.key);
                assert!(check_text(f.default, f.placeholders, f.label).is_ok(), "{}", f.key);
            }
        }
    }
}
