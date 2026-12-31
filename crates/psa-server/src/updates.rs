//! Ticket updates (#49): the composer's one command and canned responses.

use super::*;
use psa_store::NewUpdate;

/// The composer as the ticket screen sends it.
#[derive(Deserialize)]
pub(crate) struct UpdateForm {
    body: String,
    kind: UpdateKind,
    visibility: UpdateVisibility,
    /// Minutes as typed; empty for none.
    minutes: String,
    use_timer: bool,
    work_type_id: Option<Id>,
    billable: Option<bool>,
    charge_item_id: Option<Id>,
    /// A public reply also goes to the ticket's contact by email (#56).
    #[serde(default)]
    email_contact: bool,
}

/// Note, time and charge in one step. The command needs ticket edit; time needs Time: create and
/// a charge Charges: create, checked here because they depend on what the form carries.
pub(crate) fn post_update(s: &Ctx, ticket_id: Id, form: UpdateForm) -> R<String> {
    let by = s.me()?;
    let minutes = parse_update_minutes(&form.minutes)?;
    let access = s.access()?;
    if minutes.is_some() || form.use_timer {
        access.require(Permission::Can(Area::Time, Verb::Create))?;
    }
    if form.charge_item_id.is_some() {
        access.require(Permission::Can(Area::Charges, Verb::Create))?;
    }
    if form.email_contact && form.visibility != UpdateVisibility::Public {
        return Err("Only a public reply can be emailed to the contact.".into());
    }
    let body = form.body.clone();
    let mut d = s.desk()?;
    let p = d.post_update(
        &NewUpdate {
            ticket_id,
            body: form.body,
            kind: form.kind,
            visibility: form.visibility,
            minutes,
            use_timer: form.use_timer,
            work_type_id: form.work_type_id,
            billable: form.billable,
            charge_item_id: form.charge_item_id,
        },
        by,
        now(),
    )?;
    drop(d);
    let said = match (p.time_entry_id, p.charge_id) {
        (None, _) => "Update added.".to_string(),
        (Some(_), None) => format!("Update added with {}.", fmt_minutes(p.minutes)),
        (Some(_), Some(_)) => format!("Update added with {}, charged.", fmt_minutes(p.minutes)),
    };
    if !form.email_contact {
        return Ok(said);
    }
    // The update stands whatever the mail does; a failure is said, and retried by the schedule.
    match crate::mail::email_reply(s, ticket_id, &body) {
        Ok(sent) => Ok(format!("{said} {sent}")),
        Err(why) => Ok(format!("{said} {why}")),
    }
}

#[derive(Serialize)]
pub(crate) struct UpdateChoices {
    kinds: Vec<Choice<UpdateKind>>,
    canned: Vec<CannedResponse>,
}

pub(crate) fn canned_responses(s: &Ctx) -> R<UpdateChoices> {
    Ok(UpdateChoices {
        kinds: UpdateKind::ALL.iter().map(|k| Choice { key: *k, label: k.label() }).collect(),
        canned: s.desk()?.canned_responses()?,
    })
}

pub(crate) fn save_canned_response(s: &Ctx, canned: CannedResponse) -> R<Id> {
    let d = s.desk()?;
    if canned.id == 0 {
        d.add_canned_response(&canned)
    } else {
        d.update_canned_response(&canned).map(|_| canned.id)
    }
}

pub(crate) fn set_canned_retired(s: &Ctx, id: Id, retired: bool) -> R<()> {
    s.desk()?.set_canned_retired(id, retired)
}
