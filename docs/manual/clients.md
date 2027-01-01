# Clients

The **Clients** screen has the client list on the left and the open client on the right.

## The list

Type in **Search clients**. **New client** opens the form for a new client (you need permission
to create clients). Each row shows the name, the phone and the number of open tickets. Press a
row to open its page. Right-click a row (or press the menu key, or Shift+F10) for **Open**,
**Show tickets** and **New ticket**.

### Sorting, columns and saved views

These work the same on the lists of clients, [assets](assets.md), [invoices](invoices.md) and
[users](settings.md):

- Press a column's name to sort by it: upwards, then downwards, then the list's usual order.
- **Columns** shows, hides and moves columns. The first column stays. **Standard columns** puts
  them back. The choice is kept on this computer.
- **Views**, **Save view** keeps the search and filters, the sort and the columns under a name.
  Choose the view to get them back, or **Standard** for the usual list. With your own view chosen
  you can **Update view**, **Pin** it (a button above the list), **Share** it with the team, or
  **Delete view**. Only the person who made a view can change it.

## The client page

The header shows the name, the phone and the number of open tickets, with these buttons:

- **Edit** (**Edit client**): changes the client's name and phone, in a form.
- **New ticket**: opens [New ticket](tickets.md#new-ticket) with this client chosen.
- **Show tickets**: opens the Queue with only this client's tickets.

The page then shows, from top to bottom:

- **Summary**: the balance, prepaid hours, credit on account, the total invoiced, open tickets,
  and the client's contracts. **Invoices** opens the Invoices screen for this client. The
  contacts, sites and notes each have an **Edit** button, and **New contact** and **New site**
  add one (**+ New > Contact** does the same from any screen). **Edit notes** changes the notes.
- **Money**: the billing details (tax, payment terms, billing email, the billing period), prepaid
  hours, credit on account, recurring invoices, usage counts and managed nodes. See
  [Changing billing](#changing-billing) and
  [Prepaid hours, credit and node counts](#prepaid-hours-credit-and-node-counts).
- **Work**: recurring tickets, projects, assets, and a Patch (Action1) panel. Press an asset's
  name to open it on the [Assets](assets.md) screen; **Add asset** starts a new one there for
  this client. The Patch panel has not been seen with the sample
  data, which has no Action1 organization.
- **Timeline**: the client's interactions, tickets and money. Filter it with **All**,
  **Interactions**, **Tickets** and **Money**. **Show more** shows older entries. **Log
  interaction** adds one, see [Logging an interaction](#logging-an-interaction).

## Changing billing

These buttons show when your role allows the change. A refusal leaves what you typed in the form.

- **Change billing** (Billing card): how often the client is billed and on which day, the month
  the cycle starts in (not for monthly), the tax region, payment terms and billing email. The
  form shows the period those settings give now and the next one; after typing a day, press
  **Preview**. **Save billing** saves all of it.
- **Change the plan** (Recurring invoices card): switch it on from a date, finalize or leave a
  draft, the address to email, which tickets' pending charges are taken (none ticked: all),
  applying credit, and prepaid hours added at each run. **Save plan**.
- **Record a count** (under a usage line): the month it counts from, the count and a note. It
  bills from that month until a later count. Counts are history and are not edited.

## Prepaid hours, credit and node counts

These buttons also show only when your role allows the change.

- **Sell hours** (Prepaid hours card; needs permission to create invoices): type the hours, such
  as 10 or 2.5, and press **Sell block**. The balance on the card goes up at once, and the block
  is billed on the next invoice.
- **Set expiry** or **Change expiry** (under a credit on the Credit on account card; needs **Set
  credit expiry**): the last day the credit can be used, today or later and at most ten years
  ahead. **Clear** takes the date away. A dated credit says how long it has, such as "Expires in
  30 days". Credit that is used up or has expired cannot be given a date.
- **Record a count** (under a line on the Managed nodes card; needs permission to edit node
  counts): the month, the node type, the count and a note saying why it differs from the assets.
  It bills instead of the asset count for that month only. **Typed counts** below the line lists
  what has been recorded, by whom and when.

## Logging an interaction

**Log interaction** (Timeline card; needs permission to create clients) opens the form. Choose
**Call**, **Email**, **Meeting** or **Note**; for a call or email, whether it was outbound or
inbound; and, if you like, the contact and one of the client's open tickets. **When** is empty for
now, or a date and time such as `2026-12-30 14:00`. Calls and meetings can have minutes. A subject
is required. **Log it** keeps it as history: it cannot be changed later.

## Recurring tickets

**Add a recurring ticket** and **Change** open the form: title, what to do (the ticket's first
note), how often and on which day, the start date, board, category, priority, who it is assigned
to, a checklist, and whether it is on. **Remove** asks to be pressed a second time; tickets it
has already opened stay.

## Not in the app yet

The history of a credit's expiry dates. The full list is in
[what is missing](../rune.md#still-missing-on-clients-and-the-client-page).
