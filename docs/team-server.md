# Team server (#28)

> In the app, a change made elsewhere is read again only by the Dashboard, Queue, Schedule, ticket
> page and Team server page, and **Join a team server** is not on the first-run form
> ([manual](manual/team.md)).

One program, two ways to work. The desktop app always talks to a **PSA server** through one
command (`call`); the server holds the sign-in, runs the role guard and writes the data file.
Which server it talks to is the only thing that changes between the modes.

| | Solo (working alone) | Team |
|---|---|---|
| Where the data file is | This computer (`PSA_DATA`, else the OS data folder `PSA/psa.db`) | Only on the server computer |
| Who answers requests | The server inside the app, in the same process | `psa-server` on one computer, or the app on one computer with **Share this PSA with my team** turned on |
| Network port | None. Nothing listens. | The server listens (default `0.0.0.0:47320`); desktops connect out to it |
| Guard, sign-in, stamping, lock | Inside the app (same code as the server) | On the server |

The server code is `crates/psa-server` (copied from Nummly's `nummly-server` design and adapted,
no shared dependency). `psa_server::host` keeps what belongs to the desktop's own
computer (the mode and its key); `crates/psa-files` keeps its documents folder (#48) and the PDFs
saved there.

## Modes

**Solo.** Behaviour as before #28: the app opens its own data file (a new, empty one gets the
sample data), the sign-in and the guard run in the app. No port is opened.

**PSA Live (#130).** The build for real data (the `live` cargo feature, built by
`apps/rune/scripts/build-windows-live.sh`) has its own folders, so its settings, its key and its data
(`PSA-Live/psa.db`) are apart from the sample build's, and both can be open at once. It never makes
sample data; a file it cannot open stops it with the reason. `cargo test --features live` checks it.

