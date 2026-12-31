# Labour-type time requirements (#84)

**Settings > Time rules** (permission **Manage time rules**: Manager and Admin). A rule belongs to one work
type or one hourly labour charge item and sets any of:

| Setting | Meaning |
|---|---|
| Minimum time | the billed minutes of an entry are at least this |
| Rounding | to 5, 6, 10, 15, 30 or 60 minutes, up or to the nearest (halves up) |
| Minimum per visit | the first entry of a visit is raised to this; a visit is one person's time on one ticket in one day (billing time zone) |
| Note required | the time cannot be saved without text |

**Order:** minutes worked, rounded, raised to the minimum time, then (first entry of the visit) raised to the
minimum per visit. When an update's time is charged as a labour item, the item's rule wins for each setting
it sets and a note is required if either asks.

**Where it applies:** Log time, a timer's Stop (also when a new timer stops the old one, and the person who
stops someone else's timer is not asked for the note: their stop note is the record), and an update with
minutes or its timer (the update's text is its note). The entry holds the billed minutes (its start moves
earlier so start and end give them), so every list, report and charge agrees; `actual_minutes` keeps what was
worked when a rule changed it. Time already saved is never re-rounded, and charging an existing entry bills
what it holds.

**Before saving:** under Log time, the update's Time row and the running timer, the screen shows "20 minutes
worked, 30 billed. Rounded up to the next 15 minutes: 20 to 30." and, when required, "Admin time needs a note:
say what was done." It asks the server (`time_preview`), which uses the same function as saving.

The sample has a rule on Project (round up to 15, at least 30, a visit at least 60, note required).
Layout 66 adds `time_rules` and `time_entries.actual_minutes`; the upgrade test is built on a real layout-65
file. Commands: `time_rules` (Settings: view), `time_preview` (Time: create), `save_time_rule`,
`delete_time_rule` (Manage time rules).
