# Clients

The **Clients** screen has the client list on the left and the open client on the right.

## The list

Type in **Search clients**. **New client** opens the form for a new client (you need permission
to create clients). Each row shows the name, the phone and the number of open tickets. Press a
row to open its page.

## The client page

The header shows the name, the phone and the number of open tickets, with these buttons:

- **Edit** (**Edit client**): changes the client's name and phone, in a form.
- **New ticket**: opens [New ticket](tickets.md#new-ticket) with this client chosen.
- **Show tickets**: opens the Queue with only this client's tickets.

The page then shows, from top to bottom:

- **Summary**: the balance, prepaid hours, credit on account, the total invoiced, open tickets,
  and the client's contracts. **Invoices** opens the Invoices screen for this client. The
  contacts, sites and notes each have an **Edit** button, and **New contact** and **New site**
  add one. **Edit notes** changes the notes.
- **Money**: the billing details (tax, payment terms, billing email, the billing period), prepaid
  hours, credit on account, recurring invoices and usage counts. See
  [Changing billing](#changing-billing). Prepaid hours, credit and node counts are read only.
- **Work**: recurring tickets, projects, assets, and a Patch (Action1) panel. Press an asset's
  name to open it on the [Assets](assets.md) screen; **Add asset** starts a new one there for
  this client. The Patch panel has not been seen with the sample
  data, which has no Action1 organization.
- **Timeline**: the client's interactions, tickets and money. Filter it with **All**,
  **Interactions**, **Tickets** and **Money**. **Show more** shows older entries.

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

## Recurring tickets

**Add a recurring ticket** and **Change** open the form: title, what to do (the ticket's first
note), how often and on which day, the start date, board, category, priority, who it is assigned
to, a checklist, and whether it is on. **Remove** asks to be pressed a second time; tickets it
has already opened stay.

## Not in the app yet

Logging an interaction from the timeline, selling prepaid hours, setting a credit's expiry and
recording node counts. Also missing are the client list's columns, sorting and right-click menu. The full list is in
[what is missing](../rune.md#still-missing-on-clients-and-the-client-page).
