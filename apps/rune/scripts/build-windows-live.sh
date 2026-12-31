#!/usr/bin/env bash
# PSA Live for Windows x64 (#130), drawn with Rune: the build for real data. psa-live.exe
# (portable), psa.exe (the command line and MCP server for agents) and an installer of the two.
# It never makes sample data and uses PSA Live's folders (%APPDATA%\PSA-Live and
# %APPDATA%\tech.psa.live). Commit first: a build for real data is only made from a clean tree.
# Output: apps/rune/dist/windows-live. Nothing is copied anywhere else.
set -euo pipefail
source "$(dirname "$0")/common.sh"
[ -z "$(git -C "$repo" status --porcelain)" ] || { echo "Commit first: PSA Live is built from a clean tree." >&2; exit 1; }
sha="$(git -C "$repo" rev-parse --short HEAD)"
windows_env
# Its own target folder, so that a sample build never ends up in the Live one.
live="$rune/target/live"
(cd "$rune" && CARGO_TARGET_DIR="$live" cargo_ xwin build --release --features live --target $windows_target)
(cd "$repo" && CARGO_TARGET_DIR="$repo/target" cargo_ xwin build --release -p psa-cli --target $windows_target)
out="$rune/dist/windows-live"
rm -rf "$out"; mkdir -p "$out"
cp "$live/$windows_target/release/psa-app.exe" "$out/psa-live.exe"
cp "$repo/target/$windows_target/release/psa.exe" "$out/"
no_vc_runtime "$out"/*.exe
no_home_folder "$out"/*.exe
licences "$out"
installer "PSA Live" psa-live "$out" "$out/PSA-Live_${version}_x64-setup.exe" psa
printf 'PSA Live built from %s on %s\nData: %%APPDATA%%\\PSA-Live\\psa.db\n' "$sha" "$(date '+%F %H:%M')" > "$out/BUILD-live.txt"
ls -l "$out"; cat "$out/BUILD-live.txt"
