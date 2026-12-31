//! Automations (#76): the rules screen's data (rules in running order with what they say in
//! words, and the choices the editor offers), saving, ordering and switching rules, the run log
//! and the dry run. The engine itself runs in `psa_store` and is driven from here: after every
//! command that changed data and on the beat (`Server::run_automations`).

use crate::*;

#[derive(Serialize)]
pub(crate) struct RuleView {
    rule: Rule,
    trigger_label: &'static str,
    board_name: String,
    /// "Priority is Urgent and Tag is vip".
    when_text: String,
    /// "Set the priority to Urgent, then add the tag x".
    then_text: String,
    /// The last time it ran, or "Never".
    last_ran: String,
    ran: i64,
}

#[derive(Serialize)]
pub(crate) struct AutoChoice {
    key: String,
    label: String,
}

#[derive(Serialize)]
pub(crate) struct FieldChoice {
    key: String,
    label: String,
    ops: Vec<AutoChoice>,
    /// What the value is: "board", "client", "priority", "status", "tag", "text", "hour", "weekday".
    values: &'static str,
}

#[derive(Serialize)]
pub(crate) struct AutomationsView {
    rules: Vec<RuleView>,
    triggers: Vec<AutoChoice>,
    fields: Vec<FieldChoice>,
    actions: Vec<AutoChoice>,
    boards: Vec<AutoChoice>,
    clients: Vec<AutoChoice>,
    techs: Vec<AutoChoice>,
    priorities: Vec<AutoChoice>,
    statuses: Vec<AutoChoice>,
    /// The company's own email templates an automation may send (#78): key is the template's number.
    email_templates: Vec<AutoChoice>,
    /// Canned responses that can still be chosen (#78).
    canned: Vec<AutoChoice>,
    /// Charge items that can still be chosen; `hourly` ones take minutes (#78).
    charge_items: Vec<ChargeChoice>,
    max_depth: u32,
    /// Days of run log kept (#92).
    keep_days: i64,
    /// Waiting to be processed (normally 0).
    pending: i64,
}

#[derive(Serialize)]
pub(crate) struct LogView {
    id: Id,
    at: String,
    rule_id: Id,
    rule: String,
    ticket_id: Option<Id>,
    ticket_ref: String,
    outcome: String,
    outcome_label: &'static str,
    why: String,
    done: String,
    /// The ticket values the conditions were checked against, as they were then.
    facts: String,
    caught_up: bool,
}

