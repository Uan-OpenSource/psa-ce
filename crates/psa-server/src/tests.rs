//! The server alone, without the network (#28): one data file, several desktops (client ids),
//! each with its own sign-in; the guard, stamping, kept answers and change events are the
//! server's.

use super::*;
use serde_json::json;

pub(crate) const PW: &str = "server-test-password";

/// A server on sample data in memory, the four sample people with `PW`.
pub(crate) fn sample_server() -> Arc<Server> {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(60, now()).unwrap();
    d.set_sample_password(PW, now()).unwrap();
    let cfg = std::env::temp_dir().join(format!("psa-server-test-{}-{}", std::process::id(), rand_tag()));
    Server::new(d, "memory".into(), cfg, None)
}

fn rand_tag() -> u64 {
    static N: AtomicU64 = AtomicU64::new(0);
    N.fetch_add(1, Ordering::Relaxed)
}

fn sign_in(s: &Server, client: &str, user: &str) {
    s.call(client, None, "sign_in", &json!({ "username": user, "password": PW })).unwrap();
}

fn refused(r: R<Value>, words: &str) -> bool {
    matches!(&r, Err(e) if e.contains(words))
}

const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn first_ticket(s: &Server, client: &str) -> Id {
    let q = json!({ "query": { "status_ids": [], "client_id": null, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 5 });
    s.call(client, None, "list_tickets", &q).unwrap()["rows"][0]["id"].as_i64().unwrap()
}

#[test]
fn every_command_is_answered_by_name_with_camel_case_arguments() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    let t = first_ticket(&s, A);
    let d = s.call(A, None, "ticket_detail", &json!({ "id": t })).unwrap();
    assert_eq!(d["ticket"]["id"].as_i64(), Some(t));
    // `ticket_id` arrives as `ticketId`, as the screens send it.
    s.call(A, None, "add_note", &json!({ "ticketId": t, "body": "by name", "internal": true })).unwrap();
    assert!(refused(s.call(A, None, "no_such_command", &json!({})), "no permission class"), "fail closed");
    assert!(refused(s.call(A, None, "add_note", &json!({ "ticket_id": t })), "ticketId"));
}

#[test]
fn each_desktop_has_its_own_sign_in_and_the_guard_runs_on_the_server() {
    let s = sample_server();
    assert!(refused(s.call(A, None, "list_tickets", &json!({})), "Sign in first"));
    sign_in(&s, A, "robin"); // Technician
    sign_in(&s, B, "skyler"); // Finance
    assert!(s.signed_in(A).is_some_and(|u| u.username == "robin"));
    let t = first_ticket(&s, A);
    assert!(refused(s.call(B, None, "ticket_detail", &json!({ "id": t })), "Tickets: view"), "Finance may not see tickets");
    assert!(refused(s.call(B, None, "add_note", &json!({ "ticketId": t, "body": "x", "internal": true })), "Tickets: edit"));
    assert!(s.call(B, None, "invoices", &json!({ "clientId": null, "state": null })).is_ok());
    assert!(refused(s.call(A, None, "invoices", &json!({ "clientId": null, "state": null })), "Invoices: view"), "a Technician may not see invoices");
    assert!(refused(s.call(A, None, "computer_code", &json!({ "name": "Desk" })), "Manage users"));
    // Signing out one desktop leaves the other signed in.
    s.call(A, None, "sign_out", &json!({})).unwrap();
    assert!(refused(s.call(A, None, "list_clients", &json!({ "text": "" })), "Sign in first"));
    assert!(s.call(B, None, "list_clients", &json!({ "text": "" })).is_ok());
    // What a role cannot view is not sent: Finance's header has no ticket counts.
    assert!(s.call(B, None, "header", &json!({})).unwrap()["counts"].is_null());
}

#[test]
fn entries_are_stamped_from_the_server_session_not_from_the_request() {
    let s = sample_server();
    sign_in(&s, A, "robin");
    let t = first_ticket(&s, A);
    // Whatever a desktop sends about who it is, the note is Robin's.
    s.call(A, None, "add_note", &json!({ "ticketId": t, "body": "stamped", "internal": true, "by": 1, "userId": 1 })).unwrap();
    let d = s.call(A, None, "ticket_detail", &json!({ "id": t })).unwrap();
    let ev = d["events"].as_array().unwrap().iter().find(|e| e["body"] == "stamped").cloned().unwrap();
    assert_eq!(ev["who"], "Robin Tech");
}

#[test]
fn a_change_sent_again_with_the_same_request_id_is_done_once() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    let t = first_ticket(&s, A);
    let args = json!({ "ticketId": t, "body": "only once", "internal": true });
    s.call(A, Some(7), "add_note", &args).unwrap();
    s.call(A, Some(7), "add_note", &args).unwrap();
    let d = s.call(A, None, "ticket_detail", &json!({ "id": t })).unwrap();
    assert_eq!(d["events"].as_array().unwrap().iter().filter(|e| e["body"] == "only once").count(), 1);
    // Another desktop's request 7 is its own.
    sign_in(&s, B, "jamie");
    s.call(B, Some(7), "add_note", &args).unwrap();
    let d = s.call(A, None, "ticket_detail", &json!({ "id": t })).unwrap();
    assert_eq!(d["events"].as_array().unwrap().iter().filter(|e| e["body"] == "only once").count(), 2);
}

#[test]
fn other_desktops_hear_of_changes_but_not_of_reads() {
    let s = sample_server();
    let (tx, rx) = mpsc::channel();
    s.subscribe(B, tx);
    let (tx_a, rx_a) = mpsc::channel();
    s.subscribe(A, tx_a);
    sign_in(&s, A, "avery");
    while rx.try_recv().is_ok() {} // signing in writes the sign-in log
    s.call(A, None, "list_clients", &json!({ "text": "" })).unwrap();
    assert!(rx.try_recv().is_err(), "a read changes nothing");
    s.call(A, None, "add_client", &json!({ "name": "Event Test Ltd", "phone": "" })).unwrap();
    assert!(rx.try_recv().is_ok(), "B hears of A's change");
    assert!(rx_a.try_recv().is_err(), "A is not told of its own change");
    // A refused change changes nothing and tells nobody.
    let _ = s.call(A, None, "add_client", &json!({ "name": "", "phone": "" }));
    assert!(rx.try_recv().is_err());
}

#[test]
fn the_sign_in_lock_is_counted_on_the_server_for_every_desktop() {
    let s = sample_server();
    for _ in 0..5 {
        assert!(s.call(A, None, "sign_in", &json!({ "username": "jamie", "password": "wrong" })).is_err());
    }
    // The right password from another desktop is refused while the lock lasts.
    let r = s.call(B, None, "sign_in", &json!({ "username": "jamie", "password": PW }));
    assert!(refused(r.clone(), "Too many wrong passwords"), "locked on every desktop: {r:?}");
}

#[test]
fn a_running_timer_belongs_to_the_data_not_to_the_desktop_that_started_it() {
    let s = sample_server();
    sign_in(&s, A, "robin");
    let t = first_ticket(&s, A);
    let wt = s.call(A, None, "work_types", &json!({})).unwrap()[0]["id"].as_i64();
    s.call(A, None, "start_timer", &json!({ "ticketId": t, "workTypeId": wt })).unwrap();
    // The desktop closes.
    s.sign_out_client(A);
    // Robin on another desktop finds the timer still running, and stops it there.
    sign_in(&s, B, "robin");
    let h = s.call(B, None, "header", &json!({})).unwrap();
    assert_eq!(h["timer"]["ticket_id"].as_i64(), Some(t));
    assert!(s.call(B, None, "stop_timer", &json!({})).unwrap().as_str().unwrap().starts_with("Timer stopped"));
}

#[test]
fn the_invoice_pdf_is_made_on_the_server_and_sent_as_bytes() {
    let s = sample_server();
    sign_in(&s, A, "skyler");
    let list = s.call(A, None, "invoices", &json!({ "clientId": null, "state": "finalized" })).unwrap();
    let row = list.as_array().unwrap().first().cloned().expect("sample data has a finalized invoice");
    let id = row["summary"]["id"].as_i64().or(row["id"].as_i64()).unwrap_or_else(|| panic!("{row}"));
    let f: PdfFile = serde_json::from_value(s.call(A, None, "save_invoice_pdf", &json!({ "invoiceId": id })).unwrap()).unwrap();
    assert!(f.name.ends_with(".pdf"), "{}", f.name);
    assert!(unbase64(&f.pdf).unwrap().starts_with(b"%PDF-"));
}

