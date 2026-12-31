# PSA on Rune (`apps/rune`)

The desktop app. What it does not have yet is listed in `../../docs/rune.md`. The server commands
it sends are in `../../crates/psa-server/src/lib.rs`, and the shapes of their answers are the
serde types beside them and in `../../crates/psa-core`.

- `cargo run` opens the window on sample data in its own folder.
- `--features live` is PSA Live, on real data folders: never run it with your own `HOME`;
  `cargo test --features live` checks it in temporary ones. Packages: `scripts/build-*.sh` (`../../docs/rune.md`, Packages).
- `cargo build && ./target/debug/psa-app --scene <name> --snap out/<name>.png` draws a screen with
  no window. Look at the picture before committing.
- `cargo test` includes the checks that drive the app with no window or display (`src/ui_tests`).
  Each test has its own temporary data folder, so they run side by side. Find elements by key (`click`),
  button label (`click_button`) or text (`shows`), never by place; check what was stored with `rows`.
- Scenes: `signin`, `dashboard` (also `-tech`, `-list`), `queue`, `schedule` (also `-table`, `-drawer`, `-people`, `-week`, `-entry`),
  `clients`, `clients-admin`, `clients-edit`, `search`, `calendar`, `assets` (also `-open`, `-edit`, `-import`), `projects` (also `-task`), `timesheets` (also `-approve`),
  `accounting` (also `-codes`), `reports` (also `-tickets`, `-revenue`),
  `unsorted`, `invoices` (also `-draft`), `quotes` (also `-accepted`), `contracts` (also `-edit`), `owed`, `ticket` (also `-merge`, `-charges`), `new-ticket`, `settings-` followed by `account`,
  `company`, `dashboard`, `asset-types`, `email`, `users`, `roles`, `teams`, `boards`, `statuses`,
  `priorities`, `numbers`, `calendars`, `policies`, `worktypes`, `canned`, `ticket-templates`, `time-rules`,
  `automations`, `surveys`, `cost-rates`, `services`, `charge-items`, `contract-templates`, `doc-templates`,
  `tax`, `invoice-numbers`, `reminders`, `credits` or `node-types`.
  `--only assets` runs one screen's checks by themselves.
- The window check takes half an hour or so. It reads the clock: it books on today and later days.

## A screen
One module in `src/` (a folder when it grows past ~600 lines): its state struct, `open`/`load`,
`view`, and `scene`. It is added in `main.rs` (`Screen`, `State`, `scenes`) and `shell.rs` (menu,
`open`). Ask the server with `s.ask(cmd, args, |s, answer: T| ...)`; never call it on the window's
thread. `data.rs` (or the screen's own module) holds only the fields a screen reads. Shared pieces
(buttons, banners, drop-downs, fields) go in `theme.rs` or `widgets.rs`, not copied between screens.
A settings page is a module in `src/settings/` with `parts` and `view`, and an entry in `PAGES` in
`settings/mod.rs` (its menu group, permissions and search words); only pages listed there show.
A drop-down (`widgets::pick`) adds its open list to the `layer` the frame draws over the page.
Give siblings that come and go a `.key(...)`, and a multi-line field a `min_h`, or only its first
line takes a click.

Rune's source and `docs/api-index.md` are under `~/.cargo/git/checkouts/rune-*/2a85f95/`.
