#!/usr/bin/env bash
# Makes my-music.ssdpack from the audio files in tracks/ (see README.txt). Linux, macOS, Termux.
set -euo pipefail

themes="title recap story field battle boss tension menace hype sad victory cell room games awakening"
here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
tracks="$here/tracks"
output="$here/my-music.ssdpack"

die() {
    printf '\nERROR: %s\nNo pack was written.\n' "$1" >&2
    exit 1
}
lower() { printf '%s' "$1" | LC_ALL=C tr 'A-Z' 'a-z'; }
is_theme() { case " $themes " in *" $1 "*) return 0 ;; esac; return 1; }
theme_list() { printf '%s' "$themes" | sed 's/ /, /g'; }

# Whether the file is Ogg Vorbis, mono or stereo (usable as it is)
is_vorbis() {
    local hex segments start
    hex="$(od -An -v -tx1 -N 320 "$1" | tr -d ' \n')"
    [ "${hex:0:8}" = "4f676753" ] && [ "${#hex}" -ge 56 ] || return 1
    segments=$((16#${hex:52:2}))
    start=$(((27 + segments) * 2))
    [ "${hex:$start:14}" = "01766f72626973" ] || return 1
    case "${hex:$((start + 22)):2}" in 01 | 02) return 0 ;; esac
    return 1
}

# check_number <word> <max> <where>: sets $number ('' for '-'); a comma is read as the decimal point
check_number() {
    number=""
    [ "$1" = "-" ] && return 0
    number="${1/,/.}"
    [[ "$number" =~ ^([0-9]+\.?[0-9]*|\.[0-9]+)$ ]] &&
        LC_ALL=C awk -v v="$number" -v m="$2" 'BEGIN { exit !(v + 0 <= m + 0) }' ||
        die "$3: '$1' is not a number from 0 to $2 (or -)."
    number="$(LC_ALL=C awk -v v="$number" 'BEGIN { s = sprintf("%.3f", v); sub(/0+$/, "", s); sub(/\.$/, "", s); print s }')"
}

[ -d "$tracks" ] || die "There is no 'tracks' folder next to this script."

work="$(mktemp -d "${TMPDIR:-/tmp}/music-kit.XXXXXX")"
trap 'rm -rf "$work"' EXIT
mkdir "$work/pack" "$work/chosen" "$work/loops"

count=0
for file in "$tracks"/*; do
    [ -f "$file" ] || continue
    name="${file##*/}"
    extension="$(lower "${name##*.}")"
    case "$extension" in
        txt | ini) continue ;;
        ogg | mp3 | wav | flac | m4a | opus) ;;
        *)
            echo "Skipped $name: not one of .ogg .mp3 .wav .flac .m4a .opus"
            continue
            ;;
    esac
    theme="$(lower "${name%.*}")"
    is_theme "$theme" || die "'$name' is not named after a theme. The themes are: $(theme_list)."
    [ ! -f "$work/chosen/$theme" ] ||
        die "Two files for the theme '$theme': $(cat "$work/chosen/$theme") and $name. Keep one."
    printf '%s' "$name" > "$work/chosen/$theme"
    count=$((count + 1))
done
[ "$count" -gt 0 ] || die "No audio files in the 'tracks' folder (see README.txt)."