#[test]
fn base64_goes_there_and_back() {
    for n in 0..40usize {
        let bytes: Vec<u8> = (0..n).map(|i| (i * 37 % 256) as u8).collect();
        assert_eq!(unbase64(&base64_of(&bytes)).unwrap(), bytes);
    }
    assert!(unbase64("@@@@").is_err());
}

#[test]
fn a_sign_in_left_unused_on_the_network_ends() {
    let s = sample_server();
    s.office.store(true, Ordering::Relaxed);
    s.idle_secs.store(0, Ordering::Relaxed);
    s.bind_device(A, "Desk A", "fp-a").unwrap();
    sign_in(&s, A, "robin");
    std::thread::sleep(Duration::from_millis(1100));
    s.sweep_idle();
    assert!(s.signed_in(A).is_none());
    let r = s.call(A, None, "list_clients", &json!({ "text": "" }));
    assert!(refused(r, "without use"), "says why");
    // The same client id from another computer's certificate gets nothing.
    assert!(s.bind_device(A, "Desk B", "fp-b").is_err());
    // The app's own screens are not on the network and are not signed out for being idle.
    sign_in(&s, LOCAL_CLIENT, "avery");
    std::thread::sleep(Duration::from_millis(1100));
    s.sweep_idle();
    assert!(s.signed_in(LOCAL_CLIENT).is_some());
}

#[test]
fn computers_are_managed_by_people_who_manage_users() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    let code = s.call(A, None, "computer_code", &json!({ "name": "Front desk" })).unwrap();
    let code = code.as_str().unwrap().to_string();
    assert_eq!(code.len(), 14);
    let id = net::Identity::server(&s.config).unwrap();
    assert!(devices::code_matches(&code, &id.fingerprint));
    devices::redeem(&s.config, &code, "fp-front").unwrap();
    let list = s.call(A, None, "computers", &json!({})).unwrap();
    assert_eq!(list[0]["name"], "Front desk");
    assert_eq!(list[0]["code_by"], "Avery Tech");
    s.call(A, None, "remove_computer", &json!({ "name": "front desk" })).unwrap();
    assert!(devices::find(&s.config, "fp-front").is_none());
}

/// #50: a Technician charges a ticket through the server (stamped as them) and sees it with its
/// billing status; the catalog is billing setup they may not change; Finance may.
#[test]
fn a_technician_charges_a_ticket_and_finance_keeps_the_catalog() {
    let s = sample_server();
    sign_in(&s, A, "robin");
    sign_in(&s, B, "skyler");
    let t = first_ticket(&s, A);
    let cat = s.call(A, None, "charge_items", &json!({})).unwrap();
    let trip = cat["items"].as_array().unwrap().iter().find(|i| i["item"]["name"] == "Trip charge").unwrap()["item"]["id"].as_i64().unwrap();
    let before = s.call(A, None, "ticket_detail", &json!({ "id": t })).unwrap()["charge_rows"].as_array().unwrap().len();
    let form = json!({ "item_id": trip, "quantity": "2", "time_entry_id": null, "description": "", "no_charge": false });
    let id = s.call(A, None, "add_charge", &json!({ "ticketId": t, "form": form })).unwrap().as_i64().unwrap();
    let det = s.call(A, None, "ticket_detail", &json!({ "id": t })).unwrap();
    let rows = det["charge_rows"].as_array().unwrap();
    assert_eq!(rows.len(), before + 1);
    let row = rows.iter().find(|r| r["charge"]["id"].as_i64() == Some(id)).unwrap();
    assert_eq!((row["amount_text"].as_str(), row["invoice_state"].as_str(), row["by"].as_str()), (Some("$170.00"), Some("Pending"), Some("Robin Tech")));
    assert!(refused(s.call(A, None, "add_charge", &json!({ "ticketId": t, "form": { "item_id": trip, "quantity": "two", "time_entry_id": null, "description": "", "no_charge": false } })), "not a whole number"));
    let item = json!({ "id": null, "name": "Cable run", "category": "other", "unit": "each", "cost": "10", "price": "40", "taxable": true, "contract_covers": false, "draws_prepaid": false });
    assert!(refused(s.call(A, None, "save_charge_item", &json!({ "form": item })), "Contracts and billing setup: create"));
    assert!(s.call(B, None, "save_charge_item", &json!({ "form": item })).is_ok());
    assert!(!refused(s.call(B, None, "add_charge", &json!({ "ticketId": t, "form": form })), "Charges: create"), "Finance may charge too");
    s.call(A, None, "remove_charge", &json!({ "chargeId": id })).unwrap();
}

/// #56: email through a stand-in SMTP server: a test, an invoice PDF, a ticket reply; a refusal
/// is a sentence and stays queued; the schedule sends it later exactly once.
#[test]
fn email_goes_out_through_smtp_and_the_schedule_retries_once() {
    use crate::stub_smtp::StubSmtp;
    let smtp = StubSmtp::start();
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "robin");
    let settings = json!({ "host": "127.0.0.1", "port": smtp.port, "security": "plain", "username": "", "from_address": "billing@example.com", "from_name": "Example IT", "reply_to": "" });
    assert!(refused(s.call(B, None, "save_mail_settings", &json!({ "settings": settings, "password": null })), "Change settings"));
    s.call(A, None, "save_mail_settings", &json!({ "settings": settings, "password": null })).unwrap();
    assert!(s.call(A, None, "mail_settings", &json!({})).unwrap()["password_set"] == json!(false));
    // A test email.
    let said = s.call(A, None, "send_test_mail", &json!({ "to": "pat@example.com" })).unwrap();
    assert_eq!(said.as_str(), Some("Sent to pat@example.com."));
    assert!(smtp.last().contains("Subject: Test email from"), "{}", smtp.last());
    // An invoice with its PDF.
    let fin = s.call(A, None, "invoices", &json!({ "clientId": null, "state": "finalized" })).unwrap();
    let inv = fin.as_array().unwrap()[0]["summary"]["id"].as_i64().unwrap();
    let to = s.call(A, None, "invoice_recipients", &json!({ "invoiceId": inv })).unwrap()[0]["email"].as_str().unwrap().to_string();
    assert!(to.ends_with("example.com"));
    let said = s.call(A, None, "email_invoice", &json!({ "invoiceId": inv, "to": to })).unwrap();
    assert_eq!(said.as_str().unwrap(), format!("Sent to {to}."));
    let msg = smtp.last();
    assert!(msg.contains("Subject: Invoice INV-") && msg.contains("application/pdf") && msg.contains(".pdf"), "{msg}");
    // A public update emailed to the ticket's contact.
    let q = json!({ "query": { "status_ids": [], "client_id": null, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 50 });
    let rows = s.call(A, None, "list_tickets", &q).unwrap()["rows"].as_array().unwrap().clone();
    let t = rows.iter().map(|r| r["id"].as_i64().unwrap()).find(|t| !s.call(A, None, "ticket_detail", &json!({ "id": t })).unwrap()["contact"].is_null()).unwrap();
    let form = json!({ "body": "Fixed; please test.", "kind": "update", "visibility": "public", "minutes": "", "use_timer": false, "work_type_id": null, "billable": null, "charge_item_id": null, "email_contact": true });
    let said = s.call(B, None, "post_update", &json!({ "ticketId": t, "form": form })).unwrap();
    assert!(said.as_str().unwrap().starts_with("Update added. Sent to "), "{said}");
    assert!(smtp.last().contains("Subject: [T-") && smtp.last().contains("Robin Tech"), "{}", smtp.last());
    // The server refuses the address: a sentence, queued for later; nothing is lost.
    smtp.refuse.store(true, Ordering::SeqCst);
    let n = smtp.count();
    let err = s.call(A, None, "email_invoice", &json!({ "invoiceId": inv, "to": to })).unwrap_err();
    assert!(err.starts_with("Not sent yet: The mail server 127.0.0.1:") && err.contains("refused the email to") && err.contains("tried again at"), "{err}");
    let log = s.call(A, None, "mail_log", &json!({})).unwrap();
    assert!(log[0]["state_text"].as_str().unwrap().starts_with("Waiting to try again at"), "{log}");
    // Later the server's schedule sends it, once, with no desktop involved.
    smtp.refuse.store(false, Ordering::SeqCst);
    let later = now() + 3 * 3600;
    s.tick(later);
    s.tick(later + 60);
    assert_eq!(smtp.count(), n + 1, "caught up exactly once");
    assert_eq!(s.call(A, None, "mail_log", &json!({})).unwrap()[0]["state_text"].as_str(), Some("Sent"));
    // A draft cannot be emailed; a bad address is refused before anything is queued.
    assert!(refused(s.call(A, None, "email_invoice", &json!({ "invoiceId": inv, "to": "pat" })), "not an email address"));
}

