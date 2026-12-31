# Building Uan PSA

The desktop app is `apps/rune`, drawn with the [Rune](https://github.com/anomalyco/rune) UI framework.
The server, the rules, the PDFs and the command line are the crates at the top of the repository.

## What you need

- Git and [rustup](https://rustup.rs). The project pins its Rust version in
  `rust-toolchain.toml`, which rustup installs by itself.
- A C toolchain.
- A network connection for the first build: Rune is fetched from GitHub at a fixed commit.
- For the PDF tests, `pdftotext` (`poppler-utils` on Ubuntu).

The builds have been made on Ubuntu 24.04. A fresh machine has not been tried, so there is no
complete list of system packages for Linux.

## Run it

```sh
cd apps/rune
cargo run --release                   # the sample app
cargo run --release --features live   # PSA Live: your real data folders
```

Do not use PSA Live for development. See [PSA Live and sample data](manual/psa-live.md).

The command line and the team server, from the top of the repository:

```sh
cargo build --release --locked -p psa-cli -p psa-server
```

They are `target/release/psa` and `target/release/psa-server`.

## Packages

The scripts are in `apps/rune/scripts`. Their results go to `apps/rune/dist`, which git ignores.
They run at low priority on 4 cores (`JOBS=8` changes that).

| Script | Makes |
|---|---|
| `build-linux.sh` | An AppImage, `psa-server` and `psa`, from the last commit |
| `build-windows.sh` | The sample app for Windows: program, installer and `psa-server.exe` |
| `build-windows-live.sh` | PSA Live for Windows: program, installer and `psa.exe`. Commit first |

`build-linux.sh` needs `linuxdeploy` and its AppImage plugin (`LINUXDEPLOY`,
`LINUXDEPLOY_PLUGIN`, else `~/.local/bin`). With
`cargo-zigbuild`, `psa-server` and `psa` run on older Linux servers.

The Windows scripts cross-build from Linux. They need `cargo-xwin`, the
`x86_64-pc-windows-msvc` target, and `clang-cl`, `lld-link`, `llvm-rc` and `makensis` set up by
`~/.local/wintools/env.sh`. That folder is made by hand and no script here creates it.

## Check

```sh
cargo test --workspace --locked     # at the top of the repository
cd apps/rune && cargo test --locked
```

The app's screens are checked by `cargo test` in `apps/rune`, with no window or display; `cargo test
--features live` checks PSA Live. See [testing](testing.md).

A picture of one screen, with no window:

```sh
cd apps/rune
cargo build && ./target/debug/psa-app --scene queue --snap queue.png
```

Scene names are listed in [the app's notes](../apps/rune/README.md).