if [ -f "$here/loops.txt" ]; then
    line_number=0
    while IFS= read -r line || [ -n "$line" ]; do
        line_number=$((line_number + 1))
        read -r theme start end volume rest <<< "${line//$'\r'/}" || true
        case "$theme" in '' | '#'*) continue ;; esac
        where="loops.txt line $line_number"
        theme="$(lower "$theme")"
        is_theme "$theme" || die "$where: no theme '$theme'. The themes are: $(theme_list)."
        [ -z "$rest" ] || die "$where: write 'theme start end volume'."
        [ ! -f "$work/loops/$theme" ] || die "$where: '$theme' is listed twice."
        check_number "${start:--}" 3600 "$where"
        start="$number"
        check_number "${end:--}" 3600 "$where"
        end="$number"
        check_number "${volume:--}" 200 "$where"
        volume="$number"
        if [ -n "$end" ]; then
            LC_ALL=C awk -v s="${start:-0}" -v e="$end" 'BEGIN { exit !(e + 0 > s + 0) }' ||
                die "$where: the end must be after the start."
        fi
        case "$volume" in *.*) die "$where: the volume is a whole number." ;; esac
        {
            if [ -n "$start" ]; then echo "loop_start = $start"; fi
            if [ -n "$end" ]; then echo "loop_end = $end"; fi
            if [ -n "$volume" ]; then echo "volume = $((10#$volume))"; fi
        } > "$work/loops/$theme"
        [ -f "$work/chosen/$theme" ] || echo "Note: $where names '$theme', which has no file in tracks."
    done < "$here/loops.txt"
fi

ffmpeg=""
if [ -x "$here/ffmpeg" ]; then
    ffmpeg="$here/ffmpeg"
elif command -v ffmpeg > /dev/null 2>&1; then
    ffmpeg="ffmpeg"
fi

# A new version at every build, so the game takes the new files when the pack is installed again
seconds="$(date +%s)"
version="1.$((seconds / 86400 - 18262)).$((seconds % 86400 / 2))"
manifest="$work/pack/pack.toml"
printf '[pack]\nid = "my.music"\nname = "My music"\nversion = "%s"\ngame = "A8CF4F2A"\n' "$version" > "$manifest"

files="pack.toml"
for theme in $themes; do
    [ -f "$work/chosen/$theme" ] || continue
    name="$(cat "$work/chosen/$theme")"
    ogg="$work/pack/$theme.ogg"
    if [ "$(lower "${name##*.}")" = "ogg" ] && is_vorbis "$tracks/$name"; then
        echo "$theme  <-  $name"
        cp "$tracks/$name" "$ogg"
    else
        [ -n "$ffmpeg" ] || die "$name must be converted to Ogg Vorbis, and ffmpeg was not found. Install it (Termux: pkg install ffmpeg) or use Ogg Vorbis files."
        echo "$theme  <-  $name (converting)"
        # from inside tracks/, so that ffmpeg gets a plain file name whatever the folders above are called
        (cd "$tracks" && "$ffmpeg" -nostdin -hide_banner -loglevel error -y -i "./$name" -map 0:a:0 \
            -map_metadata -1 -ac 2 -c:a libvorbis -q:a 5 "$ogg") || die "ffmpeg could not convert $name."
    fi
    printf '\n[[track]]\ntheme = "%s"\nfile = "%s.ogg"\n' "$theme" "$theme" >> "$manifest"
    if [ -f "$work/loops/$theme" ]; then cat "$work/loops/$theme" >> "$manifest"; fi
    files="$files $theme.ogg"
done

# The files go at the root of the zip. $files holds only theme names, so it may be split.
if command -v zip > /dev/null 2>&1; then
    # shellcheck disable=SC2086
    (cd "$work/pack" && zip -q -0 ../pack.zip $files)
else
    python=""
    for candidate in python3 python; do
        if "$candidate" -c 'import zipfile' > /dev/null 2>&1; then
            python="$candidate"
            break
        fi
    done
    [ -n "$python" ] || die "Neither zip nor python was found. Install one (Termux: pkg install zip)."
    # shellcheck disable=SC2086
    (cd "$work/pack" && "$python" -c 'import sys, zipfile
with zipfile.ZipFile("../pack.zip", "w") as pack:
    for name in sys.argv[1:]:
        pack.write(name, name)' $files)
fi
mv -f "$work/pack.zip" "$output"

printf '\nDone: %s (%s theme(s))\n' "$output" "$count"
echo "Install it from the game: Data packs (Y on the title) > Install a pack..."
