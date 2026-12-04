#!/usr/bin/env python3
"""Makes the field stamps of the last places of "The Androids": Karin's tower and its clearing (added to the set `wild`),
the time machine (added to the set `country`) and Karin's room (the set `room_karin`).

    python tools/mods/androids-end-stamps.py <sheets folder> <work folder> [--pack examples/story-trunks]

The source art is the project's own AI-made sheets (`T-rocks-b`, `T-farm-b`, `I-karin`), not derived from the game. The
stamps added to a terrain kit keep the set's palette (`field-stamps.py --share`) and have an overlay picture, the alpha-cut
element that `layout-to-map.py` lays over any ground in the maps' HD art. Running it again replaces the same stamps; the
set's other stamps are not touched (`terrain-kit.py make` writes a kit anew, so run this again after it).
"""

import importlib.util
import json
import re
import subprocess
import sys
import tomllib
from pathlib import Path

import numpy as np
from PIL import Image
from scipy import ndimage as ndi

HERE = Path(__file__).resolve().parent
CELL = 64
NL = chr(10)


def _load(name: str, file: str):
    spec = importlib.util.spec_from_file_location(name, HERE / file)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


TK = _load("terrain_kit", "terrain-kit.py")


def sized(rgb: np.ndarray, alpha: np.ndarray, cols: int, rows: int) -> np.ndarray:
    size = (cols * CELL, rows * CELL)
    c = Image.fromarray(rgb.astype(np.uint8)).resize(size, Image.LANCZOS)
    a = Image.fromarray((alpha * 255).astype(np.uint8)).resize(size, Image.LANCZOS)
    return np.dstack([np.asarray(c, dtype=np.float64), np.asarray(a, dtype=np.float64)])


def keyed(img: Image.Image, cols: int, rows: int, thr=40, keep=900, erode=3) -> np.ndarray:
    """The element of a picture that stands on a patch of plain ground: the ground (the colour of the picture's rim) is
    flooded from the rim up to the element's dark outlines; small stones and tufts (under `keep` pixels) go with it."""
    a = np.asarray(img.convert("RGB"), dtype=np.float64)
    rim = np.concatenate([a[:6].reshape(-1, 3), a[-6:].reshape(-1, 3), a[:, :6].reshape(-1, 3), a[:, -6:].reshape(-1, 3)])
    ground = np.median(rim, axis=0)
    dist = np.sqrt(((ndi.gaussian_filter(a, (1.0, 1.0, 0)) - ground) ** 2).sum(axis=2))
    lab, _ = ndi.label(dist < thr)
    edge = set(lab[0]) | set(lab[-1]) | set(lab[:, 0]) | set(lab[:, -1])
    edge.discard(0)
    obj = ~np.isin(lab, list(edge))
    obj = ndi.binary_opening(obj, iterations=erode)
    obj = ndi.binary_fill_holes(obj)
    lab, n = ndi.label(obj)
    sizes = ndi.sum(obj, lab, range(1, n + 1))
    obj = np.isin(lab, [i + 1 for i, s in enumerate(sizes) if s > keep])
    alpha = ndi.gaussian_filter(obj.astype(np.float64), 1.2)
    return sized(a, np.clip((alpha - 0.2) / 0.6, 0, 1), cols, rows)


def soft_patch(img: Image.Image, cols: int, rows: int, keep, feather=36, seed=5) -> np.ndarray:
    """A painted patch that carries its own floor (ferns round the time machine): its rim fades out raggedly, except inside the
    ellipse `keep` (centre and radii as shares of the picture), which the thing itself fills."""
    img = img.convert("RGB").resize((cols * CELL, rows * CELL), Image.LANCZOS)
    a = np.asarray(img, dtype=np.float64)
    h, w = a.shape[:2]
    yy, xx = np.mgrid[0:h, 0:w]
    edge = np.minimum(np.minimum(xx, w - 1 - xx), np.minimum(yy, h - 1 - yy)).astype(np.float64)
    noise = ndi.gaussian_filter(np.random.default_rng(seed).normal(0, 1, (h, w)), 7)
    noise = noise / np.abs(noise).max() * feather * 0.8
    alpha = np.clip((edge + noise - 2) / feather, 0, 1)
    round_ = np.sqrt(((xx / w - 0.5) * 2) ** 2 + ((yy / h - 0.5) * 2) ** 2) + noise / w * 4
    alpha = np.minimum(alpha, np.clip((1.22 - round_) / 0.3, 0, 1))
    # the legs and their feet stay whole
    for fx, fy in ((0.09, 0.66), (0.90, 0.65), (0.49, 0.89)):
        alpha = np.maximum(alpha, np.clip((1.25 - np.sqrt(((xx / w - fx) / 0.085) ** 2 + ((yy / h - fy) / 0.075) ** 2)) / 0.25, 0, 1))
    cx, cy, rx, ry = keep
    r = np.sqrt(((xx / w - cx) / rx) ** 2 + ((yy / h - cy) / ry) ** 2)
    alpha = np.maximum(alpha, np.clip((1.04 - r) / 0.04, 0, 1))
    return np.dstack([a, alpha * 255.0])


