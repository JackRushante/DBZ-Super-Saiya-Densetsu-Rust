#!/usr/bin/env bash
# Builds the Android app: libmain.so (the game) and libSDL3.so for the ABIs given, SDL's Java glue, then the APK.
#   bash android/build-apk.sh [--release | --fast] [abi ...]   default ABI: x86_64 (the emulator); use arm64-v8a for a phone
# --fast: a signed release APK built with the `phone` profile (no LTO, incremental) and a warm Gradle daemon, for test builds.
# Needs: Rust with the Android targets, cargo-ndk, the Android SDK and NDK (ANDROID_HOME, ANDROID_NDK_HOME),
# a JDK 17+, cmake. The APK lands in android/app/build/outputs/apk/.
set -euo pipefail
cd "$(dirname "$0")/.."
# .cargo/config.toml points CMAKE at a Windows path; an environment value wins over it.
export CMAKE="${CMAKE_ANDROID:-$(command -v cmake)}"
profile=debug; cargo_profile=(); gradle_task=assembleDebug
if [ "${1:-}" = "--release" ]; then profile=release; cargo_profile=(--release); gradle_task=assembleRelease; shift; fi
daemon=--no-daemon
if [ "${1:-}" = "--fast" ]; then profile=phone; cargo_profile=(--profile phone); gradle_task=assembleRelease; daemon=--daemon; shift; fi
abis=("$@"); [ ${#abis[@]} -eq 0 ] && abis=(x86_64)
# A debug build still runs the game's own crates fully optimised: at the dev profile's level 1 the HD renderer is too slow
# on a phone. Without debug info the library is ten times smaller.
export CARGO_PROFILE_DEV_OPT_LEVEL="${CARGO_PROFILE_DEV_OPT_LEVEL:-3}" CARGO_PROFILE_DEV_DEBUG="${CARGO_PROFILE_DEV_DEBUG:-0}"

if [ "$profile" != debug ]; then
    # The programs name the source files they were built from: without the builder's folders, which hold a user name.
    # (The later of two prefixes that match wins.)
    remap() { printf '%s' "--remap-path-prefix=$1=$2"; }
    win() { if command -v cygpath >/dev/null 2>&1; then cygpath -w "$1"; else printf '%s' "$1"; fi; }
    CARGO_ENCODED_RUSTFLAGS="$(remap "$(win "$HOME")" home)"$'\x1f'"$(remap "$(win "${CARGO_HOME:-$HOME/.cargo}")" cargo)"$'\x1f'"$(remap "$(win "$PWD")" .)"
    export CARGO_ENCODED_RUSTFLAGS
fi

: "${ANDROID_NDK_HOME:?}"
export CMAKE_TOOLCHAIN_FILE="$PWD/android/android.toolchain.cmake"
jni=android/app/src/main/jniLibs
target="${CARGO_TARGET_DIR:-target}"
# SDLActivity checks the full native version at startup. Both caches can hold several releases.
sdl_version=$(awk -F '"' '/^name = "sdl3-src"/ { getline; print $2 }' Cargo.lock)
[ -n "$sdl_version" ] || { echo "No sdl3-src in Cargo.lock" >&2; exit 1; }
rm -rf "$jni"
for abi in "${abis[@]}"; do
    case $abi in
        arm64-v8a) triple=aarch64-linux-android ;;
        x86_64) triple=x86_64-linux-android ;;
        *) echo "unsupported ABI $abi" >&2; exit 2 ;;
    esac
    export ANDROID_ABI="$abi" ANDROID_PLATFORM=android-26
    cargo ndk -t "$abi" -o "$jni" build --locked -p ssd-android "${cargo_profile[@]}"
    # cargo-ndk copies libmain.so only; SDL's shared library is built by its build script.
    sdl=
    for lib in "$target/$triple/$profile"/build/sdl3-sys-*/out/lib*/libSDL3.so; do
        [ -f "$lib" ] || continue
        tr -d '\r' < "${lib%/*}/pkgconfig/sdl3.pc" | grep -Fxq "Version: $sdl_version" || continue
        if [[ -z "$sdl" || "$lib" -nt "$sdl" ]]; then sdl=$lib; fi
    done
    [ -n "$sdl" ] || { echo "SDL $sdl_version library not found for $abi" >&2; exit 1; }
    cp "$sdl" "$jni/$abi/libSDL3.so"
    # Devices with 16 KB pages do not load a library whose segments are aligned to 4 KB. A build folder that already
    # held SDL keeps CMake's old settings, so the libraries are looked at and not assumed to be right.
    ndk=${ANDROID_NDK_HOME//\\//}
    readelf=$(ls "$ndk"/toolchains/llvm/prebuilt/*/bin/llvm-readelf* 2>/dev/null | head -1 || true)
    [ -n "$readelf" ] || { echo "llvm-readelf not found under $ndk" >&2; exit 1; }
    for lib in "$jni/$abi/libmain.so" "$jni/$abi/libSDL3.so"; do
        aligns=$("$readelf" -lW "$lib" | tr -d '\r' | awk '$1 == "LOAD" { print $NF }')
        [ -n "$aligns" ] || { echo "$lib: no LOAD segment read" >&2; exit 1; }
        for align in $aligns; do
            (( align >= 0x4000 )) && continue
            echo "$lib: a segment is aligned to $align, below 16 KB." >&2
            echo "Run: cargo clean -p sdl3-sys --target $triple ${cargo_profile[*]}" >&2
            exit 1
        done
    done
done

# SDL's Java glue (zlib licence) comes from the SDL sources cargo already fetched; it is not tracked.
sdl_java=("${CARGO_HOME:-$HOME/.cargo}"/registry/src/*/sdl3-src-"$sdl_version"/SDL/android-project/app/src/main/java/org/libsdl/app)
[ -d "${sdl_java[0]}" ] || { echo "SDL $sdl_version Java sources not found" >&2; exit 1; }
rm -rf android/app/src/main/java/org
mkdir -p android/app/src/main/java/org/libsdl
cp -r "${sdl_java[0]}" android/app/src/main/java/org/libsdl/app

# The licences go into the APK with the program.
licences=android/app/src/main/assets/licenses
rm -rf "$licences"
mkdir -p "$licences"
for candidate in LICENSE tools/public/LICENSE; do
    if [ -f "$candidate" ]; then cp "$candidate" "$licences/LICENSE.txt"; break; fi
done
for candidate in NOTICE.md tools/public/NOTICE.md; do
    if [ -f "$candidate" ]; then cp "$candidate" "$licences/NOTICE.md"; break; fi
done
cp third_party/jgenesis/LICENSE "$licences/jgenesis-GPL-3.0.txt"
cp assets/fonts/*-OFL.txt "$licences/"
# On Windows `python3` can be the Store's placeholder, which only says that Python is missing: the first one that runs.
python=""
for candidate in python3 python; do
    if "$candidate" -c "" >/dev/null 2>&1; then python="$candidate"; break; fi
done
[ -n "$python" ] || { echo "Python is needed to gather the licences (tools/licences.py)." >&2; exit 1; }
"$python" tools/licences.py "$licences/THIRD-PARTY-LICENSES.txt" aarch64-linux-android x86_64-linux-android

# Gradle packages an APK incrementally over the last one and never gives back the room of a bigger old library.
rm -rf android/app/build/outputs/apk
(cd android && sh ./gradlew "$daemon" "$gradle_task")
