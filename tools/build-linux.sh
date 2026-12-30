#!/usr/bin/env bash
# tools/build-linux.sh [appimage|flatpak|both] [output directory]
# See tools/linux/README.md for the build tools and runtime; tools/linux/build-in-container.sh runs this with all of
# them pinned. SSD_BINARY packs an executable built before (its .packaged copy) instead of building one.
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
. tools/linux/pins.sh

# The two tools of the AppImage are files of the builder's: taken only when they are the pinned ones.
if [[ $format != flatpak ]]; then
    appimagetool=$(command -v "${APPIMAGETOOL:?Set APPIMAGETOOL to the appimagetool of pins.sh}")
    runtime=${APPIMAGE_RUNTIME:?Set APPIMAGE_RUNTIME to the runtime-x86_64 of pins.sh}
    printf '%s  %s\n' "$APPIMAGETOOL_SHA256" "$appimagetool" "$APPIMAGE_RUNTIME_SHA256" "$runtime" |
        sha256sum --check --quiet -
fi

# Build the same interpreter as the Windows download. Neither the ROM nor the HD pack is a build input.
target=x86_64-unknown-linux-gnu
build=${CARGO_TARGET_DIR:-target}
# Keep the builder's directory out of Rust panics and SDL's C assertions.
cargo_home=${CARGO_HOME:-$HOME/.cargo}
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=home"$'\x1f'"--remap-path-prefix=$cargo_home=cargo"$'\x1f'"--remap-path-prefix=$PWD=."
export CFLAGS="${CFLAGS:-} -ffile-prefix-map=$cargo_home=cargo -ffile-prefix-map=$PWD=."
binary=${SSD_BINARY:-}
if [[ -z $binary ]]; then
    cargo build --locked --release --target "$target" -p ssd-app --bin ssd-recompiled
    binary="$build/$target/release/ssd-recompiled.packaged"
    strip --strip-unneeded -o "$binary" "$build/$target/release/ssd-recompiled"
fi

id=io.github.jackrushante.DBZSSDRecompiled
name=dbz-ssd-recompiled-linux-x86_64
stage=$(mktemp -d "$out/.ssd-build.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
umask 022
appdir="$stage/$name.AppDir"
prefix="$appdir/usr"
icons="share/icons/hicolor/256x256/apps"
licenses="$prefix/share/licenses/$id"
install -Dm755 "$binary" "$prefix/bin/ssd-recompiled"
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
    flatpak build-init --arch=x86_64 "$tree" "$id" org.freedesktop.Sdk org.freedesktop.Platform "$FLATPAK_RUNTIME"
    cp -a "$prefix/." "$tree/files/"
    # build-bundle looks here for the description and icons shown by the software centre.
    info="$tree/files/share/app-info"
    appstreamcli compose --no-net --prefix=/ --origin="$id" --data-dir="$info/xmls" \
        --icons-dir="$info/icons/flatpak" "$tree/files"
    # Use the portal for selected files. The game needs no home or network access.
    flatpak build-finish --command=ssd-launcher --require-version=1.15.6 \
        --socket=wayland --socket=fallback-x11 --share=ipc --socket=pulseaudio \
        --device=dri --device=input "$tree"
    # FLATPAK_EXPORT_OPTS: more options of the export (tools/linux/build-in-container.sh).
    flatpak build-export ${FLATPAK_EXPORT_OPTS:-} "$stage/repo" "$tree" stable
    flatpak build-bundle --runtime-repo=https://dl.flathub.org/repo/flathub.flatpakrepo \
        "$stage/repo" "$stage/$name.flatpak" "$id" stable
fi

if [[ $format != flatpak ]]; then
    ln -s usr/bin/ssd-launcher "$appdir/AppRun"
    ln -s "usr/share/applications/$id.desktop" "$appdir/$id.desktop"
    ln -s "usr/$icons/$id.png" "$appdir/$id.png"
    # appimagetool looks for the older .appdata.xml name when validating AppStream.
    mv "$prefix/share/metainfo/$id.metainfo.xml" "$prefix/share/metainfo/$id.appdata.xml"
    # The AppImage alone carries the runtime in front of the game.
    install -m644 tools/linux/appimage-runtime-licences.txt "$licenses/"
    ARCH=x86_64 "$appimagetool" --runtime-file "$runtime" "$appdir" "$stage/$name.AppImage"
fi

for package in "$stage/$name.AppImage" "$stage/$name.flatpak"; do
    if [[ -f $package ]]; then mv "$package" "$out/"; fi
done
