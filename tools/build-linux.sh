#!/usr/bin/env bash
# tools/build-linux.sh [appimage|flatpak|both] [output directory]
# See tools/linux/README.md for the build tools and runtime.
set -euo pipefail

format=${1:-both}
if [[ $# -gt 2 || ! $format =~ ^(appimage|flatpak|both)$ ]]; then
    echo "Usage: $0 [appimage|flatpak|both] [output directory]" >&2
    exit 2
fi
root=$(cd "$(dirname "$0")/.." && pwd)
out=${2:-"$root/dist"}
mkdir -p "$out"
out=$(cd "$out" && pwd)
cd "$root"

# Build the same interpreter as the Windows download. Neither the ROM nor the HD pack is a build input.
target=x86_64-unknown-linux-gnu
build=${CARGO_TARGET_DIR:-target}
# Keep the builder's directory out of Rust panics and SDL's C assertions.
cargo_home=${CARGO_HOME:-$HOME/.cargo}
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=home"$'\x1f'"--remap-path-prefix=$cargo_home=cargo"$'\x1f'"--remap-path-prefix=$PWD=."
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$cargo_home=cargo -ffile-prefix-map=$PWD=."
cargo build --locked --release --target "$target" -p ssd-app --bin ssd-recompiled

id=io.github.jackrushante.DBZSSDRecompiled
name=dbz-ssd-recompiled-linux-x86_64
stage=$(mktemp -d "$out/.ssd-build.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
umask 022
appdir="$stage/$name.AppDir"
prefix="$appdir/usr"
icons="share/icons/hicolor/256x256/apps"
licenses="$prefix/share/licenses/$id"
install -Dm755 "$build/$target/release/ssd-recompiled" "$prefix/bin/ssd-recompiled"
strip --strip-unneeded "$prefix/bin/ssd-recompiled"
install -m644 re/symbols.toml "$prefix/bin/"
install -m755 tools/linux/ssd-launcher "$prefix/bin/"
install -Dm644 "tools/linux/$id.desktop" "$prefix/share/applications/$id.desktop"
install -Dm644 "tools/linux/$id.metainfo.xml" "$prefix/share/metainfo/$id.metainfo.xml"
mkdir -p "$prefix/$icons"
# Nearest neighbour keeps the square pixels of the existing launcher icon.
convert assets/icon/sfera-4-stelle-54.png -sample 256x256 "$prefix/$icons/$id.png"

mkdir -p "$licenses"
for file in LICENSE NOTICE.md LICENSE-ART.md; do
    if [[ -f $file ]]; then
        install -m644 "$file" "$licenses/"
    else
        install -m644 "tools/public/$file" "$licenses/"
    fi
done
install -m644 third_party/jgenesis/LICENSE "$licenses/jgenesis-GPL-3.0.txt"
install -m644 assets/fonts/*-OFL.txt "$licenses/"
python3 tools/licences.py "$licenses/THIRD-PARTY-LICENSES.txt" "$target"

if [[ $format != appimage ]]; then
    tree="$stage/flatpak"
    flatpak build-init --arch=x86_64 "$tree" "$id" org.freedesktop.Sdk org.freedesktop.Platform 26.08
    cp -a "$prefix/." "$tree/files/"
    # build-bundle looks here for the description and icons shown by the software centre.
    info="$tree/files/share/app-info"
    appstreamcli compose --no-net --prefix=/ --origin="$id" --data-dir="$info/xmls" \
        --icons-dir="$info/icons/flatpak" "$tree/files"
    # Use the portal for selected files. The game needs no home or network access.
    flatpak build-finish --command=ssd-launcher --require-version=1.15.6 \
        --socket=wayland --socket=fallback-x11 --share=ipc --socket=pulseaudio \
        --device=dri --device=input "$tree"
    flatpak build-export "$stage/repo" "$tree" stable
    flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
        "$stage/repo" "$stage/$name.flatpak" "$id" stable
fi

if [[ $format != flatpak ]]; then
    ln -s usr/bin/ssd-launcher "$appdir/AppRun"
    ln -s "usr/share/applications/$id.desktop" "$appdir/$id.desktop"
    ln -s "usr/$icons/$id.png" "$appdir/$id.png"
    # appimagetool looks for the older .appdata.xml name when validating AppStream.
    mv "$prefix/share/metainfo/$id.metainfo.xml" "$prefix/share/metainfo/$id.appdata.xml"
    ARCH=x86_64 "${APPIMAGETOOL:-appimagetool}" --runtime-file "${APPIMAGE_RUNTIME:?Set APPIMAGE_RUNTIME to runtime-x86_64}" \
        "$appdir" "$stage/$name.AppImage"
fi

for package in "$stage/$name.AppImage" "$stage/$name.flatpak"; do
    if [[ -f $package ]]; then mv "$package" "$out/"; fi
done
