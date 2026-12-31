//! Templates (#78): what every document and email the PSA makes is built from, kept per company
//! and editable. The engine, the placeholder lists and the default texts live here; saving and
//! history are the store's (`psa_store::templates`), the commands the server's.
//!
//! A template is addressed by a key: `pdf.invoice`, `pdf.quote`, `pdf.credit_note`,
//! `mail.invoice`, `mail.quote`, `mail.credit_note`, `mail.reminder`, `mail.reply`,
//! `mail.survey`, `mail.escalation` and `mail.custom.<n>` (the company's own, for automations).

mod engine;
mod mail;
mod pdf;

pub use engine::*;
pub use mail::*;
pub use pdf::*;

use serde::{Deserialize, Serialize};

/// Which template.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TemplateRef {
    Pdf(PdfKind),
    Mail(MailTemplateKind),
    /// A company's own email template, by number.
    Custom(i64),
}

impl TemplateRef {
    pub fn parse(key: &str) -> Option<TemplateRef> {
        let (group, rest) = key.split_once('.')?;
        match group {
            "pdf" => PdfKind::ALL.into_iter().find(|k| k.key() == rest).map(TemplateRef::Pdf),
            "mail" => {
                if let Some(n) = rest.strip_prefix("custom.") {
                    return n.parse::<i64>().ok().filter(|n| *n > 0).map(TemplateRef::Custom);
                }
                MailTemplateKind::SYSTEM.into_iter().find(|k| k.key() == rest).map(TemplateRef::Mail)
            }
            _ => None,
        }
    }
    pub fn key(self) -> String {
        match self {
            TemplateRef::Pdf(k) => format!("pdf.{}", k.key()),
            TemplateRef::Mail(k) => format!("mail.{}", k.key()),
            TemplateRef::Custom(n) => format!("mail.custom.{n}"),
        }
    }
    pub fn is_pdf(self) -> bool {
        matches!(self, TemplateRef::Pdf(_))
    }
    pub fn mail_kind(self) -> Option<MailTemplateKind> {
        match self {
            TemplateRef::Mail(k) => Some(k),
            TemplateRef::Custom(_) => Some(MailTemplateKind::Custom),
            TemplateRef::Pdf(_) => None,
        }
    }
    /// Every built-in template, in the order the screen lists them.
    pub fn system() -> Vec<TemplateRef> {
        PdfKind::ALL.into_iter().map(TemplateRef::Pdf).chain(MailTemplateKind::SYSTEM.into_iter().map(TemplateRef::Mail)).collect()
    }
    pub fn title(self) -> &'static str {
        match self {
            TemplateRef::Pdf(k) => k.label(),
            TemplateRef::Mail(k) => k.label(),
            TemplateRef::Custom(_) => "Automation email",
        }
    }
}

/// The default content of a template as JSON text (what is kept and shown).
pub fn default_content(r: TemplateRef) -> String {
    match r {
        TemplateRef::Pdf(_) => serde_json::to_string(&PdfTemplate::default()),
        _ => serde_json::to_string(&default_mail(r.mail_kind().expect("an email"))),
    }
    .expect("a template is JSON")
}

/// Reads and checks a template's JSON; `Ok` is the text to keep.
pub fn validate_content(r: TemplateRef, json: &str) -> Result<String, String> {
    match r {
        TemplateRef::Pdf(k) => {
            let t: PdfTemplate = serde_json::from_str(json).map_err(|_| "That is not a PDF template.".to_string())?;
            validate_pdf(k, &t)?;
            serde_json::to_string(&t).map_err(|e| e.to_string())
        }
        _ => {
            let t: MailTemplate = serde_json::from_str(json).map_err(|_| "That is not an email template.".to_string())?;
            validate_mail(r.mail_kind().expect("an email"), &t)?;
            serde_json::to_string(&t).map_err(|e| e.to_string())
        }
    }
}

/// One line saying what a version changed, for the history: the first thing that differs from
/// the version before (or from the default).
pub fn describe_change(r: TemplateRef, before: &str, after: &str) -> String {
    match r {
        TemplateRef::Pdf(k) => {
            let (a, b): (PdfTemplate, PdfTemplate) = (serde_json::from_str(before).unwrap_or_default(), serde_json::from_str(after).unwrap_or_default());
            let mut v: Vec<String> = vec![];
            if a.layout != b.layout {
                v.push(format!("layout {}", b.layout.key()));
            }
            if a.table_style != b.table_style {
                v.push(format!("table {}", b.table_style.key()));
            }
            if a.show_logo != b.show_logo {
                v.push(if b.show_logo { "logo shown".into() } else { "logo hidden".into() });
            }
            if a.logo_size != b.logo_size {
                v.push(format!("logo {}", b.logo_size.key()));
            }
            for f in pdf_fields(k) {
                if a.text(k, f.key) != b.text(k, f.key) {
                    v.push(f.label.to_lowercase());
                }
            }
            if v.is_empty() { "No change".into() } else { format!("Changed {}", v.join(", ")) }
        }
        _ => {
            let (a, b): (MailTemplate, MailTemplate) = match (serde_json::from_str(before), serde_json::from_str(after)) {
                (Ok(a), Ok(b)) => (a, b),
                _ => return "Changed".into(),
            };
            match (a.subject != b.subject, a.body != b.body) {
                (true, true) => "Changed subject and body".into(),
                (true, false) => "Changed subject".into(),
                (false, true) => "Changed body".into(),
                (false, false) => "No change".into(),
            }
        }
    }
}

/// A shown placeholder, for the screen.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PlaceholderInfo {
    pub name: String,
    pub meaning: String,
    pub example: String,
    pub optional: bool,
}

impl From<&Placeholder> for PlaceholderInfo {
    fn from(p: &Placeholder) -> PlaceholderInfo {
        PlaceholderInfo { name: p.name.into(), meaning: p.meaning.into(), example: p.example.into(), optional: p.optional }
    }
}

#[cfg(test)]
mod tests;
