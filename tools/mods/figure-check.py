#!/usr/bin/env python3
"""The size and the cuts of the battle figures of "The Androids" (`docs/mods/art.md`, "Figure size and cuts").

    python tools/mods/figure-check.py check [<pack folder>] [--originals <dir>] [--pending <file>]
    python tools/mods/figure-check.py fit <art folder> [--originals <dir>]

`check` reads the pose variants of the placed pack and fails (exit 1) on a painting of a battle pose that is not the size of
the pose's picture grown by the variant's margin, is larger than its unit's share of that frame (`SHARES`), is far smaller, or ends in a straight edge
with no outline (a cut). `fit` shrinks the paintings of an art folder (`variants/index.json`) that are larger than their
unit's share, keeping the feet where they are; run `xtask mod-pose-cuts` after it, which makes the cut poses again.

A painting with a margin is compared with the pose's picture grown by it. Its box may then reach past the pose's
(hair, a crest), so its size is judged by the area of the figure, not by its box.

The originals are the poses' pictures of the art store (`class2`). A painting named in the pending file waits for a new
picture: its cut is reported and does not fail.
"""

import json
import os
import re
import sys
import tomllib
from pathlib import Path
from typing import NamedTuple

import numpy as np
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
PENDING = Path(__file__).with_name("figure-redraw.txt")

# The share of the borrowed pose's frame a unit's figure fills at most. 1.0: the unit is as large as the original whose
# poses it borrows. Under 1.0: the original is a bigger body (Android 18 and 19 borrow Dodoria, 20 Nappa, the soldier
# Burter).
SHARES = {
    9: 1.0,  # Gohan
    12: 1.0,  # Yamcha
    75: 1.0,  # Super Saiyan Vegeta
    80: 1.0,  # Vegeta
    113: 0.86,  # Android 19
    114: 0.8,  # Android 20
    115: 1.0,  # Prototype
    116: 1.0,  # Guard Robot
    117: 0.8,  # Ribbon Grunt
    118: 1.0,  # Android 17
    119: 0.85,  # Android 18
    120: 1.0,  # Android 16
    122: 1.0,  # Heavy Robot (the Guard Robot recoloured)
    123: 0.9,  # Proto Android (tall; borrows Nappa)
    124: 0.77,  # Looter (an ordinary man; borrows Burter)
}

SMALLEST = 0.75  # of the share: under this a figure is "small"
LARGEST_GROWN = 1.15  # of the share: a figure with a margin is "big" over this, by the square root of its area
CUT_RUN = 24  # art pixels: a shorter straight edge is a sole or a cuff
SIDES = ("top", "bottom", "left", "right")


class Fault(NamedTuple):
    kind: str  # "size", "big", "small" or "cut"
    side: str  # for a cut, the way the edge faces
    value: str


def opaque(image: Image.Image) -> np.ndarray:
    return np.asarray(image.convert("RGBA"))[..., 3] > 128


def bbox(image: Image.Image) -> tuple[int, int, int, int]:
    on = opaque(image)
    rows, columns = np.flatnonzero(on.any(axis=1)), np.flatnonzero(on.any(axis=0))
    if rows.size == 0:
        return (0, 0, 0, 0)
    return (int(columns[0]), int(rows[0]), int(columns[-1]) + 1, int(rows[-1]) + 1)


def longest(lines: np.ndarray) -> int:
    """The longest run of set pixels along the rows of `lines`."""
    best = 0
    for line in np.atleast_2d(lines):
        edges = np.flatnonzero(np.diff(np.concatenate(([0], line.astype(np.int8), [0]))))
        if edges.size:
            best = max(best, int((edges[1::2] - edges[::2]).max()))
    return best


def cropped(original: Image.Image) -> set[str]:
    """The sides of the frame the pose itself leaves: a figure crossing the screen's edge, a close-up."""
    on = opaque(original)
    lines = {"top": on[0], "bottom": on[-1], "left": on[:, 0], "right": on[:, -1]}
    return {side for side, line in lines.items() if longest(line) >= max(40, 0.35 * line.size)}


