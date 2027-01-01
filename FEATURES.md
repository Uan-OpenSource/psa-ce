# Uan PSA CE: features

What the app can do today, by area. Alpha: see the [README](README.md) for what is built and tested.

"Server/CLI only" marks something the server or the `psa` command does but the desktop app does not offer.
Things the app does not do yet are not listed here: see [docs/rune.md](docs/rune.md).

## Platforms and versions

- Linux: built and checked on Ubuntu 24.04 under WSL2.
- Windows: the sample app installs, starts and uninstalls on Windows 11; little else has been tried there.
- Mac: not built.
- PSA Sample: the sample app, with invented data, for trying it out.
- PSA Live: the same app for real records. It never makes sample data.

## Signing in and working in the app

- First run makes the first administrator, from a person already in the file or someone new, with a username and password, and then leads to Settings, Users.
- Asks before unsaved changes are dropped: the asset form, a contract and the Settings pages.
- Sign in with a username and password.
- Join a team server or work on this computer only, from the sign-in screen.
- Light and dark themes, or follow the computer's setting.
- Side menu shows only the screens your role allows.
- A search box (Ctrl+K) over the tickets, clients, contacts, invoices, quotes and assets your role may open.
- "+ New" starts a ticket, client, contact, quote, project or asset; a contact is for the open client.
- A calendar beside the date boxes; dates can also be typed.
- Sign out.
- Keys: N starts a new ticket, Escape goes back, Ctrl+S saves Settings, Our company and a connector page, Ctrl+Enter adds a ticket update, Ctrl+Shift+Enter resolves and closes.

## Tickets

- Queue: open tickets in working order, up to 500 rows, with a search. Coming back to it keeps the place you had scrolled to.
- Queue views: All, Mine or Unassigned.
- Queue opens narrowed to a client, board or priority from a client page or a dashboard figure, with a chip to clear it.
- New ticket: client (type to find; every match can be scrolled to), contact, template, title, board, category, priority, assignee and description.
- Ticket templates fill in New ticket (set up in Settings).
- Ticket page: timeline of updates, with internal notes, public replies and the client's replies.
- Update kind and canned responses for each update.
- Time on an update, typed or from the running timer.
- A public reply can be emailed to the contact. Email has not been tried with a real mail account.
- Timer: start and stop, with a work type. Starting one here stops a timer running on another ticket, and says so.
- Log time: minutes, what was done, work type, billable or not.
- Change status, priority and assignee, if your role may edit tickets.
- Shows client, contact, board, due date, tags and "waiting on".
- SLA: response and resolve targets, the policy, the clocks and an Overdue mark.
- Resolve and close.
- Save an attachment that came with a ticket's email to the Attachments folder.
- Change board, category, due date, tags and "waiting on".
- Team and watchers; watch or stop watching.
- Checklists: add one from a template and tick its items.
- Linked tickets and linked assets.
- Charges: add and remove them, and choose what an update's time is charged as.
- A preview of what the time rules will do before time is logged, on an update, and while the timer runs.
- The client's prepaid hours, overdue invoices and SLA escalations on the ticket.
- Interactions (calls, emails, meetings, notes) on the ticket, and logging one.
- The satisfaction survey's answer, with its follow-up ticket.
- A timer running on another ticket shows at the top of the ticket, and opens it.
- Merge a ticket into another, and see what was merged in.

## Schedule

