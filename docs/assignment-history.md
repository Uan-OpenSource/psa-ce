# Ticket assignment history (#93)

Every change of a ticket's assignee or team is kept: who made it, when, and what it was before and after
(`ticket_assignment_log`, layout 65). The names are kept as they were, so renaming a team or a person
later does not rewrite history. The log cannot be changed or deleted (triggers).

**How it is recorded.** Schema triggers on `tickets` write a row on insert (a ticket made with an
assignee or team) and on every update of `assignee_id` or `team_id`, so every path is covered: the
ticket screen, an automation, a merge. The commands pass who made the change; a change nobody named
(an automation) is kept with no person and shows as "Automation or system".

**Where it shows.**

- **The ticket's timeline**: "Assignee: Assigned to Robin Tech (was Avery Tech)", "Team: Moved to team
  Support (was no team)", "Team: Taken out of team Support". A ticket merged into this one brings its
  entries too (#80).
- **Reports > Assignment changes** (needs Tickets: view): changes in the range, assignee changes, team
  changes, handed from one person to another, tickets affected; a table by person (received, handed on)
  and the list of changes. Every figure is worked out from the list.
- **The watcher digest** (#79): the same email, one more line per change ("Avery Tech: Assigned to
  Robin Tech (was Avery Tech)"); never to the person who made it, never twice.

**Upgrade.** A layout-64 file gets a **starting entry** for each ticket that already has an assignee or
a team ("Started with Avery as assignee", by nobody, at the ticket's creation time). It shows in the
timeline, is not counted as a change in the report and is never mailed (the beat starts from the end
of the log).

No new commands: assigning and setting a team keep Tickets: edit; the report goes through `report`.
