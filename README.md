<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/branding/uan-psa-lockup-dark.svg">
  <img alt="Uan PSA" width="280" src="docs/branding/uan-psa-lockup-light.svg">
</picture>

# Uan PSA CE

[![Licence: AGPL v3](https://img.shields.io/badge/licence-AGPL_v3-blue)](LICENSE)
![Status: alpha](https://img.shields.io/badge/status-alpha-orange)
![Linux, Windows untested](https://img.shields.io/badge/platforms-Linux_%7C_Windows_(untested)-blue)
![Built with Rust](https://img.shields.io/badge/built_with-Rust-blue)

Tickets, schedule, time and invoices for managed service providers, in one desktop app.

![The dashboard, with invented data](docs/images/dashboard.png)

Uan PSA CE is the free Community Edition of Uan PSA. It takes a ticket from the first call to the paid invoice. You book a technician, record the work, and bill the time and the monthly contracts. The data is a file on your own computer, or on one computer or server that your team joins.

Uan PSA is made in a private repository, and each public release comes here as one commit. Not every
version is released, so numbers can skip; [the changelog](CHANGELOG.md) says what changed in all of
them.

**This is alpha software.** Expect faults, and do not rely on it for real records yet. Start with the sample data.

## Download

| System | File |
|---|---|
| Windows 11 | [PSA-Sample_0.2.0_x64-setup.exe](https://github.com/Uan-OpenSource/psa-ce/releases/download/v0.2.0/PSA-Sample_0.2.0_x64-setup.exe) |
| Linux (x86_64) | [PSA-Sample_0.2.0_amd64.AppImage](https://github.com/Uan-OpenSource/psa-ce/releases/download/v0.2.0/PSA-Sample_0.2.0_amd64.AppImage) |

This is the **sample app**, with invented data. The files are not signed, so your system may warn you: compare the checksum with [SHA256SUMS](https://github.com/Uan-OpenSource/psa-ce/releases/download/v0.2.0/SHA256SUMS) before you open one. On Linux, make the file executable first (`chmod +x`). Older and newer versions are on the [releases page](https://github.com/Uan-OpenSource/psa-ce/releases). For anything else, [build it yourself](docs/building.md).

## What it does

- **Tickets:** a queue, and a page per ticket with its history, internal notes and replies, a timer, logged time, files and SLA clocks. New tickets can start from a template with a checklist.
- **Schedule:** see the team's day, or one person's day or week. Drag a ticket onto a time, move it or make it longer. Clashes are marked. Save a calendar as an iCal file.
- **Clients and assets:** each client's tickets, contacts, sites, contracts, money and timeline on one page. Assets with your own fields, and a CSV of them.
- **Projects and timesheets:** phases, tasks and estimates against the time worked. Timesheets are submitted, then approved or returned.
- **Quotes, contracts and invoices:** make draft invoices for a month, finalize them, save them as PDF, record payments and issue credit notes. See what is owed and how late it is.
- **Accounting and reports:** export batches for your accounts. Reports on tickets, SLA, time, revenue, profit and more, as PDF or CSV.
- **Roles:** each person signs in, and sees and does only what their role allows.
- **Team:** share one computer's data with the others, or run a server. Connections between them are encrypted.
- **Command line and assistants:** `psa` reads your PSA from a terminal, and an assistant such as Claude Code can use it too. It cannot change anything.

Every feature, by area, is listed in [FEATURES.md](FEATURES.md).

## What it looks like

Every company, person and amount in these pictures is invented.

**A ticket,** with its history, timer and SLA:

![A ticket with its history, a timer and the SLA clocks](docs/images/ticket.png)

**Book the work** by dragging a ticket onto the day:

![A technician's day, with the unscheduled tickets beside it](docs/images/schedule.png)

**Bill it,** and see what is still open:

![The invoice list and one finalized invoice](docs/images/invoices.png)

**Know the client** before you call back:

![A client page with tickets, contacts, money and contracts](docs/images/client.png)

## Where it works

| | |
|---|---|
| Linux | Built and checked on Ubuntu 24.04, under WSL2 on a test display. Not yet tried on a normal Linux desktop |
| Windows | The sample app installs, starts and uninstalls on Windows 11. Little else has been tried there, and PSA Live has not been run |
| Mac | Not built or tried |

## Start

1. [Build it](docs/building.md).
2. [Install and start it](docs/manual/install.md).
3. [Sign in for the first time](docs/manual/first-run.md).

To only look around, with Rust installed:

```sh
cd apps/rune
cargo run --release
```

This opens the sample app with invented data. The [manual](docs/manual/README.md) has the rest.

## Good to know

- **Some things are not in this app yet.** You cannot yet see an asset's tickets on a client page, or choose the client list's columns. [The full list](docs/rune.md).
- **Most outside services are untested with real accounts.** Level has been tried with a real account. Email, Action1 and Stripe have only been tried against local stand-ins. Do not rely on those yet.
- **The data file is not encrypted.** Anyone who can copy it can read it without signing in.
- **There is no automatic backup.** [Make your own](docs/manual/backup.md).
- **The installers are not signed.**

## Roadmap

What is being built next: [ROADMAP.md](ROADMAP.md).

## Problems and ideas

Open an issue on this repository. Say which commit you built, and on what system. Use invented data in examples, and remove passwords and join codes from what you paste. Report security problems privately, as [SECURITY.md](SECURITY.md) describes.

We cannot take code from others yet, because the terms for that are not settled. Reports and ideas are welcome.

See also [the changelog](CHANGELOG.md), [CONTRIBUTING.md](CONTRIBUTING.md) and the [engineering notes](docs/engineering.md).

## Licence

Copyright (C) 2026 Uan Software

Uan PSA CE is free software: you can redistribute it and/or modify it under the terms of the GNU Affero General Public License, version 3, as published by the Free Software Foundation. It is distributed in the hope that it will be useful, but without any warranty; without even the implied warranty of merchantability or fitness for a particular purpose. The full text is in [LICENSE](LICENSE).
