//! Teams and watchers (#79), the server's commands and its beat.

use super::*;

#[derive(Serialize)]
pub(crate) struct TeamsView {
    teams: Vec<Team>,
    /// Everyone who can be put in a team or made a watcher.
    people: Vec<Tech>,
    /// The signed-in person's teams (the queue's "My teams").
    mine: Vec<Id>,
}

pub(crate) fn teams(s: &Ctx) -> R<TeamsView> {
    let d = s.desk()?;
    let mine = match s.me()? {
        Some(me) => d.teams_of(me)?,
        None => vec![],
    };
    Ok(TeamsView { teams: d.teams()?, people: d.techs()?, mine })
}

pub(crate) fn add_team(s: &Ctx, name: String) -> R<Id> {
    s.desk()?.add_team(&name)
}

pub(crate) fn rename_team(s: &Ctx, id: Id, name: String) -> R<()> {
    s.desk()?.rename_team(id, &name)
}

pub(crate) fn set_team_retired(s: &Ctx, id: Id, retired: bool) -> R<()> {
    s.desk()?.set_team_retired(id, retired)
}

pub(crate) fn set_team_members(s: &Ctx, id: Id, members: Vec<Id>) -> R<()> {
    s.desk()?.set_team_members(id, &members)
}

/// Puts the ticket in a team, or takes it out (no team).
pub(crate) fn set_ticket_team(s: &Ctx, ticket_id: Id, team_id: Option<Id>) -> R<()> {
    let by = s.me()?;
    s.desk()?.set_ticket_team_by(ticket_id, team_id, by, now())
}

/// Starts watching: the signed-in person, or someone else when `tech_id` is given.
pub(crate) fn watch_ticket(s: &Ctx, ticket_id: Id, tech_id: Option<Id>) -> R<()> {
    let me = s.me()?;
    let who = tech_id.or(me).ok_or("Sign in as a person to watch a ticket.")?;
    s.desk()?.watch_ticket(ticket_id, who, me, now())?;
    Ok(())
}

pub(crate) fn unwatch_ticket(s: &Ctx, ticket_id: Id, tech_id: Option<Id>) -> R<()> {
    let me = s.me()?;
    let who = tech_id.or(me).ok_or("Sign in as a person to stop watching a ticket.")?;
    s.desk()?.unwatch_ticket(ticket_id, who, me, now())?;
    Ok(())
}

impl Server {
    /// The beat's watcher work: one digest per ticket per watcher for what was added since the
    /// last beat, queued for `deliver_due` to send right after. Returns the emails queued.
    pub fn watchers_due(&self, now: Ts) -> usize {
        let n = lk(&self.desk).run_watch_mail(now).unwrap_or(0);
        if n > 0 {
            self.publish("");
        }
        n
    }
}