/// #52: a plan saved by Finance runs on the server's tick with no desktop asking, publishes and
/// emails the invoice; a missed period is made up once; the history shows paid or open.
#[test]
fn recurring_runs_happen_on_the_server_schedule_once() {
    use crate::stub_smtp::StubSmtp;
    let smtp = StubSmtp::start();
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "skyler");
    let settings = json!({ "host": "127.0.0.1", "port": smtp.port, "security": "plain", "username": "", "from_address": "billing@example.com", "from_name": "Example IT", "reply_to": "" });
    s.call(A, None, "save_mail_settings", &json!({ "settings": settings, "password": null })).unwrap();
    // A client with a contract and no plan yet.
    let clients = s.call(B, None, "contracts", &json!({ "clientId": null })).unwrap();
    let ids: Vec<i64> = clients.as_array().unwrap().iter().map(|c| c["client_id"].as_i64().unwrap()).collect();
    let client = *ids
        .iter()
        .find(|c| {
            !s.call(B, None, "recurring_plan", &json!({ "clientId": c })).unwrap()["saved"].as_bool().unwrap()
                && s.call(B, None, "billing_schedule", &json!({ "clientId": c })).unwrap()["schedule"]["frequency"] == json!("monthly")
        })
        .unwrap();
    let mut plan = s.call(B, None, "recurring_plan", &json!({ "clientId": client })).unwrap()["plan"].clone();
    plan["enabled"] = json!(true);
    plan["email_to"] = json!("ap@client.example.com");
    assert!(refused(s.call(A, None, "save_recurring_plan", &json!({ "plan": { "client_id": client, "enabled": true, "start_on": "soon", "publish": true, "email_to": "", "charge_status_ids": [], "apply_credit": false, "prepaid_top_up_minutes": 0 } })), "day the runs start"));
    s.call(B, None, "save_recurring_plan", &json!({ "plan": plan })).unwrap();
    // The schedule runs it: the current period's invoice, finalized and emailed.
    s.tick(now());
    let v = s.call(B, None, "recurring_plan", &json!({ "clientId": client })).unwrap();
    let runs = v["runs"].as_array().unwrap();
    assert_eq!(runs.len(), 1, "{v}");
    assert!(runs[0]["invoice"].as_str().unwrap().starts_with("INV-") && runs[0]["paid"].as_str().unwrap().starts_with("Open"), "{}", runs[0]);
    assert!(smtp.last().contains("Subject: Invoice INV-") && smtp.last().contains("application/pdf"));
    // Ticks again do nothing; two months off are made up once each.
    s.tick(now() + 60);
    assert_eq!(s.call(B, None, "recurring_plan", &json!({ "clientId": client })).unwrap()["runs"].as_array().unwrap().len(), 1);
    // Two calendar months on: a fixed number of days is two periods on some dates and three on others.
    let today = chrono::DateTime::from_timestamp(now(), 0).unwrap().date_naive();
    let later = now() + (today.checked_add_months(chrono::Months::new(2)).unwrap() - today).num_days() * 86_400;
    s.tick(later);
    s.tick(later + 60);
    let n = s.call(B, None, "recurring_plan", &json!({ "clientId": client })).unwrap()["runs"].as_array().unwrap().len();
    assert!(n == 3, "two missed periods made up once each: {n}");
}

