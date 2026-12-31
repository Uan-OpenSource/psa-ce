//! Accounting export (#27): account codes, export batches and their files.

use super::*;

pub(crate) fn account_codes(s: &Ctx) -> R<Vec<CodeRow>> {
    let t = now();
    s.desk()?.code_rows(&|at| short_local(at, t))
}

pub(crate) fn set_account_code(s: &Ctx, key: String, code: String) -> R<()> {
    let by = s.me()?;
    s.desk()?.set_account_code(&key, &code, by, now())
}

#[derive(Serialize)]
pub(crate) struct ExportPreview {
    totals: ExportTotals,
    /// Names still needing a code; the batch is refused until this is empty.
    missing: Vec<String>,
    /// "12 invoices ($4,210.00 before tax, $120.00 tax), 1 credit note ($50.00), 9 payments ($3,900.00)".
    said: String,
}

fn said(t: &ExportTotals) -> String {
    let n = |k: i64, one: &str, many: &str| format!("{k} {}", if k == 1 { one } else { many });
    format!(
        "{} ({} before tax, {} tax), {} ({}), {} ({})",
        n(t.invoices, "invoice", "invoices"),
        fmt_money(t.invoiced),
        fmt_money(t.tax),
        n(t.credit_notes, "credit note", "credit notes"),
        fmt_money(t.credited),
        n(t.payments, "payment", "payments"),
        fmt_money(t.received)
    )
}

pub(crate) fn export_preview(s: &Ctx, from: String, to: String, only_new: bool) -> R<ExportPreview> {
    let (f, t) = report_range(&from, &to)?;
    let d = s.desk()?;
    let set = d.export_set(f, t, only_new)?;
    let codes = d.account_codes()?;
    let totals = set.totals();
    Ok(ExportPreview { missing: set.missing_codes(&|c| codes.get(&c).cloned()), said: said(&totals), totals })
}

pub(crate) fn make_export_batch(s: &Ctx, from: String, to: String, only_new: bool) -> R<Id> {
    let (f, t) = report_range(&from, &to)?;
    let by = s.me()?;
    s.desk()?.make_export_batch(f, t, only_new, by, now())
}

#[derive(Serialize)]
pub(crate) struct BatchView {
    batch: ExportBatch,
    when: String,
    said: String,
}

pub(crate) fn export_batches(s: &Ctx) -> R<Vec<BatchView>> {
    let t = now();
    Ok(s.desk()?.export_batches()?.into_iter().map(|b| BatchView { when: short_local(b.made_at, t), said: said(&b.totals), batch: b }).collect())
}

/// A batch's file: "csv" (generic), "nummly_customers" or "nummly_items".
pub(crate) fn save_export(s: &Ctx, batch_id: Id, format: String) -> R<SavedFile> {
    let d = s.desk()?;
    let (name, text) = match format.as_str() {
        "csv" => {
            let (_, set, codes) = d.export_batch(batch_id)?;
            (format!("psa-batch-{batch_id}.csv"), export_csv(&export_rows(&set, &|c| codes.get(&c).cloned().unwrap_or_default())))
        }
        "nummly_customers" => (format!("nummly-customers-batch-{batch_id}.csv"), nummly_customers_csv(&d.nummly_lists(batch_id)?.0)),
        "nummly_items" => (format!("nummly-items-batch-{batch_id}.csv"), nummly_items_csv(&d.nummly_lists(batch_id)?.1)),
        _ => return Err("Save the generic CSV or the Nummly files.".into()),
    };
    Ok(SavedFile { folder: "Exports".into(), name, data: base64(text.as_bytes()) })
}
