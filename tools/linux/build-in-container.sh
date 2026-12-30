#!/usr/bin/env bash
# bash tools/linux/build-in-container.sh [output directory]
# Builds both Linux packages in the containers of tools/linux/Containerfile. Needs Docker or Podman (ENGINE), no
# privileged container, and the network for the images, the crates and the Flatpak runtime. What is kept from one
# build to the next is under SSD_BUILD_DIR (default .work/linux-build). CONTAINER_OPTS holds more options of the
# runs, such as limits.
set -euo pipefail

root=$(cd "$(dirname "$0")/../.." && pwd)
engine=${ENGINE:-docker}
out=${1:-"$root/dist"}
work=${SSD_BUILD_DIR:-"$root/.work/linux-build"}
mkdir -p "$out" "$work/cargo" "$work/target" "$work/flatpak"
out=$(cd "$out" && pwd)
work=$(cd "$work" && pwd)
read -r -a opts <<<"${CONTAINER_OPTS:-}"

for stage in appimage flatpak; do
    "$engine" build -q -f "$root/tools/linux/Containerfile" --target "$stage" -t "ssd-linux-$stage" "$root/tools/linux"
done

run() {
    "$engine" run --rm ${opts[@]+"${opts[@]}"} -v "$root:/src:ro" -v "$work/cargo:/work/cargo" -v "$work/target:/work/target" \
        -v "$work/flatpak:/var/lib/flatpak" -v "$out:/out" -w /src \
        -e CARGO_HOME=/work/cargo -e CARGO_TARGET_DIR=/work/target "$@"
}

run ssd-linux-appimage bash tools/build-linux.sh appimage /out

# The same executable goes into the Flatpak. The export checks the icon in a sandbox of its own, which an ordinary
# container cannot make: the icon is the repository's, so it is checked without one.
run -e FLATPAK_EXPORT_OPTS=--disable-sandbox -e SSD_BINARY=/work/target/x86_64-unknown-linux-gnu/release/ssd-recompiled.packaged ssd-linux-flatpak bash -euc '
    . tools/linux/pins.sh
    flatpak remote-add --if-not-exists flathub https://dl.flathub.org/repo/flathub.flatpakrepo
    for part in Platform Sdk; do
        ref=org.freedesktop.$part//$FLATPAK_RUNTIME
        commit=FLATPAK_${part^^}_COMMIT
        flatpak info "$ref" >/dev/null 2>&1 || flatpak install -y --noninteractive --no-related flathub "$ref"
        if [[ $(flatpak info --show-commit "$ref") != "${!commit}" ]]; then
            flatpak update -y --noninteractive --no-related --commit="${!commit}" "$ref"
        fi
        [[ $(flatpak info --show-commit "$ref") == "${!commit}" ]]
    done
    bash tools/build-linux.sh flatpak /out
'
