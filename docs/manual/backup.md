# Backup and restore

The app makes no backups of its own. The one exception: before a newer version changes the layout
of the data file, it leaves a copy beside it, `psa.db.layout<N>-backup`. Keep your own copies on
another disk.

## What to copy

| What | Where |
|---|---|
| The data | The whole data folder ([where](psa-live.md#where-the-data-is)) |
| This computer's settings and keys (PSA Live) | The `tech.psa.live` folder |
| Saved PDF and CSV files | Your documents folder, if you want to keep them |
| A `psa-server` | The whole `--data` folder, including `.psa-server` (its certificate and enrolled computers) |

## Back up

1. Close the app, or stop `psa-server`. Then no change is left half written.
2. Copy the folders. If `psa.db-wal` is there, copy it too: it can hold most of your recent work.

## Restore

1. Close the app.
2. Move the current folder aside. Do not delete it.
3. Put the copy in its place and start the app.

The copies are not encrypted. Anyone who can read one can read your records.