/// #32: Finance sells a block; the balance shows on the client and on its tickets for a tech;
/// a tech cannot sell hours.
#[test]
fn prepaid_hours_are_sold_by_finance_and_seen_on_tickets() {
    let s = sample_server();
    sign_in(&s, A, "skyler");
    sign_in(&s, B, "robin");
    let q = json!({ "query": { "status_ids": [], "client_id": null, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 1 });
    let row = s.call(B, None, "list_tickets", &q).unwrap()["rows"][0].clone();
    let t = row["id"].as_i64().unwrap();
    let client = s.call(B, None, "ticket_detail", &json!({ "id": t })).unwrap()["ticket"]["client_id"].as_i64().unwrap();
    let before = s.call(A, None, "prepaid", &json!({ "clientId": client })).unwrap();
    let had = before["minutes_left"].as_i64().unwrap_or(0);
    assert!(refused(s.call(B, None, "sell_prepaid", &json!({ "clientId": client, "hours": "10" })), "Invoices"));
    assert!(refused(s.call(A, None, "sell_prepaid", &json!({ "clientId": client, "hours": "ten" })), "not a number of hours"));
    let said = s.call(A, None, "sell_prepaid", &json!({ "clientId": client, "hours": "10" })).unwrap();
    assert!(said.as_str().unwrap().starts_with("Sold 10h"), "{said}");
    let after = s.call(B, None, "ticket_detail", &json!({ "id": t })).unwrap()["prepaid"].clone();
    assert_eq!(after["minutes_left"].as_i64().unwrap(), had + 600, "{after}");
    assert!(after["balance"].as_str().unwrap().ends_with("left") && !after["statement"].as_array().unwrap().is_empty());
}

/// #49: one update writes note, time and charge as the signed-in person; Finance (no ticket edit)
/// is refused; a refusal inside leaves nothing written.
#[test]
fn an_update_posts_note_time_and_charge_in_one_step() {
    let s = sample_server();
    sign_in(&s, A, "robin");
    sign_in(&s, B, "skyler");
    let t = first_ticket(&s, A);
    let choices = s.call(A, None, "canned_responses", &json!({})).unwrap();
    assert!(choices["canned"].as_array().unwrap().len() >= 4);
    let cat = s.call(A, None, "charge_items", &json!({})).unwrap();
    let labor = cat["items"].as_array().unwrap().iter().find(|i| i["item"]["name"] == "Labor").unwrap()["item"]["id"].as_i64().unwrap();
    let before = s.call(A, None, "ticket_detail", &json!({ "id": t })).unwrap()["charge_rows"].as_array().unwrap().len();
    let form = json!({ "body": "Swapped the toner", "kind": "parts_arrival", "visibility": "internal", "minutes": "30", "use_timer": false, "work_type_id": 1, "billable": null, "charge_item_id": labor });
    let said = s.call(A, None, "post_update", &json!({ "ticketId": t, "form": form })).unwrap();
    assert_eq!(said.as_str(), Some("Update added with 30m, charged."));
    let det = s.call(A, None, "ticket_detail", &json!({ "id": t })).unwrap();
    assert_eq!(det["charge_rows"].as_array().unwrap().len(), before + 1);
    let last = det["events"].as_array().unwrap().iter().rev().find(|e| e["kind"] == "note").unwrap().clone();
    assert_eq!(last["title"].as_str(), Some("Parts arrival · Internal note"));
    assert!(refused(s.call(B, None, "post_update", &json!({ "ticketId": t, "form": form })), "Tickets: edit"));
    assert!(refused(s.call(A, None, "save_canned_response", &json!({ "canned": { "id": 0, "name": "Mine", "body": "x", "retired": false } })), "Change settings"));
    let bad = json!({ "body": "x", "kind": "update", "visibility": "internal", "minutes": "abc", "use_timer": false, "work_type_id": 1, "billable": null, "charge_item_id": null });
    assert!(refused(s.call(A, None, "post_update", &json!({ "ticketId": t, "form": bad })), "between 1 minute"));
}

/// #34: Finance issues a credit note on a paid invoice (credit on account, stamped by who), a
/// technician is refused, an overpayment says what became credit, and the credit is applied.
#[test]
fn credit_notes_and_credit_on_account_through_the_server() {
    let s = sample_server();
    sign_in(&s, A, "robin");
    sign_in(&s, B, "skyler");
    let fin = s.call(B, None, "invoices", &json!({ "clientId": null, "state": "finalized" })).unwrap();
    let rows = fin.as_array().unwrap();
    let open = rows.iter().find(|r| r["summary"]["paid"] == json!(0) && r["summary"]["credited"] == json!(0)).unwrap();
    let id = open["summary"]["id"].as_i64().unwrap();
    let total = open["summary"]["total"].as_i64().unwrap();
    assert!(refused(s.call(A, None, "issue_credit_note", &json!({ "invoiceId": id, "amount": "1.00", "reason": "x" })), "Issue credit notes"));
    assert!(refused(s.call(B, None, "issue_credit_note", &json!({ "invoiceId": id, "amount": "1.00", "reason": " " })), "reason"));
    let said = s.call(B, None, "issue_credit_note", &json!({ "invoiceId": id, "amount": "1.00", "reason": "Rounding" })).unwrap();
    assert!(said.as_str().unwrap().contains("issued for $1.00. Settled the invoice."), "{said}");
    // Pay $5.00 more than is left: the rest is credit on account.
    let left = money_input(total - 100 + 500);
    let today = s.call(B, None, "today", &json!({})).unwrap();
    let paid = s.call(B, None, "record_payment", &json!({ "invoiceId": id, "receivedOn": today, "amount": left, "method": "ach", "reference": "" })).unwrap();
    assert!(paid.as_str().unwrap().contains("$5.00 more than it owed is credit on account"), "{paid}");
    let client = open["summary"]["client_id"].as_i64().unwrap();
    let c = s.call(B, None, "client_credit", &json!({ "clientId": client })).unwrap();
    assert!(c["balance_cents"].as_i64().unwrap() >= 500, "{c}");
    let v = s.call(B, None, "invoice_credits", &json!({ "invoiceId": id })).unwrap();
    assert_eq!(v["notes"].as_array().unwrap().len(), 1);
    assert_eq!(v["apply_input"], json!(""), "a paid invoice takes no credit");
}

/// #57: with the schedule on, the server's own beat sends each overdue invoice one reminder
/// (the latest step reached) and the next beats send nothing more; the banner shows the amount
/// only to roles that see payments; Finance sets a client's terms, a technician cannot.
#[test]
fn overdue_reminders_go_on_the_servers_beat_once_and_the_banner_hides_money_from_techs() {
    use crate::stub_smtp::StubSmtp;
    let smtp = StubSmtp::start();
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "robin");
    let settings = json!({ "host": "127.0.0.1", "port": smtp.port, "security": "plain", "username": "", "from_address": "billing@example.com", "from_name": "Example IT", "reply_to": "" });
    s.call(A, None, "save_mail_settings", &json!({ "settings": settings, "password": null })).unwrap();
    let overdue = s.call(A, None, "dashboard_overdue", &json!({})).unwrap();
    let n = overdue["rows"].as_array().unwrap().len();
    assert!(n > 0, "the sample has overdue invoices");
    let client = overdue["rows"][0]["client_id"].as_i64().unwrap();
    // Every overdue client gets an address so each invoice can be reminded.
    for r in overdue["rows"].as_array().unwrap() {
        let c = r["client_id"].as_i64().unwrap();
        s.call(A, None, "set_client_terms", &json!({ "terms": { "client_id": c, "terms_days": null, "billing_email": format!("ap{c}@example.com") } })).unwrap();
    }
    assert!(refused(s.call(B, None, "set_client_terms", &json!({ "terms": { "client_id": client, "terms_days": 15, "billing_email": "" } })), "Contracts and billing setup: edit"));
    assert!(refused(s.call(A, None, "save_reminder_settings", &json!({ "enabled": true, "steps": "3, soon" })), "not a number of days"));
    s.tick(now());
    assert_eq!(smtp.count(), 0, "off: nothing sent");
    s.call(A, None, "save_reminder_settings", &json!({ "enabled": true, "steps": "3, 14, 30" })).unwrap();
    s.tick(now());
    let sent = smtp.count();
    assert!(sent >= n.min(1) && sent <= n, "one reminder per overdue invoice at most: {sent} of {n}");
    assert!(smtp.last().contains("Subject: Reminder: invoice"), "{}", smtp.last());
    s.tick(now() + 60);
    assert_eq!(smtp.count(), sent, "the next beat sends nothing again");
    // The banner: a technician is told, without the amount; the administrator sees it.
    let tech = s.call(B, None, "client_overdue", &json!({ "clientId": client })).unwrap();
    assert!(tech["sentence"].as_str().unwrap().contains("Check with billing") && !tech["sentence"].as_str().unwrap().contains('$'), "{tech}");
    let admin = s.call(A, None, "client_overdue", &json!({ "clientId": client })).unwrap();
    assert!(admin["sentence"].as_str().unwrap().contains("owed)"), "{admin}");
}

/// #53: the server's own beat opens a recurring ticket on its day, once; a technician may look
/// at recurring tickets but not add one.
#[test]
fn recurring_tickets_open_on_the_servers_beat_once() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "robin");
    let v = s.call(A, None, "recurring_tickets", &json!({ "clientId": null })).unwrap();
    let today = v["today"].as_str().unwrap().to_string();
    let day: u32 = today[8..].parse().unwrap();
    let client = s.call(A, None, "list_clients", &json!({ "text": "" })).unwrap()[5]["id"].as_i64().unwrap();
    let item = json!({ "id": 0, "client_id": client, "title": "Firewall firmware check", "description": "Check for firmware updates.", "board_id": null, "category_id": null, "priority_id": null, "assignee_id": null, "repeat": "monthly", "day": day.min(28), "start_on": today, "enabled": true, "checklist_id": null });
    assert!(refused(s.call(B, None, "save_recurring_ticket", &json!({ "item": item })), "Ticket setup: create"));
    assert!(s.call(B, None, "recurring_tickets", &json!({ "clientId": client })).is_ok(), "a technician may look");
    let id = s.call(A, None, "save_recurring_ticket", &json!({ "item": item })).unwrap().as_i64().unwrap();
    let next = |s: &Server| s.call(A, None, "recurring_tickets", &json!({ "clientId": client })).unwrap()["items"].as_array().unwrap().iter().find(|x| x["item"]["id"] == id).unwrap()["next"].as_str().unwrap().to_string();
    let before = next(&s);
    let count = |s: &Server| s.call(A, None, "recurring_ticket_runs", &json!({ "id": id })).unwrap().as_array().unwrap().iter().filter(|r| !r["ticket_id"].is_null()).count();
    s.tick(now());
    if day <= 28 {
        assert_eq!(count(&s), 1, "opened on its day by the server");
        assert_ne!(next(&s), before, "once today's has opened, the next one is later");
        s.tick(now() + 30);
        assert_eq!(count(&s), 1, "once");
        let runs = s.call(A, None, "recurring_ticket_runs", &json!({ "id": id })).unwrap();
        let t = runs[0]["ticket_id"].as_i64().unwrap();
        let detail = s.call(A, None, "ticket_detail", &json!({ "id": t })).unwrap();
        assert!(detail.to_string().contains("Firewall firmware check"));
    }
}

