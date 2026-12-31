//! Accounting export (#27).

use super::*;

const NOW: Ts = 1_797_244_680; // Monday 2026-12-14 10:38 UTC

fn day(s: &str) -> NaiveDate {
    parse_date(s).unwrap()
}

fn sample() -> Desk {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(300, NOW).unwrap();
    d
}

/// Gives every service, item and fixed code an account code.
fn code_all(d: &mut Desk) {
    for r in d.code_rows(&|_| String::new()).unwrap() {
        let code = match r.group.as_str() {
            "Service" => "4000",
            "Charge item" => "4100",
            _ => match r.key.as_str() {
                "other_lines" => "4900",
                "sales_tax" => "2200",
                "receivable" => "1200",
                "payments_into" => "1010",
                _ => "4950",
            },
        };
        d.set_account_code(&r.key, code, Some(4), NOW).unwrap();
    }
}

#[test]
fn codes_keep_their_history_and_are_checked() {
    let mut d = sample();
    assert!(d.set_account_code("receivable", "12 00", None, NOW).unwrap_err().contains("not an account code"));
    assert!(d.set_account_code("service:9999", "4000", None, NOW).is_err());
    assert!(d.set_account_code("nonsense", "4000", None, NOW).is_err());
    d.set_account_code("receivable", "1200", Some(4), NOW).unwrap();
    d.set_account_code("receivable", "1210", Some(4), NOW + 60).unwrap();
    assert_eq!(d.account_codes().unwrap().get(&CodeFor::Receivable).map(String::as_str), Some("1210"));
    let rows = d.code_rows(&|_| "then".into()).unwrap();
    let r = rows.iter().find(|r| r.key == "receivable").unwrap();
    assert_eq!((r.code.as_str(), r.said.as_str()), ("1210", "Set by Skyler Tech, then"));
    d.set_account_code("receivable", "", Some(4), NOW + 120).unwrap();
    assert!(!d.account_codes().unwrap().contains_key(&CodeFor::Receivable), "blank clears");
    assert!(d.conn.execute("DELETE FROM account_codes", []).is_err());
}

