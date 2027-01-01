# Tickets and the queue

## The queue

The **Queue** screen lists tickets in the queue's working order. Each row shows the ticket
reference, title, client, status, priority, who it is assigned to, and its SLA. Press a row to
open the ticket. The queue shows up to 500 tickets. Coming back to the queue leaves the list
where you had scrolled it.

- **Search tickets**: type and press Enter.
- **All**, **Mine** and **Unassigned** choose whose tickets are listed.
- **New ticket** opens the form for a new ticket (you need permission to create tickets). Press
  **N** anywhere outside a text box to do the same.
- A chip above the list shows a narrowing you chose: **Client: …**, **Board: …** or
  **Priority: …**. Press its ✕ to clear it. A list that a dashboard figure opened has a chip too.

The columns cannot be sorted or chosen in Rune yet. There are no status, board or priority
filters of its own. Those narrowings come from the client page or the dashboard.

## A ticket

The top of the ticket shows a **← Queue** (or **← Dashboard**, **← Client** and so on) button,
the reference and title, an **Overdue** mark when it applies, and the priority and status. Press
**Escape** to go back to the screen you came from. While your timer runs on another ticket, its
reference and time show there too; press it to open that ticket. A client with overdue invoices
is said in a line under the top.

The left side is the timeline, with the composer under it:

- **Update kind**: the kind of update, from the list the server holds.
- **Canned response**: inserts a saved text into the note.
- **Time** and a minutes box, for time spent on the update.
- The note box. **Ctrl+Enter** adds the update. **Ctrl+Shift+Enter** resolves and closes the
  ticket, with what is in the box as the closing note.
- Where the update goes: **Internal note** (techs only), **Public reply** (to the client; the
  ticket then waits on them) or **Client's reply** (what the client said).
- **Use my timer** appears while your timer runs on this ticket. When it is on, the update takes
  the running time in place of the minutes box.
- **Email contact** appears on a public reply when the contact has an email address. It emails
  the reply to them. Email has not been tried with a real mail account.
- **Add update** and **Resolve and close**.

The right side has:

- **Start timer** and **Stop timer**, with **Timer work type**. Starting a timer here stops a
  timer that is running on another ticket, and says so. While the timer runs, the time rules'
  verdict says what stopping it now would bill.
- **Log time**: minutes, a time note ("What was done"), a work type, and **Billable** or
  **Not billable**. Then the **Log time** button.
- **Status**, priority and assignee.
- **Details**: the client, contact and date created, and the **Board**, **Category**, **Due** date
  (typed as `2027-01-31 17:00`; **Set** or Enter keeps it, **Clear** removes it), **Tags** (type
  one and press Enter; press a tag to remove it) and **Waiting on** (us or the client).
  **Satisfaction** says who was sent a survey and how they rated the ticket; after a low score,
  **Follow-up** opens the ticket that was made for it.
- **Team and watchers**: the ticket's **Team**, the people watching it, **Watch** and **Stop
  watching** for yourself, and **Add a watcher** for someone else.
- **Checklists**: tick and untick items; each says who did it last. **Add a checklist** adds one
  from those set up in Settings.
- **Linked tickets**: type a ticket's number and press **Add as child** or **Make it the parent**.
  Press a linked ticket to open it; **Unlink** removes the link.
- **Assets**: the client's assets linked to this ticket. **Link an asset** adds one, **Unlink**
  removes it.

- **Charges**: the client's prepaid hours, when it has any, and what the ticket is charged, with who added it and whether it is invoiced. Choose an
  item under **Add a charge…**, type the minutes (for labour by the hour) or the count, a
  description, or tick **No charge**, then press **Add charge**. **Remove** takes off a charge that
  is not invoiced. When billable time is not charged, the ticket says so and **Charge it** charges
  it with the labour item you choose.

Changing these needs the right to edit tickets, the asset section the right to see assets, and
charges the rights to see and create them.

When minutes are typed in **Log time** or on an update, the time rules' verdict shows before you
save: the minutes billed, what rounded them, and a note the rule asks for. An update with time also
has **Charge the time as**, which adds the charge with the update.
- **SLA**: the response and resolve targets, any escalations, and the policy.
- **Interactions**: the calls, emails, meetings and notes logged against this ticket. **Log
  interaction** adds one: the kind, direction, contact, when, minutes, a subject and details. It
  is kept as history and cannot be changed later. Seeing them needs the rights to view clients
  and tickets, logging one the right to add clients.
- **Attachments**: **Save** saves a file that came with the ticket's email to the Attachments
  folder in your documents folder ([where the files go](first-run.md#where-the-documents-go)).

### Merging tickets

**Merge…** at the top folds this ticket into another ticket of the same client. Find it by number
or title and press it to see what would move, then **Merge into** it. This ticket is closed and
read-only, and its updates, time and charges show on the other. A merge cannot be undone. The
ticket that stays lists what was merged into it, and each links to the other. You need the right to
merge tickets.

## New ticket

The **New ticket** form has: **Client** (type to find one; scroll the list, or move through it with the arrow keys and press
Enter), the
**Contact**, a **Template**, the **Title**, the **Board**, the **Category**, the **Priority**, the
**Assignee** and the **Description**. The description is saved as the first public note. Press
**Create ticket**, or **Cancel**. The board's default priority and assignee are shown in brackets.

On a client page, **New ticket** opens this form with the client already chosen.

## Unsorted mail

With [email intake](integrations.md) on, an email from someone who is no client's contact waits to
be sorted. The side menu then shows **Unsorted mail** with how many wait. Each one shows its
subject, sender, why it was not filed, and its text. Choose the client and press **Open a
ticket**, which opens the ticket, or press **Discard**. Discarding is not undone here. You need the
right to create tickets.

