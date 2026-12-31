#!/usr/bin/env bash
# Linux release build of the Rune app (sample) from a clean worktree at HEAD:
#   - AppImage of the desktop app (built on this machine's glibc)
#   - psa-server and psa, built against glibc 2.28 with cargo-zigbuild so they run on older
#     server distros; this machine's glibc if zigbuild is unavailable.
# Output: apps/rune/dist/linux. Nothing is copied anywhere else.
# Needs linuxdeploy and its appimage plugin: LINUXDEPLOY and LINUXDEPLOY_PLUGIN, else
# ~/.local/bin.
set -euo pipefail
source "$(dirname "$0")/common.sh"
# first_of FILE...: the first that exists and can be run.
first_of() { local f; for f in "$@"; do if [ -f "$f" ] && [ -x "$f" ]; then echo "$f"; return; fi; done; }
deploy="${LINUXDEPLOY:-$(first_of ~/.local/bin/linuxdeploy ~/.local/bin/linuxdeploy-x86_64.AppImage)}"
plugin="${LINUXDEPLOY_PLUGIN:-$(first_of ~/.local/bin/linuxdeploy-plugin-appimage*)}"
[ -n "$deploy" ] && [ -n "$plugin" ] || { echo "linuxdeploy and linuxdeploy-plugin-appimage not found: set LINUXDEPLOY and LINUXDEPLOY_PLUGIN" >&2; exit 1; }
sha="$(git -C "$repo" rev-parse --short HEAD)"
wt="${TMPDIR:-/tmp}/psa-linux-$sha"
work="$(mktemp -d)"
rm -rf "$wt"; git -C "$repo" worktree add -f --detach "$wt" HEAD >/dev/null
trap 'git -C "$repo" worktree remove --force "$wt" >/dev/null 2>&1 || true; rm -rf "$work"' EXIT
export CARGO_TARGET_DIR="$rune/target/linux-release"
export RUSTFLAGS="$remap"

(cd "$wt/apps/rune" && cargo_ build --release --locked)
app="$CARGO_TARGET_DIR/release/psa-app"
cd "$wt"
if command -v cargo-zigbuild >/dev/null && { command -v zig >/dev/null || python3 -c 'import ziglang' 2>/dev/null; }; then
  cargo_ zigbuild --release -p psa-server -p psa-cli --target x86_64-unknown-linux-gnu.2.28
  srv="$CARGO_TARGET_DIR/x86_64-unknown-linux-gnu/release"; base="glibc 2.28"
else
  cargo_ build --release -p psa-server -p psa-cli
  srv="$CARGO_TARGET_DIR/release"; base="glibc $(ldd --version | head -1 | awk '{print $NF}')"
fi

out="$rune/dist/linux"
rm -rf "$out"; mkdir -p "$out" "$work/tools"
# linuxdeploy finds its plugin beside it.
cp "$deploy" "$work/tools/linuxdeploy"; cp "$plugin" "$work/tools/linuxdeploy-plugin-appimage.AppImage"
cp "$app" "$work/psa-sample"
cp "$wt/apps/rune/assets/psa-icon-256.png" "$work/psa-sample.png"
licences "$out"
# Inside the AppImage too.
mkdir -p "$work/AppDir/usr/share/doc/psa-sample"
cp "$out/LICENSE.txt" "$out/THIRD-PARTY-NOTICES.txt" "$work/AppDir/usr/share/doc/psa-sample/"
cat > "$work/psa-sample.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=PSA Sample
Exec=psa-sample
Icon=psa-sample
Categories=Office;
Terminal=false
DESKTOP
(cd "$work" && APPIMAGE_EXTRACT_AND_RUN=1 NO_STRIP=true \
  LDAI_OUTPUT="$out/PSA-Sample_${version}_amd64.AppImage" OUTPUT="$out/PSA-Sample_${version}_amd64.AppImage" \
  nice -n 19 "$work/tools/linuxdeploy" --appdir "$work/AppDir" --executable "$work/psa-sample" --desktop-file "$work/psa-sample.desktop" --icon-file "$work/psa-sample.png" --output appimage)
cp "$srv/psa-server" "$srv/psa" "$out/"; chmod +x "$out/psa-server" "$out/psa" "$out"/*.AppImage
no_home_folder "$app" "$out/psa-server" "$out/psa"
printf 'Built from %s on %s\npsa-server needs %s or newer\n' "$sha" "$(date '+%F %H:%M')" "$base" > "$out/BUILD.txt"
ls -la "$out"; cat "$out/BUILD.txt"
