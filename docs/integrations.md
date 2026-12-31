# Outside services: the connector framework, Level, Action1, email intake

The PSA server talks to outside services. In solo mode that is the server inside the app. In team
mode it is the team server. Desktops never talk to these services. Their keys, secrets and
passwords stay in the server's data file and never go to a desktop: a screen only learns whether
one is kept. The tests and `scripts/check.py` use local stand-ins (`crates/psa-standin`) shaped
like each service's published API. Nothing in this repository has been tried against a real Level
account, Action1 account or mailbox yet.

## The connector framework (#70)

Every integration is a **connector** on one framework. Settings has an **Integrations** section:
**All integrations** (a catalogue) and one page per connector. The server's registry lists each
connector. The catalogue, the pages, the roles grid and the dashboard's "is failing" line are all
drawn from that registry, so adding a connector needs **no edit to the Settings screen, the roles
grid or the dashboard**.

What every connector gets from the framework, free (`crates/psa-server/src/integrations/mod.rs`,
`crates/psa-store/src/integrations.rs`, `crates/psa-core/src/integrations.rs`):

- **Secrets kept on the server.** A field of kind `Secret` is saved in the data file and never sent
  to a desktop. Its page shows only whether one is set. Sending `null` keeps it, and `""` clears it.
- **A schedule with backoff.** The server's beat (every 30 s) runs each switched-on, set-up
  connector when its interval field's minutes have passed since the last try. Each failure in a
  row doubles the wait (at most 16 times, never more than a day). A success resets it.
- **Status.** The last success, and the failure in a sentence. The card's state is Connected,
  Failing, Switched off or Not set up.
- **A run log.** Every run (schedule, Check now, Test, Dry run) is written with its time, length,
  outcome and who ran it. Runs are kept 90 days. Test and Dry run change nothing, so they do not
  move the schedule.
- **A client mapping table.** The outside service's orgs or groups are listed with a client picker
  (`integration_mappings_seen`, `set_integration_mapping`, `mappings()`).