def bare_runs(image: Image.Image, skip: set[str]) -> dict[str, int]:
    """For each way an edge can face: the longest straight edge of the picture that has no dark outline. The edges
    along the sides of the frame in `skip` are left out."""
    pixels = np.asarray(image.convert("RGBA")).astype(np.int32)
    on = pixels[..., 3] > 128
    bright = (pixels[..., 0] * 3 + pixels[..., 1] * 6 + pixels[..., 2]) // 10 > 70
    pad = np.pad(on, 1)
    runs = {}
    for side, (dy, dx) in zip(SIDES, ((-1, 0), (1, 0), (0, -1), (0, 1))):
        beyond = pad[1 + dy : pad.shape[0] - 1 + dy, 1 + dx : pad.shape[1] - 1 + dx]
        edge = on & bright & ~beyond
        if side in skip:
            edge[{"top": (0,), "bottom": (-1,), "left": (slice(None), 0), "right": (slice(None), -1)}[side]] = False
        runs[side] = longest(edge if dy else edge.T)
    return runs


def share_of(original: Image.Image, share: float) -> float:
    """A pose cropped on two sides or more (a close-up, a strip at the screen's edge) keeps the original's size."""
    return 1.0 if len(cropped(original)) >= 2 else share


def grown(original: Image.Image, margin: int) -> Image.Image:
    """The pose's picture with `margin` clear pixels on each side: the frame of a variant with that margin."""
    frame = Image.new("RGBA", (original.width + 2 * margin, original.height + 2 * margin), (0, 0, 0, 0))
    frame.paste(original.convert("RGBA"), (margin, margin))
    return frame


def scale_by_area(painting: Image.Image, original: Image.Image) -> float:
    return float(np.sqrt(opaque(painting).sum() / max(1, opaque(original).sum())))


def faults(painting: Image.Image, original: Image.Image, share: float, margin: int = 0) -> list[Fault]:
    wanted = (original.width + 2 * margin, original.height + 2 * margin)
    if painting.size != wanted:
        return [Fault("size", "", f"{painting.size} for a frame of {wanted}")]
    found = []
    share = share_of(original, share)
    skip = cropped(original)
    if margin:
        scale = scale_by_area(painting, original)
        measured = f"{scale:.2f} of the figure by area, share {share}"
        big, small = scale > share * LARGEST_GROWN, scale < share * SMALLEST
    else:
        left, top, right, bottom = bbox(painting)
        o_left, o_top, o_right, o_bottom = bbox(original)
        ratios = ((right - left) / max(1, o_right - o_left), (bottom - top) / max(1, o_bottom - o_top))
        measured = f"{ratios[0]:.2f} x {ratios[1]:.2f} of the frame, share {share}"
        big, small = max(ratios) > share * 1.03 + 0.01, max(ratios) < share * SMALLEST
    if big:
        found.append(Fault("big", "", measured))
    elif small:
        found.append(Fault("small", "", measured))
    # The margin on a side the pose leaves its frame by is not looked at: the edge there is the frame's
    box = (
        margin if "left" in skip else 0,
        margin if "top" in skip else 0,
        wanted[0] - (margin if "right" in skip else 0),
        wanted[1] - (margin if "bottom" in skip else 0),
    )
    own = bare_runs(painting.crop(box), skip)
    theirs = bare_runs(grown(original, margin).crop(box), skip)
    for side in SIDES:
        if own[side] >= CUT_RUN * share and own[side] > theirs[side] + 8:
            found.append(Fault("cut", side, f"{own[side]} px"))
    return found


def fit(painting: Image.Image, original: Image.Image, share: float, margin: int = 0) -> Image.Image:
    """The painting shrunk until its figure fills at most `share` of the frame: the feet stay on their line (the head,
    for a pose cropped at the top) and the middle in place (the side, for a pose leaving the screen there). With a
    margin the figure's size is that of its area, as `faults` judges it."""
    share = share_of(original, share)
    left, top, right, bottom = bbox(painting)
    o_left, o_top, o_right, o_bottom = bbox(original)
    if share >= 1.0 or right == left:
        return painting
    if margin:
        factor = share / scale_by_area(painting, original)
    else:
        factor = min((o_right - o_left) * share / (right - left), (o_bottom - o_top) * share / (bottom - top))
    if factor >= 0.99:
        return painting
    width, height = max(1, round((right - left) * factor)), max(1, round((bottom - top) * factor))
    figure = painting.convert("RGBA").crop((left, top, right, bottom))
    # (premultiplied: the colour of the clear pixels must not bleed into the outline)
    figure = figure.convert("RGBa").resize((width, height), Image.LANCZOS).convert("RGBA")
    sides = cropped(original)
    if "left" in sides:
        x = left
    elif "right" in sides:
        x = right - width
    else:
        x = round((left + right - width) / 2)
    y = top if "top" in sides else bottom - height
    fitted = Image.new("RGBA", painting.size, (0, 0, 0, 0))
    fitted.paste(figure, (x, y))
    return fitted