#[derive(Serialize)]
pub(crate) struct DryRunView {
    ticket_id: Id,
    ticket_ref: String,
    title: String,
    fires: bool,
    why: String,
    would: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct ChargeChoice {
    key: String,
    label: String,
    hourly: bool,
}

fn ch(key: impl Into<String>, label: impl Into<String>) -> AutoChoice {
    AutoChoice { key: key.into(), label: label.into() }
}

fn ops_for(f: CondField) -> (Vec<CondOp>, &'static str) {
    use CondField::*;
    use CondOp::*;
    match f {
        Board => (vec![Is, IsNot], "board"),
        Client => (vec![Is, IsNot], "client"),
        Category => (vec![Is, IsNot], "number"),
        Contact => (vec![Is, IsNot], "number"),
        Priority => (vec![Is, IsNot, AtLeast], "priority"),
        Status => (vec![Is, IsNot], "status"),
        FromStatus => (vec![Is, IsNot], "status"),
        Tag => (vec![Is, IsNot, Contains], "text"),
        TitleContains => (vec![Contains], "text"),
        Hour => (vec![Is, AtLeast, Between], "hour"),
        Weekday => (vec![Is, Between], "weekday"),
        Amount => (vec![AtLeast, Is], "money"),
        DaysLate => (vec![AtLeast, Is], "number"),
    }
}

fn op_key(o: CondOp) -> String {
    serde_json::to_value(o).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

fn field_key(f: CondField) -> String {
    serde_json::to_value(f).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
}

fn action_choices() -> Vec<AutoChoice> {
    [
        ("set_priority", "Set the priority"),
        ("set_status", "Set the status"),
        ("assign", "Assign to"),
        ("add_note", "Add an internal note"),
        ("add_tag", "Add the tag"),
        ("set_board", "Move to the board"),
        ("open_linked_ticket", "Open a linked ticket"),
        ("open_client_ticket", "Open a ticket for the client"),
        ("send_email", "Send email from a template"),
        ("send_canned_reply", "Send a canned reply"),
        ("add_charge", "Add a charge"),
    ]
    .into_iter()
    .map(|(k, l)| ch(k, l))
    .collect()
}

/// A condition in words, ids as names.
fn condition_text(d: &Desk, c: &Condition) -> String {
    let v = c.value.trim();
    let id: Id = v.parse().unwrap_or(0);
    let value = match c.field {
        CondField::Board => d.board(id).map(|b| b.name).unwrap_or_else(|_| v.into()),
        CondField::Client => d.client(id).map(|c| c.name).unwrap_or_else(|_| v.into()),
        CondField::Priority => priority_ref(v).and_then(|i| d.priority_def(i).ok()).map(|p| p.name).unwrap_or_else(|| v.into()),
        CondField::Status | CondField::FromStatus => status_ref(v).and_then(|i| d.status_def(i).ok()).map(|s| s.name).unwrap_or_else(|| v.into()),
        _ => v.to_string(),
    };
    format!("{} {} {}", c.field.label(), c.op.label(), value)
}

pub(crate) fn automations(s: &Ctx) -> R<AutomationsView> {
    let d = s.desk()?;
    let zone = d.billing_zone()?;
    let mut rules = vec![];
    for r in d.automation_rules()? {
        let last = d.automation_log(Some(r.id), 500)?;
        let ran = last.iter().filter(|l| l.outcome == "ran").count() as i64;
        let last_ran = last.iter().find(|l| l.outcome == "ran").map(|l| fmt_local_datetime(&zone, l.at)).unwrap_or_else(|| "Never".into());
        let when_text = if r.conditions.is_empty() { "always".to_string() } else { r.conditions.iter().map(|c| condition_text(&d, c)).collect::<Vec<_>>().join(" and ") };
        let then_text = r.actions.iter().map(|a| d.action_sentence_for(a)).collect::<Vec<_>>().join(", then ");
        rules.push(RuleView { trigger_label: r.trigger.label(), board_name: r.board_id.and_then(|b| d.board(b).ok()).map(|b| b.name).unwrap_or_else(|| "Every board".into()), when_text, then_text, last_ran, ran, rule: r });
    }
    let fields = CondField::ALL
        .into_iter()
        .map(|f| {
            let (ops, values) = ops_for(f);
            FieldChoice { key: field_key(f), label: f.label().into(), ops: ops.into_iter().map(|o| ch(op_key(o), o.label())).collect(), values }
        })
        .collect();
    Ok(AutomationsView {
        rules,
        triggers: Trigger::ALL.into_iter().map(|t| ch(t.key(), t.label())).collect(),
        fields,
        actions: action_choices(),
        boards: d.boards()?.into_iter().filter(|b| !b.retired).map(|b| ch(b.id.to_string(), b.name)).collect(),
        clients: d.client_names()?.into_iter().map(|(i, n)| ch(i.to_string(), n)).collect(),
        techs: d.techs()?.into_iter().map(|t| ch(t.id.to_string(), t.name)).collect(),
        priorities: d.priority_defs()?.into_iter().filter(|p| !p.retired).map(|p| ch(p.id.to_string(), p.name)).collect(),
        statuses: d.status_defs()?.into_iter().filter(|s| !s.retired).map(|s| ch(s.id.to_string(), s.name)).collect(),
        email_templates: d.custom_templates()?.into_iter().map(|(_, n, name)| ch(n.to_string(), name)).collect(),
        canned: d.canned_responses()?.into_iter().filter(|c| !c.retired).map(|c| ch(c.id.to_string(), c.name)).collect(),
        charge_items: d.charge_items()?.into_iter().filter(|i| !i.retired).map(|i| ChargeChoice { key: i.id.to_string(), label: i.name, hourly: i.unit == ChargeUnit::Hour }).collect(),
        max_depth: MAX_CHAIN_DEPTH,
        keep_days: d.automation_keep_days()?,
        pending: d.automation_pending()?,
    })
}

pub(crate) fn save_automation(s: &Ctx, rule: Rule) -> R<Id> {
    s.desk()?.save_automation(&rule, now())
}

pub(crate) fn set_automation_enabled(s: &Ctx, id: Id, enabled: bool) -> R<()> {
    s.desk()?.set_automation_enabled(id, enabled, now())
}

pub(crate) fn delete_automation(s: &Ctx, id: Id) -> R<()> {
    s.desk()?.delete_automation(id)
}

pub(crate) fn save_automation_settings(s: &Ctx, keep_days: i64) -> R<()> {
    s.desk()?.set_automation_keep_days(keep_days)
}

pub(crate) fn move_automation(s: &Ctx, id: Id, earlier: bool) -> R<()> {
    s.desk()?.move_automation(id, earlier, now())
}

pub(crate) fn automation_log(s: &Ctx, rule_id: Option<Id>) -> R<Vec<LogView>> {
    let d = s.desk()?;
    let zone = d.billing_zone()?;
    d.automation_log(rule_id, 200)?
        .into_iter()
        .map(|l| {
            let ticket_ref = match l.ticket_id {
                Some(t) => d.ticket(t).map(|t| d.reference(t.number)).unwrap_or_default(),
                None => String::new(),
            };
            Ok(LogView {
                id: l.id,
                at: fmt_local_datetime(&zone, l.at),
                rule_id: l.rule_id,
                rule: l.rule_name,
                ticket_id: l.ticket_id,
                ticket_ref,
                outcome_label: match l.outcome.as_str() {
                    "ran" => "Ran",
                    "no_match" => "Did not match",
                    "skipped" => "Skipped",
                    _ => "Error",
                },
                outcome: l.outcome,
                why: l.why,
                done: l.done,
                facts: l.facts,
                caught_up: l.caught_up,
            })
        })
        .collect()
}

pub(crate) fn automation_dry_run(s: &Ctx, rule: Rule) -> R<Vec<DryRunView>> {
    let d = s.desk()?;
    d.automation_dry_run(&rule, now())?
        .into_iter()
        .map(|r| {
            let t = d.ticket(r.ticket_id)?;
            Ok(DryRunView { ticket_id: r.ticket_id, ticket_ref: d.reference(t.number), title: r.title, fires: r.fires, why: r.why, would: r.would })
        })
        .collect()
}

impl Server {
    /// Takes the queued automation events and runs the rules for each, as the system (the server
    /// does this after every command that changed data and on every beat). Never fails the
    /// command that caused it: a failure is written to the error log.
    pub fn run_automations(&self, now: Ts) {
        let mut d = lk(&self.desk);
        if let Err(why) = d.process_automations(now) {
            eprintln!("psa-server: automations: {why}");
        }
    }

    /// The beat: daily rules due now queue their events, then everything queued runs.
    pub(crate) fn automations_tick(&self, now: Ts) {
        {
            let mut d = lk(&self.desk);
            if let Err(why) = d.queue_scheduled_automations(now) {
                eprintln!("psa-server: scheduled automations: {why}");
            }
            // Invoice rules (#92): invoices that became overdue or reached a reminder step.
            if let Err(why) = d.run_invoice_automations(now) {
                eprintln!("psa-server: invoice automations: {why}");
            }
        }
        // The run log keeps its window (#92); the oldest lines go, nothing else does.
        if let Err(why) = lk(&self.desk).prune_automation_log(now) {
            eprintln!("psa-server: pruning the automation log: {why}");
        }
        self.run_automations(now);
    }
}
