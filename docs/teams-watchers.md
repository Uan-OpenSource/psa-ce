# Ticket watchers and teams (#79)

## Teams

A team is a group of people a ticket can be assigned to. **Settings > Teams** (permission **Manage
teams**: Manager and Admin) creates, renames, retires and brings back teams and ticks who is in each.
One person can be in several teams. A retired team takes no new tickets; the ones it has keep it.

On a ticket, **Team** sits next to Assignee. The rules, kept by the schema as well as the screens:

- When a ticket has both a team and an assignee, the assignee is in the team. Assigning someone
  outside it, or moving the ticket to a team its assignee is not in, is refused by name ("Casey is
  not in Support. Choose someone in the team, or take the ticket out of the team first."). Any other
  path (an automation, a connector) is stopped by a trigger.
- A person cannot leave a team while they hold its tickets that are not closed ("Avery holds 1
  ticket of Support that is not closed; reassign it first.").
- A merged ticket (#80) takes no team change.

The queue has a **Team** filter (All teams, My teams, each team, No team) and an optional **Team**
column (off in the standard columns; choose it with Columns; it sorts like every column, tickets with
no team last). The assignee filter also has **Watching**.

## Watchers

**Watch** / **Stop watching** on a ticket is for yourself; **Add a watcher** adds someone else (both
need Tickets: edit). A person is listed once, with who added them; every add and remove is kept in
`ticket_watch_log`, which cannot be changed. When a ticket is merged, its watchers are added to the
survivor.

**Updates by email.** The server's beat (every 30 seconds) looks at what was added since it last ran:
notes of every kind, client replies and status changes. Each watcher gets **one email per ticket per
beat** listing them (template `mail.ticket_watch`, "Ticket watcher email" in Document templates:
`{company}` `{tech}` `{reference}` `{title}` `{client}` `{count}` `{updates}`; at most 12 lines, the
rest counted). The person who made an update is never told about it. The beat's place is saved before
anything is sent, so an update is never mailed twice; the first beat after the upgrade starts from
what is there, so old tickets produce no mail. A watcher with no email address (Settings > Users), a
switched-off account, or a mail server that is not set up is skipped without failing anything; the
reason is kept in `watch_mail_log` and the mail log shows what went out.

Layout 64 adds `teams`, `team_members`, `tickets.team_id`, `ticket_watchers`, `ticket_watch_log`,
`watch_cursor`, `watch_mail_log` and the triggers; the upgrade test is built on a real layout-63 file
and checks the backup.

## Commands

`teams` (Tickets: view); `add_team`, `rename_team`, `set_team_retired`, `set_team_members` (Manage
teams); `set_ticket_team`, `watch_ticket`, `unwatch_ticket` (Tickets: edit).
