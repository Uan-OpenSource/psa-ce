# Automations (#76)

Behaviour is from our own spec; no other product's code or schema.

**Rule** = when (trigger) + if (all conditions) + then (actions in order), global or for one board, with a position, an on/off switch and "stop after".

- Triggers: ticket created, priority/board/assignee changed, status changed, client replied, an alert opened a ticket, SLA escalation reached, daily (at the hour its Hour condition names).
- Conditions: board, client, priority (is, at least), category, tag, contact, status, status it came from, title contains, local hour (is, at least, between, wrapping past midnight), weekday. Each says why it held or not.
- Actions: set priority, set status, assign, internal note, tag, move board, open a linked ticket (the new ticket is the parent, so the old one can still be finished). Email from a template, canned replies and charges (#78, see below).
- Engine: `psa_core::automation` (pure evaluator, loop guard, validation), `psa_store::automation` (layout 58: rules, queued events, append-only log, daily-run record), `psa-server/src/automations.rs` (commands; `Server::run_automations` after every command that changed data and on the beat).
- Events are queued where the change is made (create, status, client reply, assign, priority, board, SLA, alert) and only when a switched-on rule listens. Each is processed once; the log has a line per rule per event (ran, did not match, skipped, error) with the reason. Rules for another trigger or board leave no line; switched-off rules leave none in a real run.
- Loop protection: an event made by a rule's action carries the chain of rule ids; a rule already in the chain is skipped ("would run itself") and a chain of 5 stops ("too deep").
- Permissions: Automations view (list, log, dry run) and edit (save, order, switch, delete). Manager has both; Technician and Finance none.
- Dry run: the 25 most recently changed tickets, as if the trigger had just happened; changes and logs nothing.
- Starting rules: five switched-off examples in the sample data.
## Follow-ups (#92)

- **Catch-up exactly once.** A daily rule whose hour passed while the server was down runs once when it comes back (not once per missed day); the log line says "caught up". A rule made or changed after its hour began that day is not owed that day's run.
- **Invoice triggers.** "An invoice becomes overdue" (once per invoice) and "An overdue invoice reaches a reminder step" (once per step of Settings > Payment reminders; a backlog runs the latest step once). Conditions: client, amount owed, days late. Their actions: "Open a ticket for the client", "Send email from a template" and "Add a charge" (#78). Layout 59 keeps which invoice each rule ran for. A rule whose conditions do not hold leaves no log line and is looked at again later. No dry run for these (the dry run is on tickets).
- **Run log window.** 90 days by default (30 to 3650, a setting beside the log); the server beat prunes older lines. Nothing else can delete a line.
- **Conditions at the event.** Each log line keeps the ticket (or invoice) values the conditions were checked against, shown as "Ticket then: ...".
- **#91.** The connector's label column is wider; an asset from Level lists "Alerts below the minimum" (alerts recorded that opened no ticket).
- Honest limit: conditions on a ticket rule still look at the ticket as it is when the rule runs; the log line is what it was then.

## Email, canned reply and charge actions (#78)

- **Send email from a template**: the value is one of the company's own email templates (Settings > Document templates > Automation emails). It goes to the ticket's contact; a rule on an invoice sends it to the client's first contact with an address and attaches the invoice's PDF. It is queued in the send log (kind Automation) and sent by the server's beat like every other email, so retries and the log apply. Placeholders: the ticket's or the invoice's values; one that does not apply prints empty and the run log line says "no value for {number}". Nobody to write to is an error line, not a crash.
- **Send a canned reply** (ticket rules only): the canned response becomes a public update on the ticket and is emailed to the contact through the Ticket reply template.
- **Add a charge**: a charge item and a quantity (minutes for an hourly item, units for the rest; one hour or one unit when left empty), on the ticket, or for an invoice rule on the client. The usual charge rules decide who pays (a "Late fee" rule on an overdue invoice is the typical use).
- Checked when a rule is saved: the template, canned response and charge item must exist (a retired one cannot be chosen). A template cannot be deleted while a rule sends it.
- Invoice rules may now open a ticket, send an email or add a charge; "Send a canned reply" is for tickets.
