# Invoices and payments

Three screens cover the money that comes in: **Invoices**, where invoices are drafted, finished
and paid; **Money owed**, which lists what clients owe; and the payments and credits inside an
invoice.

## Invoices

Across the top are figures for the invoices. Press one to show only those invoices; press it
again to show them all. **Invoice state** narrows the list to drafts, finalized, open, overdue
or paid in the last 30 days. **Invoices of client** narrows it to one client. The arrow keys
(or **j** and **k**) step through the list.

The list can be sorted by number, client, period, state or total, and **Columns** and **Views**
work [as on the client list](clients.md#sorting-columns-and-saved-views). Right-click an invoice
for **Open**, **Open PDF** (once finalized) and **Only this client's invoices**.

### Making drafts

**Generate for day** takes the billing period of the day typed in the box, such as `2027-01-15`.
**Generate drafts** makes drafts for all clients, and the server says what it did. With a client
chosen the button says **Generate draft** and makes one draft for that client.

### A draft

A draft's lines save as you leave each one. Each line has a description and an amount, and can
be taxable. **Add line** adds a line of your own. A product can be added with **Add product**.

Work not yet billed for the client is listed under **Pending ticket charges**. **Add chosen** adds
the ticked charges, **Add all** adds every one, and **Add** adds a single charge. Each line can be
**Remove**d. What a removed line billed can be billed again.

**Finalize** asks you to confirm with **Finalize now**. It gives the invoice its number and locks
it: "It cannot be changed afterwards." **Delete draft** throws the draft away, and what it billed
can be billed again.

### A finalized invoice

It is read only. **Open PDF** saves the invoice as a PDF in the Invoices folder and opens it.
**Show in folder** saves it and shows you the folder. ([Where the files go](first-run.md#where-the-documents-go).)

### Emailing

A finalized invoice has an **Email** card. **Email to** starts with the address of the client's
first contact that has one; type another, or pick a contact from the list beside it.
**Email invoice** sends it with its PDF. **Send reminder**, shown while something is owed, sends a
payment reminder. A credit note's **Email** button sends that credit note with its PDF to the same
address. The words come from the templates in [Settings](settings.md), and the mail server is set
in **Settings > Email**. If the mail server refuses, the message says so, and the server tries
again later. You need the right to edit invoices.

## Payments and credits

On an invoice, the payments and credits are:

- **Record payment** records a payment with its method, amount, date and reference (such as a
  check number).
- The payments list shows the paid amount, the balance due, and each payment's date and method.
- **Issue credit note** makes a credit note with an amount, a reason printed on it and an optional
  expiry date. Each credit note has a **PDF** button, which saves it as a PDF.
- **Apply credit on account** uses the client's credit on account against this invoice.

The **Overdue reminders** card lists the reminders the server holds for the invoice.
Reminders are also sent by the server on the days set in
[Settings > Payment reminders](settings.md), by email. Email has not been tried with a real
mail account.

With the Stripe connector on, **Card payments (Stripe)** shows the payment link for the balance
and what was paid by card. A link is made when the invoice is emailed; **Make payment link** makes
one without emailing. This has not been tried with a real Stripe account.

## Money owed

**Money owed** lists each client's balance by age: **Current**, **1–30 days**, **31–60 days**,
**Over 60** and **Owed**. Press a client to see that client's invoices, with the unpaid one that has been due longest open.
