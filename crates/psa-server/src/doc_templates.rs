//! Templates (#78): the screen's data (every template with whether it was edited, one template's
//! content, default, placeholders and history), the live preview with sample data, and saving,
//! resetting, restoring and the company's own emails. The words and the placeholder rules are
//! `psa_core::templates`; keeping them and their history is `psa_store`.

use crate::*;
use psa_store::EditedTemplate;

#[derive(Serialize)]
pub(crate) struct TemplateRow {
    key: String,
    title: String,
    /// "PDF", "Email" or "Automation emails".
    group: &'static str,
    about: String,
    edited: bool,
    /// "Dec 14, 2026 by Avery", or "" when it has its default.
    last_edit: String,
    custom: bool,
}

#[derive(Serialize)]
pub(crate) struct TemplatesView {
    rows: Vec<TemplateRow>,
    layouts: Vec<Choice<PdfLayout>>,
    table_styles: Vec<Choice<TableStyle>>,
    logo_sizes: Vec<Choice<LogoSize>>,
    /// The company has a logo (Settings > Company), so the preview can show it.
    has_logo: bool,
}

#[derive(Serialize)]
pub(crate) struct FieldView {
    key: &'static str,
    label: &'static str,
    default: &'static str,
    multiline: bool,
    optional: bool,
    placeholders: Vec<PlaceholderInfo>,
}

#[derive(Serialize)]
pub(crate) struct VersionView {
    id: Id,
    when: String,
    by: String,
    note: String,
}

#[derive(Serialize)]
pub(crate) struct TemplateDetail {
    key: String,
    title: String,
    group: &'static str,
    about: String,
    pdf: bool,
    custom: bool,
    /// The content in force, as JSON ({subject, body} or the PDF template).
    content: String,
    /// The default content, as JSON.
    default: String,
    edited: bool,
    /// The texts a PDF template has (with their placeholders).
    fields: Vec<FieldView>,
    /// The placeholders an email template has.
    placeholders: Vec<PlaceholderInfo>,
    history: Vec<VersionView>,
    /// Automation rules that send this email.
    used_by: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct TemplatePreview {
    /// Why the draft cannot be saved ("" when it can).
    error: String,
    /// An email's subject and body filled with sample data.
    subject: String,
    body: String,
    /// A PDF's pages, drawn as SVG pictures.
    pages: Vec<String>,
    /// "{contact} has no value here and prints empty."
    warnings: Vec<String>,
}

fn group_of(r: TemplateRef) -> &'static str {
    match r {
        TemplateRef::Pdf(_) => "PDF",
        TemplateRef::Mail(_) => "Email",
        TemplateRef::Custom(_) => "Automation emails",
    }
}

fn choices<K: Copy>(items: &[K], label: impl Fn(K) -> &'static str) -> Vec<Choice<K>> {
    items.iter().map(|k| Choice { key: *k, label: label(*k) }).collect()
}

fn about_of(r: TemplateRef) -> String {
    match r {
        TemplateRef::Pdf(PdfKind::Invoice) => "The invoice PDF: saved from an invoice and attached to the invoice, recurring and reminder emails.".into(),
        TemplateRef::Pdf(PdfKind::Quote) => "The quote PDF: saved from a quote and attached when it is sent.".into(),
        TemplateRef::Pdf(PdfKind::CreditNote) => "The credit note PDF: opened from the credit note and attached when it is emailed.".into(),
        TemplateRef::Mail(k) => k.about().into(),
        TemplateRef::Custom(_) => MailTemplateKind::Custom.about().into(),
    }
}

fn last_edit(zone: &str, e: &EditedTemplate) -> String {
    format!("{} by {}", fmt_local_datetime(zone, e.edited_at), if e.by_name.is_empty() { "the system" } else { &e.by_name })
}

pub(crate) fn doc_templates(s: &Ctx) -> R<TemplatesView> {
    let d = s.desk()?;
    let zone = d.billing_zone()?;
    let edited = d.edited_templates()?;
    let mut rows = vec![];
    for r in TemplateRef::system() {
        let e = edited.iter().find(|e| e.key == r.key());
        rows.push(TemplateRow { key: r.key(), title: r.title().into(), group: group_of(r), about: about_of(r), edited: e.is_some(), last_edit: e.map(|e| last_edit(&zone, e)).unwrap_or_default(), custom: false });
    }
    for (key, _, name) in d.custom_templates()? {
        let e = edited.iter().find(|e| e.key == key);
        let r = TemplateRef::parse(&key).expect("a custom key");
        rows.push(TemplateRow { key, title: name, group: group_of(r), about: about_of(r), edited: true, last_edit: e.map(|e| last_edit(&zone, e)).unwrap_or_default(), custom: true });
    }
    Ok(TemplatesView {
        rows,
        layouts: choices(&PdfLayout::ALL, PdfLayout::label),
        table_styles: choices(&TableStyle::ALL, TableStyle::label),
        logo_sizes: choices(&LogoSize::ALL, LogoSize::label),
        has_logo: d.logo()?.is_some(),
    })
}

fn parse_key(key: &str) -> R<TemplateRef> {
    TemplateRef::parse(key).ok_or_else(|| "That template does not exist.".to_string())
}

