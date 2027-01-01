//! Invoices, as avery: a draft's lines (text, added, product, charges, removed), finalized and
//! numbered, paid, credited, credit on account applied to an older invoice, drafts deleted and made
//! again, and the same from a client's page.

use super::Ui;
use super::shared::{choose, column, first_key, same};

/// (description, amount in cents, taxable) of each line of an invoice.
fn lines_of(ui: &Ui, invoice: &str) -> Vec<Vec<String>> {
    ui.rows(&format!("SELECT description, amount, taxable FROM invoice_lines WHERE invoice_id = {invoice} ORDER BY id"))
}

/// Finalized invoices still owing, in the order the list has them.
pub fn open_invoices(ui: &Ui) -> Vec<String> {
    column(ui, "SELECT i.id FROM invoices i WHERE i.state = 'finalized' AND \
        (SELECT coalesce(sum(amount + tax), 0) FROM invoice_lines WHERE invoice_id = i.id) > \
        (SELECT coalesce(sum(amount), 0) FROM payment_allocations WHERE invoice_id = i.id) + \
        (SELECT coalesce(sum(to_invoice), 0) FROM credit_notes WHERE invoice_id = i.id) - \
        (SELECT coalesce(sum(amount), 0) FROM client_credits WHERE invoice_id = i.id AND kind = 'applied') \
        ORDER BY i.issued_on DESC, i.number DESC, i.id DESC")
}

fn billed_charges(ui: &Ui, invoice: &str) -> i64 {
    ui.one(&format!("SELECT count(*) FROM invoice_charges c JOIN invoice_lines l ON l.id = c.invoice_line_id WHERE l.invoice_id = {invoice}")).and_then(|n| n.parse().ok()).unwrap_or(-1)
}

/// (amount, method, reference) of each payment on an invoice.
fn paid(ui: &Ui, invoice: &str) -> Vec<Vec<String>> {
    ui.rows(&format!("SELECT p.amount, p.method, p.reference FROM payments p JOIN payment_allocations a ON a.payment_id = p.id WHERE a.invoice_id = {invoice} ORDER BY p.id"))
}

fn count(ui: &Ui, sql: &str) -> i64 {
    ui.one(sql).and_then(|n| n.parse().ok()).unwrap_or(-1)
}

fn drafts(ui: &Ui) -> i64 {
    count(ui, "SELECT count(*) FROM invoices WHERE state = 'draft'")
}

fn state(ui: &Ui, invoice: &str) -> Vec<String> {
    ui.rows(&format!("SELECT state, number FROM invoices WHERE id = {invoice}")).into_iter().next().unwrap_or_default()
}