def rounded(rgba: np.ndarray, seed=9) -> np.ndarray:
    """The element with ragged round corners: a clump of trees cut off by its box on the sheet, so that clumps laid side by side
    read as one wood and not as a row of squares."""
    h, w = rgba.shape[:2]
    yy, xx = np.mgrid[0:h, 0:w]
    r = (np.abs(xx / w - 0.5) * 2) ** 3 + (np.abs(yy / h - 0.5) * 2) ** 3
    noise = ndi.gaussian_filter(np.random.default_rng(seed).normal(0, 1, (h, w)), 9)
    r = r + noise / np.abs(noise).max() * 0.35
    out = rgba.copy()
    out[..., 3] *= np.clip((1.12 - r) / 0.08, 0, 1)
    return out


def tower_picture(sheet: Image.Image, bands=3) -> Image.Image:
    """Karin's tower, its shaft drawn on upwards: the sheet's piece is cut off above the second carved band, so the rows of
    one band and its ring (73 pixels, the shaft's rhythm) are repeated above it."""
    piece = sheet.crop((26, 37, 692, 500))
    top, period = 22, 73  # of the piece: where a whole period of the shaft begins
    extra = bands * period
    out = Image.new("RGB", (piece.width, piece.height + extra))
    out.paste(piece, (0, extra))
    unit = piece.crop((0, top, piece.width, top + period))
    for y in range(extra + top - period, -period, -period):
        out.paste(unit, (0, y))
    # beside the shaft the new rows must be the bare ground
    ground = piece.crop((0, top, 150, top + period))
    shaft = (162, 515)  # the shaft's sides in the piece
    for y in range(0, extra + top, period):
        for x0, x1 in ((0, shaft[0]), (shaft[1], piece.width)):
            for x in range(x0, x1, ground.width):
                out.paste(ground.crop((0, 0, min(ground.width, x1 - x), min(period, extra + top - y))), (x, y))
    return out


def alpha_walls(rgba: np.ndarray, share=0.45) -> np.ndarray:
    """Quarter walls (rows x cols of 8 game pixels) where the element covers more than `share` of the quarter."""
    h, w = rgba.shape[0] // 32, rgba.shape[1] // 32
    al = rgba[: h * 32, : w * 32, 3].reshape(h, 32, w, 32).mean(axis=(1, 3)) / 255.0
    return al > share


def thicket(sheet: Image.Image, cols: int, rows: int) -> np.ndarray:
    """A closed wood that tiles with itself every 4 cells: the sheet's clump of trees, crowns and trunks, laid over itself in
    staggered rows, wrapping round, on a dark floor."""
    period = 4 * CELL
    clumps = []
    for seed, flip in ((9, False), (2, True)):
        rgba = rounded(keyed(sheet.crop((1092, 534, 1513, 970)), 3, 3, thr=44, keep=1200), seed=seed)
        clump = Image.fromarray(np.clip(rgba, 0, 255).astype(np.uint8), "RGBA")
        clumps.append(clump.transpose(Image.FLIP_LEFT_RIGHT) if flip else clump)
    tile = Image.new("RGBA", (period, period), (44, 62, 28, 255))
    spots = [(0, 0), (128, 20), (64, 82), (196, 98), (8, 164), (136, 180)]
    for dy in (-period, 0, period):
        for i, (x, y) in enumerate(spots):
            for dx in (-period, 0, period):
                layer = Image.new("RGBA", tile.size)
                layer.paste(clumps[i % 2], (x + dx - 96, y + dy - 96))
                tile.alpha_composite(layer)
    shaded = np.asarray(tile.convert("RGB"), dtype=np.float64) * 0.82
    out = Image.new("RGB", (cols * CELL, rows * CELL))
    for y in range(0, out.height, period):
        for x in range(0, out.width, period):
            out.paste(Image.fromarray(shaded.astype(np.uint8)), (x, y))
    return np.dstack([np.asarray(out, dtype=np.float64), np.full((out.height, out.width), 255.0)])


