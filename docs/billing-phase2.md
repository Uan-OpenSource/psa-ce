# Billing, Phase 2: credits, terms, reminders, money at a glance

The rules in words for #34, #57 and #58. Each rule has a test in the core (`crates/psa-core`), the
store (`crates/psa-store`, which also enforces the money rules in the schema) or both. Money is
integer cents, USD only (#2); nothing finalized ever changes.

## Credits and credit notes (#34)

| # | Rule |
|---|---|
| 1 | A credit note is issued against one **finalized** invoice. A draft is changed instead. |
| 2 | It is for more than $0.00 and at most what the invoice charged less the credit notes already issued against it. |
| 3 | It has a reason (1 to 200 characters), is dated the day it is issued (billing time zone), and is stamped with who issued it. |
| 4 | It takes the next **credit note number**: its own gap-free sequence, separate from invoices, with a settable prefix, minimum digits and next number (Settings > Invoice numbers; default `CN-00001`). A refused credit note uses no number. The next number may only be set above the last one issued. |
| 5 | A credit note never changes and is never deleted (triggers). |
| 6 | The part of a credit note up to what the invoice still owes settles the invoice; the rest (the invoice was already paid, in part or in full) becomes the client's **credit on account**. |
| 7 | A payment above what the invoice owes pays it in full; the rest becomes credit on account (the payment form says so before saving and the message names the amount). |
| 8 | Credit on account is an append-only ledger per client: overpayments and credit-note remainders in, credit applied to invoices out. It never goes below zero (trigger). |
| 9 | Credit is applied to a finalized invoice of the **same client**, at most the credit left and at most what the invoice owes. |
| 10 | What an invoice owes = total − payments − credits settled on it (credit notes' part + credit applied). Money owed by age, the invoice list's balance and state ("Paid", "Part paid", "Credited"), reminders and the PDF ("Credited" row) all use it. |
| 11 | A recurring run with "apply credit" (#52) applies as much credit on account as the new invoice owes, after finalizing and before emailing, and says so in the run's notes. A run that leaves a draft applies nothing (credit is applied to finalized invoices only). |
| 12 | Permissions: "Issue credit notes" is its own action (Manager and Finance start with it; a file upgraded from layout 23 gives it to those roles if they still exist). Applying credit needs "Record payments". Credit on account is shown with "Payments: view". |

Not built yet: a credit note PDF and emailing a credit note; credit expiry.

## Payment terms and overdue reminders (#57)

| # | Rule |
|---|---|
| 1 | A client may have its own payment terms, Net 0 to Net 365 (client page, Payment terms; needs "Contracts and billing setup: edit"). Without them the company's terms (Settings > Our company) apply. |
| 2 | Finalizing sets the due date from the issue date and the client's terms at that moment; invoices already finalized keep their due dates. |
| 3 | Overdue means finalized, still owing (after payments and credits), and past the due date; due today is not overdue. |
| 4 | Reminders follow one schedule for the company (Settings > Payment reminders): days late, 1 to 365, up to six, each once (default 3, 14, 30; off until turned on). |
| 5 | The server's own beat (every 30 seconds, no desktop needed) queues the reminders due and sends them through Settings > Email with the invoice PDF attached; a failure is retried like any email (#56). |
| 6 | Each step goes at most once per invoice (unique invoice and step, never changed). When several steps are due at once (the server was off, or the schedule was just turned on), only the latest goes and the earlier ones are recorded as passed over: a client never gets a burst. A step added below one already sent is not sent late. |
| 7 | A reminder goes to the client's billing email, else the address the invoice was emailed to, else the recurring plan's address, else the first contact with an email address; with none, the step is recorded as not sent, once. |
| 8 | The invoice screen lists the reminders it has had; the send log has each email. |
| 9 | An overdue client's page and every one of its tickets carry a banner naming how many invoices are overdue and how late the oldest is. The amount is shown only to roles with "Payments and money owed: view"; a technician is told to check with billing without seeing money. |
| 10 | The dashboard's Money section has Overdue invoices (count and amount), which opens the list of them (invoice, client, due, days late, reminders sent, owed); the store test checks the figure equals the list. |

## Usage-based lines (#31)

| # | Rule |
|---|---|
| 1 | A contract line for a **per-unit** service (Microsoft 365 seats, backup GB) is a usage line: it bills its rate per unit per month times that month's **count**. Fixed and hourly lines are unchanged. |
| 2 | A count is for a calendar month and stays until a later month's count: a month bills the newest count recorded for it, else for the nearest month before it. No count yet: the month bills nothing. |
| 3 | Counts are never changed or deleted (triggers); a correction is a new count for the same month, and the newest wins. Each keeps who entered it, when, a note and where it came from (entered, on the contract, carried over, imported). |
| 4 | A new usage line starts with the count typed on the contract, from the contract's start month. Changing the count on the contract records a new count from the current month. |
| 5 | A count is 0 to 100,000; 0 bills nothing. A count cannot be for a month the line has already billed (on a draft or a finalized invoice): it starts from the month after, and the invoice keeps the count it billed. |
| 6 | Each month of a billing period is its own invoice line ("Microsoft 365 Business Standard, December 2026", quantity the count, unit price the rate), billed once per line and month (the same month table as fixed fees), so a quarterly invoice shows each month's count. Recurring invoice runs (#52) bill the same way. |
| 7 | The client page has a Usage counts panel for each usage line of a contract that has not ended: this month's count, what is billed so far, a form to record a count (month, count, note) and every count kept. Seeing it needs "Contracts and billing setup: view"; recording needs "...: edit". |
| 8 | A per-unit line that existed before (layout 30) gets its quantity as a count from its contract's start month, so it bills as it did. |

Not built yet: importing counts from an RMM or a vendor (the count's source is kept so an import can be told apart).

## Per-node billing by node type (#67)

| # | Rule |
|---|---|
| 1 | **Node types are asset types** with a "billable node" flag (Settings > Node types). A new file, and layout 44 on upgrade, start with PC, Laptop, Server, Virtual server, Edge device, Switch, Firewall, Access point, Printer, Mobile and Other, all billable; the old starting Workstation and Phone or tablet become PC and Mobile (same ids and assets); Network device stays, not billable. Types are added, renamed and retired in Settings > Asset types, never deleted. |
| 2 | **Mapping from the RMM**: when Level (#24) or Action1 (#25) adds or updates an asset, its device kind (Level's role, else platform; Action1's operating system) picks the node type: rules of the device's own source first, then rules for any RMM, the longest text the kind contains first (case ignored), else the default type (Other to start; none: the first type). Only active types map. "Apply to assets now" re-maps without waiting for the next check. |
| 3 | **Per-asset override**: a type a person chooses on the asset (by hand, or any save that changes it) is kept; the sync never overwrites it. "Follow the RMM" on the asset hands the type back to the mapping. Layout 44 marks every hand-made asset, and every RMM asset whose type is not the one the old sync gave (PC or Server), as chosen by hand. |
| 4 | **Rate card**: a contract line for a **per-node** service ("Managed nodes") holds a rate per node type and a default rate. A type with no rate bills at the default rate when that is above $0.00, else is not billed. One per-node line per contract; templates carry the card and a contract made from a template copies it. A rate is for a billable type; a retired type keeps the rate it had but cannot be added to a card. |
| 5 | **Counting period**: the calendar month of each month slice of a billing period ("2026-12"). A client's **snapshot** for a month is taken once, when its invoice for that month is first drafted (by hand, Generate drafts, or the recurring run), and kept for good (triggers): a deleted and redrafted invoice, or a run caught up later, uses the same snapshot. It records, per client and month, the source (`assets`), the line, the rule in force, every asset counted (id, name, type id and name) and every asset left out with the reason. |
| 6 | **Counted**: the client's active assets of a billable type at the moment of the snapshot, retired types included. With "only nodes that checked in" set on the contract line, only assets whose RMM check-in is on or after the first day of the month before the slice; assets with no RMM never check in and are left out. |
| 7 | **Moved mid-period (decided)**: an asset counts once per month, for the client it belongs to when that client's snapshot is taken; the first snapshot wins (unique on month and asset in the database). Another client's later snapshot that month leaves it out, "Counted for <client> this period"; from the next month it is removed for the old client and added for the new one, by name, in the changes before finalizing. |
| 8 | **Invoice lines**: one per node type and month with a rate and a count above 0: "Managed nodes: Server, December 2026", count × rate, taxed as the service says, integer cents. Each (line, type, month) is billed once (`invoice_node_months`, locked with the invoice) and keeps its snapshot and typed count. When a client has two contracts with per-node lines active in a month, the oldest contract's line bills it. |
| 9 | **Typed count**: Node billing: edit can type a count for a line, node type and month (0 to 100,000, a note required, never changed; the newest for the month wins). It bills instead of the asset count for that month only, with its note shown beside the line; the snapshot stays as the explanation. A month already billed is refused. |
| 10 | **Before finalizing**: the invoice shows, per month, the count by type (assets, billed, rate, amount, typed note), the assets counted by type, those left out and why, and the changes since the client's previous snapshot (added and removed by name per type). The client page's Managed nodes panel shows this month's count (the snapshot once taken, else the assets now), the changes since last month and the typed counts. |
| 11 | **Recurring runs** (#52) draft through the same path, so they use the month's snapshot and are caught up exactly once. |
| 12 | **Rights**: new area "Node billing" (view, edit): Manager and Finance, granted on upgrade; Technicians none. Node types for the rate card need Contracts: view; the invoice's node panel needs Invoices: view; "Follow the RMM" needs Assets: edit. |

Not built: counts from an RMM's billing API (the assets are the count); part-month proration.

## Products on contracts and invoices (#33)

| # | Rule |
|---|---|
| 1 | Products are the catalog's items sold by the unit (Settings > Charge items: Hardware, SaaS, Deposit, Other …) with cost, price, category and taxable. Labour (by the hour) and prepaid hours are not products. No stock, UPC or purchase orders (not planned). |
| 2 | A draft invoice takes a product (Add product: product, quantity 1 to 100,000, price; an empty price is the product's). It is a billable charge for the client with the product's cost copied, on its own line, taxed as the product says. Taken off the draft it waits with the pending charges. Needs "Invoices: edit"; a retired product cannot be added. |
| 3 | A contract carries products billed monthly (product, description, quantity, monthly price defaulting to the product's). Each month slice of a billing period the contract is active on bills quantity × price once (`invoice_product_months`, keyed by product and month and locked with the invoice), taxed as the product says. Saved with the contract (Contracts create/edit); a removed product is kept, hidden, because invoices point at it. |
| 4 | Prices and costs are copied: a catalog change never changes a contract product (its cost is copied when it is added or its product is changed) or a line already made (`invoice_line_costs`, never changed, locked with the invoice). |
| 5 | Margin = price − cost, with its percent of the price. The contract shows its products a month with cost and margin; an invoice shows the price, cost and margin of its product lines (contract products and charges of items sold by the unit). |
| 6 | Monthly recurring revenue on the dashboard counts contract products as well as fixed fees and usage estimates; the figure is the sum of the list it opens (store test). |

## Contract renewals and notice periods (#35)

| # | Rule |
|---|---|
| 1 | Each contract has renewal terms, saved with it (Contracts create/edit): **Ends on its end date** (the default; no end date means no renewal date), **Renews automatically** every 1 to 60 months counted from the start, or **Evergreen** (runs until ended, reviewed every 12 months from the start). A renewing or evergreen contract given an end date is ending and has no renewal. |
| 2 | A **notice period** of 0 to 365 days (default 30): notice by = renewal date − notice days; after it the contract says "notice period passed". |
| 3 | The next renewal date: the end date (until it passes), else the first start + k × term (k ≥ 1) on or after today. The contract page says it in a sentence ("Renews automatically every 12 months; renews Mar 1, 2027, notice by Jan 30, 2027."). |
| 4 | **Renewal ticket, one place only:** the server's own beat opens a ticket for the client 30 days before the renewal date (title "Contract renewal: Complete care, renews Mar 1, 2027", first note with the terms and the notice date), once per contract and date (`renewal_tickets`, unique, never changed); after the server was off it opens when it is back unless the date has passed. Recurring invoice runs never open one. |
| 5 | **Upcoming renewals:** contracts whose next date is within 90 days, soonest first (client, contract, terms, date, notice by, days left, the renewal ticket). The dashboard's Money section has "Contract renewals in 90 days", which opens that list (rows open the ticket, else the client's contracts); the store test checks the figure equals the list. The list needs "Contracts and billing setup: view". |

## Quotes (#41)

Rules (core: `psa_core::quotes`; store: `crates/psa-store/src/quotes.rs`, layout 47; tests in
`quotes.rs`, `tests_quotes.rs` in store and server, and check.py `quotes`):

1. A quote belongs to one client (it never moves to another), with an optional contact, a title (up
   to 120 characters), notes printed on the PDF and a valid-until date. A blank date is today plus
   the valid-for days (30, Settings > Invoice numbers); a date in the past is refused.
2. Lines: **product** (a charge item sold by the unit), **labour** (a charge item sold by the hour;
   hours typed as 1.5 or 1:30, kept in minutes), **service** (a fixed-fee or per-unit service,
   billed monthly; hourly and per-node services are refused with the reason) and **other** (typed).
   A blank price takes the catalog's; the unit cost always comes from the catalog. Integer cents,
   USD. Each taxable line is taxed at the client's tax region's rate, per line, rounded half up.
3. Totals: one-off (products, labour, other) and monthly (services) apart, each with its tax; the
   margin (price minus cost on products and labour) is shown on screen only, never printed.
4. Versions: lines belong to a version. Only the newest version changes, and only while it is a
   draft (the tables refuse changing a sent version's lines or text). New version copies the newest
   version's lines into a draft valid for the default days from today. Throwing away a draft removes
   that version; a quote never sent goes altogether; a sent quote is never deleted.
5. Number: given when the quote is first sent (its own counter and prefix), never reused, the same
   for every version: `Q-00012`, `Q-00012 v2`. A draft has none.
6. States: draft, sent, accepted, declined, and expired (a sent version past its valid-until date,
   worked out from the date and never stored). Sending freezes the version with the tax rate of that
   day. An expired quote can be declined but not accepted: send a new version first.
7. The client's answer is recorded by staff on the newest sent version: who answered for the client
   (required) and a note (a PO number); once recorded it is not changed.
8. Quotes and billing are separate (#73, layout 53; replaces the #41/#39 rule). **Accepting makes
   nothing billable**: it only records who, when and which version. From an accepted quote the user
   makes, as separate actions (each also needs the target's own Create permission):
   - a **project** (Projects: create): the chosen free one-off lines (none ticked: all of them)
     become tasks in a phase "Delivery" (labour with the quoted hours as the estimate); billing is
     chosen then: **fixed fee** (the lines' total BEFORE tax is the phase's milestone, #75; the invoice adds its own tax once, as for every milestone; invoiced
     through the project's own billing when the phase is complete) or **time and materials**
     (the estimates are the budget; time bills through the client's contracts). Never billed through
     the quote. One project per quote.
   - a **contract**: the quote's services, starting on a chosen date; one contract per quote.
   - a **one-off invoice**: a draft (`invoices.one_off = 1`, labour as hourly lines at the quoted
     rate, taxed at the rate the quote was sent with) for the chosen free products, labour and typed
     lines; a quote may make several, each for other lines. It never takes the place of the month's
     invoice.
   **Each line is used once** (`quote_line_uses`, one row per line: a table key, with triggers that
   keep services for contracts and the rest for projects and invoices, accepted quotes only): a line
   taken into a project cannot also go onto an invoice or contract; the quote lists where each line
   went. **Undo** (a conversion's own button) works only while what it made is untouched: a draft
   invoice (deleted), a contract no invoice or count has used (deleted; `contracts.from_quote_id`),
   a planned project with no task started or ticket and no phase completed or invoiced (deleted;
   only a quote's project, by trigger); the lines are then free again. The quote shows its links and
   **Quoted** against **billed**, both before tax (#75): quoted is the one-off lines plus the
   monthly lines for each month its contract has billed; billed is finalized invoice lines only
   (drafts bill nothing): the invoices made from the quote, the invoiced amounts of the contract
   made from it, its project's milestone invoices, and the invoiced time (a line's share by the
   seconds worked on the project's tickets) and charges on the project's tickets. Layout 55
   recalculates fixed-fee milestones an older file made with tax included when still uninvoiced and
   unchanged by hand; invoiced ones stay and the project says so. Upgrading keeps what the old rule converted: its lines are marked used, and
   `quotes.invoice_id` is no longer used (`invoices.quote_id` lists the invoices).
9. Email: Send emails the newest version with its PDF (`Q-00012 v2.pdf`) through the send log (kind
   Quote, the version kept on the log row so a retry attaches the same version); Mark sent numbers
   and freezes it without email.