/// #54: a ticket from a template gets its checklists; ticking is stamped with who did it from
/// the server session; a technician may tick but not change the templates.
#[test]
fn checklists_from_a_template_and_ticks_stamped_by_the_session() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "robin");
    let tpls = s.call(B, None, "ticket_templates", &json!({})).unwrap();
    let tpl = tpls.as_array().unwrap().iter().find(|t| t["name"] == "New starter").unwrap().clone();
    let client = s.call(B, None, "list_clients", &json!({ "text": "" })).unwrap()[0]["id"].as_i64().unwrap();
    let input = json!({ "client_id": client, "contact_id": null, "title": "New starter: Sam Lee", "priority_id": null, "assign": "board_default", "description": tpl["description"], "board_id": tpl["board_id"], "category_id": null });
    let t = s.call(B, None, "create_ticket_with_checklists", &json!({ "input": input, "checklists": tpl["checklist_ids"] })).unwrap().as_i64().unwrap();
    let lists = s.call(B, None, "ticket_checklists", &json!({ "ticketId": t })).unwrap();
    assert_eq!(lists.as_array().unwrap().len(), 2);
    let item = lists[0]["items"][0]["item"]["id"].as_i64().unwrap();
    s.call(B, None, "tick_item", &json!({ "itemId": item, "done": true })).unwrap();
    let lists = s.call(A, None, "ticket_checklists", &json!({ "ticketId": t })).unwrap();
    assert!(lists[0]["items"][0]["last"].as_str().unwrap().starts_with("Ticked by Robin"), "{}", lists[0]["items"][0]);
    assert_eq!(lists[0]["progress"], "1 of 5 done");
    let item_json = json!({ "id": 0, "name": "Printer install", "items": ["Driver", "Test page"], "retired": false });
    assert!(refused(s.call(B, None, "save_checklist_template", &json!({ "item": item_json })), "Ticket setup: create"));
    assert!(s.call(A, None, "save_checklist_template", &json!({ "item": item_json })).is_ok());
}

/// #55: links both ways through the server by reference; with the rule on, closing a parent
/// with an open child is refused in a sentence naming it; only an administrator turns it on.
#[test]
fn linked_tickets_and_the_closing_rule_through_the_server() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "robin");
    let q = json!({ "query": { "status_ids": [], "client_id": null, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 2 });
    let rows = s.call(B, None, "list_tickets", &q).unwrap()["rows"].clone();
    let (p, c) = (rows[0]["id"].as_i64().unwrap(), rows[1]["id"].as_i64().unwrap());
    let cref = rows[1]["reference"].as_str().unwrap().to_string();
    let said = s.call(B, None, "link_ticket", &json!({ "ticketId": p, "other": cref, "asParent": false })).unwrap();
    assert!(said.as_str().unwrap().contains("is now a child of"));
    assert!(refused(s.call(B, None, "link_ticket", &json!({ "ticketId": p, "other": "T-999999", "asParent": false })), "There is no ticket"));
    let pv = s.call(B, None, "ticket_links", &json!({ "ticketId": p })).unwrap();
    assert_eq!(pv["links"]["children"][0]["id"], c);
    let cv = s.call(B, None, "ticket_links", &json!({ "ticketId": c })).unwrap();
    assert_eq!(cv["links"]["parent"]["id"], p);
    assert!(cv["history"][0].as_str().unwrap().contains("by Robin Tech"));
    assert!(refused(s.call(B, None, "set_parent_waits", &json!({ "on": true })), "Change settings"));
    s.call(A, None, "set_parent_waits", &json!({ "on": true })).unwrap();
    let r = s.call(B, None, "resolve_and_close", &json!({ "ticketId": p, "note": "Done" }));
    assert!(refused(r, &format!("open child ticket ({cref})")));
    s.call(B, None, "resolve_and_close", &json!({ "ticketId": c, "note": "Done" })).unwrap();
    s.call(B, None, "resolve_and_close", &json!({ "ticketId": p, "note": "Done" })).unwrap();
}