#[test]
fn a_draft_is_edited_finalized_paid_credited_and_its_drafts_deleted() {
    let mut ui = Ui::start("avery");
    ui.click("nav-Invoices");
    ui.click("figure-draft");
    let draft_row = ui.rows("SELECT id, client_id FROM invoices WHERE state = 'draft' ORDER BY period_start DESC, id DESC LIMIT 1").into_iter().next().unwrap_or_default();
    let draft = draft_row.first().cloned().unwrap_or_default();
    let start = lines_of(&ui, &draft).len() as i64;
    // The charge buttons below need three pending charges; on some days the sample data has fewer.
    let client = draft_row.get(1).cloned().unwrap_or_default();
    let pending = format!("FROM charges WHERE client_id = {client} AND billing = 'billable' AND removed = 0 AND ticket_id IS NOT NULL AND id NOT IN (SELECT charge_id FROM invoice_charges)");
    while (1..3).contains(&count(&ui, &format!("SELECT count(*) {pending}"))) {
        ui.write_data(&format!("INSERT INTO charges (client_id, ticket_id, item_id, description, quantity, unit, unit_price, unit_cost, billing, amount, taxable, on_date, created_at) SELECT client_id, ticket_id, item_id, description, quantity, unit, unit_price, unit_cost, billing, amount, taxable, on_date, created_at {pending} LIMIT 1"));
    }

    // The first line's text, saved on leaving the box.
    let first_line = ui.one(&format!("SELECT id FROM invoice_lines WHERE invoice_id = {draft} ORDER BY id LIMIT 1")).unwrap_or_default();
    ui.retype(&format!("line-text-{first_line}"), "workstations");
    ui.click("invoice-head");
    let now = lines_of(&ui, &draft);
    ui.check("leaving a draft line saves its text", now.first().map(|l| l[0].as_str()) == Some("workstations"), now.first());

    ui.retype("nl-text", "travel");
    ui.retype("nl-amount", "25.00");
    ui.click("nl-taxable");
    ui.click("add-line-button");
    let now = lines_of(&ui, &draft);
    ui.check("Add line adds it, untaxed, at the amount typed", now.last().is_some_and(|l| l[..] == ["travel", "2500", "0"]), now.last());

    choose(&mut ui, "pick-in-product", 0);
    ui.click("add-product-button");
    let now = lines_of(&ui, &draft);
    ui.check("Add product adds its line", now.len() as i64 == start + 2, now.last());

    // A product is a charge too.
    let had = billed_charges(&ui, &draft);
    ui.click(&first_key(&ui, "charge-"));
    ui.click("add-chosen");
    let now = billed_charges(&ui, &draft);
    ui.check("Add chosen bills the ticked charge", now == had + 1, now);

    ui.click(&first_key(&ui, "add-charge-"));
    let now = billed_charges(&ui, &draft);
    ui.check("Add bills one charge", now == had + 2, now);

    ui.click("add-all");
    let now = billed_charges(&ui, &draft);
    ui.check("Add all bills the rest", now == had + 3, now);

    let had = lines_of(&ui, &draft).len() as i64;
    ui.click_button("Remove invoice line 1");
    let now = lines_of(&ui, &draft);
    ui.check("Remove takes a line off", now.len() as i64 == had - 1 && now.first().map(|l| l[0].as_str()) != Some("workstations"), now.first());

    ui.click("finalize");
    let now = state(&ui, &draft);
    ui.check("Finalize asks first", now.first().map(String::as_str) == Some("draft"), &now);
    ui.click("finalize-now");
    let now = state(&ui, &draft);
    ui.check("Finalize now numbers and locks it", now.first().map(String::as_str) == Some("finalized") && !["", "null"].contains(&now.get(1).map_or("", String::as_str)), &now);

    ui.click("figure-open");
    let open = open_invoices(&ui);
    ui.check("it heads the open invoices", open.first() == Some(&draft), open.iter().take(2).collect::<Vec<_>>());

    ui.retype("pay-amount", "10.00");
    choose(&mut ui, "pick-pay-method", 1);
    ui.retype("pay-ref", "1234");
    ui.click("record-payment");
    let now = paid(&ui, &draft);
    ui.check("Record payment records the amount, method and reference", same(&now, &[&["1000", "check", "1234"]]), &now);

    ui.retype("cn-amount", "5.00");
    ui.retype("cn-reason", "goodwill");
    ui.click("issue-note");
    let notes = ui.rows(&format!("SELECT amount, to_invoice, reason FROM credit_notes WHERE invoice_id = {draft}"));
    ui.check("Issue credit note issues it", same(&notes, &[&["500", "500", "goodwill"]]), &notes);

    // Paying another invoice 20.00 too much leaves credit, which its client's older one takes.
    let open = open_invoices(&ui);
    let other = open.get(1).cloned().unwrap_or_default();
    let owner = text(&ui, &format!("SELECT client_id FROM invoices WHERE id = {other}"));
    ui.click(&format!("invoice-{other}"));
    let owed = count(&ui, &format!("SELECT (SELECT sum(amount + tax) FROM invoice_lines WHERE invoice_id = {other}) - (SELECT coalesce(sum(amount), 0) FROM payment_allocations WHERE invoice_id = {other})"));
    ui.retype("pay-amount", &format!("{:.2}", (owed + 2000) as f64 / 100.0));
    ui.click("record-payment");
    let made: i64 = paid(&ui, &other).iter().filter_map(|p| p[0].parse::<i64>().ok()).sum();
    ui.check("more than the balance pays it in full", made == owed + 2000, format!("{:?}", paid(&ui, &other)));
    let credit = count(&ui, &format!("SELECT coalesce(sum(amount), 0) FROM client_credits WHERE client_id = {owner}"));
    ui.check("and the rest is credit on account", credit == 2000, credit);

    let open = open_invoices(&ui);
    let older = open.iter().find(|i| text(&ui, &format!("SELECT client_id FROM invoices WHERE id = {i}")) == owner).cloned().unwrap_or_default();
    ui.click(&format!("invoice-{older}"));
    ui.click("apply-credit");
    let credit = count(&ui, &format!("SELECT coalesce(sum(amount), 0) FROM client_credits WHERE client_id = {owner}"));
    let applied = ui.rows(&format!("SELECT invoice_id, amount FROM client_credits WHERE kind = 'applied' AND client_id = {owner} ORDER BY id DESC LIMIT 1"));
    ui.check("Apply credit on account settles the older invoice with it", credit == 0 && same(&applied, &[&[older.as_str(), "-2000"]]), format!("{credit} {applied:?}"));

    ui.click("figure-draft");
    let had = drafts(&ui);
    let theirs = text(&ui, "SELECT client_id FROM invoices WHERE state = 'draft' ORDER BY period_start DESC, id DESC LIMIT 1");
    ui.click("delete-draft");
    ui.check("Delete draft throws it away", drafts(&ui) == had - 1, format!("{had} -> {}", drafts(&ui)));
    ui.click("generate-drafts");
    let of_theirs = count(&ui, &format!("SELECT count(*) FROM invoices WHERE state = 'draft' AND client_id = {theirs}"));
    ui.check("Generate drafts makes drafts, the deleted one again", drafts(&ui) >= had && of_theirs >= 1, format!("{} -> {}", had - 1, drafts(&ui)));

    // From the client page: the list is that client's alone, so its first draft is theirs.
    ui.click("nav-Clients");
    ui.retype("client-search", "acme dental");
    let acme = text(&ui, "SELECT id FROM clients WHERE name = 'Acme Dental'");
    let of_acme = |ui: &Ui| count(ui, &format!("SELECT count(*) FROM invoices WHERE state = 'draft' AND client_id = {acme}"));
    let had = drafts(&ui);
    let mine = of_acme(&ui);
    ui.click("to-invoices");
    ui.click("delete-draft");
    ui.check("the client page's Invoices shows that client's", mine > 0 && drafts(&ui) == had - 1 && of_acme(&ui) == mine - 1, format!("{had} -> {}, theirs {mine} -> {}", drafts(&ui), of_acme(&ui)));
    ui.finish();
}

/// The first value of a query, as text, or nothing.
fn text(ui: &Ui, sql: &str) -> String {
    ui.one(sql).unwrap_or_default()
}
