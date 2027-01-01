//! Money owed, as avery: a client's row opens their invoices, and paying one of them there is
//! counted against that client.

use super::Ui;
use super::shared::first_numbered;

/// Each client with an open invoice, and what they owe in total, in the order the list has them.
fn owes(ui: &Ui) -> Vec<(String, i64)> {
    let mut out: Vec<(String, i64)> = Vec::new();
    for i in super::invoices::open_invoices(ui) {
        let row = ui.rows(&format!(
            "SELECT client_id, (SELECT sum(amount + tax) FROM invoice_lines WHERE invoice_id = {i}) - \
            (SELECT coalesce(sum(amount), 0) FROM payment_allocations WHERE invoice_id = {i}) - \
            (SELECT coalesce(sum(to_invoice), 0) FROM credit_notes WHERE invoice_id = {i}) + \
            (SELECT coalesce(sum(amount), 0) FROM client_credits WHERE invoice_id = {i} AND kind = 'applied') FROM invoices WHERE id = {i}"));
        let Some(row) = row.first() else { continue };
        let balance: i64 = row[1].parse().unwrap_or(0);
        match out.iter_mut().find(|(c, _)| *c == row[0]) {
            Some(entry) => entry.1 += balance,
            None => out.push((row[0].clone(), balance)),
        }
    }
    out
}

#[test]
fn a_client_on_money_owed_opens_their_invoices() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Money owed");
    ui.click(&first_numbered(&ui, "owed-"));

    // The client who owes most: the first row is theirs.
    let mut theirs = String::new();
    let mut most = i64::MIN;
    for (client, balance) in owes(&ui) {
        if balance > most {
            (theirs, most) = (client, balance);
        }
    }
    let paid_by_them = |ui: &Ui| ui.one(&format!("SELECT count(*) FROM payments p JOIN payment_allocations a ON a.payment_id = p.id JOIN invoices i ON i.id = a.invoice_id WHERE i.client_id = {theirs}")).and_then(|n| n.parse::<i64>().ok()).unwrap_or(-1);
    let had = paid_by_them(&ui);
    // Their oldest unpaid finalized invoice is the one open, not a draft.
    let unpaid: Vec<String> = super::invoices::open_invoices(&ui).iter().map(|i| i.to_string()).collect();
    let oldest = ui.rows(&format!("SELECT id FROM invoices WHERE client_id = {theirs} AND state = 'finalized' ORDER BY due_on, id"))
        .into_iter().map(|r| r[0].clone()).find(|id| unpaid.contains(id)).expect("an unpaid invoice");
    let open = ui.rt.state.invoices.selected.map(|id| id.to_string());
    ui.check("the oldest unpaid invoice is open, ready for its payment", open.as_ref() == Some(&oldest) && ui.shows("Record payment"), (&open, &oldest));
    ui.click("record-payment");
    let now = paid_by_them(&ui);
    ui.check("a client on Money owed opens their invoices", now == had + 1, format!("{had} -> {now}"));
    ui.finish();
}
