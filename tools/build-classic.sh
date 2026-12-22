#!/usr/bin/env bash
# Builds the game without the recompiled code and lays out the Windows folder (the prebuilt
# download), from Git Bash.
#
#   tools/build-classic.sh [out dir] [--zip]      (out dir: dist/dbz-ssd-recompiled-windows)
#
# The Classic build: the original game runs in the emulator core, and the routines ported by hand
# (re/symbols.toml) are there for --hooks rust. It needs the Rust toolchain (rustup installs the
# pinned one), CMake and the MSVC build tools (SDL3 is built from source). No ROM is needed to build.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

out="dist/dbz-ssd-recompiled-windows"
zip_flag=""
for arg in "$@"; do
    case "$arg" in
        --zip) zip_flag="--zip" ;;
        *) out="$arg" ;;
    esac
done

# The programs name the source files they were built from: without the builder's folders, which hold a user name.
# (The later of two prefixes that match wins.)
remap() { printf '%s' "--remap-path-prefix=$1=$2"; }
win() { if command -v cygpath >/dev/null 2>&1; then cygpath -w "$1"; else printf '%s' "$1"; fi; }
CARGO_ENCODED_RUSTFLAGS="$(remap "$(win "$HOME")" home)"$'\x1f'"$(remap "$(win "${CARGO_HOME:-$HOME/.cargo}")" cargo)"$'\x1f'"$(remap "$(win "$PWD")" .)"$'\x1f'"$(remap "${CARGO_TARGET_DIR:-target}" target)"
export CARGO_ENCODED_RUSTFLAGS
# SDL is C: its assertions name their source files too. The Microsoft compiler reads more options from CL (written with a
# dash, and left alone by Git Bash, which would take one with a slash for a path).
export CL="-d1trimfile:$(win "${CARGO_HOME:-$HOME/.cargo}")\\registry\\src\\" MSYS2_ENV_CONV_EXCL="CL${MSYS2_ENV_CONV_EXCL:+;$MSYS2_ENV_CONV_EXCL}"

cargo build --release -p ssd-app
tools/windows/assemble.sh "${CARGO_TARGET_DIR:-target}/release/ssd-recompiled.exe" "$out" "" $zip_flag
