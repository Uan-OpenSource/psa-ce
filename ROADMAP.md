# Roadmap

Where Uan PSA CE is going. It lists direction, not dates, and the order can change.
The detailed list of what each screen still lacks is in [docs/rune.md](docs/rune.md).

## Now: prove the alpha

The desktop app has been rebuilt in [Rune](https://github.com/anomalyco/rune).

- Try PSA Sample and PSA Live further on Windows.
- Client page: an asset's tickets, and following the RMM.

## Next

- Import from Syncro.
- Email intake with Microsoft 365 and Gmail sign-in.
- Card payments, and payment links tried with a real Stripe account.
- Inventory, purchase orders and a sales pipeline.

## Later

- **Tickets:** split and quick resolve, templates that open child tickets, custom fields, optional
  AI summaries.
- **Billing:** deposits, late fees, client statements.
- **Schedule:** appointment types and reminders, two-way calendar sync.
- **Clients:** a client portal for logging and following tickets, knowledge base, credential links,
  leads from email.
- **Platform:** single sign-on and two-factor sign-in, an audit log, notification preferences,
  easier self-hosting, a wall-display dashboard.
- **Upkeep:** replace `chrono` and `chrono-tz`, which are marked unmaintained
  ([RUSTSEC-2026-0543](https://rustsec.org/advisories/RUSTSEC-2026-0543),
  [RUSTSEC-2026-0555](https://rustsec.org/advisories/RUSTSEC-2026-0555)). Neither advisory reports a
  security hole.

## Editions

Uan PSA CE is the free Community Edition. A commercial edition is planned.

## Suggestions

Open an issue: see [CONTRIBUTING.md](CONTRIBUTING.md).
