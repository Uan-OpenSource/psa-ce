//! Invented sample data. Deterministic (fixed generator), so both shells show the
//! same queue. Names use 555 phone numbers and example.com addresses.

use crate::{Desk, NewCharge};
use psa_core::*;
use rusqlite::{params, OptionalExtension};

struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    fn pick<'a, T>(&mut self, xs: &'a [T]) -> &'a T {
        &xs[(self.next() as usize) % xs.len()]
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
}

const COMPANIES: &[&str] = &[
    "Acme Dental", "Brightline Logistics", "Cedar Law Group", "Delta Machine Works", "Evergreen Clinic",
    "Fairview Realty", "Granite Accounting", "Harbor Freight Brokers", "Ironwood Builders", "Juniper Schools",
    "Keystone Insurance", "Lakeside Vet", "Maple Street Bakery", "Northwind Traders", "Oakridge Church",
    "Pinnacle Engineering", "Quarry Supply", "Riverside Pharmacy", "Summit Physical Therapy", "Tidewater Marine",
    "Union Hall Credit", "Valley Orthodontics", "Westgate Auto", "Yellowstone Outfitters", "Zenith Architects",
    "Blue Fern Spa", "Copperleaf Dental", "Driftwood Hotel", "Elm Street Pediatrics", "Foxglove Florist",
    "Golden Gate Movers", "Highland Title", "Indigo Print Shop", "Jasper CPA", "Kingsley Manufacturing",
    "Larkspur Daycare", "Meridian Surveying", "Nightingale Home Care", "Orchard Veterinary", "Prairie Seed Co",
];
const FIRST: &[&str] = &["Alex", "Blair", "Casey", "Dana", "Eli", "Frankie", "Gray", "Harper", "Indy", "Jordan", "Kai", "Lee", "Morgan", "Noor", "Quinn", "Riley", "Sam", "Taylor"];
const LAST: &[&str] = &["Adams", "Brooks", "Chen", "Diaz", "Evans", "Fischer", "Garcia", "Hughes", "Ito", "Jones", "Khan", "Lopez", "Moore", "Nguyen", "Ortiz", "Patel", "Reyes", "Singh"];
const TECHS: &[&str] = &["Avery Tech", "Jamie Tech", "Robin Tech", "Skyler Tech"];
const PROBLEMS: &[&str] = &[
    "Printer offline on front desk", "Outlook keeps asking for password", "New hire laptop setup",
    "VPN drops every few minutes", "Shared drive mapped wrong", "Phone system no dial tone",
    "Wi-Fi slow in back office", "Locked out of account", "Backup job failed overnight",
    "Replace failing hard drive", "Teams camera not detected", "Scanner to email not working",
    "Website contact form not sending", "Firewall firmware update", "Offboard departing employee",
    "QuickBooks cannot open company file", "MFA reset request", "Monitor flickering",
    "Disk space low on server", "Suspicious email reported", "License renewal for Office",
    "Install line-of-business app update", "Patch failed on workstation", "Label printer jams",
];
const NOTES: &[&str] = &[
    "Called the user, reproduced the problem.", "Remoted in and checked the event log.",
    "Waiting on the vendor's reply.", "Rebooted and it came back.", "Asked the client for a good time to call.",
    "Ordered a replacement part.", "Applied the fix and tested with the user.", "Escalated to senior tech.",
];

/// Board and category for each entry of PROBLEMS: (board, category name, subcategory name).
/// Board 1 is Helpdesk (made by the layout-2 step), 2 Projects, 3 Alerts.
const PROBLEM_HOME: &[(i64, &str, &str)] = &[
    (1, "Hardware", "Printer"), (1, "Email", ""), (2, "Onboarding", ""),
    (1, "Network", "VPN"), (1, "Network", ""), (1, "Phones", ""),
    (1, "Network", "Wi-Fi"), (1, "Accounts", ""), (3, "Backup", ""),
    (1, "Hardware", "Laptop"), (1, "Software", ""), (1, "Hardware", "Printer"),
    (1, "Software", ""), (2, "Network projects", ""), (2, "Offboarding", ""),
    (1, "Software", ""), (1, "Accounts", ""), (1, "Hardware", ""),
    (3, "Disk space", ""), (1, "Security", ""), (1, "Software", ""),
    (1, "Software", ""), (3, "Patching", ""), (1, "Hardware", "Printer"),
];

/// An optional tag for each entry of PROBLEMS.
const PROBLEM_TAG: &[Option<&str>] = &[
    Some("printer"), Some("m365"), Some("onboarding"), Some("vpn"), None, Some("phones"),
    Some("wifi"), Some("m365"), Some("backup"), None, None, Some("printer"),
    None, Some("firewall"), Some("offboarding"), None, Some("m365"), None,
    None, Some("security"), Some("m365"), None, Some("patching"), Some("printer"),
];

/// The sample service catalog: name, kind, method, default rate in cents.
const SERVICES: &[(&str, ServiceKind, BillingMethod, Cents, bool)] = &[
    ("Managed workstation", ServiceKind::ManagedServices, BillingMethod::Fixed, 4_500, true),
    ("Managed server", ServiceKind::ManagedServices, BillingMethod::Fixed, 15_000, true),
    ("Remote support", ServiceKind::HourlySupport, BillingMethod::Hourly, 12_500, false),
    ("Onsite support", ServiceKind::HourlySupport, BillingMethod::Hourly, 15_000, false),
    ("Project work", ServiceKind::Project, BillingMethod::Hourly, 14_000, false),
    ("Cloud backup", ServiceKind::Backup, BillingMethod::Fixed, 6_000, true),
    ("Security monitoring", ServiceKind::Security, BillingMethod::Fixed, 8_000, true),
    ("Microsoft 365 Business Standard", ServiceKind::Licences, BillingMethod::PerUnit, 1_250, true),
];