- Views: People (everyone's day), Day, and Week for one person.
- Today, and step one day or one week earlier or later.
- Working hours shown for each person.
- Unscheduled tickets beside the calendar, in a side panel, a table or a drawer. Filter by Mine, Unassigned or All, and search.
- Book a ticket by dragging it onto a time, or with its Book button.
- New entry form: entry kind (such as time off), person, ticket, title, start and end, travel before and after, and a note.
- Drag a booking to move it, or drag its edge to change its length.
- Clashes are shown. The entry is saved anyway.
- Point at a booking to read its times and clashes, and at ⓘ for how to book.
- Remove an entry, if your role may delete entries. Open its ticket from the form.
- Export iCal (Day and Week): a read-only calendar file for one person's bookings.

## Time (timesheets)

- My timesheet: move between periods, with a card for each day and the week's total.
- All entries of a period in one list.
- Submit a period for approval.
- A returned timesheet shows the return note.
- To approve: approve (which locks the time) or return it with a note.
- The period kind is set from the Timesheets screen by people who may change settings.
- Time rules in Settings: minimum time, rounding and a required note, per work type or charge item.
- Cost rates in Settings: what each person costs an hour, from a date. Used by the profit report.

## Projects

- Project list, with a client filter and a toggle for done and cancelled projects.
- New project, or from a saved template.
- Project: title, client, status, billing (fixed fee by milestones, time and materials, or not billed), manager, start and due dates, and a description.
- Phases, with a milestone amount on fixed-fee projects.
- Mark a phase complete, then invoice its milestone as a draft invoice.
- Tasks in a phase: title, description, estimate in hours, assignee and due date. Logged hours are shown against the estimate.
- Work as ticket: turn a task into a ticket, then log its time there.
- Save a project's phases and tasks as a template.
- Done and cancelled projects stop their tasks from changing.

## Clients

- Client list with a search, and a count of open tickets for each client.
- Sort the list, choose and order its columns, save views (pin and share them), and right-click a client to open it, show its tickets or start a ticket.
- New client. Edit a client's name and phone.
- Client page: summary with balance, prepaid hours, credit on account, total invoiced, open tickets and contracts.
- Add contacts and sites, and edit the client's notes.
- Billing on the client page: schedule with a preview, tax region, payment terms and billing email.
- The recurring invoice plan, and its run history.
- Record usage counts for per-unit contract lines.
- Add, change and remove recurring tickets.
- The client's projects and assets; an asset opens on the Assets screen, and Add asset starts one there.
- Sell prepaid hours from the client page; they are billed on the next invoice.
- Set, change and clear the date a credit on account expires, with how long it has left.
- Managed node counts: record a count for a month and node type, and see the typed counts.
- Log a call, email, meeting or note from the client's timeline.
- Timeline of interactions, tickets and money, with filters and Show more.
- New ticket and Show tickets buttons go to the Queue for that client.

## Assets

- Asset list, sortable by column, paged 200 at a time.
- Choose and order the columns, save views (pin and share them), and right-click an asset to open, retire or restore it.
- Search by name, serial, hostname, IP and notes.
- Filters: client, node type, billable, source, warranty ending soon, and state (Active, Retired or All).
- Add an asset, and edit it.
- Retire and restore an asset. Nothing is deleted.
- Asset card: name, client, warranty, node type, serial, hostname, make and model, location, notes, and the fields of its type.
- Export CSV: the list as filtered and sorted.
- Export to: the same CSV, saved where you choose.
- Import template: a blank CSV to fill in.
- Import from CSV or Excel: preview every row, choose where columns go, then import; the last import can be undone.
- Asset types and their fields are set up in Settings. Retired types and fields are kept.
- Level devices arrive as assets (server/CLI only, through the Level connector).

## Quotes

- Quote list, with a client filter, and New quote.
- Quote: client, contact, title, valid-until date, and notes printed on the quote.
- Lines: product, labour, service (monthly), or other. Each has an item from the catalogue or typed text, a quantity or hours, a price and a tax flag.
- Totals show one-off and monthly amounts, margin and tax.
- Save as a draft. Mark sent numbers the quote and freezes that version. Email the quote to a contact from a sent or unsent quote.
- Record the client's answer (accepted or declined), who answered and a note such as a PO number.
- New version from a sent quote.
- Save PDF to the Quotes folder.
- Throw away a draft that was never sent.
- From an accepted quote: make a project (fixed fee or time and materials), make a one-off draft invoice, or make a contract from a start date.
- Each thing made from a quote can be opened, or undone to free its lines.

## Contracts

- Contract list, with a client filter, and New contract.
- Contract: client, name, start date, and an end date or no end date.
- Renewal: ends on its end date, renews automatically, or evergreen (reviewed yearly). Renewal term and notice days for renewing contracts.
- Product lines and service lines, with the invoice description, price and quantity.
- Services charged per node type, counted monthly, or as a monthly fee. Per-unit services can count only nodes that checked in with the RMM.
- Start a contract from a saved template, or save its lines as one.
- Edit a contract. End a contract by its last day billed or an end date.
- Unbilled time for the contract, with its totals.

## Invoices and payments

- Invoice list with figures that filter it, and a state filter: drafts, finalized, open, overdue, or paid in the last 30 days.
- Filter by client. Step through the list with the arrow keys or j and k.
- Generate drafts for all clients for a billing day, or one draft for one client.
- Draft: edit lines (description, amount, taxable), add a line, or add a product.
- Pending ticket charges: add the ticked ones, all of them, or one, to a draft.
- Delete a draft.
- Finalize: gives the invoice its number and locks it.
- Finalized invoice: read only. Open PDF or Show in folder.
- Record payment: method, amount, date and reference.
- Payments list with paid amount and balance due.
- Issue credit note: amount, a reason printed on it, and an optional expiry date. Credit note PDF.
- Apply the client's credit on account to an invoice.
- Overdue reminders listed on an invoice. The server sends reminders by email on the days set in Settings. Email has not been tried with a real mail account.
- Email an invoice, a payment reminder or a credit note, choosing the recipient.
- Card payments panel (Stripe): the payment link and what was paid by card. Make payment link makes one for the balance due. The server also makes one when the invoice is emailed. Not tried with a real Stripe account.
- Sort the list by any column, choose and order the columns, save views (pin and share them), and right-click an invoice to open it, open its PDF or show only that client's.
- Money owed: each client's balance by age (current, 1 to 30 days, 31 to 60 days, over 60), and each client's invoices, opened at the oldest unpaid one.

## Accounting export

- Accounting screen, for people with the export permission.
- Batch for a date range, or a quick range such as last month or this year.
- Leaves out records an earlier batch took, unless you untick that.
- Preview of invoices, credit notes and payments in the batch.
- Shows which records lack an account code, and where to set them.
- A batch keeps the codes it was made with.
- History of batches: number, range, who made it, and what it took.
- Files: a CSV with one row per invoice line, tax, credit note and payment, each with its accounts.
- Files: Nummly customers and Nummly items, for import as lists.
- Account codes for each kind of record, saved with Save codes.

## Reports

- Reports overview with a card for each report. Star reports to make them favourites. Favourites follow you to other computers.
- Reports: Tickets, SLA, Utilisation, Revenue, Satisfaction, Profit, and Assignment changes.
- Revenue, Profit and Assignment changes also need their own permissions.
- Set a date range, or a quick range.
- Open PDF, Save PDF or Save CSV.

## Dashboard

- First screen after sign-in. Shows only what your roles allow.
- Banner for each failing integration, with a button to its settings page.
- Key figure tiles. Press a tile to open its list; point at it to read what it counts.
- My work: your open, overdue and soonest-due tickets, tickets waiting on us, your hours today and this week, your running timer, and your bookings today and tomorrow.
- Service: open tickets by board and priority, SLA figures, tickets needing attention, today's counts and averages.
- Money: unbilled time, overdue invoices, money owed by age, drafts to finalize, paid this month, monthly recurring, and renewals in the next 90 days.
- Active timers, with Stop (asks for a reason). Also lists timers stopped by someone else.
- Settings > Dashboard sets when a ticket is stale, whether a parent ticket waits for its children, and when a timer counts as long.

## Email

- Settings > Email: mail server, sender, a test email, and a send log.
- Sent email is retried by the server if it fails (server/CLI only).
- Ticket replies can be emailed to the contact.
- Payment reminders are sent by the server by email on the days set in Settings.
- Email intake (Settings > Email intake): reads an IMAP mailbox on a schedule, with a password or app password. The mailbox is only read, so messages stay unread.
- Email intake outcomes: new tickets, replies to tickets, and mail held in an Unsorted list.
- Unsorted mail screen: assign a held message to a client, or discard it.
- Email settings and intake have not been tried with real mail accounts.

## Integrations

- All integrations: each connector you may see, with its state and last success. Filter by Connected, Failing or Available, or search.
- Test and Check now buttons on each connector card.
- Each connector page: an on or off switch, its fields, Save, Test connection, Check now, and Dry run where offered.
- Secrets are kept on the server and never shown again. Typing a new value replaces it.
- Groups from an outside service are mapped to clients, or new clients are created for them.
- Run log kept for 90 days.
- Level (RMM): devices become assets, active alerts become tickets, and alerts can resolve tickets. Checked on a schedule.
- Action1: groups mapped to clients. Read only: nothing is sent to Action1 except reads.
- Email intake: see Email above.
- Stripe: finalized invoices with a balance get a payment link, from the invoice's card payments panel or when emailed. Not tried with a real Stripe account.
- Level has been tested with a real account. The other outside services have only been tried against local stand-ins.

## Agent access, command line and MCP

- Server/CLI only: `psa` reads your PSA from a terminal, for example `psa tickets`, `psa client` and `psa owed`. `--json` gives JSON.
- Server/CLI only: `psa mcp` serves the same reads to an assistant over MCP.
- Reads only. Nothing can be changed from the CLI or MCP.
- What an agent may read depends on the role it is given. A refusal names the missing permission.
- In the app: Settings > Team server > Agents. Make a code for an agent with a name and role.
- Connect with `psa connect ADDRESS CODE`. `psa status` shows which PSA it is connected to.
- The app or the server must be running for the CLI to read.

## Settings

- Five groups in the settings menu: Company, People, Tickets, Billing and Integrations.
- Search settings by page name or by a field's name.
- Company: Our company (name, address, tax number, payment text and logo), Dashboard, Documents folder, Asset types, Email, and Team server.
- People: My account, Users, Roles, and Teams.
- Tickets: Boards, Statuses, Priorities, Ticket numbers, Business hours, SLA policies, Work types, Canned responses, Checklists and templates, Time rules, Automations (rules with a dry run and a run log), and Satisfaction surveys.
- Billing: Cost rates, Services, Charge items, Templates, Document templates, Tax rates, Invoice numbers, Payment reminders, Credits, and Node types.
- Integrations: All integrations, and each connector's page.
- A page you can see but not change says so, and its controls are dimmed.
- Most pages have their own Save button.

## Roles and permissions

- Each person signs in with their own username and password.
- Users: add a user, set a password, deactivate a user, and set roles. The list sorts, with a choice of columns and saved views.
- Roles: create, edit and delete roles. A permission grid by area (view, create, edit, delete) and named actions.
- Integration permissions per role, so a role can use or see each connector.
- The side menu, the dashboard and every screen check the person's roles.
- Teams: groups of people a ticket can be assigned to, set up in Settings.

## Team mode

- Alone: the data is on this computer, and no network port is opened.
- Share from the app: Settings > Team server > Share this PSA with my team. This computer stays on with the app open.
- Make a code for each other computer on that page. A code works once, within 24 hours.
- Join: choose Join a team server at sign-in, and type the address and the code.
- Connections are encrypted. Every request is checked against the signed-in person's roles.
- The open screen reads the data again when others change it, keeping what is being typed. New ticket and Settings forms (other than Team server) do not.
- Server/CLI only: run a team server with `psa-server --data DIR`, and make a code for a computer with `--enroll NAME`.
- Not tried on Windows.

## PSA Live

- Built with the `live` option. It is titled PSA Live and never makes sample data.
- Uses its own data folders. It can use the data of the earlier PSA Live app, but copy it first.
- Windows: an installer per user, with no administrator prompt. It does not touch data, settings or documents.
- The PSA Live build and installer have not been run on Windows yet.

## Files, PDFs and documents

- PDFs: invoices, credit notes, quotes and reports. Open them, or save them to a folder.
- CSV: report data, the accounting batch, and the asset list.
- iCal: a person's bookings, for a calendar app.
- Files go to the Documents folder: `PSA Sample` or `PSA Live`, in folders such as Invoices, Quotes, Reports, Exports and Attachments.
- Settings > Documents changes the folder, or goes back to the default.
- Ticket attachments: save an attachment that came with a ticket's email.
- Company logo on invoices, quotes and credit notes, with a size and a show or hide setting.
- Document templates: the wording and layout of the invoice, quote and credit note PDFs and their emails. The preview uses sample data and shows the template's version history.
- Contract templates: standard contract plans that new contracts start from.
- Asset import template: a blank CSV to fill in, and import from CSV or Excel.
- The app does not back up data. Copy the data folder yourself.
