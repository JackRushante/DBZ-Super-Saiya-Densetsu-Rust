#!/usr/bin/env python3
"""Makes an enemy's pose pictures from another unit's by changing colours (art only).

    python tools/mods/recolor-variants.py <index.json folder> --from-unit 116 --to-unit 122 --out <folder>

The folder holds `index.json` (a list of {art, file, set, when}) and the pictures it names, as the folder `variants/` of an
art store does. Every picture of `when = "unit <from>"` is written to `--out` under the other unit, and `--out`'s
`index.json` gets its entries (those it already had for that unit are replaced, the rest kept, so `--out` may be the source
folder itself). Colours turn to rust red and gunmetal: the coloured armour to rust red, the greys to a dark blue grey; reds
(the eye, the mark), whites and the near black lines stay, and the alpha is not touched. The source pictures are never changed.
The pictures are derived from the game's art: neither the source nor the output is tracked.
"""

import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image

RUST_HUE = 14 / 360
METAL_HUE = 220 / 360
METAL_SATURATION = 0.18
METAL_DARKEN = 0.58
GREY_BELOW = 0.3  # saturation: under it a pixel of no armour hue is metal, whatever its hue
METAL_BELOW = 0.55  # saturation: the blue greys of the metal reach it in their shadows
WHITE_FROM = 0.92  # value: from it a pixel with next to no colour is white and stays
ARMOUR_HUES = (50 / 360, 180 / 360)  # the greens of the armour, pale highlights included
ARMOUR_FROM = 0.12  # saturation: from it a pixel of those hues is armour
LINE_BELOW = 0.2  # value: under it a pixel is a line or a shadow's black
RED_WITHIN = 30 / 360  # of hue 0: left as it is


def recolor(picture: Image.Image) -> Image.Image:
    """A new RGBA picture in rust red and gunmetal with the alpha of `picture`."""
    rgba = picture.convert("RGBA")
    hsv = np.asarray(rgba.convert("RGB").convert("HSV"), dtype=np.float32) / 255
    h, s, v = hsv[..., 0], hsv[..., 1], hsv[..., 2]
    lit = v >= LINE_BELOW
    armour = (h >= ARMOUR_HUES[0]) & (h <= ARMOUR_HUES[1]) & (s >= ARMOUR_FROM)
    red = (h <= RED_WITHIN) | (h >= 1 - RED_WITHIN)
    white = (v >= WHITE_FROM) & (s < ARMOUR_FROM)
    metal = lit & ~armour & ~white & ((s < GREY_BELOW) | (~red & (s < METAL_BELOW)))
    rust = lit & armour
    out = hsv.copy()
    out[..., 0] = np.where(metal, METAL_HUE, np.where(rust, RUST_HUE, h))
    out[..., 1] = np.where(metal, METAL_SATURATION, np.where(rust, np.clip(s * 1.2, 0, 0.85), s))
    out[..., 2] = np.where(metal, v * METAL_DARKEN, np.where(rust, np.clip(v * 1.05, 0, 1), v))
    turned = Image.fromarray(np.rint(out * 255).astype(np.uint8), "HSV").convert("RGB")
    # the pixels left alone keep their own bytes: a round trip through HSV would move them by a level
    kept = np.asarray(rgba)[..., :3]
    colour = np.where((metal | rust)[..., None], np.asarray(turned), kept)
    return Image.fromarray(np.dstack([colour, np.asarray(rgba)[..., 3]]).astype(np.uint8), "RGBA")


def renamed(name: str, from_unit: int, to_unit: int) -> str:
    path = Path(name)
    return f"{path.stem.removesuffix(f'-u{from_unit}')}-u{to_unit}{path.suffix}"


def run(folder: Path, from_unit: int, to_unit: int, out: Path) -> int:
    """Writes the pictures and the index; returns how many."""
    entries = json.loads((folder / "index.json").read_text(encoding="utf-8"))
    found = [entry for entry in entries if entry["when"] == f"unit {from_unit}"]
    if not found:
        raise SystemExit(f"no variant of unit {from_unit} in {folder / 'index.json'}")
    out.mkdir(parents=True, exist_ok=True)
    made = []
    for entry in found:
        name = renamed(entry["file"], from_unit, to_unit)
        with Image.open(folder / Path(entry["file"]).name) as source:
            recolor(source).save(out / name)
        made.append(dict(entry, file=f"variants/{name}", set=f"unit-{to_unit}", when=f"unit {to_unit}"))
    index = out / "index.json"
    old = json.loads(index.read_text(encoding="utf-8")) if index.is_file() else []
    kept = [entry for entry in old if entry["when"] != f"unit {to_unit}"]
    index.write_text(json.dumps(kept + made, indent=1) + "\n", encoding="utf-8", newline="\n")
    return len(made)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("folder", type=Path, help="the folder that holds index.json")
    parser.add_argument("--from-unit", type=int, required=True)
    parser.add_argument("--to-unit", type=int, required=True)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    count = run(args.folder, args.from_unit, args.to_unit, args.out)
    print(f"{count} pictures of unit {args.from_unit} recoloured for unit {args.to_unit} into {args.out}")


if __name__ == "__main__":
    main()