pub(crate) fn doc_template(s: &Ctx, key: String) -> R<TemplateDetail> {
    let d = s.desk()?;
    let r = parse_key(&key)?;
    let zone = d.billing_zone()?;
    let content = d.template_content(&key)?;
    let (fields, placeholders) = match r {
        TemplateRef::Pdf(k) => (
            pdf_fields(k).iter().map(|f| FieldView { key: f.key, label: f.label, default: f.default, multiline: f.multiline, optional: f.optional, placeholders: f.placeholders.iter().map(PlaceholderInfo::from).collect() }).collect(),
            vec![],
        ),
        _ => (vec![], mail_placeholders(r.mail_kind().expect("an email")).iter().map(PlaceholderInfo::from).collect()),
    };
    let used_by = match r {
        TemplateRef::Custom(n) => d.automation_rules()?.into_iter().filter(|x| x.actions.iter().any(|a| matches!(a, AutoAction::SendEmail(v) if v.trim() == n.to_string()))).map(|x| x.name).collect(),
        _ => vec![],
    };
    let history = d.template_history(&key, 100)?.into_iter().map(|v| VersionView { id: v.id, when: fmt_local_datetime(&zone, v.at), by: v.by_name, note: v.note }).collect();
    Ok(TemplateDetail {
        title: d.template_title(&key)?,
        group: group_of(r),
        about: about_of(r),
        pdf: r.is_pdf(),
        custom: matches!(r, TemplateRef::Custom(_)),
        default: default_content(r),
        edited: content != default_content(r),
        content,
        fields,
        placeholders,
        history,
        used_by,
        key,
    })
}

/// The live preview: the draft as it would print, with sample data, nothing saved. `blank` lists
/// placeholders to leave without a value, to see what a missing one prints.
pub(crate) fn doc_template_preview(s: &Ctx, key: String, content: String, blank: Option<Vec<String>>) -> R<TemplatePreview> {
    let d = s.desk()?;
    let r = parse_key(&key)?;
    let none = |error: String| TemplatePreview { error, subject: String::new(), body: String::new(), pages: vec![], warnings: vec![] };
    if let Err(why) = validate_content(r, &content) {
        return Ok(none(why));
    }
    let blank = blank.unwrap_or_default();
    match r {
        TemplateRef::Pdf(kind) => {
            let t: PdfTemplate = serde_json::from_str(&content).map_err(|_| "That is not a PDF template.".to_string())?;
            let logo = d.logo()?.map(|(b, _)| b);
            let doc = psa_pdf::sample_doc(kind, &t, logo.as_deref())?;
            // What the footer and payment text would print with a value left out.
            let mut warnings = vec![];
            let mut v = pdf_sample_values(kind);
            for p in pdf_fields(kind).iter().flat_map(|f| f.placeholders.iter()) {
                if blank.iter().any(|b| b == p.name) {
                    v.set(p.name, "");
                }
            }
            for f in pdf_fields(kind) {
                for m in t.render(kind, f.key, &v).missing {
                    let w = format!("{{{m}}} has no value here and prints empty ({}).", f.label.to_lowercase());
                    if !warnings.contains(&w) {
                        warnings.push(w);
                    }
                }
            }
            Ok(TemplatePreview { error: String::new(), subject: String::new(), body: String::new(), pages: doc.svg_pages(), warnings })
        }
        _ => {
            let kind = r.mail_kind().expect("an email");
            let t: MailTemplate = serde_json::from_str(&content).map_err(|_| "That is not an email template.".to_string())?;
            let mut v = sample_values(kind);
            let company = d.company()?.name;
            if mail_placeholders(kind).iter().any(|p| p.name == "company") {
                v.set("company", if company.trim().is_empty() { String::new() } else { company });
            }
            for b in &blank {
                if let Some(p) = mail_placeholders(kind).iter().find(|p| &p.name == b) {
                    v.set(p.name, "");
                }
            }
            let out = render_mail(kind, &t, &v);
            let warnings = out.missing.iter().map(|m| format!("{{{m}}} has no value here and prints empty.")).collect();
            Ok(TemplatePreview { error: String::new(), subject: out.subject, body: out.body, pages: vec![], warnings })
        }
    }
}

pub(crate) fn save_doc_template(s: &Ctx, key: String, content: String) -> R<String> {
    let by = s.me()?;
    let mut d = s.desk()?;
    let title = d.template_title(&key)?;
    if d.save_template(&key, &content, by, now())? {
        Ok(format!("{title} saved."))
    } else {
        Ok(format!("{title} is as it was; nothing to save."))
    }
}

pub(crate) fn reset_doc_template(s: &Ctx, key: String) -> R<String> {
    let by = s.me()?;
    let mut d = s.desk()?;
    let title = d.template_title(&key)?;
    d.reset_template(&key, by, now())?;
    Ok(format!("{title} is back to its default text."))
}

pub(crate) fn restore_doc_template_version(s: &Ctx, version_id: Id) -> R<String> {
    let by = s.me()?;
    let mut d = s.desk()?;
    let key = d.restore_template_version(version_id, by, now())?;
    Ok(format!("{} restored from its history.", d.template_title(&key)?))
}

pub(crate) fn new_email_template(s: &Ctx, name: String) -> R<String> {
    let by = s.me()?;
    s.desk()?.new_custom_template(&name, by, now())
}

pub(crate) fn rename_email_template(s: &Ctx, key: String, name: String) -> R<()> {
    let by = s.me()?;
    s.desk()?.rename_custom_template(&key, &name, by, now())
}

pub(crate) fn delete_email_template(s: &Ctx, key: String) -> R<()> {
    let by = s.me()?;
    s.desk()?.delete_custom_template(&key, by, now())
}
