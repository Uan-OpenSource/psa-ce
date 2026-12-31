# Testing

There are two Rust test suites, one for the shared crates and one for the desktop app.
[Building](building.md) lists what you need first.

## The shared crates: `cargo test` at the root

From the top of the repository:

```sh
cargo test --locked --workspace
```

This runs the tests of the workspace's crates: `psa-core`, `psa-store`, `psa-pdf`, `psa-auth`,
`psa-server`, `psa-standin`, `psa-cli` and `psa-files`. The PDF tests need `pdftotext`
(`poppler-utils` on Ubuntu).

## The desktop app: `cargo test` in `apps/rune`

`apps/rune` is its own workspace, with its own `Cargo.lock` and target folder. From there:

```sh
cd apps/rune
cargo test --locked
```

This runs the app's unit tests, and the in-process UI tests in `src/ui_tests/`.

### The in-process UI tests

These drive the app in the test's own process. There is no window and no display, so they run
anywhere `cargo test` does.

- `src/ui_tests/mod.rs` is the harness. Each test starts its own `Ui` with its own temporary data
  folder of sample data, and signs in as one of the sample people.
- A test finds what it needs by key (`click`), by button label (`click_button`) or by text
  (`shows`). It does not use screen positions.
- Typing: `type_text`, `retype` (which replaces a field's text) and `command` for shortcuts such as
  Ctrl+S.
- Checks on stored data use `rows` and `one`, which read the test's data file directly.
- `check` records a named pass or fail. `finish` fails the test and lists every check that did
  not pass.

There is a file for each area of the app. Add checks for each screen you change. PSA Live's first run
and folders are checked with `cargo test --features live` (Linux only). The tests do not cover the real
window, its drawing, or the system's keyboard and clipboard, so try a release by hand.

The harness refuses to run if `PSA_SERVER` is set, because it would then join a team server
instead of using the test's folder. Unset it first.

## What to use for what

- **Behaviour:** the in-process tests. Run those for what you changed while working, and all of them
  before a release.
- **Layout and looks:** draw the screen and look at the picture (below).
- **The real thing:** try a build by hand on Windows: the window, the taskbar and title bar icons,
  typing, the clipboard, file dialogs and the installer. No test covers these.

## Looking at a screen

To see a screen without a window, from `apps/rune`:

```sh
cargo build && ./target/debug/psa-app --scene queue --snap queue.png
```

Scene names are listed in [the app's notes](../apps/rune/README.md). Look at the picture for every
screen you change.

## Rules for test data

Use sample data only. Never use PSA Live, or a copy of real records, for development, tests or
screenshots. Before review, run `git diff --check` and look through the staged files for local
records, screenshots and secrets.

When you report a test run, give the commands you ran, the pass and fail totals, and what you did
not test.

## Before an alpha

Try the packages by hand with [the alpha checklist](alpha-testing.md).
