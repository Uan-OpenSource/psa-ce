#!/usr/bin/env bash
# Windows x64 build of the sample app from WSL (no sudo): the portable psa-sample.exe, its
# installer, and the headless team server psa-server.exe. Output: apps/rune/dist/windows-sample.
# Nothing is copied anywhere else. Needs ~/.local/wintools (clang-cl, lld-link, llvm-rc,
# makensis), cargo-xwin and the x86_64-pc-windows-msvc target.
set -euo pipefail
source "$(dirname "$0")/common.sh"
windows_env
(cd "$rune" && CARGO_TARGET_DIR="$rune/target" cargo_ xwin build --release --target $windows_target)
(cd "$repo" && CARGO_TARGET_DIR="$repo/target" cargo_ xwin build --release -p psa-server --target $windows_target)
out="$rune/dist/windows-sample"
rm -rf "$out"; mkdir -p "$out"
cp "$repo/target/$windows_target/release/psa-server.exe" "$out/"
cp "$rune/target/$windows_target/release/psa-app.exe" "$out/psa-sample.exe"
no_vc_runtime "$out"/*.exe
no_home_folder "$out"/*.exe
licences "$out"
installer "PSA Sample" psa-sample "$out" "$out/PSA-Sample_${version}_x64-setup.exe"
sha="$(git -C "$repo" rev-parse --short HEAD)"
[ -z "$(git -C "$repo" status --porcelain --untracked-files=no)" ] || sha="$sha plus uncommitted changes"
printf 'Built from %s on %s\nData: %%APPDATA%%\\PSA-Sample\\psa.db\nNo program here needs the Visual C++ runtime (static C runtime)\n' "$sha" "$(date '+%F %H:%M')" > "$out/BUILD.txt"
ls -l "$out"; cat "$out/BUILD.txt"