/// The set equals the source rows; missing codes refuse; a batch is append-only, keeps its
/// codes, and only-new skips what earlier batches took.
#[test]
fn a_batch_takes_exactly_the_ranges_records_once() {
    let mut d = sample();
    let (f, t) = (day("2026-01-01"), day("2026-12-14"));
    let set = d.export_set(f, t, true).unwrap();
    let q = |sql: &str| -> i64 { d.conn.query_row(sql, params![date_text(f), date_text(t)], |r| r.get(0)).unwrap() };
    assert_eq!(set.invoices.len() as i64, q("SELECT COUNT(*) FROM invoices WHERE state='finalized' AND issued_on BETWEEN ?1 AND ?2"));
    assert_eq!(set.payments.len() as i64, q("SELECT COUNT(*) FROM payments WHERE received_on BETWEEN ?1 AND ?2"));
    assert_eq!(set.credits.len() as i64, q("SELECT COUNT(*) FROM credit_notes WHERE issued_on BETWEEN ?1 AND ?2"));
    let tot = set.totals();
    assert_eq!(tot.invoiced + tot.tax, q("SELECT COALESCE(SUM(l.amount + l.tax), 0) FROM invoice_lines l JOIN invoices i ON i.id = l.invoice_id WHERE i.state='finalized' AND i.issued_on BETWEEN ?1 AND ?2"));
    assert_eq!(tot.received, q("SELECT COALESCE(SUM(amount), 0) FROM payments WHERE received_on BETWEEN ?1 AND ?2"));
    assert!(!set.invoices.is_empty() && !set.payments.is_empty());
    let err = d.make_export_batch(f, t, true, Some(4), NOW).unwrap_err();
    assert!(err.starts_with("Give these an account code first") && err.contains("Accounts receivable"), "{err}");
    code_all(&mut d);
    let b1 = d.make_export_batch(f, t, true, Some(4), NOW).unwrap();
    let (batch, again, codes) = d.export_batch(b1).unwrap();
    assert_eq!(batch.totals, tot, "recorded totals equal the set");
    assert_eq!(again, set, "the batch reads back the same records");
    assert_eq!(codes.get(&CodeFor::Receivable).map(String::as_str), Some("1200"));
    // The file's rows equal the batch's totals.
    let rows = export_rows(&again, &|c| codes.get(&c).cloned().unwrap_or_default());
    let sum = |rec: &str| rows.iter().filter(|r| r.record == rec).map(|r| r.amount).sum::<Cents>();
    assert_eq!((sum("Invoice line"), sum("Invoice tax"), sum("Payment"), sum("Credit note")), (tot.invoiced, tot.tax, tot.received, tot.credited));
    assert!(rows.iter().all(|r| !r.account.is_empty() && !r.debit.is_empty()));
    // A later code change does not touch the batch.
    d.set_account_code("receivable", "1299", Some(4), NOW + 60).unwrap();
    assert_eq!(d.export_batch(b1).unwrap().2.get(&CodeFor::Receivable).map(String::as_str), Some("1200"));
    // Only-new: nothing left; all records: a second batch with the same records.
    assert!(d.make_export_batch(f, t, true, Some(4), NOW).unwrap_err().contains("earlier batch"));
    let b2 = d.make_export_batch(f, t, false, Some(4), NOW).unwrap();
    assert_eq!(d.export_batch(b2).unwrap().0.totals, tot);
    assert_eq!(d.exported_in(ExportDoc::Invoice, set.invoices[0].id).unwrap(), Some(b1));
    assert_eq!(d.export_batches().unwrap().iter().map(|b| b.id).collect::<Vec<_>>(), vec![b2, b1]);
    for sql in ["DELETE FROM export_batches", "UPDATE export_batches SET to_day='x'", "DELETE FROM export_batch_docs", "DELETE FROM export_batch_codes"] {
        assert!(d.conn.execute(sql, []).is_err(), "{sql}");
    }
}

#[test]
fn nummly_lists_hold_the_batchs_clients_and_items() {
    let mut d = sample();
    code_all(&mut d);
    let b = d.make_export_batch(day("2026-11-01"), day("2026-11-30"), true, Some(4), NOW).unwrap();
    let (_, set, _) = d.export_batch(b).unwrap();
    let (customers, items) = d.nummly_lists(b).unwrap();
    let mut names: Vec<String> = set.invoices.iter().map(|i| i.client.clone()).chain(set.payments.iter().map(|p| p.client.clone())).chain(set.credits.iter().map(|c| c.client.clone())).collect();
    names.sort_by_key(|n| n.to_lowercase());
    names.dedup();
    assert_eq!(customers.iter().map(|c| c.name.clone()).collect::<Vec<_>>(), names);
    assert!(customers.iter().all(|c| c.terms_days >= 0));
    assert!(!items.is_empty() && items.iter().all(|i| i.income_account == "4000" || i.income_account == "4100"));
    let csv = nummly_items_csv(&items);
    assert!(csv.starts_with("Item,Type,Description,Price,Income account\r\n"));
}

#[test]
fn layout39_file_gets_accounting_and_the_export_action() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..38] {
            step(&tx).unwrap();
        }
        tx.execute("DELETE FROM role_grants WHERE permission = 'action.export_accounts'", []).ok();
        tx.execute_batch("PRAGMA user_version=39;").unwrap();
        tx.commit().unwrap();
    }
    let d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout39-backup").exists());
    let has = |role: Id| -> bool { d.conn.query_row("SELECT EXISTS (SELECT 1 FROM role_grants WHERE role_id = ?1 AND permission = 'action.export_accounts' AND granted = 1)", [role], |r| r.get(0)).unwrap() };
    assert!(has(2) && has(4) && !has(3));
    assert!(d.export_batches().unwrap().is_empty());
}