def default_originals() -> Path:
    data = os.environ.get("SSD_DATA_DIR") or Path(os.environ.get("LOCALAPPDATA", ".")) / "dbz-ssd-recompiled"
    return Path(data) / "hd" / "class2"


def unit_of(when: str) -> int | None:
    found = re.fullmatch(r"unit (\d+)", when)
    return int(found[1]) if found else None


def paintings(entries: list[dict]):
    """The entries that are paintings of a battle pose of a unit of `SHARES` (not the cut poses made from them)."""
    for entry in entries:
        unit = unit_of(entry["when"])
        art = entry["art"]
        if unit in SHARES and art != "closeup" and not art.startswith("field-"):
            if not Path(entry["file"]).name.startswith("cut-"):
                yield unit, entry


def check(pack: Path, originals: Path, pending_file: Path) -> int:
    manifest = tomllib.loads((pack / "pack.toml").read_text(encoding="utf-8"))
    pending = set()
    if pending_file.is_file():
        for line in pending_file.read_text(encoding="utf-8").splitlines():
            words = line.split("#")[0].split()
            if words:
                pending.add((int(words[0]), words[1]))
    seen, failed, waiting = 0, 0, 0
    for unit, entry in paintings(manifest.get("pose_variant", [])):
        file, original = pack / entry["file"], originals / f"{entry['art']}.png"
        if not file.is_file() or not original.is_file():
            continue
        seen += 1
        found = faults(Image.open(file), Image.open(original), SHARES[unit], entry.get("margin", 0))
        listed = (unit, entry["art"]) in pending
        bad = [f for f in found if not (listed and f.kind == "cut")]
        waiting += bool(found) and not bad
        failed += bool(bad)
        for fault in bad:
            print(f"unit {unit} {entry['art']}: {fault.kind} {fault.side} {fault.value}")
    print(f"figure-check: {seen} paintings, {failed} at fault, {waiting} waiting for a new picture")
    if seen == 0:
        print("figure-check: nothing was checked (the pack's art, or --originals)")
        return 1
    return 1 if failed else 0


def fit_folder(art: Path, originals: Path) -> int:
    folder = art / "variants"
    entries = json.loads((folder / "index.json").read_text(encoding="utf-8"))
    changed = {}
    for unit, entry in paintings(entries):
        name = Path(entry["file"]).name
        original = originals / f"{entry['art']}.png"
        if name in changed or not original.is_file():
            continue
        painting = Image.open(folder / name).convert("RGBA")
        source = Image.open(original)
        margin = entry.get("margin", 0)
        if painting.size != (source.width + 2 * margin, source.height + 2 * margin):
            continue
        fitted = fit(painting, source, SHARES[unit], margin)
        if fitted is not painting:
            fitted.save(folder / name)
            changed[name] = unit
    print(f"figure-check fit: {len(changed)} paintings shrunk")
    if not any((originals / f"{entry['art']}.png").is_file() for _, entry in paintings(entries)):
        print(f"figure-check fit: no original in {originals}")
        return 1
    return 0


def main(args: list[str]) -> int:
    originals, pending = default_originals(), PENDING
    rest = []
    words = iter(args)
    for word in words:
        if word == "--originals":
            originals = Path(next(words))
        elif word == "--pending":
            pending = Path(next(words))
        else:
            rest.append(word)
    match rest:
        case ["check"]:
            return check(ROOT / "examples" / "story-trunks", originals, pending)
        case ["check", pack]:
            return check(Path(pack), originals, pending)
        case ["fit", art]:
            return fit_folder(Path(art), originals)
    sys.exit(__doc__)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