pub(crate) fn seed(d: &mut Desk, n_tickets: usize, now: Ts) -> Result<(), String> {
    if !d.is_empty()? {
        return Err("Sample data goes only into an empty data file.".into());
    }
    let mut g = Lcg(20_261_214);
    let tx = d.conn_mut().transaction().map_err(crate::e)?;
    // The four sample people (#46): usernames from their first names, one starting role each
    // (Avery Admin, Jamie Manager, Robin Technician, Skyler Finance), no password.
    for (i, t) in TECHS.iter().enumerate() {
        let id = i as i64 + 1;
        tx.execute("INSERT INTO techs(id, name, username, created_at) VALUES (?1,?2,?3,?4)", params![id, t, username_from_name(t, id), now]).map_err(crate::e)?;
        tx.execute("INSERT INTO user_roles(user_id, role_id) VALUES (?1,?2)", params![id, id]).map_err(crate::e)?;
    }
    let n_techs = TECHS.len() as i64;
    tx.execute_batch(
        "INSERT INTO boards(id, name, default_priority, default_priority_id, default_tech_id) VALUES (2, 'Projects', 'normal', 2, 2), (3, 'Alerts', 'high', 3, NULL);",
    )
    .map_err(crate::e)?;
    // Projects work office hours: its own SLA policy on the office calendar.
    tx.execute("INSERT INTO sla_policies(id, name, calendar_id) VALUES (2, 'Office hours', 2)", []).map_err(crate::e)?;
    for p in Priority::ALL {
        let t = default_target(p);
        tx.execute(
            "INSERT INTO sla_targets(policy_id, priority_id, response_min, resolution_min) VALUES (2,?1,?2,?3)",
            params![p.builtin_id(), t.response_min, t.resolution_min],
        )
        .map_err(crate::e)?;
    }
    tx.execute("UPDATE boards SET sla_policy_id=2 WHERE id=2", []).map_err(crate::e)?;
    // The service catalog (#13): ids 1..=8 in this order.
    for (name, kind, method, rate, taxable) in SERVICES {
        tx.execute(
            "INSERT INTO services(name, kind, method, rate, taxable) VALUES (?1,?2,?3,?4,?5)",
            params![name, kind.key(), method.key(), rate, taxable],
        )
        .map_err(crate::e)?;
    }
    // Tax regions (#17): ids 1..=3. Labour (the hourly services) is not taxed in the sample.
    tx.execute_batch(
        "INSERT INTO tax_regions(id, name, rate_ppm) VALUES (1, 'New York City', 88750), (2, 'New Jersey', 66250), (3, 'Trinidad and Tobago VAT', 125000);",
    )
    .map_err(crate::e)?;
    // Our company record (#18).
    tx.execute(
        "UPDATE company SET name=?1, address=?2, phone=?3, email=?4, tax_number=?5, payment_instructions=?6, terms_days=30 WHERE id=1",
        params![
            "Example IT Services LLC",
            "100 Example Street, Suite 5\nNew York, NY 10001",
            "555-0100",
            "billing@example.com",
            "EIN 00-0000000",
            "Pay by ACH to Example Bank, routing 000000000, account 0000000000, or by check to the address above. Put the invoice number on your payment."
        ],
    )
    .map_err(crate::e)?;
    // Categories named in PROBLEM_HOME, made once each; the id of each (board, cat, sub).
    let mut cat_ids: Vec<Option<i64>> = vec![];
    for (board, cat, sub) in PROBLEM_HOME {
        let find = |name: &str, parent: Option<i64>| -> rusqlite::Result<Option<i64>> {
            tx.query_row(
                "SELECT id FROM categories WHERE board_id=?1 AND COALESCE(parent_id,0)=COALESCE(?2,0) AND name=?3",
                params![board, parent, name],
                |r| r.get(0),
            )
            .optional()
        };
        let top = match find(cat, None).map_err(crate::e)? {
            Some(id) => id,
            None => {
                tx.execute("INSERT INTO categories(board_id, name) VALUES (?1,?2)", params![board, cat]).map_err(crate::e)?;
                tx.last_insert_rowid()
            }
        };
        let id = if sub.is_empty() {
            top
        } else {
            match find(sub, Some(top)).map_err(crate::e)? {
                Some(id) => id,
                None => {
                    tx.execute("INSERT INTO categories(board_id, parent_id, name) VALUES (?1,?2,?3)", params![board, top, sub]).map_err(crate::e)?;
                    tx.last_insert_rowid()
                }
            }
        };
        cat_ids.push(Some(id));
    }
    let mut contacts_by_client: Vec<Vec<i64>> = vec![];
    for (i, c) in COMPANIES.iter().enumerate() {
        tx.execute(
            "INSERT INTO clients(name, phone) VALUES (?1, ?2)",
            params![c, format!("555-01{:02}", i)],
        )
        .map_err(crate::e)?;
        let cid = tx.last_insert_rowid();
        let mut ids = vec![];
        for _ in 0..(2 + g.below(5)) {
            let f = g.pick(FIRST);
            let l = g.pick(LAST);
            let domain: String = c.to_lowercase().chars().filter(|x| x.is_ascii_alphanumeric()).collect();
            tx.execute(
                "INSERT INTO contacts(client_id, name, email, phone) VALUES (?1,?2,?3,?4)",
                params![cid, format!("{f} {l}"), format!("{}.{}@{domain}.example.com", f.to_lowercase(), l.to_lowercase()), format!("555-02{:02}", g.below(100))],
            )
            .map_err(crate::e)?;
            ids.push(tx.last_insert_rowid());
        }
        contacts_by_client.push(ids);
    }
    seed_contracts(&tx, now)?;
    // Billing schedules (#16): most clients monthly on the 1st; every tenth from the fourth
    // quarterly from January; every tenth from the eighth monthly on the 15th.
    tx.execute("UPDATE clients SET billing_frequency='quarterly' WHERE id % 10 = 4", []).map_err(crate::e)?;
    tx.execute("UPDATE clients SET billing_day=15 WHERE id % 10 = 8", []).map_err(crate::e)?;
    // Tax regions: mostly New York City, every fifth New Jersey, two in Trinidad, one none.
    tx.execute("UPDATE clients SET tax_region_id = CASE WHEN id IN (10, 30) THEN 3 WHEN id = 20 THEN NULL WHEN id % 5 = 2 THEN 2 ELSE 1 END", []).map_err(crate::e)?;
    // Locations and notes (#22): a main office each, a second site for every fourth client,
    // notes for every third.
    tx.execute_batch(
        "INSERT INTO client_locations(client_id, name, address)
           SELECT id, 'Main office', (100 + id) || ' Example Avenue' || char(10) || 'New York, NY 100' || printf('%02d', id % 50) FROM clients;
         INSERT INTO client_locations(client_id, name, address)
           SELECT id, 'Warehouse', (20 + id) || ' Industrial Road' || char(10) || 'Newark, NJ 071' || printf('%02d', id % 50) FROM clients WHERE id % 4 = 0;
         UPDATE clients SET notes = 'Server room key with reception. Ask for the office manager before any onsite visit.' WHERE id % 3 = 0;",
    )
    .map_err(crate::e)?;
    // Tickets spread over the last ~2 years, newest busiest; most old ones closed.
    let span = 730 * 86_400;
    for i in 0..n_tickets {
        let frac = (i as f64 + 1.0) / n_tickets as f64;
        let created = now - span + (frac.powf(0.6) * span as f64) as i64 - g.below(3600) as i64;
        let created = created.min(now - 60);
        let ci = g.below(COMPANIES.len() as u64) as usize;
        let client_id = ci as i64 + 1;
        let contact_id = *g.pick(&contacts_by_client[ci]);
        let age_days = (now - created) / 86_400;
        // Older than three weeks: resolved or closed (#65: nothing open for hundreds of days in the
        // sample; the generator is still called the same way so the rest of the data stays).
        let status = if age_days > 20 {
            if g.below(50) == 0 { Status::Resolved } else if g.below(4) == 0 { Status::Resolved } else { Status::Closed }
        } else {
            *g.pick(&[Status::New, Status::Open, Status::Open, Status::WaitingOnClient, Status::WaitingOnVendor, Status::Resolved, Status::Closed])
        };
        let priority = *g.pick(&[Priority::Low, Priority::Normal, Priority::Normal, Priority::Normal, Priority::High, Priority::Urgent]);
        let assignee = if status == Status::New && g.below(2) == 0 { None } else { Some(1 + g.below(n_techs as u64) as i64) };
        let first_resp = if status == Status::New { None } else { Some(created + 60 * (5 + g.below(240) as i64)) };
        let updated = (created + 60 * g.below(60 * 24 * 3) as i64).min(now);
        let pi = g.below(PROBLEMS.len() as u64) as usize;
        tx.execute(
            "INSERT INTO tickets(number, client_id, contact_id, title, status, priority, prio_rank, assignee_id, created_at, updated_at, first_response_at, board_id, category_id, status_id, priority_id)
             VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",
            params![i as i64 + 1, client_id, contact_id, PROBLEMS[pi], status.key(), priority.key(), priority.rank() - 4, assignee, created, updated, first_resp, PROBLEM_HOME[pi].0, cat_ids[pi], status.builtin_id(), priority.builtin_id()],
        )
        .map_err(crate::e)?;
        let tid = tx.last_insert_rowid();
        // Tags and due dates from the ticket's place in the list, so the generator's sequence stays.
        if let Some(tag) = PROBLEM_TAG[pi] {
            tx.execute("INSERT INTO ticket_tags(ticket_id, tag) VALUES (?1,?2)", params![tid, tag]).map_err(crate::e)?;
        }
        if ci < 4 {
            tx.execute("INSERT INTO ticket_tags(ticket_id, tag) VALUES (?1,'vip')", [tid]).map_err(crate::e)?;
        }
        if status.is_active() && i % 5 == 0 {
            let due = created + 86_400 * (1 + (i as i64 % 9));
            tx.execute("UPDATE tickets SET due_at=?2 WHERE id=?1", params![tid, due]).map_err(crate::e)?;
        }
        tx.execute(
            "INSERT INTO notes(ticket_id, author_id, body, internal, at) VALUES (?1, NULL, ?2, 0, ?3)",
            params![tid, "Reported by the client.", created],
        )
        .map_err(crate::e)?;
        if status != Status::New {
            let by = assignee.unwrap_or(1);
            let at = first_resp.unwrap_or(created + 600).min(now);
            tx.execute(
                "INSERT INTO status_changes(ticket_id, by_id, from_status, to_status, at) VALUES (?1,?2,'new','open',?3)",
                params![tid, by, at],
            )
            .map_err(crate::e)?;
            if status != Status::Open {
                tx.execute(
                    "INSERT INTO status_changes(ticket_id, by_id, from_status, to_status, at) VALUES (?1,?2,'open',?3,?4)",
                    params![tid, by, status.key(), updated.max(at)],
                )
                .map_err(crate::e)?;
            }
            for k in 0..(1 + g.below(3)) {
                let at = (at + 60 * (10 + k as i64 * 45)).min(now);
                tx.execute(
                    "INSERT INTO notes(ticket_id, author_id, body, internal, at) VALUES (?1,?2,?3,?4,?5)",
                    params![tid, by, g.pick(NOTES), g.below(3) == 0, at],
                )
                .map_err(crate::e)?;
                let mins = 5 + g.below(85) as i64;
                let billable = g.below(5) != 0;
                // Billable time is remote, onsite or project work; the rest admin or travel.
                let work_type = if billable { 1 + tid % 3 } else { 4 + tid % 2 };
                tx.execute(
                    "INSERT INTO time_entries(ticket_id, tech_id, started_at, ended_at, billable, note, work_type_id) VALUES (?1,?2,?3,?4,?5,'',?6)",
                    params![tid, by, at, at + mins * 60, billable, work_type],
                )
                .map_err(crate::e)?;
            }
        }
    }
    tx.execute_batch(crate::DERIVE_REPLY).map_err(crate::e)?;
    tx.execute_batch(crate::BACKFILL_REPLY_HISTORY).map_err(crate::e)?;
    crate::recompute_sla(&tx, None).map_err(crate::e)?;
    tx.commit().map_err(crate::e)?;
    seed_invoices(d, now)?;
    seed_credits(d, now)?;
    seed_terms(d)?;
    seed_checklists(d)?;
    seed_recurring_tickets(d)?;
    seed_links(d, now)?;
    seed_teams(d, now)?;
    seed_time_rules(d)?;
    seed_cost_rates(d)?;
    seed_long_timer(d, now)?;
    seed_charges(d, now)?;
    seed_products(d)?;
    seed_renewals(d, now)?;
    seed_board_managers(d)?;
    seed_canned(d)?;
    seed_mail(d, now)?;
    seed_recurring(d, now)?;
    seed_prepaid(d, now)?;
    seed_timesheets(d, now)?;
    seed_assets(d, now)?;
    seed_interactions(d, now)?;
    seed_nodes(d, now)?;
    seed_quotes(d, now)?;
    seed_schedule(d, now)?;
    seed_projects(d, now)?;
    seed_surveys(d, now)?;
    crate::automation::seed_rules(d, now)?;
    // The sample's own history is not news to its watchers: the first beat starts from here (#79).
    d.conn.execute("UPDATE watch_cursor SET note_id=(SELECT COALESCE(MAX(id),0) FROM notes), change_id=(SELECT COALESCE(MAX(id),0) FROM status_changes), assign_id=(SELECT COALESCE(MAX(id),0) FROM ticket_assignment_log)", []).map_err(crate::e)?;
    Ok(())
}

