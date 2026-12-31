# Custom statuses and priorities (#77)

Behaviour is from our own spec.

A ticket has a **status** and a **priority**, each a row of the company's own list (`ticket_statuses`, `ticket_priorities`; layout 61). A ticket points at the row by id (`status_id`, `priority_id`), so a rename or recolour changes nowhere but the row.

## Statuses

- Fields: name (unique, case-insensitively), colour (grey, blue, green, amber, red, purple, teal, pink), **kind** (open, waiting, resolved, closed), **pauses the SLA clock** (yes only for open and waiting; Resolved and Closed always stop it), order, and the board it belongs to (every board, or one).
- The fixed statuses became six built-in rows (ids 1-6: New, Open, Waiting on client, Waiting on vendor, Resolved, Closed). Their kinds are fixed, they can be renamed, recoloured and reordered, never deleted. The old `Status` enum survives only as a row's hidden **base**; every rule that needs "open", "waiting", "resolved" or "closed" (the Active chip, overdue, reopening, SLA, reports, automations) reads the kind.
- A ticket can move to the built-in rows and to the statuses of its board and every-board statuses; a board's own rows are not offered on other boards.
- Retire: a retired status is no longer offered. Retiring one that open tickets are in needs a replacement; the tickets move to it with a history line. Finished tickets keep it. Delete only a row nothing ever used.
- SLA pause (#30) is a flag on each row. For the built-in rows it replaces `settings.sla_pause` (migrated), and the old Escalations pause setting still saves it.

## Priorities

- Fields: name, colour, order (most urgent first). Four built-in rows (ids 1-4: Low, Normal, High, Urgent). "Priority at least" in automations and the Priority sort follow the order.
- SLA policies hold their targets per priority id. A new priority starts with the targets of the one you pick (default Normal) in every policy.
- Retire: needs a replacement; open tickets, board defaults, ticket templates and recurring tickets move to it (an automation rule that names the retired priority is refused when saved, and a run skips it with a log line). A retired priority stays a dashboard column while open tickets still have it.
- Level alerts (#91): the priority of the ticket an alert opens is a setting per severity (Settings > Priorities, "Level alerts"); the default is Low, Normal, High, Urgent.

## Everything that follows the ids

Queue (filters by status and priority id, sorts), ticket panel, new ticket, boards' default priority, ticket templates, recurring tickets, dashboard columns and figures, reports (tickets, SLA), SLA policies, automations (conditions and actions; rules saved before #77 that name a status or priority by its old key still work), Level, recurring invoice plans (charge statuses).

## Upgrade (layout 60 to 61)

A `VACUUM INTO` backup is taken first. Tickets, boards, templates, recurring tickets, SLA targets and plans get ids from the fixed values; the upgrade test builds a real layout-60 file with every status and priority in use.

## Permissions

Reading the rows is for everyone signed in (every pick list needs them). Adding, changing, ordering, retiring and deleting rows and the Level map is Settings: change (`add_status`, `update_status`, `set_status_retired`, `delete_status`, `move_status_row`, and the same for priorities).
