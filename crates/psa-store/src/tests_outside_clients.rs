//! Creating a client from an outside group (#88): the client, its first contact and the line in
//! its history; all-or-nothing around several of them.

use super::*;

const NOW: Ts = 1_797_244_680;

#[test]
fn a_client_made_from_an_outside_group_records_where_it_came_from() {
    let mut d = Desk::open_in_memory().unwrap();
    let tech = d.add_tech("Avery").unwrap();
    let id = d.create_client_from_outside("Level group", "Hartwell", "Hartwell Labs", "555-0100", "it@hartwell.example", Some(tech), NOW).unwrap();
    let c = d.client(id).unwrap();
    assert_eq!((c.name.as_str(), c.phone.as_str()), ("Hartwell Labs", "555-0100"));
    let contacts = d.contacts(id).unwrap();
    assert_eq!((contacts.len(), contacts[0].email.as_str()), (1, "it@hartwell.example"));
    let parts = TimelineParts { tickets: false, invoices: false, payments: false };
    let (events, _) = d.client_timeline(id, parts, None, 10).unwrap();
    assert_eq!(events.len(), 1);
    assert!(format!("{:?}", events[0]).contains("Created from Level group Hartwell"), "{:?}", events[0]);
    // The name is checked; an email needs an @; nothing is left behind by a refusal.
    assert!(d.create_client_from_outside("Level group", "X", "  ", "", "", None, NOW).is_err());
    assert!(d.create_client_from_outside("Level group", "X", "Ok", "", "nope", None, NOW).unwrap_err().contains("@"));
    assert_eq!(d.client_names().unwrap().len(), 1);
}

#[test]
fn several_clients_are_made_all_or_nothing() {
    let mut d = Desk::open_in_memory().unwrap();
    let r: R<()> = d.all_or_nothing(|d| {
        d.create_client_from_outside("Action1 organization", "A", "A", "", "", None, NOW)?;
        d.create_client_from_outside("Action1 organization", "B", "B", "", "", None, NOW)?;
        Err("stop".into())
    });
    assert!(r.is_err());
    assert!(d.client_names().unwrap().is_empty(), "the first one is rolled back with the second");
    d.all_or_nothing(|d| d.create_client_from_outside("Action1 organization", "A", "A", "", "", None, NOW).map(|_| ())).unwrap();
    assert_eq!(d.client_names().unwrap().len(), 1);
}
