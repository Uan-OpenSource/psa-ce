# Dashboard

The Dashboard is the first screen after you sign in. It shows only what your roles allow. If
your roles allow nothing, it says: "Your roles show nothing on the dashboard. Use the menu on the
left."

It reads the server again each time you open it. It does not update by itself when someone
else changes something.

## What is on it

- **Failing integration.** A banner per connector that is failing, with its reason and an
  **Open** button. The button goes to that connector's page in Settings ([integrations](integrations.md)).
- **Key figures.** A row of tiles. Press a tile to open its list. A list has a **Close** button,
  and each row in it has an **Open** button.
- **My work.** Your tickets, overdue ones and those due soonest first. Tickets waiting on us,
  longest first. Your hours today and this week. A line for your timer if one is running, and
  what is booked for you today and tomorrow.
- **Service.** A table of open tickets by board and priority. Press a count to open the Queue
  narrowed to that board and priority. Then the service figures, in four groups: SLA, Needs
  attention, Today and Averages.
- **Money.** Unbilled time, overdue invoices, money owed (with a bar of how old it is), drafts to
  finalize, paid this month, monthly recurring, and renewals in the next 90 days.
- **Active timers.** Who has a timer running and on which ticket. **Stop** asks for a reason
  ("Why stop") and then **Stop timer**. A **Cancel** button leaves it running. The card needs the
  permission to manage timers. Under it, **Timers stopped by someone else** shows the stops that
  were made.

Each tile is a button, and some carry a caption such as **Open time**, **Open timesheets** or
**Open invoices**. Pressing any of them opens the same list.

## Settings that change it

**Settings > Dashboard** sets when a ticket counts as stale, whether a parent ticket waits for its
children, and when a running timer is flagged as long. See [settings](settings.md).

## Not in the app yet

The text shown when you point at a figure is missing. The full list is in [what is missing](../rune.md#still-missing-on-accounting-reports-and-the-dashboard).
