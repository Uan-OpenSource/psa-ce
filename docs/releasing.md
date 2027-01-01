# Releasing

There is no written release process yet. The newest public release is [v0.2.0](https://github.com/Uan-OpenSource/psa-ce/releases/tag/v0.2.0), an alpha made by hand. Releases are not marked as a pre-release on GitHub, which would hide it from the front page of the repository. There is no release job. Every package carries `LICENSE.txt`
and `THIRD-PARTY-NOTICES.txt`, which `tools/notices.py` writes and which stops the build if a part has
no licence text. This page describes the scripts, the changelog, and one rule about the data file. It does not
describe a process that is not there.

## The public copy

Public releases are in [Uan-OpenSource/psa-ce](https://github.com/Uan-OpenSource/psa-ce), one commit
per public release. Not every version is released publicly; the changelog keeps an entry for every
version either way.

With each public release, change the version in the links of the README's Download section.

## Versions and the changelog

The version in `Cargo.toml` and `apps/rune/Cargo.toml` (now `0.2.0`) names the newest version, released publicly or not,
and [the changelog](../CHANGELOG.md) has a section for it. User-visible changes go under
**Unreleased** ([CONTRIBUTING](../CONTRIBUTING.md)).

## The build scripts

The scripts are in `apps/rune/scripts`. They build into `apps/rune/dist`, which git ignores, and
copy nothing anywhere else. They run at low priority (`nice -n 19`) on `JOBS` cores, 4 by default.
`common.sh` is not run on its own: the other scripts source it.

| Script | What it builds | Output in `apps/rune/dist/` |
|---|---|---|
| `build-linux.sh` | The sample app as an AppImage (with `linuxdeploy` and its AppImage plugin, from `LINUXDEPLOY` and `LINUXDEPLOY_PLUGIN` or `~/.local/bin`), plus `psa-server` and `psa` | `linux/` |
| `build-windows.sh` | The sample app as `psa-sample.exe`, `psa-server.exe` and an installer | `windows-sample/` |
| `build-windows-live.sh` | PSA Live (the `live` feature) as `psa-live.exe`, `psa.exe` and an installer | `windows-live/` |

Details that matter when you run them:

- **`build-linux.sh`** builds the last commit (HEAD), not the working tree. It checks HEAD out into
  a temporary worktree and removes it when it finishes. If `cargo-zigbuild` and `zig` (or the
  `ziglang` Python package) are present, `psa-server` and `psa` are built against glibc 2.28.
  Otherwise they are built against this machine's glibc.
- **`build-windows.sh`** cross-builds from Linux with `cargo-xwin`. It needs the tools that
  `~/.local/wintools/env.sh` sets up, which no script creates. It checks that the program does not
  need the Visual C++ runtime, then runs `makensis` on `installer/psa.nsi`.
- **`build-windows-live.sh`** stops unless the working tree is clean: commit first. It builds into
  its own target folder, `target/live`, so a sample build never ends up in the PSA Live output.

None of the Windows outputs has been run on Windows, and the Linux AppImage has only been started
on a hidden display.

## BUILD stamps

Each output folder has a text file saying what was built:

- `linux/BUILD.txt`: the commit it was built from (short hash), the date and time, and the glibc
  that `psa-server` needs or the one this machine has.
- `windows-sample/BUILD.txt`: the commit, the date and time, and the data path the build uses. If
  the tree had uncommitted changes, the commit is followed by "plus uncommitted changes".
- `windows-live/BUILD-live.txt`: "PSA Live built from" the commit, the date and time, and the data
  path PSA Live uses.

Read the stamp before you hand a build to anyone. It says which commit the files came from.

## Back up before an upgrade

The rule: **before you install a newer build over a data folder you use, copy the whole data folder
and, for PSA Live, its settings folder.** Close the app first. [Backup and restore](manual/backup.md)
says how.

The reason is the data file's layout. When an older build opens a file from an older layout, it
first writes a full copy beside it, named `psa.db.layout<N>-backup` (with `-2`, `-3` and so on if
those exist), and only then upgrades the file. If that copy cannot be written, the upgrade does not
start. The app copies only the data file, not the settings, and the copy is made by the app, not by
you. A build also refuses a file from a newer layout, so once a file has been upgraded, an older
build cannot open it. Keep your own copy for that reason.

[The engineering notes](engineering.md) say which layout each feature changed.