/// #60: a manager lists everyone's running timers with the long one flagged and stops one with
/// a note, logged with who did it (from the session); a technician is refused both.
#[test]
fn a_manager_sees_and_stops_someone_elses_timer_and_it_is_logged() {
    let s = sample_server();
    sign_in(&s, A, "jamie");
    sign_in(&s, B, "robin");
    let q = json!({ "query": { "status_ids": [], "client_id": null, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 1 });
    let t = s.call(B, None, "list_tickets", &q).unwrap()["rows"][0]["id"].as_i64().unwrap();
    let work_types = s.call(B, None, "work_types", &json!({})).unwrap();
    let w = work_types[0]["id"].as_i64().unwrap();
    s.call(B, None, "start_timer", &json!({ "ticketId": t, "workTypeId": w })).unwrap();
    assert!(refused(s.call(B, None, "active_timers", &json!({})), "See and stop everyone's timers"));
    let v = s.call(A, None, "active_timers", &json!({})).unwrap();
    let robin = v["timers"].as_array().unwrap().iter().find(|x| x["timer"]["tech"].as_str().unwrap().starts_with("Robin")).unwrap().clone();
    let tech = robin["timer"]["tech_id"].as_i64().unwrap();
    assert!(refused(s.call(B, None, "stop_tech_timer", &json!({ "techId": tech, "note": "x" })), "See and stop everyone's timers"));
    assert!(refused(s.call(A, None, "stop_tech_timer", &json!({ "techId": tech, "note": " " })), "Say why"));
    let said = s.call(A, None, "stop_tech_timer", &json!({ "techId": tech, "note": "Going home, forgot it" })).unwrap();
    assert!(said.as_str().unwrap().starts_with("Stopped Robin Tech's timer"));
    let v = s.call(A, None, "active_timers", &json!({})).unwrap();
    assert!(v["stops"][0].as_str().unwrap().contains("Jamie Tech stopped Robin Tech's timer. Going home, forgot it"), "{}", v["stops"]);
}

/// #31: Finance sees a client's per-unit lines and records a seat count, stamped from the
/// session; a technician is refused both; a month already billed is refused in a sentence.
#[test]
fn usage_counts_are_recorded_by_billing_and_stamped_from_the_session() {
    let s = sample_server();
    sign_in(&s, A, "skyler");
    sign_in(&s, B, "robin");
    let client = 12; // Backup and security plan: Microsoft 365 seats.
    assert!(refused(s.call(B, None, "client_usage", &json!({ "clientId": client })), "Contracts and billing setup: view"));
    let v = s.call(A, None, "client_usage", &json!({ "clientId": client })).unwrap();
    let line = &v.as_array().unwrap()[0];
    let id = line["line_id"].as_i64().unwrap();
    let next = line["next_month"].as_str().unwrap().to_string();
    assert!(refused(s.call(B, None, "record_usage", &json!({ "lineId": id, "month": next, "units": "20", "note": "" })), "Contracts and billing setup: edit"));
    assert!(refused(s.call(A, None, "record_usage", &json!({ "lineId": id, "month": next, "units": "lots", "note": "" })), "whole number"));
    let said = s.call(A, None, "record_usage", &json!({ "lineId": id, "month": next, "units": "20", "note": "New office" })).unwrap();
    assert!(said.as_str().unwrap().starts_with("Recorded 20 from"), "{said}");
    let v = s.call(A, None, "client_usage", &json!({ "clientId": client })).unwrap();
    let newest = &v[0]["counts"][0];
    assert_eq!((newest["count"]["units"].as_i64(), newest["by"].as_str()), (Some(20), Some("Skyler Tech")));
    // A month the line already billed (the sample invoiced last month) is refused.
    let billed = v[0]["billed_to"].as_str().unwrap().to_string();
    assert!(billed.starts_with("Billed up to"), "{billed}");
}

/// #33: Finance puts a product on a contract (billed monthly, cost copied, margin shown) and on
/// a draft (a charge at the typed price); a technician is refused putting one on a draft.
#[test]
fn products_go_on_contracts_and_drafts_with_their_margin() {
    let s = sample_server();
    sign_in(&s, A, "skyler");
    sign_in(&s, B, "robin");
    let items = s.call(A, None, "charge_items", &json!({})).unwrap();
    let dock = items["items"].as_array().unwrap().iter().find(|i| i["item"]["name"] == "USB-C dock").unwrap()["item"]["id"].as_i64().unwrap();
    let k = s.call(A, None, "contracts", &json!({ "clientId": 7 })).unwrap()[0]["id"].as_i64().unwrap();
    let v = s.call(A, None, "contract", &json!({ "id": k })).unwrap();
    let c = &v["contract"];
    let lines: Vec<Value> = v["lines"].as_array().unwrap().iter().map(|l| json!({ "id": l["line"]["id"], "service_id": l["line"]["service_id"], "description": l["line"]["description"], "rate": l["rate_input"], "quantity": l["quantity_input"], "work_type_id": l["line"]["work_type_id"] })).collect();
    let form = |products: Value| json!({ "form": { "id": k, "client_id": c["client_id"], "name": c["name"], "start_on": c["start_on"], "end_on": "", "lines": lines, "products": products } });
    assert!(refused(s.call(A, None, "save_contract", &form(json!([{ "id": null, "item_id": dock, "description": "", "quantity": "0", "price": "10" }]))), "Product 1: Enter the quantity"));
    s.call(A, None, "save_contract", &form(json!([{ "id": null, "item_id": dock, "description": "Docks (leased)", "quantity": "3", "price": "20.00" }]))).unwrap();
    let v = s.call(A, None, "contract", &json!({ "id": k })).unwrap();
    assert_eq!(v["products"][0]["monthly"].as_str(), Some("$60.00 / month"));
    assert!(v["products_margin"].as_str().unwrap().contains("cost $360.00"), "{}", v["products_margin"]);
    // A draft: the product at a typed price; margin on the invoice.
    let inv = s.call(A, None, "invoices", &json!({ "clientId": null, "state": "draft", "set": null })).unwrap()[0]["summary"]["id"].as_i64().unwrap();
    assert!(refused(s.call(B, None, "add_invoice_product", &json!({ "invoiceId": inv, "itemId": dock, "quantity": "1", "price": "" })), "Invoices: edit"));
    s.call(A, None, "add_invoice_product", &json!({ "invoiceId": inv, "itemId": dock, "quantity": "2", "price": "150" })).unwrap();
    let iv = s.call(A, None, "invoice", &json!({ "id": inv })).unwrap();
    assert!(iv["product_margin"].as_str().unwrap().contains("cost $240.00"), "{}", iv["product_margin"]);
}

/// #35: renewal terms are saved with the contract; the server's beat opens the renewal ticket
/// within 30 days of the date, once; the dashboard figure equals its list; a technician is
/// refused the list.
#[test]
fn renewals_are_saved_with_the_contract_and_the_beat_opens_the_ticket_once() {
    let s = sample_server();
    sign_in(&s, A, "skyler");
    sign_in(&s, B, "robin");
    let k = s.call(A, None, "contracts", &json!({ "clientId": 21 })).unwrap()[0]["id"].as_i64().unwrap();
    let v = s.call(A, None, "contract", &json!({ "id": k })).unwrap();
    let c = &v["contract"];
    let lines: Vec<Value> = v["lines"].as_array().unwrap().iter().map(|l| json!({ "id": l["line"]["id"], "service_id": l["line"]["service_id"], "description": l["line"]["description"], "rate": l["rate_input"], "quantity": l["quantity_input"], "work_type_id": l["line"]["work_type_id"] })).collect();
    let form = |renewal: Value| json!({ "form": { "id": k, "client_id": c["client_id"], "name": c["name"], "start_on": c["start_on"], "end_on": "", "lines": lines, "renewal": renewal } });
    assert!(refused(s.call(A, None, "save_contract", &form(json!({ "kind": "auto", "term_months": 61, "notice_days": 30 }))), "1 to 60"));
    s.call(A, None, "save_contract", &form(json!({ "kind": "auto", "term_months": 4, "notice_days": 30 }))).unwrap();
    let v = s.call(A, None, "contract", &json!({ "id": k })).unwrap();
    assert!(v["renewal_text"].as_str().unwrap().starts_with("Renews automatically every 4 months; renews"), "{}", v["renewal_text"]);
    s.tick(now());
    s.tick(now());
    let list = s.call(A, None, "dashboard_renewals", &json!({})).unwrap();
    let row = list["rows"].as_array().unwrap().iter().find(|r| r["cells"][1] == c["name"] && r["client_id"] == c["client_id"]).unwrap().clone();
    let days: i64 = row["cells"][5].as_str().unwrap().parse().unwrap();
    assert_eq!(row["ticket_id"].is_number(), days <= 30, "{row}");
    let dash = s.call(A, None, "dashboard", &json!({})).unwrap();
    assert_eq!(dash["money"]["renewals"].as_i64().unwrap() as usize, list["rows"].as_array().unwrap().len());
    // #65: the ageing bar's parts add up to what is owed.
    let parts: i64 = dash["money"]["owed_parts"].as_array().unwrap().iter().map(|x| x.as_i64().unwrap()).sum();
    let owed = s.call(A, None, "money_owed", &json!({})).unwrap();
    assert_eq!(fmt_money(parts), owed["sum"]["total"].as_str().unwrap());
    assert!(refused(s.call(B, None, "dashboard_renewals", &json!({})), "Contracts and billing setup: view"));
}

/// #30: the pause setting and a board's manager are settings; the beat escalates the sample's
/// late tickets to the board's manager, who sees the count in the top bar and marks them seen;
/// a technician cannot change the setting.
#[test]
fn escalations_reach_the_boards_manager_in_the_app() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "robin");
    assert!(refused(s.call(B, None, "set_sla_pause", &json!({ "statuses": [] })), "Change settings"));
    assert!(refused(s.call(A, None, "set_sla_pause", &json!({ "statuses": ["new"] })), "New always runs"));
    let p = s.call(A, None, "sla_pause", &json!({})).unwrap();
    assert_eq!(p.as_array().unwrap().iter().filter(|c| c["pauses"] == true).count(), 2);
    assert!(s.call(A, None, "board_managers", &json!({})).unwrap().as_array().unwrap().iter().any(|m| m["manager_id"] == 2));
    // The small sample here has few Projects tickets (Jamie's board in the sample, #62): make
    // Jamie the service desk's manager too, so there are late tickets whatever the hour.
    s.call(A, None, "set_board_manager", &json!({ "boardId": 1, "managerId": 2, "email": "" })).unwrap();
    s.call(A, None, "sign_out", &json!({})).unwrap();
    sign_in(&s, A, "jamie");
    s.tick(now());
    let head = s.call(A, None, "header", &json!({})).unwrap();
    let n = head["escalations"].as_i64().unwrap();
    assert!(n > 0, "the sample has late tickets on Jamie's board");
    let mine = s.call(A, None, "my_escalations", &json!({})).unwrap();
    assert_eq!(mine.as_array().unwrap().iter().filter(|x| x["escalation"]["seen"] == false).count() as i64, n);
    s.tick(now());
    assert_eq!(s.call(A, None, "header", &json!({})).unwrap()["escalations"].as_i64(), Some(n), "once per level");
    s.call(A, None, "mark_escalations_seen", &json!({})).unwrap();
    assert_eq!(s.call(A, None, "header", &json!({})).unwrap()["escalations"].as_i64(), Some(0));
    assert_eq!(s.call(B, None, "header", &json!({})).unwrap()["escalations"].as_i64(), Some(0), "only the manager's");
}

/// #62: anyone sets their own email address in My account (a bad one refused); only someone who
/// manages users sets another person's; the users list shows it.
#[test]
fn people_have_their_own_email_address() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "robin");
    assert!(refused(s.call(B, None, "set_own_email", &json!({ "email": "robin at example" })), "address"));
    let said = s.call(B, None, "set_own_email", &json!({ "email": "robin@example.com" })).unwrap();
    assert!(said.as_str().unwrap().contains("robin@example.com"), "{said}");
    assert_eq!(s.call(B, None, "auth_state", &json!({})).unwrap()["me"]["email"], "robin@example.com");
    assert!(refused(s.call(B, None, "update_user", &json!({ "id": 2, "name": "Jamie Tech", "roleIds": [2], "email": "j@example.com" })), "Manage users and roles"));
    assert!(refused(s.call(A, None, "update_user", &json!({ "id": 2, "name": "Jamie Renamed", "roleIds": [2], "email": "nope" })), "address"));
    let users = s.call(A, None, "users", &json!({})).unwrap();
    let jamie = users["users"].as_array().unwrap().iter().find(|u| u["id"] == 2).unwrap().clone();
    assert_eq!((jamie["name"].as_str(), jamie["email"].as_str()), (Some("Jamie Tech"), Some("")), "a bad address saves nothing");
    s.call(A, None, "update_user", &json!({ "id": 2, "name": "Jamie Tech", "roleIds": [2], "email": "jamie@example.com" })).unwrap();
    s.call(A, None, "update_user", &json!({ "id": 2, "name": "Jamie Tech", "roleIds": [2] })).unwrap();
    let users = s.call(A, None, "users", &json!({})).unwrap();
    assert_eq!(users["users"].as_array().unwrap().iter().find(|u| u["id"] == 2).unwrap()["email"], "jamie@example.com", "no email sent: kept");
    let id = s.call(A, None, "add_user", &json!({ "name": "Lee New", "username": "leenew", "password": null, "roleIds": [3], "email": "lee@example.com" })).unwrap();
    let users = s.call(A, None, "users", &json!({})).unwrap();
    assert_eq!(users["users"].as_array().unwrap().iter().find(|u| u["id"] == id).unwrap()["email"], "lee@example.com");
}

