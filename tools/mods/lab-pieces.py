#!/usr/bin/env python3
"""The doors, stairs and walls of Gero's lab (the set `cavelab`), from our own drawn pieces.

    python tools/mods/lab-pieces.py [--pack examples/story-trunks] [--art D:/dbz-build/story-art-cavelab] [--table]

The pieces are `<art>/pieces/<name>.hd.png` (64 pixels a map cell, opaque). For each stamp made here the script writes the HD
picture (`<name>.hd.png`) and the 1x one (`<name>.png`, quantised to the set's palette rows by `field-stamps.py`) into
`tiles/cavelab/`; both are ignored by git, so `androids-map-art.py` runs this before it composes. `--table` also appends the
stamps' entries to `cavelab.toml` (once; the tables are tracked).

A wall piece of two cells is cut into its two halves (`_a` for an even column, `_b` for an odd one), so that a wall of any
length joins as the piece does. `steel_top`, the top of a partition, is drawn again as one plain slab without a rim of its
own; the rim round a run of tops is painted by `ground-blend.py` (`ground.json`, `tops`).
"""

import json
import subprocess
import sys
import tempfile
from pathlib import Path

import numpy as np
from PIL import Image

HERE = Path(__file__).resolve().parent
ART = Path("D:/dbz-build/story-art-cavelab")
SET = "cavelab"
CELL = 64
# name: (source piece, left of the cut in cells, cells wide, tiles at most, walk of the quarters by row: `f` free, `w` wall)
DOORWAY = ["wwwwwwww", "wwwwwwww", "wwffffww", "wwffffww", "wwffffww", "wwffffww"]
STAMPS = {
    "door_w": ("door_w", 0, 2, 16, None),
    "door_n": ("door_n", 0, 4, 22, DOORWAY),
    "door_s": ("door_s", 0, 4, 22, ["ffffffff"] * 4 + ["wwwwwwww"] * 2),
    "stair_down": ("stair_down", 0, 2, 18, None),
    "stair_up_w": ("stair_up_w", 0, 2, 18, None),
    "wall_cap_a": ("wall_cap", 0, 1, 4, ["ww"] * 2),
    "wall_cap_b": ("wall_cap", 1, 1, 4, ["ww"] * 2),
    "wall_face_low_a": ("wall_face_low", 0, 1, 4, ["ww"] * 2),
    "wall_face_low_b": ("wall_face_low", 1, 1, 4, ["ww"] * 2),
    "wall_face_a": ("wall_face", 0, 1, 6, ["ww"] * 4),
    "wall_face_b": ("wall_face", 1, 1, 6, ["ww"] * 4),
    "wall_face_lamp": ("wall_face_lamp", 0, 2, 12, ["wwww"] * 4),
    "wall_face_vent": ("wall_face_vent", 0, 2, 12, ["wwww"] * 4),
    "wall_end_l": ("wall_end_l", 0, 1, 7, ["ww"] * 6),
    "wall_end_r": ("wall_end_r", 0, 1, 7, ["ww"] * 6),
}
# Darker or lighter than drawn, by piece (1 as drawn).
GRADE = {}
# The mean colour of the plain top of a partition.
TOP_MEAN = (66, 73, 86)


def graded(img: Image.Image, factor: float) -> Image.Image:
    if factor == 1:
        return img
    return Image.fromarray(np.clip(np.asarray(img, np.float32) * factor, 0, 255).astype(np.uint8))


def slab(face: Image.Image) -> Image.Image:
    """A plain steel slab of one cell that tiles: the bare metal of the face, cross-faded with itself shifted by half."""
    bare = face.crop((8, 40, 48, 80)).resize((CELL, CELL), Image.LANCZOS)
    a = np.asarray(bare, np.float32)
    a = (a - a.mean((0, 1))) * 0.7 + np.array(TOP_MEAN, np.float32)
    win = np.sin(np.linspace(0, np.pi, CELL, endpoint=False)) ** 2
    win = (win[:, None] * win[None, :])[:, :, None]
    out = a * win + np.roll(a, (CELL // 2, CELL // 2), (0, 1)) * (1 - win)
    return Image.fromarray(np.clip(out, 0, 255).astype(np.uint8))


def pictures(art: Path) -> dict:
    """name: (the HD picture, tiles at most, walk)."""
    out = {}
    for name, (source, left, cols, cap, walk) in STAMPS.items():
        path = art / "pieces" / f"{source}.hd.png"
        if not path.is_file():
            raise SystemExit(f"no piece {path} (--art)")
        img = Image.open(path).convert("RGB")
        img = graded(img.crop((left * CELL, 0, (left + cols) * CELL, img.height)), GRADE.get(source, 1))
        out[name] = (img, cap, walk or ["f" * 2 * cols] * (2 * img.height // CELL))
    return out


def quantised(made: dict, pack: Path, work: Path, extra: str = "") -> dict:
    """The 1x pictures and rows of the stamps, in the palette rows the set has: {name: (picture, rows)}."""
    stamps = []
    for name, (img, cap, _) in made.items():
        img.save(work / f"{name}.png")
        stamps.append(f'[[stamp]]\nname = "{name}"\nsource = "{name}.png"\nrect = [0, 0, {img.width}, {img.height}]\n'
                      f"max_tiles = {cap}\n{extra}")
    (work / "layout.toml").write_text(f'set = "{SET}"\n' + "".join(stamps), encoding="utf-8")
    subprocess.run([sys.executable, str(HERE / "field-stamps.py"), str(work / "layout.toml"), "--out", str(work / "out"),
                    "--share", str(pack / "tiles" / SET / f"{SET}.pal.toml")], check=True, stdout=subprocess.DEVNULL)
    import tomllib
    table = tomllib.loads((work / "out" / f"{SET}.toml").read_text(encoding="utf-8"))
    return {s["name"]: (Image.open(work / "out" / f"{s['name']}.png").convert("RGB"), s["row"]) for s in table["stamp"]}


def entry(name: str, walk, row) -> str:
    words = {"f": "free", "w": "wall"}
    rows = ", ".join(json.dumps(" ".join(words[c] for c in line)) for line in walk)
    return (f'\n[[stamp]]\nname = "{name}"\npicture = "tiles/{SET}/{name}.png"\nhd = "tiles/{SET}/{name}.hd.png"\n'
            f'row = {json.dumps(row)}\nwalk = [{rows}]\nground = "plain"\n')


def main(argv):
    option = lambda name, default: Path(argv[argv.index(name) + 1]) if name in argv else default
    pack, art = option("--pack", Path("examples/story-trunks")), option("--art", ART)
    folder = pack / "tiles" / SET
    made = pictures(art)
    with tempfile.TemporaryDirectory() as work:
        small = quantised(made, pack, Path(work))
        top = slab(Image.open(art / "pieces" / "wall_face.hd.png").convert("RGB"))
        old = quantised({"steel_top": (top, 3, ["ww"] * 2)}, pack, Path(work), "row = 2\n")
    for name, (img, _, _) in made.items():
        img.save(folder / f"{name}.hd.png")
        small[name][0].save(folder / f"{name}.png")
    top.save(folder / "steel_top.hd.png")
    old["steel_top"][0].save(folder / "steel_top.png")
    if "--table" in argv:
        path = folder / f"{SET}.toml"
        text = path.read_text(encoding="utf-8")
        new = [entry(name, walk, small[name][1]) for name, (_, _, walk) in made.items() if f'name = "{name}"' not in text]
        path.write_text(text.rstrip("\n") + "\n" + "".join(new), encoding="utf-8", newline="\n")
    print(f"{len(made) + 1} stamps of {SET}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
