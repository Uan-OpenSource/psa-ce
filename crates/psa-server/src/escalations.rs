//! Per-status SLA pause and escalation levels (#30): the pause setting, each board's manager
//! and escalation email, the server's beat escalating, and the manager's own list.

use super::*;

impl Server {
    /// Escalates tickets whose running clock reached 70%, 90% or 110% of its target, once each.
    pub fn escalate(&self, now: Ts) -> usize {
        let n = lk(&self.desk).escalate_due(now).unwrap_or(0);
        if n > 0 {
            self.publish("");
        }
        n
    }
}

#[derive(Serialize)]
pub(crate) struct PauseChoice {
    status: Status,
    /// The built-in status row's name now (it can be renamed, #77).
    label: String,
    pauses: bool,
}

/// Which statuses pause the clock, one choice per status that can.
pub(crate) fn sla_pause(s: &Ctx) -> R<Vec<PauseChoice>> {
    let d = s.desk()?;
    let p = d.sla_pause()?;
    let rows = d.status_defs()?;
    Ok(PAUSABLE
        .iter()
        .map(|st| PauseChoice { status: *st, label: rows.iter().find(|r| r.id == st.builtin_id()).map(|r| r.name.clone()).unwrap_or_else(|| st.label().to_string()), pauses: p.statuses.contains(st) })
        .collect())
}

pub(crate) fn set_sla_pause(s: &Ctx, statuses: Vec<Status>) -> R<String> {
    s.desk()?.set_sla_pause(&SlaPause { statuses })?;
    Ok("Saved. Open tickets' deadlines were worked out again.".into())
}

pub(crate) fn board_managers(s: &Ctx) -> R<Vec<BoardManager>> {
    s.desk()?.board_managers()
}

pub(crate) fn set_board_manager(s: &Ctx, board_id: Id, manager_id: Option<Id>, email: String) -> R<()> {
    s.desk()?.set_board_manager(&BoardManager { board_id, manager_id, email })
}

#[derive(Serialize)]
pub(crate) struct EscalationView {
    escalation: Escalation,
    /// "Resolution 90%".
    what: String,
    /// "Dec 14 10:38".
    when: String,
    due: String,
}

fn views(list: Vec<Escalation>) -> Vec<EscalationView> {
    let t = now();
    list.into_iter()
        .map(|x| EscalationView {
            what: format!("{} {}%", if x.clock == SlaKind::Response { "Response" } else { "Resolution" }, escalation_percent(x.level)),
            when: short_local(x.at, t),
            due: x.due_at.map(|d| short_local(d, t)).unwrap_or_default(),
            escalation: x,
        })
        .collect()
}

/// The signed-in person's escalations, as the manager of a board.
pub(crate) fn my_escalations(s: &Ctx) -> R<Vec<EscalationView>> {
    let Some(me) = s.me()? else { return Ok(vec![]) };
    Ok(views(s.desk()?.my_escalations(me)?))
}

pub(crate) fn mark_escalations_seen(s: &Ctx) -> R<usize> {
    let Some(me) = s.me()? else { return Ok(0) };
    s.desk()?.mark_escalations_seen(me, now())
}

pub(crate) fn ticket_escalations(s: &Ctx, ticket_id: Id) -> R<Vec<EscalationView>> {
    Ok(views(s.desk()?.ticket_escalations(ticket_id)?))
}
