# Engineering notes

How the parts fit and how each feature behaves. To build, see [building.md](building.md).

The feature paragraphs describe the server's rules and the screens as designed. An "App:" line says
where the desktop app does not have something yet; the full list is in [rune.md](rune.md).

| Working mode | Where the records live | Guide |
| --- | --- | --- |
| Solo | SQLite on this computer; no listening service | [Data and permissions](#reference) |
| Team | One shared database on a desktop or dedicated server | [Team setup](team-server.md) |
| Agent access | Read-only queries against the same server, scoped by role | [CLI and MCP](agents.md) |

## Project guides

- [Billing](billing-phase2.md) · [Time rules](time-rules.md) · [Automations](automations.md)
- [Integrations](integrations.md)
- GitHub issues hold the current status.

## Reference

- `crates/psa-cli`: read-only command line and MCP server
- `crates/psa-pdf`: PDF generation
- `crates/psa-files`: saving, opening and choosing files for the desktop app
- `crates/psa-standin`: local substitutes for integration tests
- `crates/psa-core`: rules (states, priorities, response clock, timeline), no UI, no storage
- `crates/psa-store`: SQLite file and the `Desk` facade
- `crates/psa-auth`: password hashing and the lockout rule for sign-in (adapted from Relief Desk's `relief-auth`)
- `crates/psa-server`: every command, the role guard and the sign-ins; answers the app in-process
  when working alone, or the team's desktops over TLS (`psa-server` binary, or the app sharing)
- `apps/rune`: the desktop app, drawn with Rune (its own Cargo workspace and lock file); it calls
  `psa_server::Server::call`, so rules and permissions are the server's

`cargo test --workspace` runs the shared tests.

The Rune app reads each answer into its own structs, which hold only the fields a screen uses
(`apps/rune/src/data.rs` and each screen's module). A renamed or retyped field is not caught when
compiling: it shows as "an answer could not be read".

Checking the screens: the tests in `apps/rune/src/ui_tests` drive the app in their own process
([testing](testing.md)).

Sign-in (#46): everyone signs in with a username and password; roles (Settings > Roles) say what
each person may do, and `crates/psa-server/src/guard.rs` checks every command against the
signed-in person's permissions before it runs, on the server (an unclassified command is refused). A file with no
administrator who can sign in opens on the first-run wizard. Sample data gets no passwords unless
`PSA_SAMPLE_PASSWORD` is set (the window checks and the picture scenes set it, with a test value). Honest limit: working
alone, anyone who can copy the data file can read it without signing in.

Team server (#28, `team-server.md`): one program, two modes. Working alone the app runs its
server in-process on its own file and opens no port. For a team, one computer runs `psa-server
--data DIR` (or the app with Settings > Team server > Share this PSA with my team); each desktop
joins from the sign-in screen with the server's address and a one-time code. The data file then
lives only on the server, every request is checked there against the signed-in person's roles,
and changes show on the other desktops by themselves (in the Rune app
only on the Dashboard, Queue, Schedule, ticket page and Team server page).

Dashboard (#47): the first screen after sign-in. Today and Service health need "Tickets: view",
Money needs "Money figures: view". Every figure is counted in `crates/psa-store/src/dashboard.rs`
and opens its list (the queue with a dashboard set, or a list on the dashboard); the store tests
in `tests_dashboard.rs` check each figure equals that list's count or sum.
The layout (#100): a row of key tiles for the person's role, each saying what it opens; My work and
Service side by side, ending level, the service figures under SLA, Needs attention, Today and
Averages; then Money, and Active timers for those who manage them.

Documents (#48): invoice PDFs are saved on the computer that asks for them, in
`<documents folder>/Invoices/` (default: the OS Documents folder plus `PSA Sample` or `PSA Live`;
Settings > Documents picks another). The choice is kept in the app's per-machine settings (`desktop.json`), never in the
data file, so in team mode each desktop has its own. Open PDF and Show in folder on an invoice save
the file first; a folder PSA cannot write to gives a sentence. `PSA_DOCUMENTS` replaces the default
(the screen checks use it); `PSA_NO_OPEN=1` skips starting the viewer and file manager. macOS
follows the same code path but is not tested yet.

Charges (#50): Settings > Charge items holds what a ticket can be charged, each with a cost and a
price (labour by the hour: Labor, Rush labor, Contract labor; fixed charges such as a Trip charge).
A charge copies the price. Who pays is decided when it is made (`psa_core::decide_charge`): an item
that draws prepaid hours takes them first, then a contract's hourly line covers labour whose item
allows it, else the charge is billed at its price; "No charge" records it unbilled. Each ticket shows
its charges and a billing status (Not charged, Pending, On draft, Invoiced, Covered, Non-billable),
also as two queue columns. Billable time from the last 90 days that nothing will bill is "Time not
charged" on the dashboard and on the ticket, with Charge it. The schema keeps one charge per time
entry and each charge on at most one invoice line (`invoice_charges`); charged time is not billed
again through the contract.

> App: the ticket page has no charges card, "Charge the time as" or Charge it, and the queue has no billing columns.

Email (#56): the PSA server sends email through the SMTP server set in Settings > Email (the
password stays on the server; desktops only see whether one is kept). Sending an invoice (with its
PDF), a reminder or a public ticket reply queues it in the send log and tries it at once; a failure
is shown as a sentence and the server's own schedule (`Server::tick`, every 30 seconds) tries it
again after 5 minutes, 30 minutes and 2 hours, with no desktop needed. Tests use a stand-in SMTP
server on 127.0.0.1; sample data points at smtp.example.com, which does not exist.

> App: a public ticket reply can be emailed; invoices, reminders by hand and credit notes cannot yet be sent from a screen.

Recurring invoices (#52) and prepaid hours (#32): a client's recurring plan is run by the
server's schedule at each period's start (a missed period is made up once; one run row and one
invoice per period). Prepaid hours are an append-only ledger: sold as a "Prepay hours" charge,
topped up by a run (billed on that run's invoice), drawn by contract labour, never below zero.

> App: the recurring plan cannot be set up and prepaid hours cannot be sold from the client page yet. The server still runs what is in the file.

Credits (#34, rules in `billing-phase2.md`): a credit note is issued against a finalized
invoice with a reason and its own gap-free number (default `CN-00001`, settable in Settings >
Invoice numbers); it settles what the invoice owes first and the rest becomes the client's credit
on account, as does a payment above the balance. Credit on account is an append-only ledger on the
client page, applied to the client's open invoices from the invoice's Credits panel, and by a
recurring run whose plan says so.

Payment terms and reminders (#57): each client may have its own terms (Net 0 to 365, on the client
page; otherwise the company's), which set the due date at finalizing. With Settings > Payment
reminders on, the server's own beat emails each overdue invoice once per step of the schedule
(default 3, 14 and 30 days late; only the latest step when several are due at once). Overdue
clients carry a banner on their page and tickets (the amount only for roles that see payments),
and the dashboard has an Overdue figure that opens its list.

> App: a client's terms are shown, not edited, and the ticket page has no overdue banner.

Money at a glance (#58): the invoice list opens with Drafts, Open, Overdue and Paid in the last 30
days (count and amount), each figure filtering the list to exactly those invoices; the client page
opens with Balance, Prepay hours, Credit and Total invoiced, Balance and Total invoiced opening the
client's invoices. A store test checks every figure against its list, for everyone and each client.

Operations figures (#59): the dashboard's Service card shows opened, resolved or closed and
updated today, due today and in the next 3 days, stale tickets (no update in a set number of days,
3 by default, in Settings > Dashboard), average first response and time to resolve over 30 days,
and tickets per active client. Each opens its list (the queue, or active tickets by client); the
averages open the tickets they average. A store test checks each figure against its list.

Recurring tickets (#53): on the client page, a ticket the client gets on a schedule (every week on
a weekday, or every 1, 3 or 12 months on day 1 to 28) with its title, first note, board, priority
and assignee. The server's own beat opens it on its day, once; after the server was off only the
latest missed occurrence opens and the rest are recorded as skipped. A new permission area,
Ticket setup (Manager all, Technician view), covers recurring tickets and #54's templates.

> App: recurring tickets cannot be added or changed yet.

Checklists and ticket templates (#54): Settings > Checklists and templates holds checklists (one
step per line) and ticket templates (title, first note, board, priority, checklists). New ticket can
start from a template; a ticket can take more checklists from its page; every tick and untick is
kept with who and when (the ticket keeps its own copy of the steps). A recurring ticket (#53) can
bring a checklist too.

> App: New ticket can start from a template; the ticket page does not show checklists yet.

Linked tickets (#55): on the ticket page, link another ticket by its number as a child or as the
parent; the parent lists its children with their status ("1 of 2 children finished") and each
child shows its parent; unlink; every link and unlink is kept. With Settings > Dashboard > "A
parent waits for its children" on, a parent cannot be resolved or closed while a child is open
(the refusal names the open children). No loops, one parent per ticket.

> App: linking is not on the ticket page yet.

Active timers (#60): roles with "See and stop everyone's timers" (Manager to start with) get an
Active timers section on the dashboard: who, client, ticket, work type and how long, with timers
over the limit (8 hours by default, Settings > Dashboard) flagged. Stopping someone else's timer
needs a note; the time run is kept, the stop is logged with who did it, and the ticket gets an
internal note.

Usage-based lines (#31): a contract line for a per-unit service (Microsoft 365 seats, backup GB)
bills its rate times each month's count. Counts are entered on the client page (Usage counts), stay
until a later month's count, are never changed (a correction is a new count) and keep who entered
them; a month already billed keeps its count. Each month of a period is its own invoice line, so
recurring runs bill the counts too. An import from an RMM or vendor comes later.

> App: usage counts are shown, not entered.

Products (#33): the catalog's items sold by the unit (hardware, licences) are products, with cost,
price, category and taxable. A contract can bill products every month (price and cost copied when
saved, each month once) and a draft invoice can take a product at a typed price (a charge with its
cost). Contracts and invoices show the products' cost and margin; monthly recurring revenue counts
contract products. No stock or purchase orders.

Contract renewals (#35): a contract ends on its end date, renews automatically every 1 to 60 months,
or is evergreen (reviewed yearly), with a notice period. The contract page says when it renews and
the notice date; the server's beat opens a renewal ticket 30 days before, once (the only place that
does; recurring invoice runs do not); the dashboard's "Contract renewals in 90 days" opens the list.

SLA pause and escalations (#30): which statuses pause the SLA clock (Open, Waiting on client, Waiting
on vendor) is a setting under SLA policies; deadlines follow it. Each board can have a manager and
an escalation email. The server's beat escalates a ticket at 70%, 90% and 110% of a running clock's
target, once per level: the manager sees "Escalations N" in the top bar (a list they mark seen), the
ticket lists them, and one email goes for the highest new level (send log kind Escalation, #62) to
the manager's own address (people have an optional email in Settings > Users and My account), else
to the board's escalation email. The sample's manager runs the small Projects board, so the sample
has a handful of escalations; nobody in the sample has an address, so it never emails.

> App: there is no top bar, so no "Escalations N" list, and the ticket page does not list escalations. The server still records and emails them.

Timesheets (#29): weekly (from Monday or Sunday) or semi-monthly periods. Each person sees their
timesheet (a week total, a card per day, every entry, state) and submits it; someone with "Approve timesheets" (Manager
by default) approves it or returns it with a note, never their own. Time on a submitted or approved
timesheet cannot be added or changed (a database rule); a returned one opens again. Every step is
kept, and the dashboard shows the timesheets waiting for approval.

Reports (#36): Tickets (opened, finished, still active, by board, client and tech, ageing), SLA
(met on time and breached per clock, breaches by priority), Utilisation (billable and non-billable
time per tech) and Revenue (invoiced, credited, collected, monthly recurring revenue, by client and
by service) over a date range of whole days in the billing time zone. The store gathers each
report's lists; every figure is counted from its list in `psa_core::reports` (store tests check
both against the source rows). New permission "Reports: view" (Manager and Finance); Revenue also
needs "Money figures: view". Save PDF (psa-pdf) and Save CSV write into the documents folder's
`Reports/` on the desktop that asks.
Reports opens on an overview (#106): a card for each report the person may open, with its area and
one line on what it answers. A star puts a report under Favourites, kept per person with the data
(layout 71). The list on the left has Overview and every report.

Per-node billing (#67), rules in `billing-phase2.md`: node types are asset types with a
billable flag (PC, Laptop, Server, Virtual server, Edge device, Switch, Firewall, Access point,
Printer, Mobile, Other to start; Settings > Node types), Level and Action1 devices get theirs from a
mapping table with a default (a type chosen on the asset is kept by the sync), and a contract's
"Managed nodes" line (a per-node service) holds a rate per node type, carried by templates. Each
month the client's assets are counted once into a kept snapshot (an asset counts for one client a
month, the first snapshot wins; optionally only nodes that checked in), billed one line per type
(count x rate), a typed count for a month winning with its note; the invoice shows the assets
counted and the changes since last period before it is finalized, and recurring runs use the same
snapshot. New permission area Node billing (Manager and Finance). Sample: Orchard Veterinary.

> App: node counts cannot be typed on the client page yet.

Assets (#37): asset types with their own fields (text, number, date, yes/no; Settings > Asset
types; retired, never deleted) and assets per client (type, name, location, serial, warranty end
said in words, notes, field values checked by kind), on the client's page and linked to tickets
(unlinking keeps the link as history). Mostly fed by Level later: an asset may carry an
`external_source`/`external_id` pair (both or neither, unique), and `upsert_asset` adds or updates
by that pair with values by field name (an unknown field is refused, never dropped). New
permission area Assets (Manager and Technician all, Finance view).

Assets page, import and export (#68): Assets in the menu (Assets: view) lists every asset across
clients, paged like the queue: search (name, serial, hostname, notes and any field's value, so an IP
kept in a field), filters (client, node type, billable or not, source manual/Level/Action1/import,
active or retired, warranty ending within N days) and every column sorting both ways (a test in
`apps/rune` checks the columns); open one to edit it, Add asset with a client picker. Export CSV writes the
filtered list to the documents folder's `Exports/` (or Export to... where the person chooses):
UTF-8 with a byte-order mark, the fixed columns (Client, Name, Node type, Serial, Hostname,
Manufacturer, Model, Location, Warranty end, Source, Outside id, Active, Notes) and one
`Type: Field` column per field of the types listed; a cell starting with `=`, `+`, `-`, `@`, tab or
CR gets a leading `'`. Import (new action "Assets: import", Manager and Admin; granted on upgrade)
reads CSV (UTF-8 or Windows-1252, comma, semicolon or tab) or Excel (calamine, MIT): a column
mapping remembered per file layout (the export needs none); client by name or one client for the
file; node type by name (unknown is an error unless "Create missing node types"; a type named by
the file counts as chosen by hand); matching by outside id (source + id), then serial, then client
and name (two candidates are an error, as are two rows for one serial, outside id or asset), and
update, skip or always add; a preview of every row (new, updated, unchanged, skipped, error with
the reason) before anything is saved; the confirmed file is one transaction, planned again and
refused if the counts moved. Imported assets get source `import` and the batch; the history (who,
when, file, counts) undoes the last import while none of its assets changed since (added assets
are deleted, the only delete there is; changed ones put back). 20,000 rows at most; a template CSV
from the import screen. Layout 45 (hostname, manufacturer, model, source, import batch, hand-set
fields; batches with before and after pictures; remembered mappings). Settings > Node types now
also adds, renames and retires node types (the same records as Asset types).

> App: the list and CSV export are there; import and its undo are not.

Card payments (#43), see docs/integrations.md: Stripe as a Payments connector (off until set up
with a secret key; built and tested against a Stripe stand-in only). A finalized invoice with money
owed gets a Stripe Payment Link for its open balance, sent in the invoice email and printed on the
PDF; the server checks Stripe every few minutes (no webhook), records each paid link once as a card
payment with Stripe's fee, and records refunds once each; a refund reopens the invoice balance by the refunded amount (layout 52, #72); a refund of a payment that partly went to credit takes the unused credit back first, then reopens the invoices that credit paid, then the invoice (layout 54, #75). No card data in the PSA. Layout 51.

> App: the card payments panel is read only: no "Make payment link".

Satisfaction surveys (#42), rules in `crates/psa-core/src/surveys.rs`: Settings > Satisfaction
surveys (off until switched on; Change settings). When a ticket first moves to Resolved its contact
gets one email with five mailto links ("Rating N [T-004821]" to the reply address), at most once
per ticket and once per contact in 14 days (1 to 365). Email intake records a rating reply from a
contact of that client on the ticket with the body (quoted text removed) as the comment, never as a
note or a ticket; the first answer counts. A score at or under the low-score line (2) opens a High
follow-up ticket for the same client, assigned to the board's manager (#30) and linked to the rated
ticket. The ticket page shows the answer. Reports > Satisfaction: sent, answered, response rate,
average and low scores by tech, board and client. No web link (it would need a server reachable
from outside). Layout 50 (mail kind `survey`, intake outcome `rating`).

> App: the ticket page does not show the answer.

Projects and tasks (#39), rules in `crates/psa-core/src/projects.rs`: Projects in the menu and a
Projects list on the client page (new permission area Projects: Manager all, Technician view and
edit, Finance view; granted on upgrade). A project belongs to a client, with a status (planned,
active, on hold, done, cancelled: closed projects keep their tasks as they were and are never
deleted), a manager, start and due dates, phases in order and tasks with an assignee, estimate
(hours), status and due date. A task can be worked as a ticket (once): the time logged on that
ticket is the task's actual, its checklists are the ticket's (#54), and resolving the ticket marks
the task done. Estimates against actuals per task (over-runs marked), phase and project. Billing
per project: fixed fee (a milestone per phase, invoiced once as a one-off draft invoice when the
phase is complete; the fee is their sum), time and materials (the tickets' time bills through the
client's contracts as usual) or not billed. Templates copy phases, tasks, estimates and milestones.
An accepted quote becomes a project (#73: chosen lines, fixed fee from the quote or time and materials, billed through the project only). Layout 49.

Schedule and dispatch (#40), rules in `crates/psa-core/src/schedule.rs`: Schedule in the menu (new
permission area Schedule: Manager all, Technician view/create/edit, Finance none; granted on
upgrade). One screen with a People, Day and Week toggle (06:00-20:00, the tech's working hours
shaded): every tech's row for a day, or one tech's calendar for a day or a week. Unscheduled tickets (active, nothing booked from now on;
the tech's own first) are dragged onto a slot (an hour's work; an unassigned ticket becomes that
tech's) or booked with the form. Entries: work, on-site visit (travel before and after drawn as part
of the block), time off, blocked time. Clashes (overlap, during time off, outside the tech's
working hours from the business-hours calendar chosen for them, else the default SLA calendar,
holidays closed) are shown as a stripe on the entry, the reasons in its tooltip and editor, and
never refused. Removing keeps the row. My work on the
dashboard lists what is booked for me today and tomorrow. Export iCal saves a read-only `.ics` of a
tech's entries (30 days back on, UTC, RFC 5545 escaping and folding) in the documents folder's
`Exports/`. Layout 48.

> App: the form lists clashes; there is no tooltip on a block.

Quotes (#41), rules in `billing-phase2.md`: Quotes in the menu (new permission area Quotes,
Manager and Finance; granted on upgrade). A quote is for one client, with a contact, a title, notes
and a valid-until date (30 days by default), and lines from the catalog: products (charge items sold
by the unit, the cost copied for the margin), labour (hours at a labour item's rate), monthly
services (fixed-fee or per-unit) and typed lines. One-off and monthly totals are shown apart with
tax, and the margin for us only. Sending (email with the PDF, or Mark sent) gives the quote its own
number (`Q-00001`, Settings > Invoice numbers) the first time and freezes that version with its tax
rate; a change after that is a new version (`Q-00001 v2`) with a copy of the lines. A sent quote
past its date is Expired: it can be declined but not accepted until a new version is sent. Staff
record the client's answer (who, a note such as a PO number). Accepting creates nothing billable
(#73): from an accepted quote the user makes a project (fixed fee or time and materials, billed
through the project only), a contract (its services) or one-off draft invoices for chosen lines
(`invoices.one_off`, which never takes the place of the client's invoice for the month); each line
is used once, the quote shows where each went and quoted against billed, and a conversion is undone
while untouched (layout 53). Layout 47; the PDF is saved in the documents
folder's `Quotes/`; the send log has the kind Quote.

> App: emailing the quote is not there yet; use Mark sent.

Interactions (#38): calls and emails (inbound or outbound), meetings and notes with a client, with
an optional contact and ticket of that client, logged by the signed-in person and never changed
(a database rule). The client's page has a Timeline (newest first, Show more) merging
interactions, tickets opened and finished, invoices, credit notes and payments; ticket entries need
"Tickets: view" and money entries "Invoices: view" or "Payments: view", filtered on the server.
The ticket page lists its interactions with Log interaction. Logging needs "Clients: create".

> App: the client's timeline is there; logging an interaction is not.

Accounting export (#27): the Accounting screen (new action "Export to accounting", Finance and
Manager). Account codes for each service and charge item and five fixed ones (other lines, sales
tax, receivable, payments received into, credit notes), history kept. An export batch takes the
finalized invoices issued, credit notes issued and payments received in a range (by default only
records no earlier batch took), is refused while a code is missing, and keeps its records and the
codes it used for good (layout 40). Files go to the documents folder's `Exports/`: a generic CSV
(one row per invoice line, invoice tax, credit note and payment, naming the account credited and
debited; its totals equal the batch's), and for Nummly, which imports lists rather than invoices
(File > Import list), the batch's customers and its services and items with their income
accounts, in headings Nummly's own `guess_mapping` maps without help (checked by running
nummly-core on the files; Nummly unchanged).

Create a client from an unmapped outside group (#88): every connector's mapping table has Create client per row and Create clients for all unmapped (preview first, sub-groups follow their parent, a matching client is suggested instead of a duplicate), and asset import can Create missing clients; needs Clients: create.

> App: the mapping tables do this; asset import is not there.

Integrations (#70, `integrations.md`): Settings is grouped into sections (Company, People and
access, Tickets, Billing, Assets, Email, Integrations). Every outside service is a connector on one
framework. A registry on the server describes each connector's fields, secrets, test, check, dry
run and schedule. The Integrations overview is a searchable catalogue (Connected, Failing,
Available, categories), and each connector's page, its roles-grid row (view, change settings, run
now) and the dashboard's "is failing" line are drawn from the registry. Every connector gets the
same plumbing: secrets kept on the server, a schedule that backs off while failing, a 90-day run
log, a client mapping table, a dry run and an on/off switch. A new connector is its own module
plus one registry line.

Level.io (#24, `integrations.md`): Settings > Integrations > Level holds a read-only API key (kept on the
server, masked, never sent to a desktop), how often the server checks Level (every 2 minutes by
default) and which client each Level group belongs to. Each check brings devices in as the client's
assets and opens one ticket per active alert on the Alerts board (severity sets the priority);
a resolved alert adds a note and, if set, resolves the ticket. A team server can also take Level's
signed webhooks when turned on. Built and checked against a local stand-in (`crates/psa-standin`),
and since tested with a real Level account.

Action1 (#25) and email intake (#23), also in `integrations.md`: Settings > Integrations > Action1 reads
patch status read-only (a Patch panel on each client's page); Settings > Integrations > Email intake reads a
support mailbox over IMAP (mail from a contact opens a ticket, replies thread by reference,
strangers wait in Unsorted mail, attachments kept, HTML shown as plain text). Both built and
checked against local stand-ins, not yet against real accounts.

> App: there is no Unsorted mail screen yet, so mail from strangers cannot be worked from the app.

Quote milestones keep taxable and non-taxable parts apart (#90): a fixed-fee milestone made from a quote that mixes both is invoiced as two lines, tax only on the taxable one (layout 56, `project_phases.milestone_exempt`).

Alerts need a minimum severity before a ticket opens (#91): the connector page's "Open tickets for alerts of at least" (information, warning by default, critical); lower alerts are recorded (layout 57, `level_alerts_seen`), counted in the run log and open a ticket once if they rise.

Automations (#76, `automations.md`): Settings > Automations (Automations: view/edit), rules of when/if/then run on the server, with a run log saying why, a dry run and loop protection (layout 58).
Custom statuses and priorities (#77, `statuses.md`): Settings > Statuses and Priorities; the company's own rows (name, colour, kind, SLA pause, order, per board) that tickets, the queue, SLA, reports, the dashboard and automations follow by id (layout 61).

Templates (#78, `templates.md`): Settings > Document templates (Templates: view/edit). The invoice, quote and credit note PDFs (a layout choice, logo, wording, footer, payment text) and every email the PSA sends (invoice, quote, credit note, reminder, ticket reply, survey, escalation, and the company's own emails for automations) are built from templates with documented `{placeholders}`; an unknown placeholder cannot be saved, a missing value prints empty with a warning in the live preview, every save is kept in a history (who, when), and Reset to default goes back to exactly what was printed before (golden-file tests). Credit notes have a PDF and an email for the first time. Automations can send email from a template, send a canned reply and add a charge (layout 60).

Credit expiry (#83, `credit-expiry.md`): a credit on account can have an expiry date (company default in Settings > Credits, a date on the credit note form, or Set credit expiry on the client page; new permission Set credit expiry for Manager and Finance). The server's beat writes an Expired line in the credit history the day after the date (catching up once after downtime), expired credit is never offered for applying and is out of every balance, and one reminder email per credit goes from the Credit expiry reminder template (layout 62).

> App: a credit's expiry cannot be set or changed on the client page.

Queue columns and merging tickets (#80, `queue-columns-merge.md`): each person chooses and orders the queue's columns (Columns button; saved on the server per person; Ref and Title always show), the Status and Priority columns are sized to the longest name so a status is never cut off, and a duplicate ticket is merged into another of the same client (new permission Merge tickets for Manager and Technician): the duplicate is closed, read-only and points to the survivor, which shows both timelines, the time and the charges; nothing is moved, and a merge is permanent (layout 63).

> App: neither choosing columns nor merging is there yet.

Ticket watchers and teams (#79, `teams-watchers.md`): Settings > Teams (permission Manage teams, Manager) makes groups of people; a ticket has an optional team and its assignee must be in it (refused by name, kept by the schema); the queue filters by team, My teams, No team and Watching and has an optional Team column; people watch a ticket (or add another watcher) and the server's beat emails each watcher one digest per ticket per beat, never to the author, never twice, from the Ticket watcher email template (layout 64). The Windows build now writes a BUILD.txt naming its commit, like the Linux build.

> App: Settings > Teams is there; the queue's team filters and column and the ticket's watchers and team are not.

Ticket assignment history (#93, `assignment-history.md`): every assignee and team change is kept (who, when, from, to) by schema triggers, shown in the ticket's timeline, listed in Reports > Assignment changes (Tickets: view; figures equal the list), added to the watcher digest, and an upgraded file starts each ticket with its current assignee as the first entry (layout 65).

Labour-type time requirements (#84, `time-rules.md`): Settings > Time rules (permission Manage time rules, Manager) sets, per work type or hourly charge item, a minimum time, rounding (up or nearest, to 5/6/10/15/30/60), a minimum per visit and a required note; every way of logging time follows them, the entry keeps the minutes worked, and the screen shows what will be saved before saving (layout 66).

Cost rate per tech and profit (#81, `cost-profit.md`): Settings > Cost rates (permissions See costs and Set cost rates: Manager and Finance, never a Technician) keeps each person's hourly cost by date; time has a cost (minutes x the rate on its day) and a price (its invoice line); Reports > Profit shows revenue, product cost, labour cost, profit and margin by client, contract, service and project, with every figure equal to its list (layout 67).

Shell (#98): the side menu is in groups (Work, Clients, Money, Insight, Settings last) with icons and collapses to icons only (kept per person on the server, layout 70); one search box in the header (Ctrl+K or /) finds tickets, clients, contacts, invoices, quotes, assets and Settings pages, only what the role may open; one + New menu offers what the role may create; the user menu holds My account, Theme and Sign out; the key hints are in the ? popover.

> App: the side menu is a plain list; there is no search box, + New menu, user menu, ? popover or Sign out. A button under the menu switches light and dark.

## Working on the code

Desktop work goes in `apps/rune`. [The app's notes](../apps/rune/README.md) say how a screen is put together. Keep business rules in the Rust crates. Classify each new server command in the role guard and deny agent access unless explicitly approved and tested as read-only. A new Settings page goes in `PAGES` in `apps/rune/src/settings/mod.rs`, with its search words. The app reads server answers into its own structs, so check the screens after renaming a field. Test schema changes against old files and a fresh install, using invented records only.

### Checking a change

See [building](building.md) for what you need. From the repository root:

```sh
cargo test --locked --workspace
cargo build --locked -p psa-server -p psa-standin
cd apps/rune
cargo test --locked
cargo test --locked --features live
cargo build --locked
```

For each screen you change, draw it (`--scene <name> --snap`) and look at the picture.

Never use PSA Live, or a copy of real data, for development, tests or screenshots. Report the commands you ran, the pass and fail totals and what was not tested.

Before review run `git diff --check` and inspect staged files for local records, screenshots and secrets. Use [private reporting](../SECURITY.md) for sensitive findings. Do not publish a release or change repository visibility as part of a pull request.
