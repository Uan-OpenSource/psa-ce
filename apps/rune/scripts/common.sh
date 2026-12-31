# Shared by the build scripts. Source it from a script in apps/rune/scripts.
# The machine is shared: builds run at low priority on a few cores (JOBS to change).
rune="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
repo="$(cd "$rune/../.." && pwd)"
version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$rune/Cargo.toml" | head -1)"
JOBS="${JOBS:-4}"
# Programs that are handed out must not name the folders of the computer that built them.
remap="--remap-path-prefix=$HOME=/build --remap-path-prefix=${TMPDIR:-/tmp}=/build/tmp"
no_home_folder() {
  local file
  for file in "$@"; do
    if grep -qaF "$HOME/" "$file"; then
      echo "$file names a folder of this computer" >&2
      exit 1
    fi
  done
}
cargo_() { nice -n 19 cargo "$@" -j "$JOBS"; }

# Windows programs built here carry the C runtime, so a clean PC needs no Visual C++
# redistributable (cargo-xwin appends its own flags to this variable).
windows_target=x86_64-pc-windows-msvc
windows_env() {
  source ~/.local/wintools/env.sh
  export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUSTFLAGS="-C target-feature=+crt-static $remap"
}
no_vc_runtime() {
  local exe
  for exe in "$@"; do
    if ~/.local/wintools/root/usr/lib/llvm-18/bin/llvm-objdump -p "$exe" | grep -iE "DLL Name: (vcruntime|msvcp)"; then
      echo "$exe needs the Visual C++ runtime: the static link did not take" >&2
      exit 1
    fi
  done
}

# licences DIR: writes the licence and the notices of other people's parts, which go with every package.
licences() {
  cp "$repo/LICENSE" "$1/LICENSE.txt"
  python3 "$repo/tools/notices.py" "$1/THIRD-PARTY-NOTICES.txt"
}

# installer PRODUCT EXE SOURCE OUTFILE [EXTRA]
installer() {
  nice -n 19 makensis -V2 -WX -DPRODUCT="$1" -DEXE="$2" -DVERSION="$version" -DNUMBERS="${version%%-*}" -DSOURCE="$3" -DOUTFILE="$4" \
    -DICON="$rune/assets/psa.ico" ${5:+-DEXTRA="$5"} "$rune/installer/psa.nsi"
}
