//! Global search (#98) and the per-person menu choice: what is found, scoped by kind, escaped,
//! and a layout 69 file upgrades with a backup.

use super::tests_charges::{fix, Fix};
use super::*;

fn all() -> SearchScope {
    SearchScope { tickets: true, clients: true, invoices: true, quotes: true, assets: true }
}

fn kinds(h: &[SearchHit]) -> Vec<&str> {
    h.iter().map(|x| x.kind.as_str()).collect()
}

fn seed(f: &mut Fix) {
    let d = &mut f.d;
    d.add_contact(f.acme, "Dana Whitfield", "dana@acme.example", "").unwrap();
    d.conn
        .execute(&format!("INSERT INTO assets(client_id, type_id, name, serial, hostname, created_at, updated_at) VALUES ({}, 1, 'Front desk PC', 'SN-7731X', 'bolt-fd01', 1, 1)", f.acme), [])
        .unwrap();
    d.conn.execute(&format!("INSERT INTO invoices(client_id, state, period_start, period_end, created_at) VALUES ({}, 'draft', '2026-11-01', '2026-11-30', 1)", f.acme), []).unwrap();
    let inv = d.conn.last_insert_rowid();
    d.add_invoice_line(inv, "Setup", 5000, false).unwrap();
    d.set_company(&Company { name: "Example IT".into(), address: "1 Main St".into(), payment_instructions: "ACH".into(), ..Company::default() }).unwrap();
    d.finalize_invoice(inv, 1_790_000_000).unwrap();
    d.conn.execute(&format!("INSERT INTO quotes(client_id, title, number, created_at) VALUES ({}, 'New firewall', 'Q-0003', 1)", f.bolt), []).unwrap();
}

#[test]
fn finds_each_kind_and_only_the_kinds_in_scope() {
    let mut f = fix();
    seed(&mut f);
    let d = &f.d;
    let hit = |q: &str| d.search(q, all(), 5).unwrap();
    assert_eq!(kinds(&hit("printer")), ["ticket"]);
    let n = d.conn.query_row("SELECT number FROM tickets WHERE id=?1", [f.t_acme], |r| r.get::<_, i64>(0)).unwrap();
    let by_number = hit(&format!("#{n}"));
    assert!(by_number.iter().any(|h| h.kind == "ticket" && h.id == f.t_acme), "{by_number:?}");
    let by_ref = hit(&d.reference(n));
    assert!(by_ref.iter().any(|h| h.kind == "ticket" && h.id == f.t_acme), "{by_ref:?}");
    assert!(hit("printer")[0].title.contains(&d.reference(n)), "the title starts with the reference");
    assert_eq!(kinds(&hit("acme")).iter().filter(|k| **k == "client").count(), 1);
    assert!(hit("whitfield").iter().any(|h| h.kind == "contact" && h.detail.contains("Acme")));
    assert!(hit("dana@acme").iter().any(|h| h.kind == "contact"), "by email");
    let number = d.conn.query_row("SELECT number FROM invoices", [], |r| r.get::<_, String>(0)).unwrap();
    assert_eq!(kinds(&hit(&number.to_lowercase())), ["invoice"], "{number}");
    assert_eq!(kinds(&hit("q-0003")), ["quote"], "case does not matter");
    for q in ["front desk", "SN-7731", "bolt-fd01"] {
        assert!(hit(q).iter().any(|h| h.kind == "asset"), "{q}");
    }
    // A scope without a kind never returns it, even when it matches.
    let none = SearchScope::default();
    assert!(d.search("acme", none, 5).unwrap().is_empty());
    let only_assets = SearchScope { assets: true, ..none };
    assert!(d.search(&number, only_assets, 5).unwrap().is_empty());
    assert_eq!(kinds(&d.search("front", only_assets, 5).unwrap()), ["asset"]);
    let no_clients = SearchScope { clients: false, ..all() };
    assert!(!kinds(&d.search("whitfield", no_clients, 5).unwrap()).contains(&"contact"), "contacts follow clients");
}