- **Create a client from an unmapped row (#88).** Built on the mapping table, so Level, Action1
  and every later connector get it with no code of their own (a connector with its own tables
  implements `mappings()` and `set_mapping_in()`, and `children_inherit()` when a child group
  already follows its parent, as Level's does; a nested group reports its `parent_id`). Each
  unmapped row has **Create client**: a small form with the outside name (editable), an optional
  phone and email (the email becomes the client's first contact); saving makes the client and
  maps the row in one step, and the client's history starts with "Created from Level group
  Hartwell". While typing, a client with the same name (case, punctuation, a leading "The" and
  trailing Inc, LLC, Ltd, Corp, Co ignored) is suggested: map to it, or Create anyway.
  **Create clients for all unmapped** shows a preview first (create, map to the existing client,
  goes with the group above) and saves nothing until confirmed; it is all or nothing, and is
  refused when the counts differ from the preview. With the sub-group option on, a child group
  follows the top group above it (or the first one that already has a client) instead of
  becoming a client; two rows with the same name make one client. It needs the connector's
  change permission and Clients: create. Commands: `integration_client_suggestion`,
  `create_client_from_outside`, `integration_create_clients_preview`, `integration_create_clients`.
  The same option exists in asset import: **Create missing clients** makes the file's unknown
  clients (listed in the preview as new clients; one that looks the same as an existing client is
  refused with a sentence instead of duplicated; also needs Clients: create). Undoing an import
  removes its assets but keeps the clients it made (a client has history).
- **Dry run.** It reads the service and says what a check would do, changing nothing.
- **An on/off switch.** Switched off, a connector never runs (not on the schedule, not by Check now
  or Dry run), and its settings are kept. Test still works.
- **Permissions.** Each connector has three: `integration.<id>.view`, `.change` (settings, the
  switch, the mapping) and `.run` (Test, Check now, Dry run). The roles grid lists them in the
  **Integration permissions** table. The first time a server registers a connector, it hands them
  out once: view to every role with Settings: view, change and run to every role with Change
  settings. A role edited later keeps what it was given. The guard checks them on the server for
  every command that names the connector.
- **The catalogue.** Search (name, category, description), Connected / Failing / Available filters,
  categories, and connected and failing first. It is built for 50+ connectors.

The generic commands are `integrations(text, filter, category)`, `integration(id)`,
`save_integration(id, values, secrets)`, `set_integration_enabled(id, on)`,
`set_integration_mapping(id, outside_id, client_id)`, `integration_test(id)`,
`integration_check_now(id)`, `integration_dry_run(id)` and `dashboard_integrations()`. Level,
Action1 and email intake were moved onto the framework with no change to what they do. They keep
their own settings tables and their older commands. Those older commands now need the connector's
own view and change permissions, which go to the same roles as before.

### Writing a connector

A connector lives in its own module (for example `crates/psa-server/src/integrations/acme_backup.rs`)
plus **one line** in `integrations::builtin()`. The contract is the `Connector` trait. Only `info`,
`test` and `check` have to be written. Everything else has the framework's storage behind it.

```rust
pub(crate) struct AcmeBackup;

impl Connector for AcmeBackup {
    fn info(&self) -> ConnectorInfo {
        ConnectorInfo {
            id: "acme_backup",                       // a-z, 0-9, _ ; part of the permission keys
            name: "Acme Backup".into(),
            category: IntegrationCategory::Backup,
            description: "Backup job results per client, read-only.".into(),
            fields: vec![
                FieldSpec::new("base_url", "API address", FieldKind::Url).required().default("https://api.acmebackup.example/v1"),
                FieldSpec::new("api_key", "API key", FieldKind::Secret).required(),
                FieldSpec::new("poll_minutes", "Minutes between checks", FieldKind::Number { min: 5, max: 1440 }).default("60"),
            ],
            interval_field: Some("poll_minutes".into()),   // None: not run on a schedule
            interval_default: 60,
            mapping: Some("Acme tenant".into()),           // None: no client mapping table
            dry_run: true,
            on_by_default: false,                          // new connectors start switched off
        }
    }

    fn test(&self, srv: &Server) -> R<String> {
        let key = lk(&srv.desk).integration_secret("acme_backup", "api_key")?;
        // ... one read-only request; a sentence either way ...
        Ok("Connected to Acme Backup: the key works.".into())
    }

    fn check(&self, srv: &Server, now: Ts) -> R<String> {
        // Read the service WITHOUT holding the desk; then write in short holds:
        // lk(&srv.desk).integration_mappings_seen("acme_backup", &tenants, now)?;
        Ok("12 jobs, 1 failed.".into())
    }
}
```

The rules for `check`:
- Never hold the desk lock during a request.
- Make each outside record idempotent (a unique outside id, so a re-run never doubles anything).
- Return failures as sentences that say what to do ("Acme Backup refused the API key. Check the
  key in Settings > Acme Backup.").
- Follow paging only to the same host.
- Read-only unless the issue says otherwise.

`api_failure_sentence` and `clean_api_url` in psa-core cover the usual HTTP answers.

**Its stand-in for tests.** Tests and `check.py` never call a real service. Add the fake to
`crates/psa-standin` (a module like `level.rs`, built on the small HTTP server in `lib.rs`). Shape
it like the service's published API: the same paths, paging and error bodies. Give it control
endpoints, so tests can add records or make it fail (`/_control/<service>/fail`). The server tests
point the connector's address at the fake. `check.py` uses the `psa-standin` binary. A
self-contained example is `crates/psa-server/src/integrations/tests_framework.rs`. A test-only
fourth connector, **Demo CRM**, is written in that one module with an in-process stand-in and
registered with `Server::with_connectors`. The tests show it:
- appears in the catalogue (search, filter, category), gets a page from its fields and a row in
  the roles grid;
- has its permissions handed out like Level's (Manager may look, Technician may not);
- keeps its secret on the server;
- never runs while switched off;
- logs its runs, maps its orgs, has a dry run;
- backs off while failing (5, 10, 20 minutes) and shows on the dashboard.

Accounting export account codes (#27) live on the Accounting screen, not in Settings, so they are
not a connector. Stripe (#43) is the first Payments connector.

## Level.io (#24)

**What it does.** Settings > Integrations > Level, which needs Level: view to see and Level: change settings to change (#70: given to the roles that had Settings: view and Change settings):

- **API key.** Pasted once, kept on the server, shown masked. A read-only key is enough: the PSA
  only reads from Level.
- **API address.** Defaults to `https://api.level.io/v2`. The checks point it at the stand-in.
- **Check every.** 1 to 60 minutes, 2 by default.
- **Resolve the ticket when Level resolves the alert.** Off by default.
- **Test connection.** Tries the key and changes nothing.
- **Check now.** Runs a check straight away.
- **Status sentence.** Says what the last check found, or why it failed, with the time of the
  last success.

**Each check** (the server's schedule, `Server::tick` every 30 s, runs one when the interval has
passed):

1. `GET /v2/groups` and `GET /v2/devices`, cursor paging with `limit=100` and `starting_after`.
2. Groups are listed in Settings > Level. Choose a client for a group once. A group with no client
   of its own follows the nearest group above it.
3. Each device in a group that has a client is added to that client's assets, or updated:
   `external_source` is `level` and `external_id` is the device id. Its type is the node type its
   role (else platform) maps to in Settings > Node types (#67; workstation PC, server and domain
   controller Server, nothing matching the default, Other). A later check updates the client,
   name, serial, device kind and last check-in, and the mapped type unless someone chose the type
   **Level's real fields (#89, developers.level.io listDevices):** `hostname` is stored in the
   asset's Hostname field (the name is the `nickname` when set, else the hostname; an empty
   hostname never wipes one, a hand-typed one is kept); `last_seen_at` is stored as sent. Level
   documents it as *the current time if the device is online*, so an online device's check-in is
   the time of the check, and an offline device's is its real last time; null is unknown, never
   "now", and never erases a known time. `platform` is `Windows`, `Mac` or `Linux`. The stand-in
   answers the same way (online devices report the request time).
   on the asset (kept until "Follow the RMM"). Location, warranty and notes set in the PSA are kept,
   and so are a client, name or serial a person changed on the asset or an import set (#68: the
   asset's `hand_fields`; "Follow the RMM" hands them back too).
4. `GET /v2/alerts?status=active`. Each alert not seen before opens one ticket on the **Alerts**
   board, which is made if missing. A retired Alerts board is refused in a sentence. The title is
   `HOST: alert name` and the description holds the severity, description, payload and ids. The
   priority comes from the severity: information Low, warning Normal, critical High, emergency
   Urgent. The device's asset is linked. The alert id is the key in `level_alerts`, so one alert
   opens one ticket however often it is seen.
5. A ticketed alert that is no longer active is asked about (`GET /v2/alerts/{id}`). If Level
   says it is resolved, or no longer has it, the ticket gets an internal note. With the setting on,
   the ticket is also moved to Resolved (only if still active). This happens once.

Devices and alerts in groups with no client wait, and the status sentence counts them.

**Webhooks (optional, team server only).** Webhooks can be turned on only while the PSA serves a
team (`psa-server`, or the app with sharing on). Working alone, the switch is refused in a
sentence: a desktop cannot be reached by Level. When webhooks are on and a signing secret is kept,
the server listens with plain HTTP on the address set (default `0.0.0.0:47321`) for
`POST /level/webhook`. Level only sends to `https://`, so put a reverse proxy with TLS in front of
it. Each request:

- `X-Level-Signature: sha256=<hex>` must be the HMAC-SHA256 of the raw body with the secret. The
  comparison is constant-time. Anything else gets 401 and nothing is done.
- `event_id` is stable across Level's retries. It is recorded in `level_webhook_events`, so a
  retry is answered 200 and not done twice.
- `alert_active` opens the ticket at once if the device is already a known asset. Otherwise the
  next check opens it, and the server checks soon.
- `alert_resolved` resolves as above.
- Device and group events make the server check soon.

Polling continues regardless, so a lost webhook is caught by the next check.

**Not built yet:** starting a Level automation from a ticket (Level's automation webhook trigger).
Devices deleted in Level are not retired in the PSA.

**Done when (as built):** with the stand-in Level, every point above passes in the Rust tests
(`psa-store` `tests_level.rs`, `psa-server` `tests_level.rs`) and in check.py `level`. To close
#24 it still needs a real Level account: paste a read-only key, Test connection, give one group to
a test client, Check now, then raise and resolve a test alert.

## Action1 (#25)

**What it does.** Settings > Integrations > Action1 (Action1: view to see, Action1: change settings to change):

- **Region.** North America (`app.action1.com`), Europe (`app.eu.action1.com`), Australia
  (`app.au.action1.com`) or another address (the checks point it at the stand-in). The API is
  `<host>/api/3.0`.
- **Client id and client secret** of an Action1 API credential. The secret is kept on the server,
  masked, never sent back.
- **Check every** 5 to 1440 minutes, 60 by default (Action1 asks for under 30 requests a minute).
- **Test connection**, **Check now**, a status sentence with the last success, and the list of
  Action1 organizations with a client picker each.

**Each check:** a token from `POST /oauth2/token` (client credentials; kept in memory, renewed a
minute before it runs out and once more if Action1 refuses it), then `GET /organizations`, and for
each organization given to a client: `/endpoints/managed/{org}?fields=*`, the missing updates of
endpoints with missing critical updates, and `/vulnerabilities/{org}`. Lists follow `next_page`
(never to another host). Each endpoint is tied to the client's asset with the same serial number,
else the same computer name (Level's devices first, a placeholder serial matches nothing, two
matches match nothing), else it is added as an asset with `external_source = action1`, its node
type mapped from the endpoint's operating system (#67: Windows Server to Server, Windows to PC). Each
check also keeps the endpoint's last check-in on its asset, for contracts that count only nodes
that checked in. Missing
updates and vulnerabilities are replaced each check: they are Action1's current picture.

**Patch panel** on a client's page (new permission "Patch status: view": Manager and Technician,
not Finance): missing critical updates by endpoint, open vulnerabilities worst CVSS first, how many
endpoints miss other updates, and when Action1 was checked. Read-only: only the token request and
GETs go to Action1.

**To close #25** it needs a real Action1 account: create a read-only API credential, pick the
region, Test connection, give one organization to a test client, Check now, and compare the Patch
panel with Action1's own console. Field names (`serial`, `missing_critical_updates`,
`security_severity`, `cvss_score`, `remediation_status`) should be confirmed then.

## Email intake (#23)

**Settings > Integrations > Email intake** (Email intake: view to see, Email intake: change settings to change; its switch is the connector's on/off switch): the mailbox the
PSA server reads over IMAP: server, security (TLS on 993; plain only to this computer, for tests),
port, user name, password or app password (kept on the server, masked, never sent back), folder
(INBOX), how often (2 minutes by default, 1 to 60), Test connection (signs in, reads nothing),
Check now, and a status sentence with the last success. Microsoft 365 and Gmail sign-in with OAuth
is not built: for now turn IMAP on for the mailbox and use an app password.

**Each check:** LOGIN, EXAMINE (read-only), `UID SEARCH UID n:*` above the last UID read, `UID
FETCH uid (UID RFC822.SIZE BODY.PEEK[])` (left unread; nothing is moved or deleted), at most 50
per check, LOGOUT. The first check, or a new mailbox or folder, starts from now: mail already
there is left alone. If the server renumbers its UIDs (UIDVALIDITY changes) the folder is read
again from the start and the processed log keeps anything from being imported twice.

**Each message** is logged once by its Message-ID (or a hash of the whole message without one):
- From a contact of exactly one client: a ticket for that client, the contact set, the subject as
  title and the email as its first note.
- A subject with a ticket's reference (`T-000123`, or `[123]`) from a contact of that ticket's
  client: the client's reply on that ticket, with the quoted history below it left out.
- Anyone else, a reference from someone who is not that client's contact, or an address two
  clients share: **Unsorted mail** (a button in the top bar for people with Tickets: create, shown
  while any wait) with the reason; there it is given to a client (a ticket opens) or discarded.
- Automatic replies (Auto-Submitted, Precedence bulk/junk/auto_reply, mailer-daemon): logged only.
- Larger than 25 MB: logged and left in the mailbox.

**Bodies** become plain text: the text part when there is one, else the HTML with `<script>`,
`<style>`, `<head>`, comments and every tag removed; remote images are counted ("1 remote image in
the email was not loaded") and never fetched. **Attachments** are kept in the data file with the
message and its ticket, listed on the ticket, and saved on request to the documents folder's
Attachments subfolder (named with the ticket reference); nothing is opened automatically.

**To close #23** it needs a real mailbox: a test support mailbox with IMAP on and an app password,
then send one mail from a contact's address, one reply with the reference and one from a stranger,
and press Check now.

## Stripe card payments (#43)

`crates/psa-server/src/integrations/stripe.rs`, store `card_payments.rs` (layout 51), stand-in
`crates/psa-standin/src/stripe.rs`. Built against the stand-in only; it needs a Stripe test-mode
account to be tried for real.

- **Off until set up.** Settings > Stripe (Payments): the API address (`https://api.stripe.com`),
  the secret key (a test `sk_test_` key first, a live key or a restricted `rk_` key with write access
  to Prices and Payment Links and read access to Checkout Sessions, Payment Intents and Refunds),
  and the minutes between checks (10). Test connection reads `/v1/balance` and says test or live
  mode. The key stays on the server.
- **Links, not card forms.** A finalized invoice with money owed gets a Stripe Payment Link for the
  open balance (`POST /v1/prices`, then `POST /v1/payment_links` limited to one completed payment,
  the invoice id and number in its metadata). It is made when the invoice is emailed (the email gets
  a "Pay by card online" line) or by Make payment link on the invoice page, and printed under the
  payment instructions on the PDF. A changed balance gets a new link; the old one is switched off in
  Stripe. One active link per invoice. The PSA never sees card numbers.
- **Polling, no webhook.** Each check lists the completed checkout sessions of every active link,
  reads each payment intent with its charge's balance transaction for the fee, and records a card
  payment on the invoice once per session (reference `Stripe pi_...`, fee kept), then switches the
  link off. A payment the invoice can no longer take (paid another way meanwhile) is reported in a
  sentence to record by hand or refund. Refunds of card payments from the last 180 days are read
  and recorded once each, never more than the payment. A refund reopens the invoice balance (#72) by the part of it that
  had paid the invoice (layout 52 keeps the invoice and the reopened amount on each refund; the
  invoice's paid figure is the payments less these, never stored on the invoice); the payment is
  never edited, the fee stays, and a credit note writes off the reopened amount. A refund of a
  payment that partly went to credit on account (#75, layout 54) is shared out in order: the
  client's unused credit from that payment is taken back first (a `refund` line on the credit
  history); credit already spent reopens the invoices it paid, newest use first (a `refund_reopen`
  line each, and the invoice's credited figure goes down); what is left reopens the invoice the
  payment paid. Nothing is edited; the card payment panel says how each refund was shared. A webhook would need a server
  reachable from the internet, so it is not built.
- **Stand-in.** `/v1/balance`, `/v1/prices`, `/v1/payment_links` (+ `/{id}`), `/v1/checkout/
  sessions`, `/v1/payment_intents/{id}` with `expand[]`, `/v1/refunds`, Bearer key check and Stripe's
  error object; control paths `/_control/stripe/pay`, `/refund`, `/fail`, `/links`.
