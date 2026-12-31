# The app: where it stands

The desktop app is `apps/rune`, drawn with [Rune](https://github.com/anomalyco/rune). It replaced an
earlier Tauri and React app, which has been removed. This page says what the app has, how it is
packaged, and what it does not have yet.

## What it is built on
The crates (store, server, permissions, PDFs, CLI) and the data file. The app calls `Server::call`,
so rules and permissions are the server's.

## Where it stands (2026-12-30)
- Screens: sign-in and first run, Queue, ticket page, New ticket, Schedule, Clients and the client
  page, Assets, Projects, Timesheets, Quotes, Contracts, Invoices, Money owed, Accounting, Reports,
  Unsorted mail (in the menu while mail waits), Dashboard (the screen after sign-in).
- Settings, with its grouped menu and search: all 37 pages. The menu lists the pages the person may
  see, and the connectors the server says they may see.
- A failing integration on the Dashboard now has its button to the connector's page.
- Email: invoices, payment reminders, credit notes and quotes are sent from their screens, to a
  typed address or a contact picked from the list. Tried only against a stand-in mail server.
  Sending holds up the app's other questions until the mail server answers.
- Saving files: invoice, credit note, quote and report PDFs, report, accounting and asset CSVs, the
  asset import template, the schedule's iCal file, ticket attachments and the company logo. The
  rules are `crates/psa-files`. The Rune app's default documents folder is
  `Documents/PSA Sample`, apart from PSA Live's. Its file dialogs on Linux need the desktop's
  XDG portal; none has been tried on a real desktop or on Windows. `PSA_PICK` and `PSA_NO_OPEN`
  (debug builds) stand in for the dialog and the opening in the window checks.
- Team mode: working alone, sharing the data file, or joining a team server
  (`psa_server::host`).
- The integration and team checks need `cargo build -p psa-standin -p psa-server` at the top of the
  repository.
- On Windows 11 the sample installer and app have been installed, started and uninstalled (2026-12-31). Nothing further, and not PSA Live.- PSA Live, the installers and the Linux package are built by scripts in `apps/rune` (see
  Packages below). Of the Windows ones, only the sample has been run there.

## Packages
From `apps/rune`; results only in `apps/rune/dist` (ignored by git), nothing is copied to Downloads.
The builds run at `nice -n 19` on 4 cores (`JOBS`).

| Script | Output in `dist/` |
|---|---|
| `scripts/build-windows.sh` | `windows-sample/`: `psa-sample.exe`, `PSA-Sample_<version>_x64-setup.exe`, `psa-server.exe`, `BUILD.txt` |
| `scripts/build-windows-live.sh` (clean tree only) | `windows-live/`: `psa-live.exe`, `psa.exe`, `PSA-Live_<version>_x64-setup.exe`, `BUILD-live.txt` |
| `scripts/build-linux.sh` (builds HEAD) | `linux/`: `PSA-Sample_<version>_amd64.AppImage`, `psa-server`, `psa`, `BUILD.txt` |

**PSA Live** is the `live` cargo feature (`src/edition.rs`): title PSA Live, never sample data,
documents in `Documents/PSA Live`, and the two folders of the earlier PSA Live, so that existing
data is used where it is:
- `%APPDATA%\PSA-Live` (or `PSA_DATA`): `psa.db` and its `-wal`, `-shm` and upgrade backups.
- `%APPDATA%\tech.psa.live`: `team.json`, `device/` (this computer's key), `server/` (the
  certificate and enrolled computers and agents, when sharing), the servers it trusts,
  `desktop.json` (the documents folder choice), and now `rune-ui.json` (the schedule's layout).

What the earlier app kept in its WebView (`%LOCALAPPDATA%\tech.psa.live`: column choices, folded
cards, the schedule's layout, the last work type) is not carried over. A file that cannot be opened
shows the reason and nothing to fill in.

Before using it in place of the earlier app for real work: close it first (two apps on one file both run the
server's schedule, and only one can share on the port), take a copy of both folders, and see the
"Still missing" lists below.

The Windows exe is about 76 MB and its installer 21 MB. The AppImage has been
started on a hidden display; on Windows only the sample app and its installer have been run.

Check, on Linux only: `cargo test --features live` in `apps/rune`.

**Installers** (`installer/psa.nsi`): per user, no administrator prompt, in
`%LOCALAPPDATA%\PSA Live` or `PSA Sample`, a Start menu shortcut and an optional desktop one. They
never touch the data, settings or documents folders, also not when removing. A running app is
asked to be closed. There is no "delete app data" box, silent update mode, or
reinstall or downgrade page.

## Team server
Solo, sharing and team mode are `psa_server::host`; the app has the join form, the "cannot be
reached" screen and Settings, Team server (with agents).

- When others change the data, the open screen reads it again, keeping what is being typed.
  New ticket and the Settings forms are not read again.
- Not tried on Windows.

## Still missing on first run
There is no "Who are you" list with "Someone new", and no "You are the administrator" page leading
to Settings, Users: the app has buttons for the people in the file and goes straight to the
Dashboard.

## Still missing on the ticket page and New ticket
Ticket page:
- A preview of the time rules for the Timer section (there is one under Log time and on an update), and the client's prepaid hours.
- Interactions.
- The satisfaction survey line and its follow-up ticket.
- The client's overdue-invoice banner and the SLA escalations.
- Ctrl+Shift+Enter to resolve and close (the button is there).
- The header's chip for a timer running on another ticket (starting one here still stops it and
  says so).
- Going back to the Queue does not keep its scroll position.

New ticket:
- The client list shows the first 8 matches.

## Still missing on the Schedule
- The calendars choose a day; times are typed, as in `2026-12-29 09:30`.
- The text shown on pointing at a block (times and clashes; the form lists the clashes), and the
  ⓘ note on how to book.
- A clashing day in Week does not widen: its blocks share the column.

Different on purpose: pressing an unscheduled ticket opens it; a booking can also be made longer or
shorter by dragging its edge; the chosen view and day are kept on coming back from a ticket.

## Still missing on Clients and the client page
A card's button opens its form: **Change billing** (schedule with its preview, tax region, payment
terms, billing email), **Change the plan** (recurring invoices), **Record a count** (usage), and
adding, changing and removing recurring tickets. An asset opens on the Assets screen, and **Add
asset** starts one there for this client.

Still read only:
- Selling prepaid hours; setting, changing and clearing a credit's expiry (and its "expires in"
  note).
- Recording node counts; the list of typed node counts.
- An asset's tickets, and following the RMM.

Not there:
- Logging an interaction from the timeline.
- The client list's column choice, sorting, saved views and right-click menu.
- Coming back from a ticket or New ticket keeps the client and the search, but the page starts at
  the top again.
- A new client is shown, but the list is not scrolled to it.

Not seen with data: the Patch panel (the sample data has no Action1 organization).

Different on purpose: the summary comes first and billing and the rest follow it; a client, a
contact and the notes are changed through a form opened with a button. Changing a client's name or
phone, and a contact, is new: the store and server gained `update_client`
and `update_contact` (Clients: edit).

## Still missing on Assets
- The import preview draws 200 rows at a time.
- Column choice, saved views and the right-click menu. The list is paged 200 at a time instead of
  scrolling through all of it.
- Being asked before unsaved changes in the form are dropped.

Different on purpose: the asset and its form sit beside the list, which drops some columns while
they are open.

## Projects
Different on purpose: the task being typed is docked at the foot of the page; "Done too" is a
button; a role that may not edit sees the project's details as text.

## Timesheets
Different on purpose: an entry in a day's card has no tooltip; "All entries" opens the full list,
which shows the start time and work type.

## Still missing on Invoices and Money owed
- "Make payment link": the card payments panel is read only.
- Column choice, sorting and saved views on the list.

Not seen with data: the card payments panel (the sample data has no Stripe account).

## Still missing on Contracts
- Being asked before unsaved changes are dropped.

The unbilled time under a contract shows the first hundred entries; the totals count them all.

## Still missing on Accounting, Reports and the Dashboard
Dashboard:
- The text shown on pointing at a figure (it is what a screen reader hears).

Different on purpose: a list a dashboard figure opens is scrolled into view.

The Queue now takes what a dashboard figure narrows it to (a named list, a board, a priority, a
sort), each shown with its way back. It still has no status, board or priority filters of its own.

## Still missing on Settings
- Integrations: the menu entries have no hint under them; searching the catalogue and the
  suggestion for a new client's name ask at each letter.
  A Test or Check now holds up the app's other questions until the outside service answers, as
  Email's test send does: there is one worker.
- Being asked before unsaved changes are dropped when moving to another page.
- The "Back to" link: the app's side menu stays beside the settings menu.
- Users: the list's column choice and saved views; it drops Email and Last signed in while a person
  is open.
- Settings pages other than Team server do not read again when someone else changes something
  (they are forms; opening the page again reads it afresh).
- Business hours: the time zone is typed, with no list to pick from; holidays and the times to try
  are typed dates, as are the cost rate's "From" date.

Different on purpose: the form that adds to a list (canned responses, time rules, services, charge
items, tax regions, node types) sits above the list, so it does not move as the list grows; a
canned response's text is a box of several lines. The PDF preview on Document templates is drawn
with Arial (or Liberation or DejaVu Sans) from the computer; with none of them it says so instead
of showing pages. The plain Light and Dark themes are drawn as Uan Light and Uan Dark; controls a
role may not use are dimmed.

## Rules
- Nothing reads or writes a file on the window's thread.
- The sample app uses its own data folder (`PSA-Sample`, or `PSA_SAMPLE_DATA`); PSA Live uses its
  own two folders.
- Rune is pinned by full `rev`; `rust-toolchain.toml` is the current stable Rust, which may be newer than the one Rune pins.
- Every screen: draw it with `--scene <name> --snap`, look at the picture, and add a window check.
