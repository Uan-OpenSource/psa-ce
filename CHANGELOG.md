# Changelog

Every version has an entry, released publicly or not. The entries before 0.1.0 are grouped by date.

## Unreleased

## 0.2.1 alpha (2027-01-02)

- An email address you removed from an invoice or a quote is no longer put back when the screen
  reads the data again, so **Email** cannot send to it.
- Closing the window with unsaved changes in an asset, a contract or a Settings page asks first, as
  does choosing another row within a Settings page.
- No empty Sign in box while the data opens.
- A recurring ticket that has opened today shows the following date as its next, and its button
  reads "Open ticket".
- The client page no longer lists a late ticket a second time under "Oldest open".

## 0.2.0 alpha (2027-01-01)

- The app icon fills more of its tile, so it is no longer tiny on a dark taskbar.
- The ticket page shows the time rules' verdict for a running timer, the client's prepaid hours,
  overdue invoices and SLA escalations, interactions (and logs them), the satisfaction survey with
  its follow-up ticket, and a timer running on another ticket. Ctrl+Shift+Enter resolves and closes.
- The Queue keeps its scroll position when you come back, and New ticket lists every matching client.
- The first run asks who you are, or takes someone new, and then leads to Settings, Users.
- Leaving a changed asset, contract or Settings page asks before the changes are dropped.
- "+ New" has "Contact", for the open client.
- A client on Money owed opens at the oldest unpaid invoice, not at a draft.
- Sell prepaid hours, set a credit's expiry, record node counts and log interactions from the
  client page.
- The lists of clients, assets, invoices and users sort, choose columns and save views; clients,
  assets and invoices have a right-click menu. Make payment link on an invoice (Stripe, not tried
  with a real account). Pointing at a schedule block or a dashboard figure says more.
- The reason typed for stopping someone's timer is no longer wiped when the dashboard refreshes.
- A refresh no longer takes the cursor out of the box being typed in on Invoices, Projects,
  Contracts and Quotes. On an invoice, the keys went nowhere and **Record payment** could record the
  whole balance instead of the amount typed.

## 0.1.0 alpha (2026-12-31)

The first alpha of Uan PSA CE as a Rust and Rune app. Expect faults, and do not rely on it for real
records yet.

- The desktop app is rebuilt in Rune; the Tauri and React app is gone. The server, rules and data
  file are unchanged.
- New in the Rune app since the entries below: emailing invoices, credit notes, quotes and payment
  reminders; the Unsorted mail screen; on tickets, merge, checklists, watchers, charges, links and
  changing board, category, due date and tags; editing client billing, recurring tickets and usage
  counts; asset import with undo; search, a + New menu, Sign out and date calendars; screens that
  refresh when someone else changes something.
- The sample app is now PSA Sample (`psa-sample`), with its own data folder, and no longer follows
  `PSA_DATA`.
- Libraries, Rust and Rune are up to date.
- On an invoice, a payment amount, date or credit being typed is no longer replaced when the screen
  refreshes, which could record a payment for the whole balance.
- A contract, quote or project you start editing just as the screen refreshes is no longer closed
  or reset.
- Packages carry the licence and the notices of other people's parts.
- The window opens maximized, so it fits smaller and scaled screens.
- Known gaps are listed in [docs/rune.md](docs/rune.md). Outside services (email, Level, Action1,
  Stripe) have only been tried against stand-ins. Not tried on a Mac. On Windows 11 only
  installing, starting and uninstalling the sample app has been checked.

## Before 0.1.0

### 2026-12-29 to 2026-12-30

- Removed the Tauri and React app, the TypeScript type generation and the scripts that served them. The project is Rust and Rune only. PSA Live keeps the same data and settings folders.
- Removed the offline issue snapshot and the script that made it.
- Moved the desktop app from Tauri and React to the Rune framework (`apps/rune`): sign-in and first run, Queue, ticket page, New ticket, Schedule, Clients, Assets, Projects, Timesheets, Quotes, Contracts, Invoices, Money owed, Accounting, Reports, Dashboard, all 37 Settings pages and team mode. The server, rules and data file are unchanged.
- Some things the older app does are not in the new one yet, among them emailing invoices and quotes, ticket charges, merging, watchers, recurring plans and asset import. The full list is in [docs/rune.md](docs/rune.md).
- Added scripts that build PSA Live, per-user Windows installers and a Linux AppImage. No Windows build has been run on Windows.
- Changing a client's name or phone, and a contact, is new.
- Rewrote the README and added a manual, build and engineering notes and new screenshots.

### 2026-12-29

- Added a Side, Table and Drawer layout for the schedule's unscheduled tickets, with search, whose tickets and due times.
- Reports now opens on an overview with a card for each report. Star the ones you use most to keep them at the top; favourites follow you between computers. The report pages and their figures are unchanged.
- Made Schedule one screen with a People, Day and Week toggle. Blocks lead with their title and keep a readable size, a clash is a red stripe down the block instead of a line that hid the title, and a short entry is drawn big enough to read.
- Showed timesheets as a week total with its billable share and a card for each day; the sortable table is under All entries.
- Gave Settings its own menu in five groups (Company, People, Tickets, Billing, Integrations) with a back link and a search by page or field name; it fits 1366x768, and the app menu shows as icons while Settings is open. Every page now has the same header and cards with a title and a help line. Teams is under People, Email and Asset types under Company, Node types under Billing and Satisfaction surveys under Tickets.
- Picking the same Settings page from the header search a second time now opens it again.
- Re-laid out the dashboard: each key tile says what it opens, My work and Service end level, and the long list of service figures is now four named groups (SLA, Needs attention, Today, Averages). Every figure still opens its list.
- Reworked the ticket page: status, the timer and Log time now show on opening a ticket at 1440x900. The right column is folding cards (Time and Details open at first; the choice is remembered), and Resolve and close and Merge moved to an Actions menu in the ticket header.

### 2026-12-28

- The header search and the ticket picker in + New > Time entry find a ticket by its number typed alone, a single digit included.
- + New > Contact starts on the client open on the Clients screen.
- The header search now finds the Integrations pages, and more of the fields on the Settings pages; a local check keeps that list complete.

### 2026-12-26

- Keep invoice selection within the filtered list and hide the previous draft while the selected invoice loads.

- Added contributor and security guidance, issue forms, a pull request checklist, local test instructions and weekly dependency reviews.

### 2026-12-24 to 2026-12-25

- Added the Uan logo and application icons, Uan Light and Uan Dark. New installations default to Uan Dark without changing saved preferences.
- Fixed dashboard overflow for bookings with travel times and warnings.
- Corrected test timing around finalized invoices and midnight.

### 2026-12-22

- Added PSA Live with its own data folder and no sample seeding.
- Added the read-only CLI and MCP server with role checks and request logging.

### 2026-12-14 to 2026-12-17

- Built the desktop workflow for clients, tickets, time, contracts, invoicing, PDF output and payments.
- Added team access, role-based permissions, shared tables, saved views, grouped navigation and theme selection.