def karin_props(sheets: Path) -> list:
    """(name, RGBA at 4x, quarter walls, tile cap) of the props of the set `wild`."""
    sheet = Image.open(sheets / "T-rocks-b.png").convert("RGB")
    out = []
    tower = keyed(tower_picture(sheet), 10, 10, thr=42, keep=4000)
    # the wood behind the tower closes the map's edge beside the shaft's top
    clump = rounded(keyed(sheet.crop((1092, 534, 1513, 970)), 3, 3, thr=44, keep=1200), seed=4)
    clump = Image.fromarray(np.clip(clump, 0, 255).astype(np.uint8), "RGBA")
    behind = Image.new("RGBA", (10 * CELL, 10 * CELL))
    for x, y in ((-30, -50), (-20, 60), (-40, 170), (478, -40), (470, 70), (490, 180)):
        layer = Image.new("RGBA", behind.size)
        layer.paste(clump, (x, y))
        behind.alpha_composite(layer)
    behind.alpha_composite(Image.fromarray(np.clip(tower, 0, 255).astype(np.uint8), "RGBA"))
    tower = np.asarray(behind, dtype=np.float64)
    walls = alpha_walls(tower)
    # the shaft is solid from the top down; the steps at the foot are walked up to the door
    walls[0:12, 5:15] = True
    walls[0:10, :5] = True  # beside the shaft's top: the wood behind the tower (the layout's decor) closes the map's edge
    walls[0:10, 15:] = True
    walls[16:20, 8:12] = False
    out.append(("karin_tower", tower, walls, 84))
    for name, box in (("totem_a", (770, 66, 928, 462)), ("totem_b", (1034, 62, 1200, 450))):
        rgba = keyed(sheet.crop(box), 2, 5, thr=34, keep=1500, erode=2)
        w = np.zeros((10, 4), bool)
        w[6:10, :] = True
        w[2:6, 1:3] = True
        out.append((name, rgba, w, 12))
    lantern = keyed(sheet.crop((1302, 94, 1478, 424)), 2, 4, thr=34, keep=1500, erode=2)
    w = np.zeros((8, 4), bool)
    w[4:8, :] = True
    out.append(("lantern", lantern, w, 8))
    grove = rounded(keyed(sheet.crop((1092, 534, 1513, 970)), 6, 6, thr=44, keep=5000))
    out.append(("grove", grove, alpha_walls(grove, 0.3), 40))
    out.append(("thicket", thicket(sheet, 4, 4), np.ones((8, 8), bool), 24))
    out.append(("thicket_h", thicket(sheet, 4, 2), np.ones((4, 8), bool), 16))
    meadow = keyed(sheet.crop((26, 534, 408, 970)), 6, 7, thr=38, keep=3000)
    out.append(("meadow", meadow, np.zeros((14, 12), bool), 14))
    return out


def machine_props(sheets: Path) -> list:
    sheet = Image.open(sheets / "T-farm-b.png").convert("RGB")
    rgba = soft_patch(sheet.crop((964, 366, 1494, 928)), 6, 6, keep=(0.485, 0.30, 0.25, 0.295))
    walls = np.zeros((12, 12), bool)
    walls[0:10, 2:10] = True  # the capsule and its dome
    walls[4:10, 0:12] = True  # the legs on both sides
    walls[10:12, 4:8] = True  # the front leg
    return [("time_machine", rgba, walls, 80)]


def walk_rows(walls: np.ndarray) -> str:
    return "[" + ", ".join('"' + " ".join("wall" if v else "free" for v in row) + '"' for row in walls) + "]"


def run_field_stamps(layout: Path, out: Path, share: Path | None):
    cmd = [sys.executable, str(HERE / "field-stamps.py"), str(layout), "--out", str(out)]
    if share:
        cmd += ["--share", str(share)]
    subprocess.run(cmd, check=True)


def work_layout(work: Path, setname: str, stamps: list) -> Path:
    """The source sheet and layout of `field-stamps.py` for (name, picture, quarter walls, cap)."""
    width = max(1792, max(p.width for _, p, _, _ in stamps))
    x = y = rowh = 0
    placed = []
    for s in sorted(stamps, key=lambda s: -s[1].height):
        w, h = s[1].size
        if x + w > width:
            x, y, rowh = 0, y + rowh, 0
        placed.append((s, x, y))
        x += w
        rowh = max(rowh, h)
    sheet = Image.new("RGB", (width, y + rowh), (255, 0, 255))
    lines = [f'set = "{setname}"', 'source = "source.png"', ""]
    for (name, picture, walls, cap), px, py in placed:
        sheet.paste(picture, (px, py))
        lines += ["[[stamp]]", f'name = "{name}"', f"rect = [{px}, {py}, {picture.width}, {picture.height}]",
                  f"walk = {walk_rows(walls)}", f"max_tiles = {cap}", ""]
    work.mkdir(parents=True, exist_ok=True)
    sheet.save(work / "source.png")
    path = work / f"{setname}.layout.toml"
    path.write_text(NL.join(lines), encoding="utf-8")
    return path