#[test]
fn short_wildcard_and_limited_asks() {
    let mut f = fix();
    seed(&mut f);
    let d = &f.d;
    assert!(d.search("a", all(), 5).unwrap().is_empty(), "one character finds nothing");
    assert!(d.search("   ", all(), 5).unwrap().is_empty());
    assert!(d.search("%%", all(), 5).unwrap().is_empty(), "a typed % means itself, not everything");
    assert!(d.search("_c_", all(), 5).unwrap().is_empty());
    assert!(d.search("'; DROP TABLE tickets;--", all(), 5).unwrap().is_empty());
    for i in 0..8 {
        d.add_client(&format!("Zeta {i}"), "").unwrap();
    }
    assert_eq!(d.search("zeta", all(), 3).unwrap().len(), 3, "at most `each` per kind");
}

#[test]
fn a_ticket_number_typed_as_digits_finds_the_ticket() {
    let mut f = fix();
    seed(&mut f);
    let d = &f.d;
    let put = |number: i64, id: Id| d.conn.execute("UPDATE tickets SET number=?1 WHERE id=?2", [number, id]).unwrap();
    put(5, f.t_acme);
    let other: Id = d.conn.query_row("SELECT id FROM tickets WHERE id<>?1 LIMIT 1", [f.t_acme], |r| r.get(0)).unwrap();
    put(4917, other);
    d.add_client("5 Star Dental", "").unwrap();
    let ids = |q: &str| d.search(q, all(), 5).unwrap().into_iter().map(|h| (h.kind, h.id)).collect::<Vec<_>>();
    // One digit: that ticket and nothing else, not every name or number holding the digit.
    assert_eq!(ids("5"), [("ticket".to_string(), f.t_acme)]);
    assert_eq!(ids(" 5 "), [("ticket".to_string(), f.t_acme)]);
    assert!(ids("7").is_empty(), "no ticket 7, although 4917 holds a 7");
    assert_eq!(ids("4917").first(), Some(&("ticket".to_string(), other)), "the exact number comes first");
    assert!(d.search("5", SearchScope { tickets: false, ..all() }, 5).unwrap().is_empty(), "scope still holds");
}

#[test]
fn a_retired_asset_is_not_found() {
    let mut f = fix();
    seed(&mut f);
    f.d.conn.execute("UPDATE assets SET retired=1", []).unwrap();
    assert!(f.d.search("front desk", all(), 5).unwrap().is_empty());
}

#[test]
fn the_menu_choice_is_kept_per_person() {
    let mut f = fix();
    let me = f.tech;
    let other = f.d.add_tech("Robin").unwrap();
    assert!(!f.d.menu_collapsed(me).unwrap(), "expanded until chosen");
    f.d.set_menu_collapsed(me, true, 5).unwrap();
    assert!(f.d.menu_collapsed(me).unwrap());
    assert!(!f.d.menu_collapsed(other).unwrap());
    f.d.set_menu_collapsed(me, false, 6).unwrap();
    assert!(!f.d.menu_collapsed(me).unwrap());
}

#[test]
fn a_layout_69_file_upgrades_with_a_backup_and_keeps_its_theme() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("psa.db");
    {
        let mut c = rusqlite::Connection::open(&path).unwrap();
        let tx = c.transaction().unwrap();
        tx.execute_batch(SCHEMA_V1).unwrap();
        for step in &STEPS[..68] {
            step(&tx).unwrap();
        }
        tx.execute_batch("INSERT INTO techs(id, name, username) VALUES (1, 'Avery', 'avery'); INSERT INTO tech_prefs(tech_id, theme, updated_at) VALUES (1, 'dark', 5); PRAGMA user_version=69;").unwrap();
        tx.commit().unwrap();
    }
    let mut d = Desk::open(&path).unwrap();
    assert!(dir.path().join("psa.db.layout69-backup").exists());
    assert_eq!(d.conn.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), LAYOUT);
    assert_eq!(d.my_theme(1).unwrap().as_deref(), Some("dark"));
    assert!(!d.menu_collapsed(1).unwrap());
    d.set_menu_collapsed(1, true, 9).unwrap();
    drop(d);
    assert!(Desk::open(&path).unwrap().menu_collapsed(1).unwrap());
}
