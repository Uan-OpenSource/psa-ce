//! Checklists and ticket templates (#54).

use super::tests_charges::NOW;
use super::*;

fn desk() -> Desk {
    let mut d = Desk::open_in_memory().unwrap();
    d.seed_demo(50, NOW).unwrap();
    d
}

#[test]
fn a_ticket_takes_checklists_and_every_tick_is_history() {
    let mut d = desk();
    let me = d.techs().unwrap()[0].id;
    let other = d.techs().unwrap()[1].id;
    let c = d.save_checklist_template(&ChecklistTemplate { id: 0, name: "Firewall upgrade".into(), items: checklist_items("Snapshot\nInstall updates\nReboot\nCheck services"), retired: false }).unwrap();
    assert!(d.save_checklist_template(&ChecklistTemplate { id: 0, name: "firewall UPGRADE".into(), items: vec!["x".into()], retired: false }).unwrap_err().contains("already a checklist"));
    let t = d.list_tickets(&TicketFilter::default(), Sort::default(), 0, 1, NOW).unwrap().rows[0].id;
    let list = d.add_checklist(t, c, Some(me), NOW).unwrap();
    assert!(d.add_checklist(t, c, Some(me), NOW).unwrap_err().contains("already has"));
    // Changing the template later does not change the ticket's copy.
    d.save_checklist_template(&ChecklistTemplate { id: c, name: "Firewall upgrade".into(), items: checklist_items("Snapshot\nInstall updates"), retired: false }).unwrap();
    let got = d.ticket_checklists(t).unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].id, list);
    assert_eq!(got[0].items.len(), 4, "the ticket keeps its copy");
    let item = got[0].items[2].id;
    d.tick_item(item, true, Some(me), NOW + 60).unwrap();
    assert!(d.tick_item(item, true, Some(me), NOW + 61).unwrap_err().contains("already ticked"));
    d.tick_item(item, false, Some(other), NOW + 120).unwrap();
    d.tick_item(item, true, Some(other), NOW + 180).unwrap();
    let got = d.ticket_checklists(t).unwrap();
    let it = &got[0].items[2];
    assert!(it.done);
    assert_eq!(it.ticks.iter().map(|k| (k.done, k.at)).collect::<Vec<_>>(), vec![(true, NOW + 60), (false, NOW + 120), (true, NOW + 180)]);
    assert_eq!(it.ticks[0].by_name, d.techs().unwrap()[0].name);
    assert_eq!(got[0].progress(), "1 of 4 done");
    assert_eq!(d.ticket(t).unwrap().updated_at, NOW + 180, "ticking is a change to the ticket");
    // History is never changed.
    assert!(d.conn.execute("DELETE FROM checklist_ticks", []).is_err());
    assert!(d.conn.execute("UPDATE ticket_checklist_items SET text='x'", []).is_err());
    // A retired checklist is not added.
    d.save_checklist_template(&ChecklistTemplate { id: c, name: "Firewall upgrade".into(), items: vec!["a".into()], retired: true }).unwrap();
    let t2 = d.list_tickets(&TicketFilter::default(), Sort::default(), 1, 1, NOW).unwrap().rows[0].id;
    assert!(d.add_checklist(t2, c, Some(me), NOW).unwrap_err().contains("retired"));
}

#[test]
fn a_template_prefills_a_new_ticket_with_its_checklists() {
    let mut d = desk();
    let me = d.techs().unwrap()[0].id;
    let tpl = d.ticket_templates().unwrap().into_iter().find(|t| t.name == "New starter").expect("the sample has a New starter template");
    assert!(!tpl.checklist_ids.is_empty());
    let client = d.list_clients("").unwrap()[0].id;
    let nt = NewTicket {
        client_id: client,
        contact_id: None,
        title: format!("{}Sam Lee", tpl.title),
        priority_id: tpl.priority_id,
        assign: Assign::BoardDefault,
        description: tpl.description.clone(),
        board_id: tpl.board_id,
        category_id: tpl.category_id,
    };
    let id = d.create_ticket_with_checklists(&nt, &tpl.checklist_ids, Some(me), NOW).unwrap();
    let lists = d.ticket_checklists(id).unwrap();
    assert_eq!(lists.iter().map(|l| l.template_id.unwrap()).collect::<Vec<_>>(), tpl.checklist_ids);
    assert!(lists.iter().all(|l| l.items.iter().all(|i| !i.done)));
    assert_eq!(d.ticket(id).unwrap().title, "New starter: Sam Lee");
    // Checks.
    let mut bad = tpl.clone();
    bad.id = 0;
    bad.name = " ".into();
    assert!(d.save_ticket_template(&bad).unwrap_err().contains("name"));
    bad.name = "Dup".into();
    bad.checklist_ids = vec![tpl.checklist_ids[0], tpl.checklist_ids[0]];
    assert!(d.save_ticket_template(&bad).unwrap_err().contains("once"));
    bad.checklist_ids = vec![9_999];
    assert!(d.save_ticket_template(&bad).unwrap_err().contains("no longer exists"));
}

#[test]
fn a_recurring_ticket_opens_with_its_checklist() {
    let mut d = desk();
    let c = d.checklist_templates().unwrap()[0].id;
    let client = d.list_clients("").unwrap()[3].id;
    let r = RecurringTicket {
        id: 0,
        client_id: client,
        title: "Backup check".into(),
        description: String::new(),
        board_id: None,
        category_id: None,
        priority_id: None,
        assignee_id: None,
        repeat: Repeat::Monthly,
        day: 14,
        start_on: "2026-12-01".into(),
        enabled: true,
        checklist_id: Some(c),
    };
    assert!(d.save_recurring_ticket(&RecurringTicket { checklist_id: Some(9_999), ..r.clone() }).unwrap_err().contains("no longer exists"));
    d.save_recurring_ticket(&r).unwrap();
    let made = d.run_recurring_tickets_due(NOW).unwrap();
    let t = made.iter().copied().find(|t| d.ticket(*t).unwrap().client_id == client).unwrap();
    assert_eq!(d.ticket_checklists(t).unwrap()[0].template_id, Some(c));
}