/// Per-node billing (#67): Orchard Veterinary (no other contract) is billed per node from its
/// assets on a "Managed nodes" contract with a rate card (PC and laptop $45, server $150,
/// virtual server $90, firewall $35, switch $20, access point $10; the printer has no rate).
/// Its devices come from Level; last month's snapshot was taken before a new PC arrived and an
/// old laptop was retired, so this month shows a change since last month.
fn seed_nodes(d: &mut Desk, now: Ts) -> Result<(), String> {
    let client: Option<Id> = d.conn.query_row("SELECT id FROM clients WHERE name='Orchard Veterinary'", [], |r| r.get(0)).optional().map_err(crate::e)?;
    let Some(client) = client else { return Ok(()) };
    let today = d.today(now)?;
    let service = d.add_service(&Service { id: 0, name: "Managed nodes".into(), kind: ServiceKind::ManagedServices, method: BillingMethod::PerNode, rate: 0, taxable: true, retired: false })?;
    let type_of = |d: &Desk, n: &str| -> Result<Id, String> { d.asset_types()?.into_iter().find(|t| t.name == n).map(|t| t.id).ok_or(format!("no type {n}")) };
    let mut rates = vec![];
    for (n, r) in [("PC", 4_500), ("Laptop", 4_500), ("Server", 15_000), ("Virtual server", 9_000), ("Firewall", 3_500), ("Switch", 2_000), ("Access point", 1_000)] {
        rates.push(NodeRate { type_id: type_of(d, n)?, rate: r });
    }
    let start = add_months(clamped_date(today.year(), today.month(), 1), -3);
    let line = ContractLine { id: 0, service_id: service, kind: LineKind::Fixed, description: "Managed nodes".into(), rate: 0, quantity: 1, work_type_id: None, nodes: NodeCard { rates, checked_in_only: false } };
    let k = d.add_contract(&Contract { id: 0, client_id: client, name: "Managed nodes".into(), start_on: date_text(start), end_on: None, currency: String::new(), lines: vec![line] }, now)?;
    let line = d.contract(k)?.lines[0].clone();
    let seen = Some(now - 3_600);
    let add = |d: &mut Desk, id: &str, kind: &str, name: &str| -> Result<Id, String> { Ok(d.import_asset(LEVEL_SOURCE, id, client, kind, name, &format!("OV{}", id.to_uppercase()), seen, now - 40 * 86_400)?.0) };
    for n in 1..=4 {
        add(d, &format!("ov-pc-{n}"), "workstation", &format!("OV-PC-0{n}"))?;
    }
    add(d, "ov-lt-1", "laptop", "OV-LT-01")?;
    let old_laptop = add(d, "ov-lt-2", "laptop", "OV-LT-02")?;
    add(d, "ov-srv-1", "server", "OV-SRV-01")?;
    add(d, "ov-hv-1", "virtual_machine", "OV-HV-01")?;
    for (t, name) in [("Firewall", "OV-FW-01"), ("Switch", "OV-SW-01"), ("Switch", "OV-SW-02"), ("Access point", "OV-AP-01"), ("Printer", "Reception printer")] {
        d.save_asset(&AssetInput { client_id: client, type_id: type_of(d, t)?, name: name.into(), ..Default::default() }, now - 40 * 86_400)?;
    }
    // Last month's count, then a new PC and the old laptop retired since.
    let last = period_containing(&d.billing_schedule(client)?, add_months(today, -1)).start;
    d.take_node_snapshot(client, last, &line, now - 20 * 86_400)?;
    add(d, "ov-pc-5", "workstation", "OV-PC-05")?;
    d.set_asset_retired(old_laptop, true, now - 5 * 86_400)?;
    Ok(())
}