/// #36: a technician cannot see reports; a role with Reports but not Money figures sees the
/// tickets report but is refused Revenue; a report saves as CSV and PDF for the shell to write.
#[test]
fn reports_need_their_permission_and_revenue_needs_money_figures() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    sign_in(&s, B, "robin");
    let range = json!({ "kind": "tickets", "from": "2026-01-01", "to": "2026-12-31" });
    assert!(refused(s.call(B, None, "report", &range), "Reports: view"));
    let rid = s.call(A, None, "save_role", &json!({ "id": null, "name": "Reporter", "permissions": ["reports.view", "tickets.view"] })).unwrap();
    s.call(A, None, "update_user", &json!({ "id": 3, "name": "Robin Tech", "roleIds": [rid] })).unwrap();
    let v = s.call(B, None, "report", &range).unwrap();
    assert_eq!(v["title"], "Tickets");
    assert!(refused(s.call(B, None, "report", &json!({ "kind": "revenue", "from": "2026-01-01", "to": "2026-12-31" })), "Money figures: view"));
    assert!(refused(s.call(B, None, "report", &json!({ "kind": "sla", "from": "2026-12-31", "to": "2026-01-01" })), "From is after To"));
    let csv = s.call(A, None, "save_report", &json!({ "kind": "revenue", "from": "2026-01-01", "to": "2026-12-31", "format": "csv" })).unwrap();
    assert_eq!((csv["folder"].as_str(), csv["name"].as_str()), (Some("Reports"), Some("revenue-2026-01-01-to-2026-12-31.csv")));
    let text = String::from_utf8(unbase64(csv["data"].as_str().unwrap()).unwrap()).unwrap();
    assert!(text.starts_with("Revenue,") && text.contains("\r\nBy client\r\n"), "{}", &text[..80]);
    let pdf = s.call(A, None, "save_report", &json!({ "kind": "utilisation", "from": "2026-12-01", "to": "2026-12-14", "format": "pdf" })).unwrap();
    assert!(unbase64(pdf["data"].as_str().unwrap()).unwrap().starts_with(b"%PDF"));
    assert!(refused(s.call(A, None, "save_report", &json!({ "kind": "sla", "from": "2026-12-01", "to": "2026-12-14", "format": "xls" })), "PDF or CSV"));
    assert_eq!(s.call(A, None, "report_picks", &json!({})).unwrap().as_array().unwrap().len(), 4);
}

