#!/usr/bin/env python3
"""Adds the stamps of the ruined farm village (map 79) to the field set `farm` of the story pack.

    python tools/mods/androids-village-stamps.py <sheets folder> <textures folder> [--pack examples/story-trunks]

The source art is the project's own AI-made sheets (`T-farm-b`, `T-farm`) and seamless textures (`X-*`), not derived from
the game. The stamps already in `farm.toml` are left as they are: the new ones are written between two marker comments at
the end (a rerun replaces what is between them) and keep the set's palette. Three kinds:

* ruins cut from the sheet (a burnt dome house, a collapsed barn, broken fences, an overturned wagon, a trampled field,
  rubble, a burnt tree, a crater) and a plank bridge;
* one-cell grounds (water, dirt, wheat, greens, ploughed and scorched soil), whose HD picture is a texture and whose 1x
  picture is a cell of a stamp the set already has, so that they cost no tiles;
* groves of 1 x 1 to 5 x 5 cells, walls drawn as loose canopies over a forest floor (the 1x picture is a part of the set's
  `forest`), so that a forest edge can follow any line instead of a row of equal squares.

It also writes the props' overlays (`ground-blend.py overlays`; `tiles/farm/ground.json` is the table).
"""

import importlib.util
import sys
import tempfile
import tomllib
from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter
from scipy import ndimage as ndi

HERE = Path(__file__).resolve().parent
CELL = 64
BEGIN = "# --- village ruins (tools/mods/androids-village-stamps.py) ---"
END = "# --- end of the village ruins ---"


def load(name, file):
    spec = importlib.util.spec_from_file_location(name, HERE / file)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


FS = load("field_stamps", "field-stamps.py")
TK = load("terrain_kit", "terrain-kit.py")
GB = load("ground_blend", "ground-blend.py")


def element(sheet: Image.Image, box) -> Image.Image:
    """The element in the rough `box` of a sheet with a flat grey background, as RGBA cut to its outline."""
    a = np.asarray(sheet.crop(box).convert("RGB")).astype(int)
    grey = np.asarray(sheet.convert("RGB").getpixel((4, 4)), int)
    keep = np.abs(a - grey).max(2) > 22
    keep = ndi.binary_opening(keep, iterations=1)
    labels, count = ndi.label(keep)
    sizes = ndi.sum(keep, labels, range(1, count + 1))
    keep = np.isin(labels, [i + 1 for i, s in enumerate(sizes) if s > 200])
    ys, xs = np.where(keep)
    cut = (slice(ys.min(), ys.max() + 1), slice(xs.min(), xs.max() + 1))
    rgba = np.dstack([a, keep * 255]).astype(np.uint8)
    return Image.fromarray(rgba[cut], "RGBA")


