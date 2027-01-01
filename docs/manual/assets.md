# Assets

The **Assets** screen lists the assets (equipment) of your clients. Asset types and their fields
are set in [Settings > Asset types](settings.md).

## The list

- **Search assets** looks at the name, serial, hostname, IP and notes.
- The filters are: the client (**All clients**), the node type (**All node types**), billable
  (**Billable or not**, **Billable nodes**, **Not billable**), the source (**Any source**), and
  the warranty (**Any warranty**, or ending in 30, 60 or 90 days, or in a year). A state filter
  shows **Active**, **Retired** or **All**.
- The columns are Name, Client, Node type, Serial, Hostname, Make and model, Location, Warranty,
  Source, Last seen and Active. Press a column heading to sort by it. **Columns** and **Views**
  work [as on the client list](clients.md#sorting-columns-and-saved-views).
- Right-click an asset for **Open** and **Retire** or **Restore**.
- The list is paged 200 at a time: **Previous page** and **Next page**.

## Buttons above the list

- **Export CSV** saves the list as it is filtered and sorted, to the Exports folder of your
  documents folder.
- **Export to...** saves the same CSV where you choose.
- **Import template** saves a CSV file to fill in.
- **Import** opens [Importing](#importing) (you need permission to import assets).
- **Add asset** opens the form for a new asset (you need permission to create assets).

## An asset

Press a row to open it on the right. Its card shows the name, client, the warranty, and the node
type, serial, hostname, make and model, location and notes, then any fields of its type. An
imported asset says so, with its import batch. Alerts below the minimum are listed, with the
note that no ticket was opened for them.

- **Edit** opens the form. Its buttons are **Save asset** (or **Add asset**) and **Cancel**.
- **Retire** makes an asset retired. **Restore** brings it back. Nothing is deleted. Show the
  retired ones with the state filter.
- **Close** closes the card.

## Importing

1. **Choose a file**: CSV or Excel, with a header row. The columns are those of **Export CSV**,
   and one per type field, named `Node type: Field`.
2. Say how to read it: one client for every row or the file's Client column; whether assets
   already here are updated, left alone or added again; how the file writes dates; whether to
   create missing node types and clients; and whether one bad row refuses the whole file.
3. **Columns** shows where each column goes. **Change the columns** to move or leave out one; the
   choice is remembered for files with the same headers.
4. **What it would do** lists every row with the reason, with a button for each kind (New,
   Updated, Unchanged, Skipped, Conflict, Error). At most 200 rows are shown at a time. A serial
   that belongs to another client is left out unless you tick **Move it**.
5. Nothing is saved until you press **Import**; then the whole file is saved at once.

**Imports**, at the bottom, is the history. The last import can be undone while none of its
assets has changed since.

## Unsaved changes

If you leave the form with changes that are not saved, PSA asks first: **Keep editing** or
**Leave without saving**.

## Not in the app yet

See [what is missing](../rune.md#still-missing-on-assets).
