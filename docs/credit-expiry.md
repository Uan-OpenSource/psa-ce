# Credit expiry (#83)

Credit on account (#34) can expire. The credit note PDF and email are #78 (`docs/templates.md`).

## Rules

- A **credit** is a line that made credit on account: an overpayment, or the part of a credit note the invoice did not need. It can have an **expiry date**. The default is none, so the money rules are unchanged until a company sets one.
- Settings > Credits (administrator): *New credit expires after N days* (0 = never) and *Remind the client N days before* (0 = no reminder, default 14). A credit note can be given its own date on the credit note form; a person with **Set credit expiry** (Manager, Finance, Admin) can set, change or clear one credit's date on the client page. Every change is kept (who, when); a date cannot be in the past or more than ten years away.
- A credit is usable **through** its date. The server's beat (every half minute, so within a day of the date and at once when the server comes back after being off) writes one **Expired** line in the client's credit history for what was left of it, dated the day after its last usable day. Writing the same line twice is refused by the schema (one per credit, only after its date, never more than the credit was). Nothing else changes: invoices, credit notes and payments stay as they were.
- Credit is used from the credit that **expires soonest** (no date last), then the oldest. A credit's date counts as it was when the credit was used: a date set later never moves credit already used. A card refund takes back from the credit its own payment made first.
- **Expired credit is not applicable.** Applying credit, a recurring plan's "apply credit", the invoice screen's apply amount, the client page's balance and the client glance use the *available* balance: the books less credit whose date has passed, even before the beat wrote its line. Applying and card refunds write any due Expired line first. The ledger still never goes below zero. Reports (revenue, ageing) do not read credit balances; money at a glance and the dashboard use the available balance.
- **Reminder**: one email per credit, from the template *Credit expiry reminder email* (placeholders in `docs/templates.md`), to the client's billing address, else its first contact with an address, when the date is within the reminder days. It is recorded in the send log (kind Credit expiry) and on the credit's history ("Sent to ..." or why not); never twice for a credit, and not when email is not set up, the credit is used up or expired.

## Storage

Layout 62 (a `VACUUM INTO` backup first): `client_credits` is rebuilt (rows and ids kept) so its kind check takes `expired` and `expired_credit_id`; new tables `credit_expiries` (append-only: credit, date or none, who, when) and `credit_expiry_reminders` (one per credit); the send log takes the kind `credit_expiry`; Manager and Finance get the permission `action.manage_credit_expiry`. The upgrade test builds a real layout 61 file with an overpayment, a credit note and applied credit.

## Commands

`client_credit` (Payments: view), `credit_expiry_history` (Payments: view), `credit_expiry_settings` (Settings: view), `set_credit_expiry_settings` (Change settings), `set_credit_expiry` (Set credit expiry); `issue_credit_note` takes an optional `expires_on`. All are in `guard.rs` and its classification test.

## Sample data

One credit dated 30 days out (outside the default reminder window) and one with a date that has passed, which the server's first beat writes off.
