# Queue columns and merging tickets (#80)

## Choose your queue columns

The queue can show 15 columns: Ref, Priority, Title, Client, Board, Status, Waiting on, Assignee, Age,
SLA, Due, Logged, Updated, Charges, Billing. **Columns** (top right of the queue's filter row) opens
a list: tick the ones you want, move them with Up and Down, **Save columns**. **Standard columns**
goes back to all fifteen.

- Ref and Title always show, and Ref is always first.
- The choice is **yours**: it is saved on the server (`queue_columns`, one row per person), so it
  follows you to another computer and never changes anyone else's queue.
- Every column sorts (click its header: ascending, descending, then queue order). The list of
  columns is one catalog in the Rust core (`queue_columns.rs`); the screen draws a cell for each
  key, and a server test fails if a column in the catalog has no sort of its own, loses or repeats a
  ticket when sorted, or has no cell on the screen.
- A saved list is checked again when read: a column that no longer exists is dropped, one added
  later is not forced on.

### A status is never cut off

The Status and Priority columns are as wide as the longest status or priority name the company has
(measured in the screen's own font), and no narrower than their header. A custom status such as
"Waiting on third-party supplier approval" shows whole. Text columns (title, client, board,
assignee) keep their ellipsis; hovering shows the full text.

## Merge a duplicate ticket

On a ticket, **Merge into another ticket...** (permission **Merge tickets**: Manager and Technician
at the start, in the roles grid). Pick the survivor from the same client's other open tickets
(search by reference or title). The preview says what comes along: its notes, time and charges.

What a merge does, in one transaction:

- The merged ticket is closed (its board's Resolved and Closed rows, as ordinary status changes),
  gets `merged_into`, and a note "Merged into T-000010 by Pat: ...".
- The survivor gets a note "T-000012 was merged into this ticket by Pat: ..." and the merged
  ticket's tags.
- **Nothing is moved or rewritten.** The merged ticket's notes, status changes, time and charges stay
  on it (locked time, approved timesheets and invoiced charges are untouched). The survivor's
  timeline, Logged, Charges and billing status read the group (itself and what was merged into it);
  items from a merged ticket are labelled "from T-000012". Time on a merged ticket is charged on the
  survivor.
- A merged ticket points to its survivor (a banner with a link; an arrow in the queue's Title
  column) and is **read-only**: the schema refuses new notes, time, charges, tags and changes to it.
- Merging is **permanent** (no unmerge) and recorded in `ticket_merges`, which cannot be changed or
  deleted: who, when, and how many notes, minutes and charges came along.

Refused in a sentence: the same ticket; a ticket of another client; either one merged already; a
target that is closed (reopen it first); a timer running on the merged ticket; a ticket that others
were merged into (merge those into it instead).

Layout 63 adds `tickets.merged_into`, `ticket_merges`, `queue_columns` and the triggers; the upgrade
test is built on a real layout-62 file and checks the backup.

## Commands

`queue_columns`, `set_queue_columns`, `reset_queue_columns` (signed in; your own choice only);
`merge_targets`, `merge_preview`, `merge_ticket` (Tickets: edit and Merge tickets).
