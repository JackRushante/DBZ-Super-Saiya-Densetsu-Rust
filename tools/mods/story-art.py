#!/usr/bin/env python3
"""Brings the art of `examples/story-trunks` into the pack: `python tools/mods/story-art.py <art folder>`.

The art folder holds `variants/` (the pictures and `index.json`: a list of {art, file, set, when}), `faces/150.png` to
`155.png`, `159.png` and `objects/40.png` to `42.png` (all 128 x 128, with the black frame), `props/*.png` (the pictures
of the map's props), and, if it has them, the tiles
of map 64 (`hd/maps/64/t<x>_<y>.webp`, made by `xtask mod-map-art`, see `pack.toml`). The pictures are derived from the
game's art: they are copied into the pack's `art/` folder, which git ignores. The `[[pose_variant]]` entries at the end
of `pack.toml` are written again from the index.
"""

import json
import shutil
import sys
from pathlib import Path

PACK = Path(__file__).resolve().parents[2] / "examples" / "story-trunks"
BEGIN = "# BEGIN pose variants (tools/mods/story-art.py)\n"
END = "# END pose variants\n"
OBJECTS = {40: "senzu", 41: "medkit", 42: "armor"}


def copy(source: Path, target: str) -> None:
    destination = PACK / target
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)


def main(art: Path) -> None:
    index = json.loads((art / "variants" / "index.json").read_text(encoding="utf-8"))
    blocks = []
    shown = None
    for entry in sorted(index, key=lambda e: (e["set"], e["art"])):
        name = Path(entry["file"]).name
        target = f"art/hd/variants/{name}"
        copy(art / "variants" / name, target)
        if entry["set"] != shown:
            shown = entry["set"]
            blocks.append(f"# {shown}\n")
        blocks.append(
            f'[[pose_variant]]\nart = "{entry["art"]}"\nwhen = "{entry["when"]}"\nfile = "{target}"\n'
            'margin = 0\nchapters = ["trunks"]\n'
        )
    for face in [*range(150, 156), 159]:
        copy(art / "faces" / f"{face}.png", f"art/hd/faces/{face}.png")
    for number, name in OBJECTS.items():
        copy(art / "objects" / f"{number}.png", f"art/hd/objects/{name}.png")
    props = sorted((art / "props").glob("*.png"))
    for prop in props:
        copy(prop, f"art/hd/props/{prop.name}")
    tiles = sorted((art / "hd" / "maps" / "64").glob("*.webp"))
    for tile in tiles:
        copy(tile, f"art/hd/maps/64/{tile.name}")

    manifest = PACK / "pack.toml"
    text = manifest.read_text(encoding="utf-8")
    block = BEGIN + "\n".join(blocks) + END
    if BEGIN in text:
        head, rest = text.split(BEGIN, 1)
        text = head + block + rest.split(END, 1)[1]
    else:
        text = text.rstrip("\n") + "\n\n" + block
    manifest.write_text(text, encoding="utf-8", newline="\n")
    print(f"{len(index)} pose variants, 7 faces, {len(OBJECTS)} object pictures, {len(props)} props and {len(tiles)} map tiles into {PACK}")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    main(Path(sys.argv[1]))