/// Interactions (#38): calls, an email and a meeting with the first clients that have open
/// tickets, one call against a ticket with its contact.
fn seed_interactions(d: &mut Desk, now: Ts) -> Result<(), String> {
    use InteractionDirection::*;
    use InteractionKind::*;
    let clients: Vec<Id> = d.list_clients("")?.into_iter().filter(|c| c.open_tickets > 0).take(4).map(|c| c.id).collect();
    for (k, cid) in clients.iter().enumerate() {
        let contact: Option<Id> = d.conn.query_row("SELECT id FROM contacts WHERE client_id=?1 ORDER BY id LIMIT 1", [cid], |r| r.get(0)).optional().map_err(crate::e)?;
        let ticket: Option<(Id, Option<Id>)> = d
            .conn
            .query_row("SELECT id, contact_id FROM tickets WHERE client_id=?1 AND status NOT IN ('resolved','closed') ORDER BY number LIMIT 1", [cid], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()
            .map_err(crate::e)?;
        let at = |h: i64| Some(now - (k as i64 * 3 + 1) * 86_400 - h * 3600);
        let base = |kind, direction, subject: &str, details: &str, at, minutes| InteractionInput { client_id: *cid, contact_id: contact, ticket_id: None, kind, direction, subject: subject.into(), details: details.into(), at, minutes };
        d.log_interaction(&base(Call, Some(Inbound), "Asked about adding two new starters next month", "Wants laptops ordered by the 20th. Sending a quote.", at(5), Some(9)), Some(2), now)?;
        d.log_interaction(&base(Email, Some(Outbound), "Quote for two laptops sent", "", at(3), None), Some(2), now)?;
        if k == 0 {
            d.log_interaction(&base(Meeting, None, "Quarterly review", "Backups, patching and the firewall renewal. Next review in March.", at(30), Some(45)), Some(1), now)?;
            if let Some((t, tc)) = ticket {
                d.log_interaction(&InteractionInput { ticket_id: Some(t), contact_id: tc.or(contact), ..base(Call, Some(Outbound), "Called back about this ticket", "Walked them through a restart; will check tomorrow.", at(1), Some(6)) }, Some(3), now)?;
            }
        }
    }
    Ok(())
}

/// Assets (#37): workstations (with a Level-style outside id), a server, a firewall and a
/// printer for the first clients; one warranty expired, one ending within the month; the first
/// client's server and a workstation linked to its first open ticket.
fn seed_assets(d: &mut Desk, now: Ts) -> Result<(), String> {
    let today = d.today(now)?;
    let day = |days: i64| date_text(today + DateSpan::days(days));
    let clients: Vec<(Id, String)> = d.list_clients("")?.into_iter().filter(|c| c.open_tickets > 0).take(6).map(|c| (c.id, c.name)).collect();
    let mut first: Vec<Id> = vec![];
    for (k, (cid, name)) in clients.iter().enumerate() {
        let tag: String = name.split_whitespace().filter_map(|w| w.chars().next()).collect::<String>().to_uppercase();
        for n in 1..=2 {
            let input = AssetInput {
                client_id: *cid,
                type_id: 1,
                name: format!("{tag}-WS-{n:02}"),
                serial: format!("5CG{:04}{n}X", 1200 + k * 7),
                warranty_end: day(match (k, n) { (0, 1) => -40, (1, 1) => 20, _ => 400 + (k as i64) * 30 }),
                external_source: "level".into(),
                external_id: format!("dev-{:03}-{n}", cid),
                values: vec![("Operating system".into(), "Windows 11 Pro".into()), ("Processor".into(), "Intel Core i5".into()), ("Memory GB".into(), if n == 1 { "16".into() } else { "8".into() })],
                ..Default::default()
            };
            let id = d.save_asset(&input, now)?;
            if k == 0 && n == 1 {
                first.push(id);
            }
        }
        if k == 0 {
            let server = d.save_asset(&AssetInput { client_id: *cid, type_id: 2, name: format!("{tag}-SRV-01"), serial: "CZJ2140ABC".into(), warranty_end: day(700), values: vec![("Operating system".into(), "Windows Server 2022".into()), ("Role".into(), "File and print".into())], ..Default::default() }, now)?;
            first.push(server);
            d.save_asset(&AssetInput { client_id: *cid, type_id: 3, name: format!("{tag}-FW-01"), serial: "FGT60F0000123".into(), values: vec![("Firmware".into(), "7.4.3".into()), ("Management IP".into(), "192.168.1.1".into())], ..Default::default() }, now)?;
            d.save_asset(&AssetInput { client_id: *cid, type_id: 4, name: "Front desk printer".into(), serial: "VNB3K12345".into(), notes: "Toner in the supply closet.".into(), ..Default::default() }, now)?;
        }
    }
    if let Some((cid, _)) = clients.first() {
        let t: Option<Id> = d.conn.query_row("SELECT id FROM tickets WHERE client_id=?1 AND status NOT IN ('resolved','closed') ORDER BY number LIMIT 1", [cid], |r| r.get(0)).optional().map_err(crate::e)?;
        if let Some(t) = t {
            for a in first {
                d.link_asset(t, a, Some(3), now)?;
            }
        }
    }
    Ok(())
}

/// Timesheets (#29): Robin Technician submitted last week's, waiting for approval; Jamie
/// Manager's from two weeks ago is approved.
fn seed_timesheets(d: &mut Desk, now: Ts) -> Result<(), String> {
    let today = d.today(now)?;
    let last = today - DateSpan::days(7);
    // Robin's week: a few hours each working day on the newest tickets.
    let tz = d.billing_zone()?;
    let monday = sheet_period(d.timesheet_kind()?, last).start;
    let tickets: Vec<Id> = {
        let mut st = d.conn.prepare("SELECT id FROM tickets ORDER BY id DESC LIMIT 5").map_err(crate::e)?;
        let v = st.query_map([], |r| r.get(0)).map_err(crate::e)?.collect::<Result<Vec<_>, _>>().map_err(crate::e)?;
        v
    };
    for (i, t) in tickets.iter().enumerate() {
        let start = day_start(&tz, monday + DateSpan::days(i as i64)) + 9 * 3600 + (i as i64) * 1800;
        let mins = [150, 95, 210, 60, 125][i % 5];
        d.conn
            .execute(
                "INSERT INTO time_entries(ticket_id, tech_id, started_at, ended_at, billable, note, work_type_id) VALUES (?1,3,?2,?3,?4,'',1)",
                params![t, start, start + mins * 60, i != 3],
            )
            .map_err(crate::e)?;
    }
    if let Err(why) = d.submit_timesheet(3, last, now - 2 * 86_400) { eprintln!("sample timesheet: {why}"); }
    if d.submit_timesheet(2, today - DateSpan::days(14), now - 9 * 86_400).is_ok() {
        let id = d.timesheet_for(2, today - DateSpan::days(14), now)?.summary.id;
        d.decide_timesheet(id, SheetState::Approved, 1, "", now - 8 * 86_400)?;
    }
    Ok(())
}

/// A prepaid-hours client (#32): a 10-hour block sold two months ago, a 5-hour top-up last
/// month, and contract labour drawn from it each month, so the statement has rows and the
/// balance shows on its tickets.
fn seed_prepaid(d: &mut Desk, now: Ts) -> Result<(), String> {
    let block: Option<Id> = d.conn.query_row("SELECT id FROM charge_items WHERE category='prepay_hours' ORDER BY id LIMIT 1", [], |r| r.get(0)).optional().map_err(crate::e)?;
    let labour: Option<Id> = d.conn.query_row("SELECT id FROM charge_items WHERE draws_prepaid=1 ORDER BY id LIMIT 1", [], |r| r.get(0)).optional().map_err(crate::e)?;
    let (Some(block), Some(labour)) = (block, labour) else { return Ok(()) };
    let client: Option<Id> = d
        .conn
        .query_row("SELECT c.id FROM clients c WHERE (SELECT COUNT(*) FROM tickets t WHERE t.client_id=c.id) >= 3 AND c.id NOT IN (SELECT client_id FROM recurring_plans) ORDER BY c.id LIMIT 1 OFFSET 2", [], |r| r.get(0))
        .optional()
        .map_err(crate::e)?;
    let Some(client) = client else { return Ok(()) };
    let tickets: Vec<Id> = {
        let mut st = d.conn.prepare("SELECT id FROM tickets WHERE client_id=?1 ORDER BY id LIMIT 3").map_err(crate::e)?;
        let v = st.query_map([client], |r| r.get(0)).map_err(crate::e)?.collect::<Result<Vec<_>, _>>().map_err(crate::e)?;
        v
    };
    const DAY: Ts = 86_400;
    d.add_charge(&NewCharge { client_id: Some(client), item_id: block, quantity: Some(600), description: "Prepaid hours (10-hour block)".into(), ..Default::default() }, Some(1), now - 62 * DAY)?;
    d.add_charge(&NewCharge { ticket_id: Some(tickets[0]), item_id: labour, quantity: Some(150), ..Default::default() }, Some(1), now - 50 * DAY)?;
    d.add_charge(&NewCharge { client_id: Some(client), item_id: block, quantity: Some(300), description: "Prepaid hours top-up".into(), top_up: true, ..Default::default() }, None, now - 31 * DAY)?;
    d.add_charge(&NewCharge { ticket_id: Some(tickets[1]), item_id: labour, quantity: Some(240), ..Default::default() }, Some(1), now - 20 * DAY)?;
    d.add_charge(&NewCharge { ticket_id: Some(tickets[2]), item_id: labour, quantity: Some(75), ..Default::default() }, Some(1), now - 2 * DAY)?;
    Ok(())
}

/// A recurring invoice plan (#52) for a client with a contract (not one the screen checks bill by
/// hand), started three periods
/// back: its runs link the invoices already there and make the ones missing, so the history
/// shows paid and unpaid runs. No email (nothing in the sample is ever sent).
fn seed_recurring(d: &mut Desk, now: Ts) -> Result<(), String> {
    let client: Option<Id> = d
        .conn
        .query_row("SELECT client_id FROM contracts c WHERE EXISTS (SELECT 1 FROM invoices i WHERE i.client_id=c.client_id AND i.state='finalized') AND client_id NOT IN (SELECT id FROM clients WHERE billing_frequency <> 'monthly' OR name IN ('Acme Dental','Cedar Law Group','Brightline Logistics','Indigo Print Shop') OR name LIKE 'Harbo%') ORDER BY client_id LIMIT 1", [], |r| r.get(0))
        .optional()
        .map_err(crate::e)?;
    let Some(client) = client else { return Ok(()) };
    let schedule = d.billing_schedule(client)?;
    let mut p = period_containing(&schedule, d.today(now)?);
    for _ in 0..2 {
        p = period_containing(&schedule, p.start.pred_opt().expect("a day before"));
    }
    let plan = RecurringPlan { enabled: true, apply_credit: false, ..RecurringPlan::new(client, &date_text(p.start)) };
    d.save_recurring_plan(&plan)?;
    d.run_recurring_due(now)?;
    Ok(())
}

/// Outgoing email (#56): the settings point at a mail server that does not exist (nothing is
/// ever sent from sample data) and the send log holds a few past emails to example.com people.
fn seed_mail(d: &mut Desk, now: Ts) -> Result<(), String> {
    d.conn
        .execute(
            "UPDATE mail_settings SET host='smtp.example.com', port=587, security='starttls', from_address='billing@example.com', from_name='Example IT Services' WHERE id=1",
            [],
        )
        .map_err(crate::e)?;
    let invoices: Vec<(Id, String, String)> = {
        let mut st = d
            .conn
            .prepare("SELECT i.id, i.number, c.name FROM invoices i JOIN clients c ON c.id=i.client_id WHERE i.state='finalized' ORDER BY i.id DESC LIMIT 6")
            .map_err(crate::e)?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(crate::e)?.collect::<Result<Vec<_>, _>>().map_err(crate::e)?;
        v
    };
    for (k, (id, number, client)) in invoices.iter().enumerate() {
        let to = format!("accounts@{}.example.com", client.split_whitespace().next().unwrap_or("client").to_lowercase());
        let at = now - (k as i64 + 1) * 86_400;
        let (state, err, sent) = if k == 3 { ("failed", "The mail server refused the address: mailbox unavailable.", None) } else { ("sent", "", Some(at + 5)) };
        d.conn
            .execute(
                "INSERT INTO mail_log(kind, to_address, subject, body, invoice_id, state, attempts, error, created_at, sent_at) VALUES ('invoice',?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![to, format!("Invoice {number} from Example IT Services"), format!("Please find invoice {number} attached."), id, state, if k == 3 { 4 } else { 1 }, err, at, sent],
            )
            .map_err(crate::e)?;
    }
    Ok(())
}

/// Canned responses (#49).
fn seed_canned(d: &mut Desk) -> Result<(), String> {
    for (name, body) in [
        ("Rebooted", "We restarted the machine and the problem is gone. Let us know if it comes back."),
        ("Need a time", "We need a few minutes on the machine. When is a good time today or tomorrow?"),
        ("Parts ordered", "We have ordered the part. We will be in touch as soon as it arrives."),
        ("Please confirm", "We believe this is fixed. Please confirm it works for you and we will close the ticket."),
        ("Remote session", "We connected remotely, made the change and closed the session."),
    ] {
        d.add_canned_response(&CannedResponse { id: 0, name: name.into(), body: body.into(), retired: false })?;
    }
    Ok(())
}

/// Sample charge items and charges (#50): Syncro's four labour and trip items plus a prepaid-hours
/// block and a part. On tickets from the last 45 days (by ticket id, no generator so the rest of
/// the sample stays the same): every fourth ticket's first uncharged time is charged (Rush labor
/// on every third of those, else Labor), every ninth gets a trip charge, every 25th a trip charge
/// at no charge. The rest of the uncharged time is left for the warning to find.
fn seed_charges(d: &mut Desk, now: Ts) -> Result<(), String> {
    let mk = |name: &str, category: ChargeCategory, unit: ChargeUnit, cost: Cents, price: Cents, covers: bool, prepaid: bool, taxable: bool| ChargeItem {
        id: 0,
        name: name.into(),
        category,
        unit,
        cost,
        price,
        taxable,
        contract_covers: covers,
        draws_prepaid: prepaid,
        retired: false,
    };
    let labor = d.add_charge_item(&mk("Labor", ChargeCategory::Labor, ChargeUnit::Hour, 4_500, 12_500, true, false, false))?;
    let rush = d.add_charge_item(&mk("Rush labor", ChargeCategory::Labor, ChargeUnit::Hour, 4_500, 18_750, false, false, false))?;
    d.add_charge_item(&mk("Contract labor", ChargeCategory::Labor, ChargeUnit::Hour, 4_500, 12_500, true, true, false))?;
    let trip = d.add_charge_item(&mk("Trip charge", ChargeCategory::Other, ChargeUnit::Each, 2_000, 8_500, false, false, true))?;
    d.add_charge_item(&mk("Prepaid hours", ChargeCategory::PrepayHours, ChargeUnit::Hour, 4_500, 11_500, false, false, false))?;
    d.add_charge_item(&mk("USB-C dock", ChargeCategory::Hardware, ChargeUnit::Each, 12_000, 18_900, false, false, true))?;
    let recent: Vec<(Id, Option<Id>)> = {
        let mut st = d.conn.prepare("SELECT id, assignee_id FROM tickets WHERE created_at >= ?1 AND status <> 'new' ORDER BY id").map_err(crate::e)?;
        let v = st.query_map([now - 45 * 86_400], |r| Ok((r.get(0)?, r.get(1)?))).map_err(crate::e)?.collect::<Result<Vec<_>, _>>().map_err(crate::e)?;
        v
    };
    let uncharged = d.uncharged_time(now)?;
    for (k, (tid, by)) in recent.iter().enumerate() {
        let by = by.or(Some(1));
        if k % 4 == 0 {
            if let Some((entry, _)) = uncharged.get(tid).and_then(|v| v.first()) {
                let item = if k % 12 == 0 { rush } else { labor };
                d.add_charge(&NewCharge { ticket_id: Some(*tid), item_id: item, time_entry_id: Some(*entry), ..Default::default() }, by, now)?;
            }
        }
        if k % 9 == 0 {
            d.add_charge(&NewCharge { ticket_id: Some(*tid), item_id: trip, quantity: Some(1), ..Default::default() }, by, now)?;
        }
        if k % 25 == 0 {
            d.add_charge(&NewCharge { ticket_id: Some(*tid), item_id: trip, quantity: Some(1), no_charge: true, description: "Trip charge (waived)".into(), ..Default::default() }, by, now)?;
        }
    }
    Ok(())
}

/// Sample invoices (#19): each contract client's periods that two and one months ago fell in
/// are invoiced and finalized (dated the day after the period, or today if that is later);
/// every third client also has a draft for the current period.
fn seed_invoices(d: &mut Desk, now: Ts) -> Result<(), String> {
    let today = d.today(now)?;
    for back in [2, 1] {
        let rep = d.generate_invoices(add_months(today, -back), now)?;
        for id in rep.made {
            let end = parse_date(&d.invoice(id)?.period_end)?;
            let issued = end.succ_opt().unwrap_or(end).min(today);
            d.finalize_invoice_on(id, issued, None, now)?;
        }
    }
    let clients: Vec<Id> = d.contracts(None)?.iter().map(|c| c.client_id).filter(|c| c % 3 == 0).collect::<std::collections::BTreeSet<_>>().into_iter().collect();
    for c in clients {
        match d.generate_invoice(c, today, now) {
            Ok(_) => {}
            Err(m) if m.contains("already has") || m.starts_with("Nothing") => {}
            Err(m) => return Err(m),
        }
    }
    // Payments (#21): by invoice id, one in five unpaid, one in five half paid, the rest paid
    // in full; received ten days after the invoice date (or today if that is sooner).
    let methods = [PaymentMethod::Ach, PaymentMethod::Check, PaymentMethod::Ach, PaymentMethod::Card];
    let mut fin = d.invoices(None, Some(InvoiceState::Finalized))?;
    fin.sort_by_key(|i| i.id);
    for i in fin {
        let amount = match i.id % 5 {
            0 => continue,
            1 => i.total / 2,
            _ => i.total,
        };
        let issued = parse_date(i.issued_on.as_deref().unwrap_or_default())?;
        let on = due_date(issued, 10).min(today);
        let m = methods[(i.id % 4) as usize];
        let reference = if m == PaymentMethod::Check { format!("Check {}", 1000 + i.id) } else { String::new() };
        if amount > 0 {
            d.record_payment(i.id, on, amount, m, &reference, now)?;
        }
    }
    Ok(())
}

/// Checklists and ticket templates (#54): three checklists and two templates; the patching
/// checklist goes on the monthly patching schedule.
fn seed_checklists(d: &mut Desk) -> Result<(), String> {
    let lists = [
        ("New user setup", "Create the account and mailbox\nAssign licences\nAdd to groups and shared drives\nSet up MFA\nSend the welcome email"),
        ("Workstation setup", "Image or reset the computer\nJoin the domain\nInstall the standard apps\nMap printers\nCheck backups and antivirus"),
        ("Server patching", "Check last night's backup\nSnapshot the server\nInstall updates\nReboot\nCheck services and event log"),
    ];
    let mut ids = vec![];
    for (name, items) in lists {
        ids.push(d.save_checklist_template(&ChecklistTemplate { id: 0, name: name.into(), items: checklist_items(items), retired: false })?);
    }
    let board = d.boards()?.first().map(|b| b.id);
    d.save_ticket_template(&TicketTemplate {
        id: 0,
        name: "New starter".into(),
        title: "New starter: ".into(),
        description: "Name, start date, job title, manager, and which computer they will use.".into(),
        board_id: board,
        category_id: None,
        priority_id: Some(Priority::Normal.builtin_id()),
        checklist_ids: vec![ids[0], ids[1]],
        retired: false,
    })?;
    d.save_ticket_template(&TicketTemplate {
        id: 0,
        name: "Server patching".into(),
        title: "Server patching".into(),
        description: "Patch the servers after hours.".into(),
        board_id: board,
        category_id: None,
        priority_id: None,
        checklist_ids: vec![ids[2]],
        retired: false,
    })?;
    Ok(())
}

/// Products (#33): a leased firewall and two access points billed monthly on one client's
/// contract (its next invoice bills them).
fn seed_products(d: &mut Desk) -> Result<(), String> {
    let mk = |name: &str, cost: Cents, price: Cents| ChargeItem { id: 0, name: name.into(), category: ChargeCategory::Hardware, unit: ChargeUnit::Each, cost, price, taxable: true, contract_covers: false, draws_prepaid: false, retired: false };
    let fw = d.add_charge_item(&mk("Firewall lease", 2_500, 4_500))?;
    let ap = d.add_charge_item(&mk("Wi-Fi access point lease", 900, 1_500))?;
    let Some(k) = d.contracts(Some(5))?.into_iter().next() else { return Ok(()) };
    d.set_contract_products(k.id, &[
        ContractProduct { id: 0, item_id: fw, description: String::new(), quantity: 1, price: 4_500, unit_cost: 0 },
        ContractProduct { id: 0, item_id: ap, description: "Access points (leased)".into(), quantity: 2, price: 1_500, unit_cost: 0 },
    ])
}

/// Renewals (#35): two contracts renew automatically in about two months (more than 30 days, so
/// no renewal ticket opens as the sample starts); the rest end on their end date (none have one).
fn seed_renewals(d: &mut Desk, _now: Ts) -> Result<(), String> {
    for (client, notice) in [(9, 30), (17, 45)] {
        if let Some(k) = d.contracts(Some(client))?.into_iter().next() {
            d.set_renewal_terms(k.id, &RenewalTerms { kind: RenewalKind::Auto, term_months: 5, notice_days: notice })?;
        }
    }
    Ok(())
}

/// SLA escalations (#30, #62): Jamie Manager manages the small Projects board, so the sample has a
/// handful of escalations, not hundreds. Nobody in the sample has an email address and the board
/// has no escalation email, so the sample never emails; the server's beat escalates to Jamie.
fn seed_board_managers(d: &mut Desk) -> Result<(), String> {
    d.set_board_manager(&BoardManager { board_id: 2, manager_id: Some(2), email: String::new() })
}

/// Active timers (#60): Skyler left a timer running on an active ticket since this morning
/// (9 h 12 m), so the long-timer flag shows.
fn seed_long_timer(d: &mut Desk, now: Ts) -> Result<(), String> {
    let Some(tech) = d.techs()?.into_iter().find(|t| t.name == "Skyler Tech") else { return Ok(()) };
    let ticket: Option<Id> = d.conn.query_row("SELECT id FROM tickets WHERE status NOT IN ('resolved','closed') ORDER BY number LIMIT 1", [], |r| r.get(0)).ok();
    let Some(ticket) = ticket else { return Ok(()) };
    d.conn
        .execute("INSERT INTO time_entries(ticket_id, tech_id, started_at, billable, note, work_type_id) VALUES (?1,?2,?3,1,'',1)", params![ticket, tech.id, now - (9 * 60 + 12) * 60])
        .map_err(crate::e)?;
    Ok(())
}

/// Linked tickets (#55): the newest active ticket is the parent of its client's two newest other
/// tickets (an office move split into jobs). The closing rule stays off.
fn seed_links(d: &mut Desk, now: Ts) -> Result<(), String> {
    // The parent: the newest active ticket; its children: that client's two newest others.
    let parent: Option<(Id, Id)> = d
        .conn
        .query_row("SELECT id, client_id FROM tickets WHERE status NOT IN ('resolved','closed') ORDER BY number DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .ok();
    let Some((p, c)) = parent else { return Ok(()) };
    let mut st = d.conn.prepare("SELECT id FROM tickets WHERE client_id=?1 AND id<>?2 ORDER BY number DESC LIMIT 2").map_err(crate::e)?;
    let kids = st.query_map(params![c, p], |r| r.get::<_, Id>(0)).map_err(crate::e)?.collect::<Result<Vec<_>, _>>().map_err(crate::e)?;
    drop(st);
    for k in kids {
        d.link_tickets(p, k, None, now)?;
    }
    Ok(())
}

/// Recurring tickets (#53): monthly patching for the first client, a quarterly backup test for
/// the second and a weekly server check for the third, all starting next month so the sample
/// opens nothing by itself on first run.
fn seed_recurring_tickets(d: &mut Desk) -> Result<(), String> {
    let clients = d.list_clients("")?;
    let techs = d.techs()?;
    let board = d.boards()?.first().map(|b| b.id);
    let start = "2027-01-01";
    let plans = [
        ("Monthly patching", "Approve and install this month's updates on servers and workstations; reboot after hours.", Repeat::Monthly, 1),
        ("Quarterly backup restore test", "Restore one file and one mailbox from last night's backup and note how long it took.", Repeat::Quarterly, 10),
        ("Weekly server health check", "Disk space, event log errors, backup status, pending reboots.", Repeat::Weekly, 1),
    ];
    for (i, (title, what, repeat, day)) in plans.into_iter().enumerate() {
        let Some(c) = clients.get(i) else { break };
        d.save_recurring_ticket(&RecurringTicket {
            id: 0,
            client_id: c.id,
            title: title.into(),
            description: what.into(),
            board_id: board,
            category_id: None,
            priority_id: None,
            assignee_id: techs.get(i).map(|t| t.id),
            repeat,
            day,
            start_on: start.into(),
            enabled: true,
            checklist_id: if i == 0 { d.checklist_templates()?.into_iter().find(|c| c.name == "Server patching").map(|c| c.id) } else { None },
        })?;
    }
    Ok(())
}

/// Payment terms (#57): two clients on their own terms (Net 15 and due on receipt) with a billing
/// address at example.com; the reminder schedule is 3, 14 and 30 days late and left off, so the
/// sample never emails anyone by itself. Invoices already finalized keep their due dates.
fn seed_terms(d: &mut Desk) -> Result<(), String> {
    let clients = d.list_clients("")?;
    for (c, days) in clients.iter().skip(1).step_by(5).zip([15, 0]) {
        let slug: String = c.name.to_lowercase().chars().filter(|x| x.is_ascii_alphanumeric()).collect();
        d.set_client_terms(&ClientTerms { client_id: c.id, terms_days: Some(days), billing_email: format!("ap@{slug}.example.com") })?;
    }
    d.set_reminder_settings(&ReminderSettings::default())
}

/// Credits (#34): for the first client with an invoice paid in full and another still unpaid,
/// a goodwill credit note on the paid one (all credit on account) and part of it applied to the
/// unpaid one; a rate correction credited on another unpaid invoice (settles it in part); and an
/// overpayment of $25.00 on the first part-paid invoice.
/// Two teams (#79): Support (Avery, Jamie, Robin) and Projects (Skyler, Jamie), some of the
/// tickets in them (their assignees are members, or nobody), and a few watched tickets.
fn seed_teams(d: &mut Desk, now: Ts) -> Result<(), String> {
    let techs = d.techs()?;
    let id = |name: &str| techs.iter().find(|t| t.name.starts_with(name)).map(|t| t.id);
    let (Some(avery), Some(jamie), Some(robin), Some(skyler)) = (id("Avery"), id("Jamie"), id("Robin"), id("Skyler")) else { return Ok(()) };
    let support = d.add_team("Support")?;
    d.set_team_members(support, &[avery, jamie, robin])?;
    let projects = d.add_team("Projects")?;
    d.set_team_members(projects, &[skyler, jamie])?;
    for (team, members, modulus, rest) in [(support, [avery, jamie, robin], 3, 0), (projects, [skyler, jamie, jamie], 7, 1)] {
        d.conn
            .execute(
                "UPDATE tickets SET team_id=?1 WHERE team_id IS NULL AND id % ?2 = ?3 AND (assignee_id IS NULL OR assignee_id IN (?4, ?5, ?6))",
                rusqlite::params![team, modulus, rest, members[0], members[1], members[2]],
            )
            .map_err(crate::e)?;
    }
    let watched: Vec<Id> = {
        let mut st = d.conn.prepare("SELECT id FROM tickets WHERE merged_into IS NULL AND id % 11 = 0 ORDER BY id LIMIT 12").map_err(crate::e)?;
        let v = st.query_map([], |r| r.get::<_, Id>(0)).map_err(crate::e)?.collect::<Result<Vec<_>, _>>().map_err(crate::e)?;
        v
    };
    for (i, t) in watched.into_iter().enumerate() {
        d.watch_ticket(t, if i % 2 == 0 { avery } else { jamie }, Some(avery), now)?;
        if i % 3 == 0 {
            d.watch_ticket(t, robin, Some(robin), now)?;
        }
    }
    seed_assignment_history(d, now, avery, skyler)?;
    Ok(())
}

/// Cost rates (#81): every person from the start of the year, and one raise on October 1.
fn seed_cost_rates(d: &mut Desk) -> Result<(), String> {
    let techs = d.techs()?;
    for (i, t) in techs.iter().enumerate() {
        let base = 4_000 + 500 * i as i64;
        d.set_cost_rate(t.id, "2026-01-01", base, None, 0)?;
        if i == 0 {
            d.set_cost_rate(t.id, "2026-10-01", base + 500, None, 0)?;
        }
    }
    Ok(())
}

/// Time rules (#84): Project time is rounded up to 15 minutes, at least 30, a visit at least an
/// hour, and needs a note. (Work type 3 is Project; the other types are left without rules.)
fn seed_time_rules(d: &mut Desk) -> Result<(), String> {
    d.save_time_rule(&TimeRule { work_type_id: Some(3), min_minutes: 30, round_minutes: 15, round_up: true, min_visit_minutes: 60, require_note: true, ..Default::default() })?;
    Ok(())
}

/// Assignment history (#93): a dozen open tickets handed over by Avery in the last days, and
/// three taken out of their team, so the report and the timelines have something to show.
fn seed_assignment_history(d: &mut Desk, now: Ts, avery: Id, skyler: Id) -> Result<(), String> {
    let pick = |d: &Desk, sql: &str| -> Result<Vec<Id>, String> {
        let mut st = d.conn.prepare(sql).map_err(crate::e)?;
        let v = st.query_map([], |r| r.get::<_, Id>(0)).map_err(crate::e)?.collect::<Result<Vec<_>, _>>().map_err(crate::e)?;
        Ok(v)
    };
    let open = "status NOT IN ('resolved','closed') AND merged_into IS NULL";
    let handed = pick(d, &format!("SELECT id FROM tickets WHERE {open} AND team_id IS NULL AND assignee_id IS NOT NULL AND assignee_id <> {skyler} AND id % 5 = 2 ORDER BY id LIMIT 12"))?;
    for (i, t) in handed.into_iter().enumerate() {
        d.assign_by(t, Some(skyler), Some(avery), now - (i as i64 + 1) * 3_600)?;
    }
    let unteamed = pick(d, &format!("SELECT id FROM tickets WHERE {open} AND team_id IS NOT NULL AND id % 4 = 1 ORDER BY id LIMIT 3"))?;
    for (i, t) in unteamed.into_iter().enumerate() {
        d.set_ticket_team_by(t, None, Some(avery), now - (i as i64 + 1) * 5_400)?;
    }
    Ok(())
}

fn seed_credits(d: &mut Desk, now: Ts) -> Result<(), String> {
    let mut fin = d.invoices(None, Some(InvoiceState::Finalized))?;
    fin.sort_by_key(|i| i.id);
    let unpaid: Vec<&InvoiceSummary> = fin.iter().filter(|i| i.paid == 0 && i.total > 0).collect();
    let pair = unpaid.iter().find_map(|u| fin.iter().find(|p| p.client_id == u.client_id && p.total > 0 && p.paid == p.total).map(|p| (p.clone(), (*u).clone())));
    if let Some((paid, open)) = pair {
        let amount = (paid.total / 5).max(100);
        let note = d.issue_credit_note(paid.id, amount, "Goodwill credit for the November printer outage", None, now)?;
        d.apply_credit(open.id, amount / 2, None, now)?;
        // What is left of the goodwill credit expires in thirty days (#83); a reminder goes out
        // once the date is inside the reminder setting's days.
        let credit: Id = d.conn.query_row("SELECT id FROM client_credits WHERE credit_note_id=?1", [note.id], |r| r.get(0)).map_err(|x| x.to_string())?;
        let soon = date_text(d.today(now)? + DateSpan::days(30));
        d.write_credit_expiry(credit, Some(&soon), None, now)?;
        if let Some(other) = unpaid.iter().find(|u| u.client_id != open.client_id) {
            d.issue_credit_note(other.id, (other.total / 10).max(100), "Rate corrected: remote support billed at the onsite rate", None, now)?;
        }
    }
    if let Some(part) = fin.iter().find(|i| i.paid > 0 && i.paid < i.total) {
        let today = d.today(now)?;
        d.record_payment(part.id, today, part.total - part.paid + 2_500, PaymentMethod::Check, &format!("Check {}", 5000 + part.id), now)?;
        // Its $25.00 of credit has a date that has passed: the server's first beat writes the
        // Expired line (the catch-up), and it is never offered for applying meanwhile (#83).
        let credit: Id = d.conn.query_row("SELECT id FROM client_credits WHERE kind='overpayment' ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).map_err(|x| x.to_string())?;
        let yesterday = date_text(today - DateSpan::days(1));
        d.write_credit_expiry(credit, Some(&yesterday), None, now)?;
    }
    Ok(())
}

/// Sample contracts (#14): four plans in turn over the clients, all starting on the first of
/// the month three months back; the last eight clients have none (their time is not covered),
/// and client 6 also has an older hourly contract that has ended.
/// Service ids follow SERVICES: 1 workstation, 2 server, 3 remote, 4 onsite, 5 project,
/// 6 backup, 7 security, 8 Microsoft 365. Work types: 2 onsite, 3 project.
fn seed_contracts(tx: &rusqlite::Transaction, now: Ts) -> Result<(), String> {
    let today = date_in_zone("UTC", now);
    let start = add_months(clamped_date(today.year(), today.month(), 1), -3);
    // (service, rate, quantity, work type) per plan
    type L = (i64, Cents, i64, Option<i64>);
    let plans: [(&str, Vec<L>); 4] = [
        ("Complete care", vec![(1, 4_500, 0, None), (2, 15_000, 1, None), (6, 6_000, 1, None), (7, 8_000, 1, None), (3, 12_500, 1, None), (4, 15_000, 1, Some(2)), (5, 14_000, 1, Some(3))]),
        ("Essentials", vec![(1, 4_500, 0, None), (3, 12_500, 1, None), (4, 15_000, 1, Some(2))]),
        ("Hourly support", vec![(3, 13_500, 1, None), (4, 16_000, 1, Some(2))]),
        ("Backup and security", vec![(6, 6_000, 1, None), (7, 8_000, 1, None), (8, 1_250, 0, None), (3, 12_500, 1, None)]),
    ];
    let names: Vec<(i64, String)> = {
        let mut st = tx.prepare("SELECT id, name FROM services").map_err(crate::e)?;
        let v = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).map_err(crate::e)?.collect::<Result<Vec<_>, _>>().map_err(crate::e)?;
        v
    };
    let name_of = |id: i64| names.iter().find(|n| n.0 == id).map(|n| n.1.clone()).unwrap_or_default();
    let add = |client: i64, name: &str, from: NaiveDate, to: Option<NaiveDate>, lines: &[L], seats: i64| -> Result<(), String> {
        tx.execute(
            "INSERT INTO contracts(client_id, name, start_on, end_on, currency, created_at) VALUES (?1,?2,?3,?4,'USD',?5)",
            params![client, name, date_text(from), to.map(date_text), now],
        )
        .map_err(crate::e)?;
        let id = tx.last_insert_rowid();
        for (service, rate, qty, wt) in lines {
            let kind = if [3, 4, 5].contains(service) { "hourly" } else { "fixed" };
            let qty = if *qty == 0 { seats } else { *qty };
            tx.execute(
                "INSERT INTO contract_lines(contract_id, service_id, kind, description, rate, quantity, work_type_id) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![id, service, kind, name_of(*service), rate, qty, wt],
            )
            .map_err(crate::e)?;
            if *service == 8 {
                // Microsoft 365 seats are counted each month (#31): the starting count from the
                // contract's start, and two more seats from last month.
                let line = tx.last_insert_rowid();
                tx.execute(
                    "INSERT INTO usage_counts(contract_line_id, month, units, source, entered_at) VALUES (?1,?2,?3,'contract',?4)",
                    params![line, usage_month(from), qty, now],
                )
                .map_err(crate::e)?;
                tx.execute(
                    "INSERT INTO usage_counts(contract_line_id, month, units, source, note, entered_by, entered_at) VALUES (?1,?2,?3,'hand','Two new starters',2,?4)",
                    params![line, usage_month(add_months(today, -1)), qty + 2, now],
                )
                .map_err(crate::e)?;
            }
        }
        Ok(())
    };
    for ci in 0..COMPANIES.len() as i64 - 8 {
        let (plan, lines) = &plans[(ci % 4) as usize];
        add(ci + 1, plan, start, None, lines, 3 + ci % 9)?;
    }
    // The four plans are also the sample templates (#15), five seats where a plan counts seats.
    for (plan, lines) in &plans {
        tx.execute("INSERT INTO contract_templates(name) VALUES (?1)", [plan]).map_err(crate::e)?;
        let id = tx.last_insert_rowid();
        for (service, rate, qty, wt) in lines {
            let kind = if [3, 4, 5].contains(service) { "hourly" } else { "fixed" };
            tx.execute(
                "INSERT INTO template_lines(template_id, service_id, kind, description, rate, quantity, work_type_id) VALUES (?1,?2,?3,?4,?5,?6,?7)",
                params![id, service, kind, name_of(*service), rate, if *qty == 0 { 5 } else { *qty }, wt],
            )
            .map_err(crate::e)?;
        }
    }
    let old_start = add_months(start, -12);
    add(6, "Hourly support (old rates)", old_start, Some(start.pred_opt().unwrap_or(start)), &[(3, 11_000, 1, None)], 1)?;
    Ok(())
}

/// Quotes (#41): one in each state for five clients: a draft, one sent and still open, one
/// accepted and not converted yet, one declined, one sent forty days ago that has expired, and one
/// accepted and made into a fixed-fee project (#73: nothing is billed through the quote).
fn seed_quotes(d: &mut Desk, now: Ts) -> Result<(), String> {
    let laptop = d.add_charge_item(&ChargeItem { id: 0, name: "Laptop 14in".into(), category: ChargeCategory::Hardware, unit: ChargeUnit::Each, cost: 72_000, price: 94_900, taxable: true, contract_covers: false, draws_prepaid: false, retired: false })?;
    let items = d.charge_items()?;
    let Some(labour) = items.iter().find(|i| i.unit == ChargeUnit::Hour && !i.retired && i.category == ChargeCategory::Labor) else { return Ok(()) };
    let services = d.services()?;
    let Some(seat) = services.iter().find(|s| s.method == BillingMethod::Fixed && !s.retired) else { return Ok(()) };
    let line = |kind, item: Option<Id>, q: &str, p: &str, taxable| QuoteLineForm { kind, item_id: item, description: if item.is_none() { "Cabling and patch panel".into() } else { String::new() }, quantity: q.into(), unit_price: p.into(), taxable };
    let clients: Vec<Id> = d.list_clients("")?.into_iter().map(|c| c.id).take(8).collect();
    if clients.len() < 8 {
        return Ok(());
    }
    let day = 86_400;
    let plans: [(usize, &str, Ts, &str); 6] = [(1, "Office move", now, "draft"), (2, "Front desk laptops", now - 3 * day, "sent"), (3, "Managed seats for the new branch", now - 5 * day, "accepted"), (5, "Wi-Fi survey and cabling", now - 8 * day, "declined"), (6, "Laptop refresh", now - 40 * day, "expired"), (4, "Server room refresh", now - 6 * day, "accepted_project")];
    for (ci, title, at, state) in plans {
        let form = QuoteForm {
            id: None,
            client_id: clients[ci],
            contact_id: d.contacts(clients[ci])?.first().map(|c| c.id),
            title: title.into(),
            valid_until: String::new(),
            notes: "Prices are valid for 30 days. Hardware ships within two weeks of acceptance.".into(),
            lines: vec![
                line(QuoteLineKind::Product, Some(laptop), "3", "", true),
                line(QuoteLineKind::Labour, Some(labour.id), "2.5", "", false),
                line(QuoteLineKind::Service, Some(seat.id), "3", "", seat.taxable),
                line(QuoteLineKind::Custom, None, "1", "350", false),
            ],
        };
        let id = d.save_quote(&form, Some(1), at)?;
        if state == "draft" {
            continue;
        }
        d.mark_quote_sent(id, Some(1), at)?;
        match state {
            "accepted" => d.record_quote_answer(id, true, "Office manager", "PO 2231", Some(1), at + day)?,
            // #73: accepted, then made into a project billed by a fixed fee (the quote's services are still free for a contract).
            "accepted_project" => {
                d.record_quote_answer(id, true, "IT lead", "PO 2240", Some(1), at + day)?;
                d.quote_to_project(id, &[], ProjectBilling::FixedFee, Some(1), at + day)?;
            }
            "declined" => d.record_quote_answer(id, false, "Owner", "Chose to wait until next year", Some(1), at + day)?,
            _ => {}
        }
    }
    Ok(())
}

/// Schedule (#40): today's bookings in the billing time zone. Robin works a ticket at 9:00 and
/// visits a client 13:00-15:00 with half an hour's travel each way; Jamie has a vendor call and a
/// team meeting that overlap (a clash the board shows); Avery is off all of tomorrow.
fn seed_schedule(d: &mut Desk, now: Ts) -> Result<(), String> {
    let zone = d.billing_zone()?;
    let today = d.today(now)?;
    let day0 = day_start(&zone, today);
    let techs = d.techs()?;
    let id = |name: &str| techs.iter().find(|t| t.name.starts_with(name)).map(|t| t.id);
    let (Some(robin), Some(jamie), Some(avery)) = (id("Robin"), id("Jamie"), id("Avery")) else { return Ok(()) };
    let _ = jamie;
    let active = |d: &Desk, who: Id| -> Result<Vec<Id>, String> {
        // Their own active tickets first, then anyone's (a small sample may give them few).
        let mut st = d
            .conn
            .prepare("SELECT id FROM tickets WHERE status NOT IN ('resolved','closed') ORDER BY (assignee_id IS NOT ?1), prio_rank DESC, created_at LIMIT 4")
            .map_err(crate::e)?;
        let v = st.query_map([who], |r| r.get(0)).map_err(crate::e)?.collect::<Result<Vec<Id>, _>>().map_err(crate::e)?;
        Ok(v)
    };
    let r = active(d, robin)?;
    if r.len() < 2 {
        return Ok(());
    }
    let h = 3600;
    let e = |tech, kind, ticket: Option<Id>, title: &str, from: Ts, to: Ts, tb: i64, ta: i64| ScheduleEntry { id: 0, tech_id: tech, kind, ticket_id: ticket, title: title.into(), start: day0 + from, end: day0 + to, travel_before_min: tb, travel_after_min: ta, note: String::new() };
    for en in [
        e(robin, EntryKind::Work, Some(r[0]), "", 9 * h, 10 * h, 0, 0),
        ScheduleEntry { note: "Ask for the office manager at the front desk.".into(), ..e(robin, EntryKind::OnSite, Some(r[1]), "", 13 * h, 15 * h, 30, 30) },
        e(jamie, EntryKind::Blocked, None, "Vendor call", 10 * h, 11 * h + 1800, 0, 0),
        e(jamie, EntryKind::Blocked, None, "Team meeting", 11 * h, 12 * h, 0, 0),
        e(avery, EntryKind::TimeOff, None, "Holiday", 86_400, 2 * 86_400, 0, 0),
    ] {
        d.save_schedule_entry(&en, Some(1), now)?;
    }
    // Robin and Jamie work office hours (08:00-17:00 New York, weekdays); the others the default.
    if d.calendars()?.iter().any(|c| c.id == 2 && c.name == "Office hours") {
        d.set_tech_calendar(robin, Some(2))?;
        d.set_tech_calendar(jamie, Some(2))?;
    }
    Ok(())
}

/// Projects (#39), after the timesheets (Robin's last week is submitted, so the project time is
/// Jamie's, on days still open): an office move billed by milestones (planning done and ready to
/// invoice, cabling under way with a
/// task worked as a ticket), a server migration on time and materials whose ticket has run over
/// its estimate, a finished firewall replacement, and the office move kept as a template.
fn seed_projects(d: &mut Desk, now: Ts) -> Result<(), String> {
    let clients: Vec<Id> = d.list_clients("")?.into_iter().map(|c| c.id).take(6).collect();
    let techs = d.techs()?;
    let id = |name: &str| techs.iter().find(|t| t.name.starts_with(name)).map(|t| t.id);
    let (Some(robin), Some(jamie)) = (id("Robin"), id("Jamie")) else { return Ok(()) };
    if clients.len() < 6 {
        return Ok(());
    }
    let today = d.today(now)?;
    let day = |n: i64| date_text(quote_valid_until(today, n));
    let t = |phase, title: &str, who: Option<Id>, h: i64, status| ProjectTask { phase_id: phase, title: title.into(), assignee_id: who, estimate_min: h * 60, status, ..Default::default() };
    let log = |d: &mut Desk, ticket: Id, tech: Id, start: Ts, mins: i64| -> Result<(), String> {
        d.conn.execute("INSERT INTO time_entries(ticket_id, tech_id, started_at, ended_at, billable) VALUES (?1,?2,?3,?4,1)", params![ticket, tech, start, start + mins * 60]).map_err(crate::e)?;
        Ok(())
    };
    // Office move, fixed fee.
    let mv = d.save_project(&Project { client_id: clients[2], name: "Office move".into(), status: ProjectStatus::Active, billing: ProjectBilling::FixedFee, manager_id: Some(jamie), start_on: day(-14), due_on: day(30), description: "Move 24 desks to the second floor over a weekend.".into(), ..Default::default() }, Some(jamie), now)?;
    let plan = d.save_phase(mv, &ProjectPhase { name: "Planning".into(), milestone: 150_000, ..Default::default() })?;
    let cab = d.save_phase(mv, &ProjectPhase { name: "Cabling".into(), milestone: 250_000, ..Default::default() })?;
    let cut = d.save_phase(mv, &ProjectPhase { name: "Cut-over weekend".into(), milestone: 100_000, ..Default::default() })?;
    d.save_task(&t(plan, "Walk the new floor", Some(jamie), 2, TaskStatus::Done))?;
    d.save_task(&t(plan, "Floor plan and port map", Some(robin), 4, TaskStatus::Done))?;
    let pull = d.save_task(&t(cab, "Pull cable to 24 desks", Some(jamie), 12, TaskStatus::Doing))?;
    d.save_task(&t(cab, "Patch and label the panel", Some(robin), 3, TaskStatus::Todo))?;
    // Sample tasks are worked on the client's own sample tickets, so the sample keeps its size.
    let Some(tk) = link_ticket(d, pull, clients[2])? else { return Ok(()) };
    log(d, tk, jamie, now - 4 * 86_400, 240)?;
    log(d, tk, jamie, now - 3 * 86_400, 210)?;
    d.save_task(&t(cut, "Move and connect the desks", Some(robin), 10, TaskStatus::Todo))?;
    d.save_task(&t(cut, "Test every port", Some(jamie), 2, TaskStatus::Todo))?;
    d.save_project_as_template(mv, "Office move", now)?;
    // Server migration, time and materials.
    let sm = d.save_project(&Project { client_id: clients[4], name: "Server migration".into(), status: ProjectStatus::Active, billing: ProjectBilling::TimeAndMaterials, manager_id: Some(jamie), start_on: day(-10), due_on: day(10), ..Default::default() }, Some(jamie), now)?;
    let prep = d.save_phase(sm, &ProjectPhase { name: "Preparation".into(), ..Default::default() })?;
    let mig = d.save_phase(sm, &ProjectPhase { name: "Migration".into(), ..Default::default() })?;
    let audit = d.save_task(&t(prep, "Audit shares and permissions", Some(jamie), 3, TaskStatus::Todo))?;
    let Some(at) = link_ticket(d, audit, clients[4])? else { return Ok(()) };
    log(d, at, jamie, now - 5 * 86_400, 150)?;
    log(d, at, jamie, now - 2 * 86_400, 90)?;
    d.save_task(&t(mig, "Copy data to the new server", Some(robin), 6, TaskStatus::Todo))?;
    d.save_task(&t(mig, "Switch the mapped drives", Some(robin), 2, TaskStatus::Todo))?;
    // A finished project.
    let fw = d.save_project(&Project { client_id: clients[5], name: "Firewall replacement".into(), status: ProjectStatus::Active, billing: ProjectBilling::TimeAndMaterials, start_on: day(-60), due_on: day(-30), ..Default::default() }, Some(jamie), now)?;
    let ph = d.save_phase(fw, &ProjectPhase { name: "Install".into(), ..Default::default() })?;
    d.save_task(&t(ph, "Install and configure the new firewall", Some(robin), 4, TaskStatus::Done))?;
    let mut done = d.project(fw)?;
    done.status = ProjectStatus::Done;
    d.save_project(&Project { phases: vec![], ..done }, Some(jamie), now)?;
    Ok(())
}

/// Links a sample task to one of its client's sample tickets nobody's task uses yet.
fn link_ticket(d: &mut Desk, task: Id, client: Id) -> Result<Option<Id>, String> {
    let t: Option<Id> = d
        .conn
        .query_row("SELECT id FROM tickets WHERE client_id=?1 AND id NOT IN (SELECT ticket_id FROM project_tasks WHERE ticket_id IS NOT NULL) ORDER BY status IN ('resolved','closed'), id DESC LIMIT 1", [client], |r| r.get(0))
        .optional()
        .map_err(crate::e)?;
    if let Some(t) = t {
        d.conn.execute("UPDATE project_tasks SET ticket_id=?2 WHERE id=?1", params![task, t]).map_err(crate::e)?;
    }
    Ok(t)
}

/// Surveys (#42): answers already in for recently resolved tickets, so Reports > Satisfaction has
/// figures. Surveys stay switched off in the sample (no email goes out until someone turns them
/// on in Settings > Email).
fn seed_surveys(d: &mut Desk, now: Ts) -> Result<(), String> {
    let rows: Vec<(Id, Id, Ts)> = {
        let mut st = d
            .conn
            .prepare(
                "SELECT t.id, t.contact_id, MAX(s.at) FROM tickets t JOIN status_changes s ON s.ticket_id = t.id AND s.to_status = 'resolved'
                 WHERE t.contact_id IS NOT NULL AND s.at >= ?1 AND s.at < ?2 GROUP BY t.id ORDER BY t.id LIMIT 60",
            )
            .map_err(crate::e)?;
        let v = st.query_map(params![now - 45 * 86_400, now], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).map_err(crate::e)?.collect::<Result<Vec<_>, _>>().map_err(crate::e)?;
        v
    };
    let comments = ["Quick and friendly, thank you.", "", "Fixed first time.", "", "Took a while to hear back.", "", "Great job as always."];
    for (i, (ticket, contact, at)) in rows.into_iter().enumerate() {
        let sent = at + 600;
        // Two of every three answered; scores lean high with the odd low one.
        let rating: Option<i64> = if i % 3 == 2 { None } else { Some([5, 4, 5, 3, 5, 4, 2, 5, 4, 1][i % 10]) };
        let comment = if rating.is_some() { comments[i % comments.len()] } else { "" };
        d.conn
            .execute(
                "INSERT INTO surveys(ticket_id, contact_id, sent_at, rating, comment, answered_at) VALUES (?1,?2,?3,?4,?5,?6)",
                params![ticket, contact, sent, rating, comment, rating.map(|_| sent + 3 * 3600)],
            )
            .map_err(crate::e)?;
    }
    Ok(())
}