**Sharing from the app.** Settings > Team server > *Share this PSA with my team* (needs *Manage
users*). The app's own server starts listening; the window shows the address others use and the
server's fingerprint, and makes one-time codes for computers. The person at that computer keeps
working in the app as before. *Stop sharing* closes the port and cuts every desktop off. The choice
is kept on this computer (`team.json` in the app's settings folder), so sharing resumes after a
restart. The computer must stay on while others work.

**Headless server.** `psa-server --data DIR` serves `DIR/psa.db` (made if missing; `--sample`
fills a new one with the sample data). `--enroll NAME` prints a code for a computer,
`--list-computers`, `--remove-computer NAME`, `--fingerprint`; `--help` lists everything. Its
settings (certificate, enrolled computers) are in `DIR/.psa-server` unless `--config` says.

**Team desktop.** Sign-in screen > *Join a team server*: the server's address and the code made
for this computer. From then on the app opens no data file of its own: it signs in on the server,
and every screen is drawn from the server's answers. *Work on this computer only* (sign-in screen)
returns to the computer's own file. If the server cannot be reached at start, the app says so and
offers *Try again* or *Work on this computer only*; it never falls back to a local file silently.

**Agents (#131)** read through the same server, as users of their own: `docs/agents.md`.

## How a desktop joins (transport, encryption, trust)

As in Nummly (#35, #38, #131):

- TLS 1.3 only (rustls with ring, no OpenSSL). The server makes its own key and self-signed
  certificate the first time and shows its **fingerprint** (first 16 bytes of the certificate's
  SHA-256, `XXXX XXXX ...`).
- Each desktop makes its own key and certificate on first use (in its settings folder, readable
  only by the user: 0600 on Unix, an owner-only access list on Windows). The server answers only
  **enrolled** computers; an unknown one may only redeem a code.
- A **code** is twelve letters and digits (`ABCD-EFGH-JKLM`), works once, for 24 hours. Eight are
  the secret, four are a check of the server's fingerprint worked out from the secret. On the first
  connection the desktop accepts the server's certificate only if the check matches, then trusts
  that fingerprint for the address from then on. A different certificate later is refused and both
  fingerprints are named. Without a code, a server new to the desktop is shown by fingerprint for
  the person to compare.
- Codes are made by someone with *Manage users* (Settings > Team server, from any desktop on the
  team) or on the server computer (`psa-server --enroll NAME`). Removing a computer cuts it off at
  its next request.
- Messages are length-prefixed JSON. A desktop that loses the connection connects again with the
  same client id and sends the unanswered request again with the same id; the server answers a
  change it already made from what it kept, so nothing is made twice. A sign-in belongs to the
  computer whose certificate made it. The id the app uses for its own screens (`local`) cannot be
  used from the network.
- Limits: 64 connections in all, 16 per address; unknown computers may send only small messages
  and must finish the handshake within 15 s.
- **Discovery:** none, as in Nummly. The person types the address the server shows.

## What is protected

- **The role guard is on the server**, in one place (`crates/psa-server/src/guard.rs`), before
  every command, failing closed: a command with no class is refused. The commands are one list
  (`commands!` in `lib.rs`) that both answers them and names them, and a test fails until every
  name is classified. The desktop shell's own few commands (mode, saved PDFs, timing) are
  classified the same way in the shell, and a test checks no data command is among them.
- **A desktop receives only what its user's role may view**: the guard refuses the command on
  the server, and screens that mix sections (header, dashboard) leave out what the role cannot see
  before answering.
- **Entries are stamped from the server's session**, never from the request (notes, time, status
  changes, finalized invoices, payments, user changes).
- **The sign-in lock is counted on the server**, from the append-only sign-in log in the data
  file: five wrong passwords on any desktop lock that person on all of them for 60 s.
- **Clocks and timers do not depend on a desktop**: SLA deadlines and due dates are worked out
  with the server's clock, a running time-entry timer is a row in the server's file (it keeps
  running when the desktop that started it closes and can be stopped from another), and the
  server's own schedule (ending sign-ins left unused for 8 hours) runs on the server whether or not
  any desktop is open. PSA has no other timed jobs yet; new ones belong in the server.
- **Encrypted on the wire**: a recording proxy test sees a TLS handshake first and none of the
  commands, usernames, passwords or data in clear.
- **Changes reach the other desktops**: after a request that changed the data, the server tells
  every other connected desktop (and the sharing app's own window), which refresh their header,
  queue, dashboard and client list.

## What is not protected

- **The server computer's disk.** The data file is not encrypted; whoever can read the server's
  disk (or its backups) can read the file without signing in. Keep the server computer locked.
- **A solo desktop's own file**, as before: anyone who can copy it can read it.
- **Lost updates on edits.** Two people saving the same contract or setting at once: the later
  save wins (no "someone else changed this" check yet, unlike Nummly's `rev`).
- **Times shown are in the server's time zone.** Dates and times are formatted on the server;
  desktops in another time zone see the server's local times.
- **Who created a ticket** is still not recorded (only its description note's author), as before.
- **Administrator computers.** Nummly lets only certain computers manage its server; PSA has no
  server settings beyond the computers, so anyone with *Manage users* may make codes and remove
  computers from any enrolled desktop.
- **The first administrator.** A new, empty server file opens the first-run wizard on the first
  desktop that connects; only enrolled computers can reach it, so make the first code for the
  administrator's own computer.

## Checks

- `crates/psa-server`: unit tests (guard table and classification, desktops each with their own
  sign-in, stamping, kept answers, change events, the lock across desktops, timers outliving their
  desktop, idle sign-out, computers) and `tests/team.rs` over real sockets (joining with a code,
  roles on the server, events to the other desktop, a code from another server, a changed
  certificate, a removed computer, the app's own id refused from the network, stopping sharing
  closes the port, the wire is encrypted, the headless binary with lost answers resent and nothing
  done twice).
- `cargo test team` in `apps/rune`: the app's team screens ([testing](testing.md)).

## SLA escalations (#30)

The server's beat (every 30 seconds) works out each open ticket's clocks and records an escalation
when a running clock reaches 70%, 90% or 110% of its target: one row per ticket, clock and level
(`sla_escalations`, never deleted; only "seen" changes). After the server was off, every level
reached is recorded on return and one email goes for the highest. The board's manager (Settings >
Boards) gets it in the app; the email goes through the send log (kind Escalation, tied to the
ticket; #62) when email is set up, to the manager's own address (Settings > Users or My account),
else to the board's escalation email; with neither, the escalation says nothing was emailed.