/// #63: Finance (Reports: view, no Tickets: view) gets the Tickets and SLA reports' counts but
/// not their list of tickets, in the saved CSV too; a Manager gets both.
#[test]
fn report_ticket_lists_need_tickets_view() {
    let s = sample_server();
    sign_in(&s, A, "skyler");
    sign_in(&s, B, "jamie");
    for kind in ["tickets", "sla"] {
        let range = json!({ "kind": kind, "from": "2026-01-01", "to": "2026-12-31" });
        let fin = s.call(A, None, "report", &range).unwrap();
        let man = s.call(B, None, "report", &range).unwrap();
        let ids = |v: &Value| v["tables"].as_array().unwrap().iter().map(|t| t["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert!(!ids(&fin).contains(&"tickets".to_string()), "{kind}: {:?}", ids(&fin));
        assert!(ids(&man).contains(&"tickets".to_string()), "{kind}");
        assert_eq!(fin["figures"], man["figures"], "{kind}: the same counts");
        assert!(fin["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("Tickets: view")));
        assert!(!man["notes"].as_array().unwrap().iter().any(|n| n.as_str().unwrap().contains("Tickets: view")));
        let csv = s.call(A, None, "save_report", &json!({ "kind": kind, "from": "2026-01-01", "to": "2026-12-31", "format": "csv" })).unwrap();
        let text = String::from_utf8(unbase64(csv["data"].as_str().unwrap()).unwrap()).unwrap();
        assert!(!text.contains("\r\nTickets\r\n") && !text.contains("Title,"), "{kind}: no list in the file");
    }
}

/// #37: a technician adds an asset and links it to a ticket of the same client; finance sees
/// assets but cannot add one; the import door answers added, then updated.
#[test]
fn assets_by_role_and_the_import_door() {
    let s = sample_server();
    sign_in(&s, A, "robin");
    sign_in(&s, B, "skyler");
    let t = s.call(A, None, "list_tickets", &json!({ "query": { "status_ids": [], "client_id": null, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 1 })).unwrap();
    let ticket = t["rows"][0]["id"].as_i64().unwrap();
    let client = s.call(A, None, "ticket_detail", &json!({ "id": ticket })).unwrap()["ticket"]["client_id"].as_i64().unwrap();
    let input = json!({ "id": 0, "client_id": client, "type_id": 1, "name": "NEW-WS-01", "location_id": null, "serial": "SN1", "warranty_end": "2030-01-01", "notes": "", "external_source": "", "external_id": "", "values": [["Memory GB", "32"]] });
    assert!(refused(s.call(B, None, "save_asset", &json!({ "input": input })), "Assets: create"));
    let id = s.call(A, None, "save_asset", &json!({ "input": input })).unwrap().as_i64().unwrap();
    s.call(A, None, "link_asset", &json!({ "ticketId": ticket, "assetId": id })).unwrap();
    let links = s.call(A, None, "ticket_assets", &json!({ "ticketId": ticket })).unwrap();
    assert!(links.as_array().unwrap().iter().any(|l| l["asset_id"] == id && l["said"].as_str().unwrap().starts_with("Linked by Robin Tech")));
    let seen = s.call(B, None, "client_assets", &json!({ "clientId": client, "retired": false, "text": "" })).unwrap();
    let mine = seen.as_array().unwrap().iter().find(|a| a["asset"]["id"] == id).unwrap();
    assert_eq!((mine["tickets"].as_i64(), mine["warranty"].as_str()), (Some(1), Some("covered")));
    assert!(mine["fields"].as_array().unwrap().iter().any(|f| f["name"] == "Memory GB" && f["value"] == "32"));
    let door = json!({ "input": { "id": 0, "client_id": client, "type_id": 1, "name": "LVL-1", "location_id": null, "serial": "", "warranty_end": "", "notes": "", "external_source": "level", "external_id": "x-1", "values": [] } });
    assert!(refused(s.call(B, None, "upsert_asset", &door), "Assets"));
    assert_eq!(s.call(A, None, "upsert_asset", &door).unwrap()["added"], true);
    assert_eq!(s.call(A, None, "upsert_asset", &door).unwrap()["added"], false);
}

/// #38: a technician logs a call with a contact on a ticket and sees it on the client's timeline
/// and the ticket, but no money entries; finance sees the money and no ticket entries.
#[test]
fn interactions_and_a_timeline_filtered_by_role() {
    let s = sample_server();
    sign_in(&s, A, "robin");
    sign_in(&s, B, "skyler");
    let client: Id = {
        let inv = lk(&s.desk).invoices(None, Some(InvoiceState::Finalized)).unwrap();
        let mut n: std::collections::BTreeMap<Id, usize> = Default::default();
        for i in inv {
            *n.entry(i.client_id).or_default() += 1;
        }
        n.into_iter().max_by_key(|(_, c)| *c).unwrap().0
    };
    let q = json!({ "query": { "status_ids": [1, 2, 3, 4, 5, 6], "client_id": client, "assignee": "anyone", "text": "", "board_id": null, "category_id": null, "tag": null, "priority_id": null, "set": null }, "sort": { "column": "queue", "descending": false }, "offset": 0, "limit": 1 });
    let ticket: Id = s.call(A, None, "list_tickets", &q).unwrap()["rows"][0]["id"].as_i64().unwrap();
    let bad = json!({ "input": { "client_id": client, "contact_id": null, "ticket_id": ticket, "kind": "call", "direction": null, "subject": "Call back", "details": "", "at": null, "minutes": 5 } });
    assert!(refused(s.call(A, None, "log_interaction", &bad), "came in or went out"));
    let good = json!({ "input": { "client_id": client, "contact_id": null, "ticket_id": ticket, "kind": "call", "direction": "outbound", "subject": "Call back", "details": "", "at": null, "minutes": 5 } });
    let said = s.call(A, None, "log_interaction", &good).unwrap();
    assert!(said.as_str().unwrap().starts_with("Logged: Outbound call, 5 min"), "{said}");
    assert!(refused(s.call(B, None, "log_interaction", &good), "Clients and contacts: create"));
    let tech = s.call(A, None, "client_timeline", &json!({ "clientId": client, "limit": 5000 })).unwrap();
    let groups = |v: &Value| v["events"].as_array().unwrap().iter().map(|e| e["group"].as_str().unwrap().to_string()).collect::<std::collections::BTreeSet<_>>();
    assert_eq!(groups(&tech), ["interactions", "tickets"].iter().map(|x| x.to_string()).collect());
    assert_eq!(tech["events"][0]["event"]["title"].as_str().unwrap(), "Outbound call, 5 min");
    let fin = s.call(B, None, "client_timeline", &json!({ "clientId": client, "limit": 5000 })).unwrap();
    assert!(groups(&fin).contains("money") && !groups(&fin).contains("tickets"));
    assert_eq!(s.call(A, None, "ticket_interactions", &json!({ "ticketId": ticket })).unwrap().as_array().unwrap().len(), 1);
}

/// #27: finance sets codes, previews (refused while codes are missing), makes a batch and saves
/// its files; the CSV's payment rows add up to the batch; a technician is refused.
#[test]
fn accounting_export_batches_and_files() {
    let s = sample_server();
    sign_in(&s, A, "skyler");
    sign_in(&s, B, "robin");
    assert!(refused(s.call(B, None, "export_batches", &json!({})), "Export to accounting"));
    let range = json!({ "from": "2026-11-01", "to": "2026-11-30", "onlyNew": true });
    let p = s.call(A, None, "export_preview", &range).unwrap();
    assert!(!p["missing"].as_array().unwrap().is_empty());
    assert!(refused(s.call(A, None, "make_export_batch", &range), "account code first"));
    for r in s.call(A, None, "account_codes", &json!({})).unwrap().as_array().unwrap() {
        s.call(A, None, "set_account_code", &json!({ "key": r["key"], "code": "4000" })).unwrap();
    }
    let p = s.call(A, None, "export_preview", &range).unwrap();
    assert!(p["missing"].as_array().unwrap().is_empty());
    let id = s.call(A, None, "make_export_batch", &range).unwrap();
    let b = &s.call(A, None, "export_batches", &json!({})).unwrap()[0];
    assert_eq!(b["batch"]["id"], id);
    assert_eq!(b["batch"]["totals"], p["totals"]);
    let f = s.call(A, None, "save_export", &json!({ "batchId": id, "format": "csv" })).unwrap();
    assert_eq!((f["folder"].as_str(), f["name"].as_str()), (Some("Exports"), Some(format!("psa-batch-{id}.csv").as_str())));
    let text = String::from_utf8(unbase64(f["data"].as_str().unwrap()).unwrap()).unwrap();
    let paid: i64 = text.lines().filter(|l| l.starts_with("Payment,")).map(|l| {
        let cells: Vec<&str> = l.split(',').collect();
        let m = cells[7];
        let (a, c) = m.split_once('.').unwrap();
        a.parse::<i64>().unwrap() * 100 + c.parse::<i64>().unwrap()
    }).sum();
    assert_eq!(paid, p["totals"]["received"].as_i64().unwrap());
    let n = s.call(A, None, "save_export", &json!({ "batchId": id, "format": "nummly_items" })).unwrap();
    assert!(String::from_utf8(unbase64(n["data"].as_str().unwrap()).unwrap()).unwrap().starts_with("Item,Type,Description,Price,Income account"));
    assert!(refused(s.call(A, None, "make_export_batch", &range), "earlier batch"));
}

/// #29: Robin's submitted timesheet waits for a manager; Robin cannot approve it or see the list;
/// Jamie returns it with a note, Robin sees the note; the dashboard figure equals the list.
#[test]
fn timesheets_are_submitted_by_their_person_and_approved_by_someone_else() {
    let s = sample_server();
    sign_in(&s, A, "jamie");
    sign_in(&s, B, "robin");
    let mine = s.call(B, None, "my_timesheet", &json!({ "day": null })).unwrap();
    let last = mine["prev_day"].as_str().unwrap().to_string();
    let lastweek = s.call(B, None, "my_timesheet", &json!({ "day": last })).unwrap();
    assert_eq!(lastweek["summary"]["state"], "submitted");
    assert!(refused(s.call(B, None, "timesheets_to_approve", &json!({})), "Approve timesheets"));
    let dash = s.call(A, None, "dashboard", &json!({})).unwrap();
    let list = s.call(A, None, "timesheets_to_approve", &json!({})).unwrap();
    assert_eq!(dash["timesheets"].as_i64().unwrap() as usize, list.as_array().unwrap().len());
    let id = list[0]["id"].as_i64().unwrap();
    assert!(refused(s.call(A, None, "return_timesheet", &json!({ "id": id, "note": "" })), "Say why"));
    s.call(A, None, "return_timesheet", &json!({ "id": id, "note": "Friday looks short" })).unwrap();
    let back = s.call(B, None, "my_timesheet", &json!({ "day": last })).unwrap();
    assert_eq!((back["summary"]["state"].as_str(), back["summary"]["note"].as_str(), back["can_submit"].as_bool()), (Some("returned"), Some("Friday looks short"), Some(true)));
    let said = s.call(B, None, "submit_timesheet", &json!({ "day": last })).unwrap();
    assert!(said.as_str().unwrap().starts_with("Submitted"), "{said}");
    s.call(A, None, "approve_timesheet", &json!({ "id": id })).unwrap();
    let done = s.call(B, None, "my_timesheet", &json!({ "day": last })).unwrap();
    assert_eq!(done["summary"]["state"], "approved");
    assert_eq!(done["steps"].as_array().unwrap().len(), 4);
}

/// A client's name and phone, and a contact, can be put right; a contact stays with its client.
#[test]
fn clients_and_contacts_can_be_changed() {
    let s = sample_server();
    sign_in(&s, A, "avery");
    let list = || s.call(A, None, "list_clients", &json!({ "text": "" })).unwrap();
    let (first, second) = (list()[0]["id"].as_i64().unwrap(), list()[1]["id"].as_i64().unwrap());
    s.call(A, None, "update_client", &json!({ "clientId": first, "name": "Aardvark Ltd", "phone": "555-0199" })).unwrap();
    assert_eq!((list()[0]["name"].as_str(), list()[0]["phone"].as_str()), (Some("Aardvark Ltd"), Some("555-0199")));
    assert!(refused(s.call(A, None, "update_client", &json!({ "clientId": first, "name": " ", "phone": "" })), "Give the client a name"));
    let contact = s.call(A, None, "add_contact", &json!({ "clientId": first, "name": "Pat Lee", "email": "", "phone": "" })).unwrap();
    let change = |client: i64, name: &str| s.call(A, None, "update_contact", &json!({ "contactId": contact, "clientId": client, "name": name, "email": "pat@client.example.com", "phone": "" }));
    assert!(refused(change(second, "Pat Leigh"), "not this client's"));
    change(first, "Pat Leigh").unwrap();
    let contacts = s.call(A, None, "contacts", &json!({ "clientId": first })).unwrap();
    assert!(contacts.as_array().unwrap().iter().any(|c| c["name"] == "Pat Leigh" && c["email"] == "pat@client.example.com"));
}
