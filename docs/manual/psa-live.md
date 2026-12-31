# PSA Live and sample data

**PSA Sample** (the plain build) is for trying things. A new data file is filled with invented
companies, people, tickets and invoices. Change and break what you like.

**PSA Live** (built with `--features live`, window title "PSA Live") is for real records. It
never makes sample data. Never use it for development, tests or screenshots.

## Where the data is

| | Windows | Linux |
|---|---|---|
| PSA Sample: data and settings | `%APPDATA%\PSA-Sample` | `~/.local/share/PSA-Sample` |
| PSA Live: data | `%APPDATA%\PSA-Live` | `~/.local/share/PSA-Live` |
| PSA Live: this computer's settings and keys | `%APPDATA%\tech.psa.live` | `~/.config/tech.psa.live` |

The data file is `psa.db`, with `psa.db-wal` and `psa.db-shm` beside it while it is in use.

Two environment variables move the data: `PSA_SAMPLE_DATA` for the sample app, and `PSA_DATA` for
PSA Live. The sample app never follows `PSA_DATA`, so it cannot open your real records that way.

## Coming from an earlier PSA Live

PSA Live uses the same two folders as the earlier app of that name. It has not been tried on Windows.

1. Close the old app. Never run both on one file.
2. [Copy both folders](backup.md).
3. Read [what this app still lacks](../rune.md).
4. Try it on a copy of your data before real work.

Choices the old app kept in its window, such as columns and folded cards, are not carried over.