def blocks(text: str) -> tuple[str, list]:
    """A set's table as its head and its `[[stamp]]` blocks."""
    parts = re.split(r"(?m)^(?=\[\[stamp\]\])", text)
    return parts[0], parts[1:]


def stamp_name(block: str) -> str:
    return re.search(r'(?m)^name = "([^"]+)"', block).group(1)


def installed_blocks(made: Path, setname: str) -> list:
    """The `[[stamp]]` blocks `field-stamps.py` wrote, with the paths a pack reads them by."""
    text = (made / f"{setname}.toml").read_text(encoding="utf-8").replace("@4x.png", ".hd.png")
    text = re.sub(r'(?m)^(picture|hd) = "', lambda m: f'{m.group(1)} = "tiles/{setname}/', text)
    return blocks(text)[1]


def save_pictures(made: Path, dest: Path, names: list):
    for name in names:
        Image.open(made / f"{name}.png").save(dest / f"{name}.png", optimize=True)
        Image.open(made / f"{name}@4x.png").save(dest / f"{name}.hd.png", optimize=True)


def add_to_kit(pack: Path, work: Path, setname: str, base: str, props: list):
    """Adds `props` to a terrain kit's set: stamps on the kit's base ground, and their overlays."""
    dest = pack / "tiles" / setname
    ground = Image.open(dest / f"{base}.hd.png").convert("RGB")
    stamps = []
    overlays = {}
    for name, rgba, walls, cap in props:
        h, w = rgba.shape[:2]
        under = Image.new("RGB", (w, h))
        for y in range(0, h, ground.height):
            for x in range(0, w, ground.width):
                under.paste(ground, (x, y))
        if rgba[..., 3].min() >= 255:  # a solid stamp (a closed wood) is drawn as it is
            pic = rgba[..., :3]
        else:
            ov = np.clip(TK.with_shadow(rgba), 0, 255).astype(np.uint8)
            overlays[name] = ov
            pic = TK.lay_on(ov.astype(np.float64), np.asarray(under, dtype=np.float64))
        stamps.append((name, Image.fromarray(np.clip(pic, 0, 255).astype(np.uint8)), walls, cap))
    made = work / setname / "made"
    run_field_stamps(work_layout(work / setname, setname, stamps), made, dest / f"{setname}.pal.toml")
    names = [name for name, *_ in props]
    head, old = blocks((dest / f"{setname}.toml").read_text(encoding="utf-8"))
    kept = [b for b in old if stamp_name(b) not in names]
    new = installed_blocks(made, setname)
    text = head + "".join(b.rstrip() + NL + NL for b in kept + new)
    (dest / f"{setname}.toml").write_text(text.rstrip() + NL, encoding="utf-8", newline=NL)
    save_pictures(made, dest, names)
    meta_path = dest / "terrains.json"
    raw = meta_path.read_text(encoding="utf-8")
    meta = json.loads(raw)
    for name, ov in overlays.items():
        Image.fromarray(ov, "RGBA").save(dest / f"{name}.ov.png", optimize=True)
        meta["overlays"][name] = {"cols": ov.shape[1] // CELL, "rows": ov.shape[0] // CELL}
    indent = 1 if raw.startswith("{" + NL) else None
    meta_path.write_text(json.dumps(meta, indent=indent, separators=None if indent else (", ", ": ")) + NL, encoding="utf-8",
                         newline=NL)


# ---------------------------------------------------------------------------------------------------------------------
# Karin's room: the painted round room on top of the tower, the sky all round it.

SKY = (64, 146, 232)
# Solid things of the painting (its own pixels, 1024 x 1024): the table, the six bean pots, the ladder hole.
ROOM_SOLID = [(398, 366, 624, 515), (318, 105, 388, 186), (636, 105, 706, 186), (114, 290, 186, 378),
              (838, 290, 908, 378), (104, 570, 182, 660), (846, 570, 920, 660), (420, 745, 606, 880)]
ROOM_FLOOR = (512, 478, 440, 386)  # the floor inside the parapet: centre and radii


def room_picture(sheets: Path) -> Image.Image:
    img = Image.open(sheets / "I-karin.png").convert("RGB").resize((1024, 1024), Image.LANCZOS)
    # the painted sky fades into one flat sky colour at the picture's rim, so that the room joins the sky round it
    yy, xx = np.mgrid[0:1024, 0:1024]
    r = np.sqrt((xx - 512) ** 2 + (yy - 505) ** 2)
    alpha = np.clip((545 - r) / 50.0, 0, 1)
    edge = np.minimum(np.minimum(xx, 1023 - xx), np.minimum(yy, 1023 - yy)).astype(np.float64)
    alpha = (alpha * np.clip(edge / 24.0, 0, 1))[..., None]
    a = np.asarray(img, dtype=np.float64)
    out = a * alpha + np.array(SKY) * (1 - alpha)
    return Image.fromarray(np.clip(out, 0, 255).astype(np.uint8))


def cloud(sheet: Image.Image, box, cols: int, rows: int) -> Image.Image:
    """A painted cloud of the room's sheet, on the flat sky: what is whiter than the sky in `box`, its rim faded out."""
    a = np.asarray(sheet.crop(box).resize((cols * CELL, rows * CELL), Image.LANCZOS), dtype=np.float64)
    h, w = a.shape[:2]
    white = np.clip((a[..., 0] - 70.0) / 110.0, 0, 1)  # the sky holds little red, a cloud much
    yy, xx = np.mgrid[0:h, 0:w]
    edge = np.minimum(np.minimum(xx, w - 1 - xx), np.minimum(yy, h - 1 - yy))
    r = np.sqrt(((xx / w - 0.5) * 2) ** 2 + ((yy / h - 0.5) * 2) ** 2)
    alpha = (white * np.clip(edge / 20.0, 0, 1) * np.clip((1.08 - r) / 0.35, 0, 1))[..., None]
    out = a * alpha + np.array(SKY) * (1 - alpha)
    return Image.fromarray(np.clip(out, 0, 255).astype(np.uint8))


def room_set(pack: Path, work: Path, sheets: Path):
    img = room_picture(sheets)
    walls = np.zeros((32, 32), bool)
    cx, cy, rx, ry = ROOM_FLOOR
    for qr in range(32):
        for qc in range(32):
            x, y = qc * 32 + 16, qr * 32 + 16
            outside = ((x - cx) / rx) ** 2 + ((y - cy) / ry) ** 2 > 1.0
            solid = any(x0 <= x < x1 and y0 <= y < y1 for x0, y0, x1, y1 in ROOM_SOLID)
            walls[qr, qc] = outside or solid
    sky = Image.new("RGB", (CELL, CELL), SKY)
    solid = lambda c, r: np.ones((r * 2, c * 2), bool)
    sheet = Image.open(sheets / "I-karin.png").convert("RGB").resize((1024, 1024), Image.LANCZOS)
    stamps = [("room", img, walls, 420), ("sky", sky, solid(1, 1), 1),
              ("cloud_a", cloud(sheet, (850, 2, 1022, 112), 6, 4), solid(6, 4), 24),
              ("cloud_b", cloud(sheet, (2, 912, 176, 1006), 6, 4), solid(6, 4), 24),
              ("cloud_c", cloud(sheet, (0, 160, 56, 262), 3, 5), solid(3, 5), 10)]
    made = work / "room_karin" / "made"
    run_field_stamps(work_layout(work / "room_karin", "room_karin", stamps), made, None)
    dest = pack / "tiles" / "room_karin"
    dest.mkdir(parents=True, exist_ok=True)
    head = 'palette = "tiles/room_karin/room_karin.pal.toml"' + NL + NL
    text = head + "".join(b.rstrip() + NL + NL for b in installed_blocks(made, "room_karin"))
    (dest / "room_karin.toml").write_text(text.rstrip() + NL, encoding="utf-8", newline=NL)
    pal = (made / "room_karin.pal.toml").read_bytes().replace(bytes([13, 10]), bytes([10]))
    (dest / "room_karin.pal.toml").write_bytes(pal)
    save_pictures(made, dest, [name for name, *_ in stamps])


def main(argv) -> int:
    pack = Path(argv[argv.index("--pack") + 1]) if "--pack" in argv else Path("examples/story-trunks")
    if len(argv) < 2:
        print(__doc__)
        return 2
    sheets, work = Path(argv[0]), Path(argv[1])
    add_to_kit(pack, work, "wild", "ground", karin_props(sheets))
    add_to_kit(pack, work, "country", "grass", machine_props(sheets))
    room_set(pack, work, sheets)
    for name in ("wild", "country", "room_karin"):
        count = len(tomllib.loads((pack / "tiles" / name / f"{name}.toml").read_text(encoding="utf-8"))["stamp"])
        print(f"{name}: {count} stamps")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