def on_grass(img: Image.Image, cols: int, rows: int, grass: np.ndarray) -> Image.Image:
    size = (cols * CELL, rows * CELL)
    reps = (size[1] // grass.shape[0] + 1, size[0] // grass.shape[1] + 1, 1)
    base = Image.fromarray(np.tile(grass, reps)[:size[1], :size[0]].astype(np.uint8)).convert("RGBA")
    base.alpha_composite(img.resize(size, Image.LANCZOS))
    return base.convert("RGB")


def words(cols, rows, wall) -> list[str]:
    """The walk table of a stamp: `wall(c, r)` says whether the cell is a wall."""
    return [" ".join("wall" if wall(c // 2, r // 2) else "free" for c in range(2 * cols)) for r in range(2 * rows)]


# name, box of T-farm-b, cols, rows, wall(c, r), tile cap
RUINS = [
    ("burnt_dome", (36, 34, 306, 306), 4, 4, lambda c, r: True, 20),
    ("wreck_barn", (342, 34, 688, 312), 5, 4, lambda c, r: True, 24),
    ("fence_br_a", (722, 100, 914, 262), 3, 2, lambda c, r: True, 7),
    ("fence_br_b", (950, 100, 1168, 262), 3, 2, lambda c, r: True, 7),
    ("wreck_wagon", (1204, 46, 1488, 284), 4, 3, lambda c, r: True, 12),
    ("field_trampled", (342, 360, 624, 628), 4, 4, lambda c, r: False, 10),
    ("farm_rubble", (660, 376, 912, 610), 3, 3, lambda c, r: True, 11),
    ("tree_burnt", (54, 678, 296, 976), 3, 4, lambda c, r: (c == 1 and r >= 2) or r == 3, 11),
    ("crater_farm", (502, 758, 708, 908), 4, 3, lambda c, r: r == 1 and 1 <= c <= 2, 9),
]


def cut_stamps(sheets: Path, textures: Path, work: Path, palette: Path, grass: np.ndarray) -> list[dict]:
    """The stamps cut from the sheets, quantised with the set's palette."""
    farm_b = Image.open(sheets / "T-farm-b.png").convert("RGB")
    farm = Image.open(sheets / "T-farm.png").convert("RGB")
    layout = {"set": "farm", "stamp": []}
    for name, box, cols, rows, wall, cap in RUINS:
        on_grass(element(farm_b, box), cols, rows, grass).save(work / f"src_{name}.png")
        layout["stamp"].append({"name": name, "source": f"src_{name}.png", "rect": [0, 0, cols * CELL, rows * CELL],
                                "walk": words(cols, rows, wall), "max_tiles": cap})
    # the deck of the sheet's bridge, laid east to west over two cells of water with a cell of bank each side
    deck = farm.crop((888, 646, 1020, 748)).resize((4 * CELL, 3 * CELL), Image.LANCZOS)
    deck.save(work / "src_plank_bridge.png")
    layout["stamp"].append({"name": "plank_bridge", "source": "src_plank_bridge.png", "rect": [0, 0, 4 * CELL, 3 * CELL],
                            "walk": words(4, 3, lambda c, r: False), "max_tiles": 7})
    out = work / "out"
    FS.build(layout, work, out, share=palette)
    made = tomllib.loads((out / "farm.toml").read_text(encoding="utf-8"))["stamp"]
    for s in made:
        s["image"] = Image.open(out / s["picture"]).convert("RGB")
        s["hd_image"] = Image.open(out / s["hd"]).convert("RGB")
    return made


def rows_of(stamp: dict, cols: int, rows: int) -> list[int]:
    row = stamp["row"]
    return row if isinstance(row, list) else [row] * (4 * cols * rows)


def part(source: dict, tile: Path, x: int, y: int, cols: int, rows: int) -> tuple[Image.Image, list[int]]:
    """The cells (x, y, cols, rows) of a stamp: its 1x picture and the palette rows of their quarters."""
    image = source.get("image") or Image.open(tile / Path(source["picture"]).name).convert("RGB")
    width = image.width // 16
    all_rows = rows_of(source, width, image.height // 16)
    picked = [all_rows[qr * 2 * width + qc] for qr in range(2 * y, 2 * (y + rows)) for qc in range(2 * x, 2 * (x + cols))]
    return image.crop((x * 16, y * 16, (x + cols) * 16, (y + rows) * 16)), picked


def off_grass(img: Image.Image, greenest: float = 112) -> Image.Image:
    """A stamp's element without the patch of lawn it stands on: from the picture's border inwards, everything that is
    lawn (a light yellow-green) or the sheet's pale grey goes; the dark outline of the element stops it. What is left in
    small bits (stones, flowers of the lawn) goes too. `greenest`: the bluest hue (degrees) that still is lawn; a tree's
    crown is bluer than the lawn, so a lower value keeps its light leaves."""
    rgb = np.asarray(img.convert("RGB"))
    hsv = np.asarray(img.convert("HSV")).astype(float)
    hue, sat, val = hsv[..., 0] * 360 / 255, hsv[..., 1] / 255, hsv[..., 2] / 255
    lawn = (hue > 44) & (hue < greenest) & (val > 0.40) & (sat > 0.25)
    pale = np.abs(rgb.astype(int) - (208, 209, 212)).max(2) <= 20
    border = np.zeros(lawn.shape, bool)
    border[:4], border[-4:], border[:, :4], border[:, -4:] = True, True, True, True
    labels, _ = ndi.label(lawn | pale | border)
    keep = ~np.isin(labels, np.unique(labels[border]))
    keep = ndi.binary_opening(keep, iterations=2)
    labels, count = ndi.label(keep)
    if count:
        sizes = ndi.sum(keep, labels, range(1, count + 1))
        keep = np.isin(labels, [i + 1 for i, s in enumerate(sizes) if s > 700])
    keep = ndi.binary_fill_holes(keep) if keep.mean() > 0.02 else keep
    alpha = np.clip((ndi.gaussian_filter(keep.astype(float), 1.1) - 0.25) / 0.55, 0, 1)
    return Image.fromarray(np.dstack([rgb, alpha * 255]).astype(np.uint8), "RGBA")


def cut_out(img: Image.Image, greenest: float = 112) -> Image.Image:
    """A prop's overlay: the element off its lawn, with a light contact shadow."""
    a = np.asarray(off_grass(img, greenest)).astype(float)
    return Image.fromarray(np.clip(TK.with_shadow(a, fade=3.0, strength=0.28), 0, 255).astype(np.uint8), "RGBA")


TREE_LAWN = 82
# the props of the set whose lawn is cut by colour (the others keep `ground-blend.py`'s own cut)
LAWN_PROPS = ["barn", "farmhouse", "dome_house", "windmill", "water_tower", "haystack", "wagon", "pond", "fence_h",
              "fence_corner", "tree", "burnt_dome", "wreck_barn", "fence_br_a", "fence_br_b", "wreck_wagon",
              "farm_rubble", "tree_burnt", "field_trampled"]


def canopies(tile: Path) -> list[Image.Image]:
    """The crown of the set's tree, cut from its patch of ground, in a few lights and both ways round."""
    tree = Image.open(tile / "tree.hd.png").convert("RGB")
    crown = off_grass(tree, TREE_LAWN)
    crown = crown.crop(crown.getchannel("A").point(lambda v: 255 if v > 128 else 0).getbbox())
    out = []
    for light in (1.0, 0.86, 0.74):
        a = np.asarray(crown).astype(float)
        a[..., :3] *= light
        shade = Image.fromarray(np.clip(a, 0, 255).astype(np.uint8), "RGBA")
        out += [shade, shade.transpose(Image.FLIP_LEFT_RIGHT)]
    return out


def grove(crowns: list, cols: int, rows: int, seed: int) -> Image.Image:
    """Loose canopies over a transparent box of `cols` x `rows` cells, the lower ones in front."""
    rng = np.random.default_rng(seed)
    w, h = cols * CELL, rows * CELL
    over = Image.new("RGBA", (w, h), (0, 0, 0, 0))
    step = 82
    nx, ny = max(1, round(w / step)), max(1, round(h / step))
    places = []
    for j in range(ny):
        for i in range(nx):
            size = min(w, h, int(rng.integers(104, 148)))
            cx = (i + 0.5) * w / nx + rng.integers(-18, 19)
            cy = (j + 0.5) * h / ny + rng.integers(-16, 17)
            places.append((cy, cx, size, int(rng.integers(len(crowns)))))
    for cy, cx, size, which in sorted(places):
        crown = crowns[which]
        k = size / max(crown.size)
        crown = crown.resize((max(1, round(crown.width * k)), max(1, round(crown.height * k))), Image.LANCZOS)
        x = int(min(max(cx - crown.width / 2, 0), w - crown.width))
        y = int(min(max(cy - crown.height / 2, 0), h - crown.height))
        shadow = Image.new("RGBA", crown.size, (6, 26, 8, 0))
        shadow.putalpha(crown.getchannel("A").point(lambda v: v * 110 // 255).filter(ImageFilter.GaussianBlur(5)))
        over.alpha_composite(shadow, (x, min(y + 8, h - crown.height)))
        over.alpha_composite(crown, (x, y))
    return over


def ground_picture(textures: Path, file: str, size: int, scale: float, light: float = 1.0) -> np.ndarray:
    return np.clip(TK.load_texture(textures / file, size, scale, feather=24) * light, 0, 255)


def derived_stamps(textures: Path, tile: Path, have: dict, cut: dict) -> list[dict]:
    """The one-cell grounds and the groves: their 1x pictures are cells of stamps the set has."""
    made = []

    def add(name, source, x, y, cols, rows, hd: Image.Image, wall: bool, overlay: Image.Image | None = None):
        image, rows_ = part(source, tile, x, y, cols, rows)
        made.append({"name": name, "image": image, "hd_image": hd.convert("RGB"), "row": rows_, "ground": "plain",
                     "walk": words(cols, rows, lambda c, r: wall), "overlay": overlay})

    def square(file, scale=0.4, light=1.0, cells=1):
        a = ground_picture(textures, file, 256, scale, light)
        return Image.fromarray(a[:cells * CELL, :cells * CELL].astype(np.uint8))

    add("water", have["stream"], 1, 1, 1, 1, square("X-water.png"), True)
    add("dirt_1", have["dirt_s"], 0, 0, 1, 1, square("X-ground.png"), False)
    add("wheat_1", have["crop_wheat"], 1, 1, 1, 1, square("X-wheat.png"), False)
    add("greens_1", have["crop_green"], 1, 1, 1, 1, square("X-crops.png"), False)
    add("soil_1", have["crop_brown"], 1, 1, 1, 1, square("X-soil.png"), False)
    add("ash_1", cut["farm_rubble"], 1, 1, 1, 1, square("X-scorch.png"), False)
    floor = square("X-grass.png", 0.4, 0.52, cells=2)
    add("woods_floor", have["forest"], 1, 1, 2, 2, floor, True)
    crowns = canopies(tile)
    sizes = [(1, 1, 3), (2, 1, 3), (1, 2, 3), (2, 2, 3), (3, 3, 3), (4, 3, 2), (3, 4, 2), (4, 4, 2), (5, 3, 1), (3, 5, 1)]
    for cols, rows, variants in sizes:
        for v in range(variants):
            name = f"woods{v}_{cols}x{rows}"
            over = grove(crowns, cols, rows, 1000 * cols + 100 * rows + v)
            reps = (rows // 2 + 1, cols // 2 + 1, 1)
            under = Image.fromarray(np.tile(np.asarray(floor), reps)[:rows * CELL, :cols * CELL]).convert("RGBA")
            under.alpha_composite(over)
            add(name, have["forest"], v % (6 - cols), (v * 2) % (6 - rows), cols, rows, under, True, over)
    return made


def entry(s: dict) -> str:
    row = s["row"]
    row = str(row[0]) if isinstance(row, list) and len(set(row)) == 1 else str(row)
    walk = ", ".join(f'"{line}"' for line in s["walk"])
    return (f'[[stamp]]\nname = "{s["name"]}"\npicture = "tiles/farm/{s["name"]}.png"\n'
            f'hd = "tiles/farm/{s["name"]}.hd.png"\nrow = {row}\nwalk = [{walk}]\nground = "plain"\n')


def main(argv) -> int:
    if len(argv) < 2:
        print(__doc__)
        return 2
    sheets, textures = Path(argv[0]), Path(argv[1])
    pack = Path(argv[argv.index("--pack") + 1]) if "--pack" in argv else Path("examples/story-trunks")
    tile = pack / "tiles" / "farm"
    table = tile / "farm.toml"
    text = table.read_text(encoding="utf-8")
    if BEGIN in text:
        head, rest = text.split(BEGIN, 1)
        text = head + rest.split(END, 1)[1].lstrip("\n")
    have = {s["name"]: s for s in tomllib.loads(text)["stamp"]}
    grass = ground_picture(textures, "X-grass.png", 256, 0.4)
    with tempfile.TemporaryDirectory() as folder:
        cut = cut_stamps(sheets, textures, Path(folder), tile / "farm.pal.toml", grass)
        by_name = {s["name"]: s for s in cut}
        made = cut + derived_stamps(textures, tile, have, by_name)
        for s in made:
            s["image"].save(tile / f"{s['name']}.png", optimize=True)
            s["hd_image"].save(tile / f"{s['name']}.hd.png", optimize=True)
    block = BEGIN + "\n" + "\n".join(entry(s) for s in made) + END + "\n"
    table.write_text(text.rstrip("\n") + "\n\n" + block, encoding="utf-8", newline="\n")
    GB.make_overlays(pack, "farm")
    for name in LAWN_PROPS:
        cut_out(Image.open(tile / f"{name}.hd.png"), TREE_LAWN if name == "tree" else 112).save(tile / f"{name}.ov.png", optimize=True)
    for s in made:  # a grove's overlay is its canopies alone: the floor under them is the map's ground
        if s.get("overlay") is not None:
            s["overlay"].save(tile / f"{s['name']}.ov.png", optimize=True)
    print(f"farm: {len(made)} stamps added")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
