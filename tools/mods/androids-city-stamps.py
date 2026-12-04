#!/usr/bin/env python3
"""Prepares the field stamps of "The Androids": the island city (set `city`) and the ruined city (set `ruins`).

    python tools/mods/androids-city-stamps.py <sheets folder> <work folder> [--set city|ruins]

The source art is the project's own AI-made sheets (`T-city`, `T-city-b`, `T-city-c`, `T-roads`, `T-ruins`), not derived
from the game. The elements on the sheets are not on a grid, so each is cut out by hand-chosen rectangles, its grey
background is removed, it is scaled to whole cells (64 pixels at 4x) and set on a ground texture. The result is one source
sheet and one layout for `tools/mods/field-stamps.py` (written to the work folder), plus `stamps.json` with the size and
the doors of each stamp, which `androids-city-maps.py` reads.
"""

import json
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter
from scipy import ndimage as ndi

CELL = 64


class Sheets:
    def __init__(self, folder: Path):
        self.folder = folder
        self.cache = {}

    def get(self, name: str) -> Image.Image:
        if name not in self.cache:
            self.cache[name] = Image.open(self.folder / f"{name}.png").convert("RGB")
        return self.cache[name]


def background(a: np.ndarray) -> np.ndarray:
    a = a.astype(int)
    mx, mn = a.max(2), a.min(2)
    return ((mx - mn) <= 16) & (mx >= 150) & (mx <= 232)


def cut(sh: Sheets, name: str, box, keep_bg=False) -> Image.Image:
    """The element inside the rough `box` of a sheet, as RGBA cut to its own outline (`keep_bg`: a full rectangle,
    for ground pieces, trimmed to the element's bounding box)."""
    a = np.array(sh.get(name).crop(box))
    if keep_bg:
        lab, _ = ndi.label(background(a))
        edge = set(lab[0, :]) | set(lab[-1, :]) | set(lab[:, 0]) | set(lab[:, -1])
        edge.discard(0)
        fg = ~np.isin(lab, list(edge))
        l2, k2 = ndi.label(fg)
        sizes = ndi.sum(fg, l2, range(1, k2 + 1))
        fg = np.isin(l2, [i + 1 for i, s in enumerate(sizes) if s > 300])
        ys, xs = np.where(fg)
        a = a[ys.min():ys.max() + 1, xs.min():xs.max() + 1]
        return Image.fromarray(a).convert("RGBA")
    lab, _ = ndi.label(background(a))
    edge = set(lab[0, :]) | set(lab[-1, :]) | set(lab[:, 0]) | set(lab[:, -1])
    edge.discard(0)
    fg = ~np.isin(lab, list(edge))
    l2, k2 = ndi.label(fg)
    sizes = ndi.sum(fg, l2, range(1, k2 + 1))
    fg = np.isin(l2, [i + 1 for i, s in enumerate(sizes) if s > 300])
    ys, xs = np.where(fg)
    x0, x1, y0, y1 = xs.min(), xs.max() + 1, ys.min(), ys.max() + 1
    rgba = np.dstack([a, (fg * 255).astype(np.uint8)])
    return Image.fromarray(rgba[y0:y1, x0:x1], "RGBA")


def fit(img: Image.Image, cols: int, rows: int) -> Image.Image:
    return img.resize((cols * CELL, rows * CELL), Image.LANCZOS)


def mirrored(patch: Image.Image, size=2) -> Image.Image:
    """A seamless `size` x `size` cells picture from one patch of a cell (mirrored)."""
    p = patch.convert("RGB").resize((CELL, CELL), Image.LANCZOS)
    top = Image.new("RGB", (CELL * 2, CELL))
    top.paste(p, (0, 0))
    top.paste(p.transpose(Image.FLIP_LEFT_RIGHT), (CELL, 0))
    quad = Image.new("RGB", (CELL * 2, CELL * 2))
    quad.paste(top, (0, 0))
    quad.paste(top.transpose(Image.FLIP_TOP_BOTTOM), (0, CELL))
    return quad


def tiled(quad: Image.Image, cols: int, rows: int) -> Image.Image:
    out = Image.new("RGB", (cols * CELL, rows * CELL))
    for y in range(0, rows * CELL, quad.height):
        for x in range(0, cols * CELL, quad.width):
            out.paste(quad, (x, y))
    return out


def water(seed: int) -> Image.Image:
    """A 2 x 2 cells picture of sea: blue with soft wave highlights, drawn here (no source art)."""
    rng = np.random.default_rng(seed)
    n = CELL * 2
    base = np.zeros((n, n, 3), np.float64)
    base[:] = (44, 118, 190)
    img = Image.fromarray(base.astype(np.uint8))
    d = ImageDraw.Draw(img)
    for _ in range(9):
        x, y = int(rng.integers(0, n)), int(rng.integers(0, n))
        w = int(rng.integers(18, 40))
        for dx in (-n, 0, n):
            for dy in (-n, 0, n):
                d.line([(x + dx, y + dy), (x + dx + w, y + dy)], fill=(120, 190, 236), width=3)
                d.line([(x + dx + 6, y + dy + 6), (x + dx + w - 8, y + dy + 6)], fill=(28, 90, 160), width=3)
    return noise(img.filter(ImageFilter.GaussianBlur(1.1)), 2, seed + 40)


class Stamp:
    def __init__(self, name, img, walk="free", doors=(), note="", cap=None, qwalk=None, high=False, counter=None):
        self.name = name
        self.img = img.convert("RGB")
        self.cols, self.rows = img.width // CELL, img.height // CELL
        assert img.width % CELL == 0 and img.height % CELL == 0, name
        self.walk = walk  # "free", "wall", or a function (col, row) -> bool wall
        self.doors = list(doors)  # (col, row) cells of the doorway
        self.note = note
        self.cap = cap
        self.qwalk = qwalk  # optional (quarter col, quarter row) -> bool wall, for a finer walk than the cell's
        self.high = high  # every wall of the stamp is a high wall (the sky, the edge of the world)
        self.counter = counter  # optional (quarter col, quarter row) -> bool: a wall that is a shop's counter

    def quarter(self, qc, qr) -> bool:
        if self.qwalk:
            return bool(self.qwalk(qc, qr))
        return self.wall(qc // 2, qr // 2)

    def wall(self, c, r) -> bool:
        if callable(self.walk):
            return bool(self.walk(c, r))
        return self.walk == "wall"


class Maker:
    def __init__(self, sheets: Path):
        self.sh = Sheets(sheets)
        self.stamps: list[Stamp] = []
        self.pave = [mirrored(self.sh.get("T-city").crop(b)) for b in
                     [(1250, 60, 1314, 124), (1330, 130, 1394, 194), (1260, 150, 1324, 214), (1400, 40, 1464, 104)]]
        self.grass = [mirrored(self.sh.get("T-roads").crop(b)) for b in
                      [(990, 385, 1054, 449), (1100, 470, 1164, 534), (1020, 580, 1084, 644), (1130, 620, 1194, 684)]]
        self.asphalt = [mirrored(self.sh.get("T-city").crop(b)) for b in
                        [(100, 100, 164, 164), (150, 170, 214, 234), (90, 200, 154, 264)]]
        self.sand = [mirrored(self.sh.get("T-roads").crop(b)) for b in
                     [(95, 770, 159, 834), (210, 790, 274, 854), (240, 860, 304, 924)]]

    def add(self, name, img, **kw):
        self.stamps.append(Stamp(name, img, **kw))
        return self.stamps[-1]

    # ground
    def ground(self):
        for i, q in enumerate(self.pave[:3]):
            self.add(f"pave{i}", q)
        for i, q in enumerate(self.grass[:3]):
            self.add(f"grass{i}", q)
        for i, q in enumerate(self.asphalt[:2]):
            self.add(f"asphalt{i}", q)
        for i, q in enumerate(self.sand[:2]):
            self.add(f"sand{i}", q)

    def sea(self):
        for i in range(2):
            self.add(f"sea{i}", water(i + 1), walk="wall", cap=5)
        # the shore: sand below, sea above, with a foam line
        sand = tiled(self.sand[0], 2, 2)
        sea = water(7)
        shore = sand.copy()
        mask = Image.new("L", shore.size, 0)
        d = ImageDraw.Draw(mask)
        pts = [(0, 0), (shore.width, 0)]
        for x in range(shore.width, -1, -8):
            pts.append((x, 54 + int(7 * np.sin(x / 10.0))))
        d.polygon(pts, fill=255)
        mask = mask.filter(ImageFilter.GaussianBlur(1.6))
        shore.paste(sea, (0, 0), mask)
        foam = Image.new("L", shore.size, 0)
        fd = ImageDraw.Draw(foam)
        for x in range(0, shore.width, 4):
            y = 54 + int(7 * np.sin(x / 10.0))
            fd.ellipse([x - 3, y - 2, x + 5, y + 4], fill=190)
        foam = foam.filter(ImageFilter.GaussianBlur(1.2))
        shore.paste(Image.new("RGB", shore.size, (232, 244, 250)), (0, 0), foam)
        self.add("shore", shore, walk=lambda c, r: r == 0, cap=8)

    def building(self, name, sheet, box, ground, cols=None, rows=None, door=None, wall=None, keep_bg=False,
                 cap=None):
        el = cut(self.sh, sheet, box, keep_bg)
        cols = cols or max(3, round(el.width / CELL))
        rows = rows or max(3, round(el.height / CELL))
        el = fit(el, cols, rows)
        base = tiled(ground, cols, rows).convert("RGBA")
        base.alpha_composite(el)
        # `door` names the cells of the bottom row (the steps); the doorway is the cell above each, and both are free
        door = door or [(cols // 2, rows - 1)]
        free = set(door) | {(c, r - 1) for c, r in door}
        if wall is None:
            def wall_fn(c, r, free=free):
                return (c, r) not in free
        else:
            wall_fn = wall
        doorways = [(c, r - 1) for c, r in door]
        self.add(name + "_solid", base, walk="wall", cap=cap)  # the same picture, the doorway closed
        return self.add(name, base, walk=wall_fn, doors=doorways, cap=cap)

    def prop(self, name, sheet, box, ground, cols, rows, wall=True, cap=None):
        el = fit(cut(self.sh, sheet, box), cols, rows)
        base = tiled(ground, cols, rows).convert("RGBA")
        base.alpha_composite(el)
        return self.add(name, base, walk="wall" if wall else "free", cap=cap)


    def piece(self, name, sheet, box, cols, rows, walk="free", cap=None, turns=0, flip=False, inset=0):
        """A ground piece (a road, a park): the element's rectangle scaled to whole cells, then turned."""
        el = cut(self.sh, sheet, box, keep_bg=True).convert("RGB")
        if inset:  # the sheet's patches have a pale rim: cut it off, so that stamps of a field join without a grid
            el = el.crop((inset, inset, el.width - inset, el.height - inset))
        el = el.resize((cols * CELL, rows * CELL), Image.LANCZOS)
        if flip:
            el = el.transpose(Image.FLIP_TOP_BOTTOM)
        if turns:
            el = el.rotate(90 * turns, expand=True)
        return self.add(name, el, walk=walk, cap=cap)


def rotate(img: Image.Image, quarter_turns: int) -> Image.Image:
    return img.rotate(90 * quarter_turns, expand=True)


def install(out: Path, dest: Path, which: str) -> None:
    """Copies the set `which` that field-stamps.py wrote into `out` to `dest` (the pack's `tiles/<set>`): a solid twin of a
    building draws with its building's pictures, the HD pictures are named `<stamp>.hd.png` and the PNGs are written again,
    smaller."""
    import re
    nl = chr(10)
    at4x = chr(64) + "4x"  # the suffix field-stamps.py gives the HD pictures
    dest.mkdir(parents=True, exist_ok=True)
    for old in dest.glob("*"):
        old.unlink()
    text = (out / f"{which}.toml").read_text(encoding="utf-8")
    twins = set(re.findall(r'name = "(\w+)_solid"', text))
    for twin in twins:
        text = text.replace(f'picture = "{twin}_solid.png"', f'picture = "{twin}.png"')
        text = text.replace(f'hd = "{twin}_solid{at4x}.png"', f'hd = "{twin}{at4x}.png"')
    text = text.replace(at4x + '.png"', '.hd.png"')
    # the pack reads the paths of a set relative to the pack's root
    prefix = "/".join(dest.parts[-2:])
    text = re.sub(r'^(palette|picture|hd) = "', lambda m: f'{m.group(1)} = "{prefix}/', text, flags=re.M)
    with open(dest / f"{which}.toml", "w", encoding="utf-8", newline=nl) as f:
        f.write(text)
    pal = (out / f"{which}.pal.toml").read_bytes().replace(bytes([13, 10]), bytes([10]))
    (dest / f"{which}.pal.toml").write_bytes(pal)
    for png in sorted(out.glob("*.png")):
        stem = png.name[: -len(".png")]
        hd = stem.endswith(at4x)
        name = stem[: -len(at4x)] if hd else stem
        if name.endswith(".preview") or (name.endswith("_solid") and name[: -len("_solid")] in twins):
            continue
        Image.open(png).save(dest / (name + (".hd.png" if hd else ".png")), optimize=True)


def main() -> int:
    args = sys.argv[1:]
    if args and args[0] == "--install":
        install(Path(args[1]), Path(args[2]), args[3])
        return 0
    designer = Path(args[args.index("--designer") + 1]) if "--designer" in args else None
    if len(args) < 2:
        print(__doc__)
        return 2
    sheets, work = Path(args[0]), Path(args[1])
    which = args[args.index("--set") + 1] if "--set" in args else "city"
    work.mkdir(parents=True, exist_ok=True)
    m = Maker(sheets)
    SETS[which](m)
    # pack into one source sheet
    W = 1792
    x = y = rowh = 0
    placed = []
    for s in sorted(m.stamps, key=lambda s: -s.rows):
        w, h = s.cols * CELL, s.rows * CELL
        if x + w > W:
            x, y, rowh = 0, y + rowh, 0
        placed.append((s, x, y))
        x += w
        rowh = max(rowh, h)
    H = y + rowh
    sheet = Image.new("RGB", (W, H), (255, 0, 255))
    lines = [f'set = "{which}"', 'source = "source.png"', ""]
    info = {}
    for s, px, py in placed:
        sheet.paste(s.img, (px, py))
        quarters = []
        for qr in range(s.rows * 2):
            words = []
            for qc in range(s.cols * 2):
                word = "free"
                if s.quarter(qc, qr):
                    word = "high_wall" if s.high else "wall"
                    if s.counter and s.counter(qc, qr):
                        word = "counter"
                words.append(word)
            quarters.append(" ".join(words))
        lines += ["[[stamp]]", f'name = "{s.name}"', f"rect = [{px}, {py}, {s.cols * CELL}, {s.rows * CELL}]",
                  "walk = [" + ", ".join(f'"{q}"' for q in quarters) + "]"]
        if s.cap:
            lines.append(f"max_tiles = {s.cap}")
        lines.append("")
        info[s.name] = {"cols": s.cols, "rows": s.rows, "doors": s.doors,
                        "wall": [[int(s.quarter(2 * c, 2 * r) and s.quarter(2 * c + 1, 2 * r + 1)) for c in range(s.cols)]
                                 for r in range(s.rows)],
                        "qwall": [[int(s.quarter(qc, qr)) for qc in range(2 * s.cols)] for qr in range(2 * s.rows)]}
    if designer:
        export_designer(m, designer)
    sheet.save(work / "source.png")
    (work / f"{which}.layout.toml").write_text("\n".join(lines) + "\n", encoding="utf-8")
    (work / f"{which}.stamps.json").write_text(json.dumps(info, indent=1), encoding="utf-8")
    print(f"{which}: {len(placed)} stamps, sheet {W} x {H}")
    return 0


# ---------------------------------------------------------------------------------------------------------------------
# The island city. Streets are 5 cells wide (the asphalt with a sidewalk of one and a half cells on each side), every piece
# of a street is scaled to that width so that the pieces join; the buildings are cut from the sheets, set on a lawn
# (houses) or a pavement (towers and shops), and each stands once as a solid scenery twin (`<name>_solid`) and, for the few
# with an inside, with its doorway open.

# (name, sheet, rough box, ground, cols, rows, door cells of the bottom row, tile cap)
BUILDINGS = [
    ("shop", "T-city", (480, 600, 960, 995), "P", 6, 5, [(2, 4), (3, 4)], 12),
    ("house_red", "T-city", (30, 600, 450, 995), "G", 5, 6, [(2, 5)], 12),
    ("dome", "T-city", (985, 600, 1470, 995), "G", 7, 6, [(3, 5)], 13),
    ("apartments", "T-city-b", (25, 55, 375, 480), "P", 4, 6, [(2, 5)], 11),
    ("glass_tower", "T-city-b", (415, 55, 735, 485), "P", 4, 7, [(2, 6)], 9),
    ("dome_yellow", "T-city-b", (780, 55, 1115, 480), "G", 5, 6, [(2, 5)], 11),
    ("diner", "T-city-b", (1155, 55, 1500, 480), "P", 5, 6, [(2, 5)], 11),
    ("gas", "T-city-b", (25, 545, 375, 955), "P", 5, 6, [(2, 5)], 11),
    ("bungalow", "T-city-b", (410, 545, 760, 955), "G", 5, 6, [(2, 5)], 12),
    ("clinic", "T-city-b", (800, 540, 1130, 950), "P", 5, 6, [(2, 5)], 11),
    ("townhouses", "T-city-b", (1160, 540, 1500, 950), "G", 5, 5, [(1, 4), (3, 4)], 10),
    ("sky_white", "T-city-c", (30, 30, 255, 625), "P", 3, 9, [(1, 8)], 9),
    ("sky_green", "T-city-c", (290, 30, 475, 625), "P", 3, 9, [(1, 8)], 9),
    ("sky_orange", "T-city-c", (500, 30, 700, 625), "P", 3, 8, [(1, 7)], 8),
    ("sky_office", "T-city-c", (720, 30, 1065, 625), "P", 5, 8, [(2, 7)], 11),
    ("sky_blue", "T-city-c", (1085, 30, 1190, 625), "P", 2, 9, [(1, 8)], 6),
    ("sky_twin", "T-city-c", (1210, 30, 1505, 625), "P", 4, 8, [(1, 7), (2, 7)], 11),
]
ENTERABLE = {"shop", "house_red", "clinic"}  # the buildings that keep an open doorway (the others are scenery)


def buildings(m: Maker, names=None, soot=False):
    grounds = {"P": m.pave[0], "G": m.grass[0]}
    for name, sheet, box, ground, cols, rows, door, cap in BUILDINGS:
        if names is not None and name not in names:
            continue
        b = m.building(name, sheet, box, grounds[ground], cols=cols, rows=rows, door=door, cap=cap)
        if soot:
            b.img = grime(b.img, 0.8, seed=cols * 7 + rows)
            twin = m.stamps[-2]
            twin.img = b.img
    # the ship (a round spaceship on its landing pad: the door cells are its steps)
    if names is None or "ship" in names:
        m.building("ship", "T-city-c", (1085, 640, 1505, 995), m.pave[0], cols=6, rows=5, door=[(2, 4), (3, 4)], cap=14,
                   wall=lambda c, r: 1 <= c <= 4 and r <= 3 and not (r == 3 and c in (2, 3)))
    if names is None:
        m.add("kiosk", fit(cut(m.sh, "T-city-b", (1160, 250, 1500, 445), keep_bg=True).convert("RGB"), 5, 3), walk="wall",
              cap=10)


def _mirror_tile(strip: Image.Image, length: int, vertical: bool) -> Image.Image:
    """A strip repeated (each repeat mirrored) to `length` pixels along its axis."""
    w, h = strip.size
    out = Image.new("RGB", (w, length) if vertical else (length, h))
    k, pos = 0, 0
    while pos < length:
        piece = strip if k % 2 == 0 else strip.transpose(Image.FLIP_TOP_BOTTOM if vertical else Image.FLIP_LEFT_RIGHT)
        out.paste(piece, (0, pos) if vertical else (pos, 0))
        pos += h if vertical else w
        k += 1
    return out


def dashes(img: Image.Image, vertical: bool, centre: float, period=1.5, start=0.35, length=0.8) -> Image.Image:
    d = ImageDraw.Draw(img)
    along = img.height if vertical else img.width
    pos = start * CELL
    while pos < along:
        a, b = pos, min(along, pos + length * CELL)
        if vertical:
            d.rectangle([centre * CELL - 3, a, centre * CELL + 3, b], fill=(226, 222, 206))
        else:
            d.rectangle([a, centre * CELL - 3, b, centre * CELL + 3], fill=(226, 222, 206))
        pos += period * CELL
    return img


def roads(m: Maker, soot=False, craters=False):
    """The streets: pieces of 5 x 5 cells (a street is 5 cells: the asphalt, 1.7 cells wide, with a sidewalk on each side).
    The crossing and the roundabout are the sheet's own; the straight pieces, the T-junctions and the curves are made from the
    crossing's arms, so that every piece joins the next. Named by the arms they have (`tee_s` has no road to the south)."""
    R = "T-roads"
    cross = m.piece("cross", R, (470, 50, 750, 330), 5, 5, cap=10)
    X = cross.img
    # the arms of the crossing, as strips
    v_src = X.crop((0, 3, 5 * CELL, 42))  # the clean top of the northern arm: sidewalk, asphalt, sidewalk
    h_src = X.crop((3, 0, 42, 5 * CELL))  # the clean left of the western arm
    VC, HC = 2.57, 2.72  # the centre line of the vertical and of the horizontal street, in cells

    def vroad(rows):
        return dashes(_mirror_tile(v_src, rows * CELL, True), True, VC)

    def hroad(cols):
        return dashes(_mirror_tile(h_src, cols * CELL, False), False, HC)

    def paste(base, patch, x, y):
        out = base.copy()
        out.paste(patch, (x, y))
        return out

    def rounded(img, corner):
        """The sharp outer corner of the asphalt rounded off with sidewalk (corner: 'sw', 'se', 'nw', 'ne')."""
        out = img.copy()
        x0, x1, y0, y1 = int(1.75 * CELL), int(3.39 * CELL), int(1.84 * CELL), int(3.61 * CELL)
        r = int(0.8 * CELL)
        mask = Image.new("L", img.size, 0)
        md = ImageDraw.Draw(mask)
        cx = x0 if corner[1] == "w" else x1
        cy = y1 if corner[0] == "s" else y0
        sx = 1 if corner[1] == "w" else -1
        sy = -1 if corner[0] == "s" else 1
        md.rectangle([min(cx, cx + sx * r), min(cy, cy + sy * r), max(cx, cx + sx * r), max(cy, cy + sy * r)], fill=255)
        ccx, ccy = cx + sx * r, cy + sy * r
        md.ellipse([ccx - r, ccy - r, ccx + r, ccy + r], fill=0)
        fill = tiled(m.pave[1], 5, 5)
        out.paste(fill, (0, 0), mask.filter(ImageFilter.GaussianBlur(0.8)))
        span = {"sw": (90, 180), "se": (0, 90), "nw": (180, 270), "ne": (270, 360)}[corner]
        ImageDraw.Draw(out).arc([ccx - r, ccy - r, ccx + r, ccy + r], span[0], span[1], fill=(170, 154, 126), width=4)
        return out

    s = m.add("cross_", X)  # placeholder removed below
    m.stamps.remove(s)
    # tees: the crossing with the arm to one side replaced by the street's sidewalk
    hb = hroad(5)
    vb = vroad(5)
    tee_s = paste(X, hb.crop((0, int(3.55 * CELL), 5 * CELL, 5 * CELL)), 0, int(3.55 * CELL))
    tee_n = paste(X, hb.crop((0, 0, 5 * CELL, int(1.78 * CELL))), 0, 0)
    tee_e = paste(X, vb.crop((int(3.45 * CELL), 0, 5 * CELL, 5 * CELL)), int(3.45 * CELL), 0)
    tee_w = paste(X, vb.crop((0, 0, int(1.7 * CELL), 5 * CELL)), 0, 0)
    for name, img in (("tee_s", tee_s), ("tee_n", tee_n), ("tee_e", tee_e), ("tee_w", tee_w)):
        m.add(name, img, cap=9)
    # curves: two arms replaced; the outer corner rounded
    sb = hb.crop((0, int(3.55 * CELL), 5 * CELL, 5 * CELL))
    nb = hb.crop((0, 0, 5 * CELL, int(1.78 * CELL)))
    eb = vb.crop((int(3.45 * CELL), 0, 5 * CELL, 5 * CELL))
    wb = vb.crop((0, 0, int(1.7 * CELL), 5 * CELL))
    y_s, y_n, x_e, x_w = int(3.55 * CELL), 0, int(3.45 * CELL), 0
    for name, (a, b), corner in (("curve_ne", (sb, wb), "sw"), ("curve_nw", (sb, eb), "se"),
                                 ("curve_se", (nb, wb), "nw"), ("curve_sw", (nb, eb), "ne")):
        img = paste(X, a, 0, y_s if a is sb else 0)
        img = paste(img, b, x_e if b is eb else 0, 0)
        m.add(name, rounded(img, corner), cap=9)
    m.piece("roundabout", R, (25, 25, 445, 445), 5, 5, cap=16)
    m.stamps[-1].qwalk = lambda qc, qr: (qc - 4.5) ** 2 + (qr - 4.5) ** 2 <= 2.5 ** 2
    m.piece("cul_s", R, (1275, 50, 1505, 330), 5, 5, cap=9)  # the turning circle, the road comes from the south
    m.piece("cul_e", R, (1275, 50, 1505, 330), 5, 5, cap=9, turns=1)
    for rows in (3, 2, 1):
        m.add(f"road_v{rows}", vroad(rows), cap=6)
        m.add(f"road_h{rows}", hroad(rows), cap=6)
    if soot:
        for st in m.stamps:
            if st.name.startswith(("cross", "tee_", "curve_", "road_", "roundabout", "cul_")):
                st.img = grime(st.img, 0.78, seed=len(st.name) * 3 + st.cols, cracks=True)
    # the car park, and the end of the street: asphalt that gives way to a dirt path (grimed in the ruins)
    def extra(name, img, cap):
        m.add(name, grime(img, 0.78, seed=len(name) * 7, cracks=True) if soot else img, cap=min(cap, 5) if soot else cap)

    park = cut(m.sh, R, (365, 735, 800, 990), keep_bg=True).convert("RGB")
    extra("parking", park.resize((6 * CELL, 3 * CELL), Image.LANCZOS), 10)
    # the end of the street: asphalt that gives way to a dirt path with grass on both sides (5 x 5, then 2 x 5 a stamp)
    grass = tiled(m.grass[0], 5, 5)
    sand = tiled(m.sand[0], 5, 5)
    mask = Image.new("L", (5 * CELL, 5 * CELL), 0)
    ImageDraw.Draw(mask).rectangle([0, int(1.8 * CELL), 5 * CELL, int(3.65 * CELL)], fill=255)
    mask = mask.filter(ImageFilter.GaussianBlur(7))
    path = grass.copy()
    path.paste(sand, (0, 0), mask)
    end = path.copy()
    cut_x = 2 * CELL
    end.paste(hb, (0, 0))
    edge = Image.new("L", end.size, 0)
    ed = ImageDraw.Draw(edge)
    rng = np.random.default_rng(4)
    ed.rectangle([0, 0, cut_x, 5 * CELL], fill=255)
    for y in range(0, 5 * CELL, 6):
        ed.rectangle([cut_x, y, cut_x + int(rng.integers(0, 22)), y + 6], fill=255)
    edge = edge.filter(ImageFilter.GaussianBlur(3))
    out = path.copy()
    out.paste(end, (0, 0), edge)
    extra("dirt", out, 9)
    extra("dirt_h", path.crop((0, 0, 2 * CELL, 5 * CELL)), 6)





def city(m: Maker):
    m.ground()
    m.sea()
    P, G = m.pave[0], m.grass[0]
    buildings(m)
    roads(m)
    R = "T-roads"
    m.piece("park", R, (470, 355, 945, 710), 7, 5, cap=16, walk=lambda c, r: not ((c == 3 or r == 2) and (c, r) != (3, 2)))
    m.piece("meadow", R, (965, 365, 1215, 710), 4, 5, cap=6, inset=6)
    m.piece("bushes", R, (1240, 355, 1495, 710), 4, 5, cap=8, walk="wall", inset=6)
    for name, flip in (("bushes_f", Image.FLIP_LEFT_RIGHT), ("bushes_g", Image.FLIP_TOP_BOTTOM)):
        b = next(s for s in m.stamps if s.name == "bushes")
        m.add(name, b.img.transpose(flip), walk="wall", cap=8)
    palm(m, 8)
    m.prop("lamp", "T-city", (848, 330, 1028, 572), P, 1, 2, cap=3)
    m.prop("bench", "T-city", (1060, 330, 1290, 572), P, 3, 2, cap=4)
    m.prop("planter", "T-city", (630, 330, 818, 572), P, 2, 2, cap=5)
    m.prop("hydrant", "T-city", (1340, 330, 1450, 572), P, 1, 2, cap=3)
    city_more(m)
    # the set holds 512 tiles: the pieces the island city's plan does not use are left out
    m.stamps = [st for st in m.stamps if st.name not in ("asphalt0", "asphalt1", "meadow", "dirt_h")]


def palm(m: Maker, cap: int):
    """A palm on a lawn: the sheet's palm, its square of grass feathered into a lawn of the set's own."""
    src = cut(m.sh, "T-city", (330, 320, 600, 580), keep_bg=True).convert("RGB").resize((4 * CELL, 4 * CELL), Image.LANCZOS)
    mask = Image.new("L", src.size, 0)
    ImageDraw.Draw(mask).ellipse([14, 6, 4 * CELL - 14, 4 * CELL - 6], fill=255)
    mask = mask.filter(ImageFilter.GaussianBlur(14))
    base = tiled(m.grass[0], 4, 4)
    base.paste(src, (0, 0), mask)
    m.add("palm", base, walk=lambda c, r: c == 2 and r >= 2 or c in (1, 2) and r == 1, cap=cap)


# ---------------------------------------------------------------------------------------------------------------------
# The ruined city: the same streets, burnt and cracked, standing buildings with soot, shells, collapsed houses, rubble,
# fires and craters. A crater is composited onto a stretch of road (so that it has no square edge).

def grime(img: Image.Image, light=0.8, seed=1, cracks=False) -> Image.Image:
    """Soot on a picture: darker, warmer, with dark smudges and, for ground, a few cracks."""
    rng = np.random.default_rng(seed)
    a = np.array(img.convert("RGB")).astype(np.float64)
    a = a * light + np.array([10, 4, 0])
    out = Image.fromarray(np.clip(a, 0, 255).astype(np.uint8))
    layer = Image.new("RGBA", out.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    for _ in range(max(3, out.width * out.height // 20000)):
        x, y = int(rng.integers(0, out.width)), int(rng.integers(0, out.height))
        r = int(rng.integers(10, 30))
        d.ellipse([x - r, y - r // 2, x + r, y + r // 2], fill=(20, 14, 10, int(rng.integers(28, 60))))
    if cracks:
        for _ in range(max(2, out.width * out.height // 30000)):
            x, y = int(rng.integers(0, out.width)), int(rng.integers(0, out.height))
            pts = [(x, y)]
            for _ in range(int(rng.integers(3, 7))):
                x += int(rng.integers(-18, 19))
                y += int(rng.integers(-18, 19))
                pts.append((x, y))
            d.line(pts, fill=(24, 20, 18, 190), width=2)
    layer = layer.filter(ImageFilter.GaussianBlur(0.8))
    out = out.convert("RGBA")
    out.alpha_composite(layer)
    return out.convert("RGB")


def crater_on(road: Image.Image, crater: Image.Image, seed: int) -> Image.Image:
    """The crater's picture (a pit in cracked asphalt) laid on a road piece through a soft, uneven round mask."""
    rng = np.random.default_rng(seed)
    size = road.size
    big = crater.resize(size, Image.LANCZOS).convert("RGB")
    mask = Image.new("L", size, 0)
    d = ImageDraw.Draw(mask)
    cx, cy = size[0] / 2, size[1] / 2
    pts = []
    for k in range(24):
        ang = 2 * np.pi * k / 24
        rad = 0.42 * size[0] * (0.88 + 0.22 * float(rng.random()))
        pts.append((cx + rad * np.cos(ang), cy + rad * np.sin(ang)))
    d.polygon(pts, fill=255)
    mask = mask.filter(ImageFilter.GaussianBlur(10))
    out = road.copy()
    out.paste(big, (0, 0), mask)
    return out


def blend_ground(img: Image.Image, tile: Image.Image, feather=14) -> Image.Image:
    """A building's picture matched to the ground it stands on in a map: the picture's tone follows the ground tile's (the
    mean of its outer ring against the tile's mean, on the pixels that look like the ground) and its edge fades into the tile, so that no lighter lawn or pavement
    shows as a box."""
    a = np.array(img.convert("RGB")).astype(float)
    h, w = a.shape[:2]
    ring = np.zeros((h, w), bool)
    ring[:8, :] = ring[-8:, :] = ring[:, :8] = ring[:, -8:] = True
    ring_mean = a[ring].mean(0)
    gain = np.clip(np.array(tile.convert("RGB")).astype(float).reshape(-1, 3).mean(0) / ring_mean, 0.6, 1.25)
    near = np.clip(1 - np.sqrt(((a - ring_mean) ** 2).sum(2)) / 70, 0, 1)[:, :, None]  # only what looks like the ground
    a = np.clip(a * (1 + (gain - 1) * near), 0, 255)
    yy, xx = np.mgrid[0:h, 0:w]
    edge = np.minimum(np.minimum(xx, w - 1 - xx), np.minimum(yy, h - 1 - yy)).astype(float)
    alpha = np.clip(edge / feather, 0, 1)[:, :, None]
    base = np.array(tiled(tile, w // CELL, h // CELL).convert("RGB")).astype(float)
    return Image.fromarray(np.clip(a * alpha + base * (1 - alpha), 0, 255).astype(np.uint8))


def ruins(m: Maker):
    sh = m.sh
    RU = "T-ruins"
    scorch0 = mirrored(sh.get(RU).crop((1010, 790, 1074, 854)))
    scorch1 = mirrored(sh.get(RU).crop((1060, 820, 1124, 884)))
    m.add("scorch0", scorch0, cap=4)
    m.add("scorch1", scorch1, cap=4)
    for i, q in enumerate(m.pave[:2]):
        m.add(f"pave{i}", grime(q, 0.74, seed=i + 5, cracks=True), cap=4)
    m.add("grass0", grime(m.grass[0], 0.55, seed=8), cap=4)  # burnt lawn
    S = scorch0
    P = grime(m.pave[0], 0.74, seed=5, cracks=True)
    buildings(m, names={"house_red", "townhouses", "bungalow", "diner"}, soot=True)
    lawn = grime(m.grass[0], 0.55, seed=8)
    for st in m.stamps:  # the intact houses stand on the ruins' own burnt lawn, the diner on its pavement
        base = st.name[:-6] if st.name.endswith("_solid") else st.name
        if base in ("house_red", "bungalow", "townhouses"):
            st.img = blend_ground(st.img, lawn)
        elif base == "diner":
            st.img = blend_ground(st.img, P)
    roads(m, soot=True)
    # shells, collapsed houses, rubble, fires
    for n, box, wall in (("ruin_red", (1240, 40, 1500, 325), True), ("ruin_grey", (25, 365, 310, 650), True),
                         ("ruin_grey2", (1240, 690, 1500, 980), True)):
        m.prop(n, RU, box, P, 4, 4, wall=wall, cap=14)
    for n, box in (("rubble0", (335, 40, 600, 325)), ("rubble1", (625, 365, 905, 650)), ("collapse", (335, 690, 600, 980)),
                   ("bricks", (625, 690, 905, 980)), ("bricks2", (25, 690, 310, 980))):
        m.prop(n, RU, box, S, 4, 4, cap=12)
    for n, box in (("fire1", (335, 365, 600, 650)), ("fire2", (1240, 365, 1500, 650))):
        m.prop(n, RU, box, S, 4, 4, wall=False, cap=12)
    m.prop("burnt", RU, (930, 690, 1215, 980), S, 4, 4, wall=False, cap=8)
    m.prop("lamp_broken", RU, (625, 40, 905, 325), P, 4, 4, wall=False, cap=8)
    # craters in the road
    c0 = cut(sh, RU, (25, 40, 310, 325), keep_bg=True).convert("RGB")
    c1 = cut(sh, RU, (930, 365, 1215, 650), keep_bg=True).convert("RGB")
    v3 = next(s for s in m.stamps if s.name == "road_v3").img
    road_v5 = Image.new("RGB", (5 * CELL, 5 * CELL))
    road_v5.paste(v3, (0, 0))
    road_v5.paste(v3.crop((0, 0, 5 * CELL, 2 * CELL)), (0, 3 * CELL))
    for i, c in enumerate((c0, c1)):
        v = crater_on(road_v5, c, i + 1)
        m.add(f"crater_v{i}", v, walk=lambda c, r: 1 <= c <= 3 and 1 <= r <= 3, cap=16)
        m.add(f"crater_h{i}", v.rotate(90, expand=True), walk=lambda c, r: 1 <= c <= 3 and 1 <= r <= 3, cap=16)
    # the green: bushes (burnt back), a sooty palm stump
    m.piece("bushes", "T-roads", (1240, 355, 1495, 710), 4, 5, cap=8, walk="wall", inset=6)
    b = m.stamps[-1]
    b.img = grime(b.img, 0.5, seed=3)
    m.add("bushes_f", b.img.transpose(Image.FLIP_LEFT_RIGHT), walk="wall", cap=8)
    m.add("bushes_g", b.img.transpose(Image.FLIP_TOP_BOTTOM), walk="wall", cap=8)
    ruins_more(m)


# ---------------------------------------------------------------------------------------------------------------------
# The insides: each room is one picture from the chapter's painted sheets (16 x 16 cells), with the walk drawn over
# the furniture and the walls, in the sheet's pixels (1024 x 1024): the shapes that cannot be walked on.

ROOM_SHEETS = {
    # sheet, crop box (the room's frame in the sheet), shapes (the sheet's pixels): ("r", x0, y0, x1, y1) a rectangle,
    # ("out_ellipse", cx, cy, rx, ry) everything outside an ellipse; `gap` the doorway that stays free
    "shop": ("I-shop", (8, 10, 1012, 1000), [
        ("r", 0, 0, 1024, 172), ("r", 0, 0, 48, 1024), ("r", 972, 0, 1024, 1024), ("r", 0, 893, 410, 1024),
        ("r", 612, 893, 1024, 1024), ("r", 282, 172, 640, 232), ("r", 640, 172, 790, 250), ("r", 798, 172, 908, 335),
        ("r", 50, 172, 114, 226), ("r", 926, 172, 975, 226), ("r", 48, 238, 130, 792), ("r", 48, 768, 120, 890),
        ("r", 893, 350, 975, 797), ("r", 908, 758, 975, 890), ("r", 318, 262, 568, 414), ("r", 575, 275, 775, 430)]),
    "ship": ("I-ship", (0, 0, 1024, 1024), [
        ("out_ellipse", 505, 528, 438, 388), ("r", 395, 97, 632, 190), ("r", 188, 65, 350, 245), ("r", 672, 115, 752, 215),
        ("r", 735, 180, 842, 290), ("r", 80, 315, 222, 478), ("r", 80, 550, 150, 720), ("r", 858, 383, 945, 525),
        ("r", 840, 560, 935, 738), ("r", 432, 285, 585, 600)], ("r", 425, 880, 590, 1024)),
    "house": ("I-house", (0, 0, 1024, 1024), [
        ("r", 0, 0, 1024, 150), ("r", 0, 0, 44, 1024), ("r", 982, 0, 1024, 1024), ("r", 0, 925, 405, 1024),
        ("r", 605, 925, 1024, 1024), ("r", 58, 150, 230, 215), ("r", 555, 150, 615, 190), ("r", 772, 140, 850, 290),
        ("r", 850, 150, 985, 290), ("r", 925, 290, 985, 445), ("r", 100, 322, 150, 360), ("r", 180, 248, 472, 397),
        ("r", 42, 375, 122, 675), ("r", 258, 465, 420, 580), ("r", 700, 568, 905, 812)]),
    "clinic": ("I-clinic", (0, 0, 1024, 1024), [
        ("r", 0, 0, 1024, 145), ("r", 0, 0, 36, 1024), ("r", 990, 0, 1024, 1024), ("r", 0, 935, 415, 1024),
        ("r", 610, 935, 1024, 1024), ("r", 62, 145, 230, 175), ("r", 58, 165, 285, 435), ("r", 752, 165, 965, 435),
        ("r", 55, 515, 112, 705), ("r", 55, 596, 335, 705), ("r", 275, 540, 335, 596), ("r", 78, 812, 320, 910),
        ("r", 912, 825, 978, 925), ("r", 925, 497, 990, 820), ("r", 675, 556, 880, 805)]),
}


# The counter of the rooms that have one, in the room's pixels (1024 x 1024): its walls are walked up to and talked over.
ROOM_COUNTERS = {"shop": (318, 262, 568, 414), "store": (175, 243, 830, 412), "clinic": (55, 515, 335, 705)}


def room_mask(shapes, size=1024):
    mask = Image.new("L", (size, size), 0)
    d = ImageDraw.Draw(mask)
    for s in shapes:
        if s[0] == "r":
            d.rectangle([s[1], s[2], s[3] - 1, s[4] - 1], fill=255)
        elif s[0] == "out_ellipse":
            _, cx, cy, rx, ry = s
            hole = Image.new("L", (size, size), 255)
            ImageDraw.Draw(hole).ellipse([cx - rx, cy - ry, cx + rx, cy + ry], fill=0)
            mask = Image.fromarray(np.maximum(np.array(mask), np.array(hole)))
            d = ImageDraw.Draw(mask)
    return mask


def room(m: Maker, key: str):
    sheet, box, shapes, *gap = ROOM_SHEETS[key]
    img = m.sh.get(sheet).crop(box).resize((16 * CELL, 16 * CELL), Image.LANCZOS)
    sx, sy = 1024 / (box[2] - box[0]), 1024 / (box[3] - box[1])
    mask = room_mask(shapes)
    if gap:
        g = gap[0]
        ImageDraw.Draw(mask).rectangle([g[1], g[2], g[3], g[4]], fill=0)
    # the doorway of the bottom wall stays open: the rectangles above stop at its sides
    q = np.array(mask.resize((32, 32), Image.BOX)).astype(float) / 255.0

    def qwalk(qc, qr):
        return q[qr, qc] >= 0.42

    counter = None
    if key in ROOM_COUNTERS:
        x0, y0, x1, y1 = ROOM_COUNTERS[key]

        def counter(qc, qr):
            return x0 <= qc * 32 + 16 < x1 and y0 <= qr * 32 + 16 < y1

    m.add("room", img, qwalk=qwalk, cap=470, counter=counter)
    m.add("void", noise(Image.new("RGB", (CELL, CELL), (14, 12, 22)), 6, 12), walk="wall", cap=1)


def room_shop(m): room(m, "shop")
def room_ship(m): room(m, "ship")
def room_house(m): room(m, "house")
def room_clinic(m): room(m, "clinic")


def noise(img: Image.Image, amount=5, seed=1) -> Image.Image:
    rng = np.random.default_rng(seed)
    a = np.array(img).astype(int)
    a += rng.integers(-amount, amount + 1, a.shape[:2])[:, :, None]
    return Image.fromarray(np.clip(a, 0, 255).astype(np.uint8))


# ---------------------------------------------------------------------------------------------------------------------
# Stamp sets made from the pieces of the painted sheets, chosen by hand (`tools/mods/androids-city-maps.py`'s successor
# `layout-to-map.py` builds a map from a designer's layout of them). A piece's rough box on a sheet is trimmed to the element
# (the sheet's flat grey is the background), then scaled to whole cells.

def trimmed(sh: Sheets, name: str, box, inset=0) -> Image.Image:
    """The element in the rough `box`: the box cut down to what differs from the sheet's background grey."""
    im = sh.get(name).crop(box)
    a = np.array(im).astype(int)
    bg = np.array(sh.get(name).getpixel((box[0] + 2, box[1] + 2)))
    diff = np.abs(a - bg).max(2) > 20
    diff = ndi.binary_opening(diff, iterations=2)
    ys, xs = np.where(diff)
    x0, x1, y0, y1 = xs.min(), xs.max() + 1, ys.min(), ys.max() + 1
    out = im.crop((x0 + inset, y0 + inset, x1 - inset, y1 - inset))
    return out


def grab(m: Maker, name, sheet, box, cols, rows, inset=0, walk="free", cap=None, qwalk=None, high=False, flip=None):
    el = trimmed(m.sh, sheet, box, inset).resize((cols * CELL, rows * CELL), Image.LANCZOS)
    if flip:
        el = el.transpose(flip)
    st = m.add(name, el, walk=walk, cap=cap, qwalk=qwalk, high=high)
    return st


def exact(m: Maker, name, sheet, box, cols, rows, walk="free", cap=None, qwalk=None, high=False):
    """A box that is cut as it is (the element's own frame is the stamp)."""
    el = m.sh.get(sheet).crop(box).resize((cols * CELL, rows * CELL), Image.LANCZOS)
    return m.add(name, el, walk=walk, cap=cap, qwalk=qwalk, high=high)


def doored(m: Maker, name, img, door, cap=None):
    """A building picture as two stamps: `<name>_solid` (scenery) and `<name>` with the doorway (the door cells of the
    bottom row and the cells above them) open."""
    cols, rows = img.width // CELL, img.height // CELL
    free = set(door) | {(c, r - 1) for c, r in door}
    m.add(name + "_solid", img, walk="wall", cap=cap)
    return m.add(name, img, walk=lambda c, r, free=free: (c, r) not in free, doors=[(c, r - 1) for c, r in door], cap=cap)


def seam(m: Maker, sheet, box):
    """A seamless 2 x 2 cells picture of ground from a patch of the sheet."""
    return mirrored(m.sh.get(sheet).crop(box))


def city_more(m: Maker):
    """The pieces of the island city's second layout: the pier, the avenue and its ends, an S-bend, the beach's life
    and the one-cell fillers."""
    D = "T-city-d"
    grab(m, "pier", D, (24, 24, 296, 382), 2, 4, walk=lambda c, r: r == 0, cap=14)
    roads_more(m)
    # the beach's life
    exact(m, "umbrella_blue", D, (1285, 122, 1470, 340), 2, 2, walk="wall", cap=6)
    exact(m, "umbrella_red", D, (74, 436, 262, 654), 2, 2, walk="wall", cap=6)
    exact(m, "lifeguard", D, (385, 412, 548, 676), 2, 3, walk="wall", cap=8)
    exact(m, "beach_kiosk", D, (692, 452, 988, 658), 3, 2, walk="wall", cap=8)
    # one-cell fillers
    m.add("pave_s", m.pave[3].crop((0, 0, CELL, CELL)), cap=2)
    m.add("grass_s", m.grass[3].crop((0, 0, CELL, CELL)), cap=2)
    m.add("sand_s", m.sand[0].crop((0, 0, CELL, CELL)), cap=2)


def card_cut(sheet: Image.Image, box) -> Image.Image:
    """The element in the rough `box` of a sheet whose pieces lie on a flat light-grey card: RGBA, cropped to the element.
    The card is found as the grey of the box's border; everything grey and light that touches the border through grey (the
    card, its soft shadow, its edge) is dropped, then the cut is eroded a pixel so that no pale fringe stays."""
    im = sheet.crop(box).convert("RGB")
    a = np.array(im).astype(int)
    border = np.concatenate([a[0], a[-1], a[:, 0], a[:, -1]])
    card = np.median(border, axis=0)
    lum = a.mean(2)
    neutral = (a.max(2) - a.min(2)) <= 18
    near = np.abs(a - card).max(2) <= 34
    bg = (neutral & (lum > 140) & (lum < 232)) | near
    lab, _ = ndi.label(bg)
    edge = set(lab[0, :]) | set(lab[-1, :]) | set(lab[:, 0]) | set(lab[:, -1])
    edge.discard(0)
    out = np.isin(lab, list(edge))
    fg = ~out
    fg = ndi.binary_opening(fg, iterations=1)
    lab2, k = ndi.label(fg)
    if k:
        sizes = ndi.sum(fg, lab2, range(1, k + 1))
        fg = np.isin(lab2, [i + 1 for i, sz in enumerate(sizes) if sz > 150])
    fg = ndi.binary_fill_holes(ndi.binary_closing(fg, iterations=2)) & ~ndi.binary_erosion(out, iterations=0)
    fg = ndi.binary_erosion(fg, iterations=1)
    ys, xs = np.where(fg)
    rgba = np.dstack([a.astype(np.uint8), (fg * 255).astype(np.uint8)])
    return Image.fromarray(rgba[ys.min():ys.max() + 1, xs.min():xs.max() + 1], "RGBA")


def ruins_more(m: Maker):
    """The ruined city's other pieces: shells and heaps of the second sheet, and the streets of the new plan."""
    RB = "T-ruins-b"
    P = grime(m.pave[0], 0.74, seed=5, cracks=True)
    S = mirrored(m.sh.get("T-ruins").crop((1010, 790, 1074, 854)))
    m.grass_burnt = grime(m.grass[0], 0.55, seed=8)
    def on_ground(box, cols, rows, ground):
        """The element of the box, cut out of its sheet's flat grey card (the card, its shadow and its edge go: a flood from
        the box's border over the grey), laid on `ground`."""
        el = card_cut(m.sh.get(RB), box).resize((cols * CELL, rows * CELL), Image.LANCZOS)
        base = tiled(ground, cols, rows).convert("RGBA")
        base.alpha_composite(el)
        return base.convert("RGB")

    for n, box, cols, rows in (("ruin_tower", (28, 22, 345, 378), 5, 6), ("ruin_glass", (372, 22, 692, 378), 5, 6),
                               ("ruin_flats", (718, 22, 1090, 378), 6, 6), ("ruin_shop", (1150, 22, 1508, 378), 6, 6),
                               ("ruin_house", (26, 398, 332, 718), 5, 5), ("ruin_dome", (376, 398, 752, 718), 6, 5),
                               ("ruin_shell", (782, 398, 1078, 718), 5, 5), ("ruin_heap_house", (1148, 398, 1508, 718), 6, 5)):
        doored(m, n, on_ground(box, cols, rows, P), [(cols // 2, rows - 1)], cap=7)
    # the same buildings on a burnt lawn, for where a plan sets them among grass
    for n, box, cols, rows in (("ruin_house", (26, 398, 332, 718), 5, 5), ("ruin_shell", (782, 398, 1078, 718), 5, 5)):
        m.add(f"{n}_g", on_ground(box, cols, rows, m.grass_burnt), walk="wall", cap=7)
    bush = next(st for st in m.stamps if st.name == "bushes")
    m.add("bushes_3", bush.img.crop((0, 0, 4 * CELL, 3 * CELL)), walk="wall", cap=8)  # the belt of trees, three rows deep
    dirt = next(st for st in m.stamps if st.name == "dirt")
    m.add("dirt_w", dirt.img.transpose(Image.FLIP_LEFT_RIGHT), cap=9)  # the track on the west half, the street on the east half
    m.add("barrier", on_ground((30, 748, 342, 1002), 5, 4, P), walk="wall", cap=6)
    m.add("crater_big", on_ground((392, 748, 762, 1002), 6, 4, S), walk=lambda c, r: 1 <= c <= 4 and 1 <= r <= 2, cap=8)
    m.add("rubble_big", on_ground((784, 748, 1140, 1002), 6, 4, S), walk="wall", cap=8)
    grab(m, "road_cracked", RB, (1172, 762, 1508, 998), 5, 4, cap=8)
    # the streets of the new plan, burnt and cracked like the others
    roads_more(m, soot=True)
    m.add("pave_s", grime(m.pave[3].crop((0, 0, CELL, CELL)), 0.74, seed=9), cap=2)
    m.add("grass_s", grime(m.grass[3].crop((0, 0, CELL, CELL)), 0.55, seed=9), cap=2)
    # the set holds 512 tiles: the pieces the two ruined towns' plans do not use are left out
    m.stamps = [st for st in m.stamps if st.name not in ("tee_e", "curve_se", "crater_v1", "road_v1")]


def roads_more(m: Maker, soot=False):
    """The pieces of the street plan that the first set of roads lacks: the avenue and its ends, the S-bend, the dirt end, the
    car park, grimed when `soot`."""
    D = "T-city-d"
    made = []

    def add(name, img, **kw):
        made.append(m.add(name, grime(img, 0.78, seed=len(name) * 5 + 1, cracks=True) if soot else img, **kw))

    grab_img = lambda box: trimmed(m.sh, D, box)  # noqa: E731
    left, right = grab_img((664, 22, 872, 382)), grab_img((930, 22, 1184, 382))
    h = left.height
    add("road_sbend", grab_img((324, 24, 598, 382)).resize((6 * CELL, 7 * CELL), Image.LANCZOS), cap=12 if soot else 18)
    add("avenue_cap_n", left.crop((0, int(h * 0.22), left.width, int(h * 0.60))).resize((6 * CELL, 2 * CELL), Image.LANCZOS), cap=7 if soot else 12)
    add("avenue_cap_s", right.crop((0, int(h * 0.30), right.width, int(h * 0.68))).resize((6 * CELL, 2 * CELL), Image.LANCZOS), cap=7 if soot else 12)
    mid = right.crop((0, int(h * 0.14), right.width, int(h * 0.50))).resize((6 * CELL, 4 * CELL), Image.LANCZOS)
    mid = dashes(dashes(mid, True, 1.55), True, 4.45)
    add("avenue", mid, cap=7 if soot else 10)




# ---------------------------------------------------------------------------------------------------------------------
# The other settings: the wasteland and the mountains (`rocks`), Gero's cave and lab (`cavelab`), the farmland (`farm`) and the
# Lookout (`lookout`).

def rocks(m: Maker):
    T = "T-rocks"
    for i, b in enumerate([(30, 70, 100, 140), (280, 70, 350, 140), (520, 70, 590, 140)]):
        m.add(f"ground{i}", seam(m, T, b), cap=6)
    m.add("ground_s", seam(m, T, (60, 150, 124, 214)).crop((0, 0, CELL, CELL)), cap=2)
    grab(m, "path_v", T, (744, 50, 980, 286), 4, 4, cap=10, inset=3)
    grab(m, "path_corner", T, (990, 50, 1236, 286), 4, 4, cap=10, inset=3)
    grab(m, "pebbles", T, (1246, 50, 1506, 286), 4, 4, cap=12, inset=3)
    grab(m, "cliff_long", T, (16, 296, 446, 570), 8, 5, walk="wall", cap=26)
    grab(m, "cliff_corner", T, (458, 296, 676, 570), 4, 5, walk="wall", cap=16)
    grab(m, "mesa", T, (684, 296, 952, 570), 5, 5, walk="wall", cap=20)
    grab(m, "spire", T, (958, 296, 1124, 570), 3, 5, walk=lambda c, r: c == 1 and r >= 2, cap=10)
    grab(m, "boulders", T, (1130, 296, 1376, 570), 4, 5, walk=lambda c, r: r >= 1 and 0 <= c <= 3, cap=14, inset=3)
    exact(m, "rock", T, (1384, 360, 1500, 478), 2, 2, walk=lambda c, r: c == 1 and r == 1 or (c == 0 and r == 1), cap=4)
    grab(m, "cliff_cave", T, (14, 584, 354, 866), 6, 5, walk=lambda c, r: not (r == 4 and c == 2), cap=24)
    grab(m, "bush", T, (376, 676, 506, 802), 2, 2, walk=lambda c, r: r == 0, cap=4, inset=2)
    grab(m, "dead_tree", T, (520, 590, 712, 866), 3, 4, walk=lambda c, r: c == 1 and r >= 2, cap=10, inset=3)
    grab(m, "crater", T, (722, 646, 912, 840), 3, 3, cap=8, inset=2)
    grab(m, "canyon", T, (926, 584, 1134, 866), 4, 5, walk=lambda c, r: c in (0, 3), cap=16)
    grab(m, "bridge", T, (1146, 584, 1506, 970), 6, 7, walk=lambda c, r: c in (0, 5), cap=26)


def seamless(img: Image.Image) -> Image.Image:
    """A texture that tiles without a seam: the picture cross-faded with itself shifted by half its size."""
    a = np.array(img.convert("RGB")).astype(float)
    h, w = a.shape[:2]
    wy = np.sin(np.linspace(0, np.pi, h, endpoint=False)) ** 2
    wx = np.sin(np.linspace(0, np.pi, w, endpoint=False)) ** 2
    win = (wy[:, None] * wx[None, :])[:, :, None]
    shifted = np.roll(np.roll(a, h // 2, 0), w // 2, 1)
    out = a * win + shifted * (1 - win)
    return Image.fromarray(np.clip(out, 0, 255).astype(np.uint8))


def rock_top(m: Maker, cells: int, seed: int) -> Image.Image:
    """Solid rock seen from above: a patch of the rock-mass texture, darkened and made seamless."""
    tex = Image.open(m.sh.folder.parent / "textures" / "X-rockmass.png").convert("RGB")
    size = cells * CELL
    off = 64 + 192 * seed
    patch = tex.crop((off, off, off + size * 2, off + size * 2)).resize((size, size), Image.LANCZOS)
    arr = np.array(seamless(patch)).astype(float) * 0.62
    return Image.fromarray(np.clip(arr, 0, 255).astype(np.uint8))


def steel_top(m: Maker) -> Image.Image:
    """The top of a steel partition: a dark steel slab with a lighter rim on every side (so that it joins in rows and columns)."""
    plate = mirrored(m.sh.get("T-cave-lab").crop((320, 330, 400, 410)))
    base = np.array(plate.crop((0, 0, CELL, CELL))).astype(float) * 0.5 + np.array([8, 12, 20])
    img = Image.fromarray(np.clip(base, 0, 255).astype(np.uint8))
    d = ImageDraw.Draw(img)
    d.rectangle([0, 0, CELL - 1, CELL - 1], outline=(92, 104, 120), width=3)
    d.rectangle([3, 3, CELL - 4, CELL - 4], outline=(30, 38, 52), width=2)
    for x, y in ((9, 9), (CELL - 10, 9), (9, CELL - 10), (CELL - 10, CELL - 10)):
        d.ellipse([x - 2, y - 2, x + 2, y + 2], fill=(110, 120, 134))
    return img


def lab_exit(m: Maker) -> Image.Image:
    """The inner side of the lab's round vault door, on the west edge: the open door's rim on the left, a hazard-striped
    threshold, the steel floor on the right."""
    w, h = 2 * CELL, 3 * CELL
    floor = tiled(mirrored(m.sh.get("T-cave-lab").crop((320, 330, 400, 410))), 2, 3)
    img = floor.copy()
    d = ImageDraw.Draw(img)
    rim = steel_top(m)
    for y in range(0, h, CELL):
        img.paste(rim.crop((0, 0, 30, CELL)), (0, y))
    # the hazard stripes, a vertical band beside the rim
    x0, x1 = 30, 64
    d.rectangle([x0, 0, x1, h], fill=(26, 26, 28))
    for k in range(-h, h, 22):
        d.polygon([(x0, k), (x1, k - 34), (x1, k - 34 + 11), (x0, k + 11)], fill=(235, 196, 40))
        d.polygon([(x0, k + 22 - 11 + 22), (x1, k - 12 + 22), (x1, k + 22 - 1 - 11 + 22 - 22 + 22), (x0, k + 33)], fill=(26, 26, 28))
    d.line([(x1, 0), (x1, h)], fill=(70, 74, 82), width=3)
    shade = Image.new("L", (w, h), 0)
    ImageDraw.Draw(shade).rectangle([64, 0, 80, h], fill=70)
    img.paste(Image.new("RGB", (w, h), (10, 14, 22)), (0, 0), shade.filter(ImageFilter.GaussianBlur(5)))
    return img


def cavelab(m: Maker):
    T = "T-cave-lab"
    m.add("floor0", seam(m, T, (40, 70, 104, 134)), cap=5)
    m.add("floor_s", seam(m, T, (120, 140, 184, 204)).crop((0, 0, CELL, CELL)), cap=2)
    m.add("metal", seam(m, T, (320, 330, 400, 410)), cap=5)
    m.add("metal_s", seam(m, T, (410, 410, 490, 490)).crop((0, 0, CELL, CELL)), cap=2)
    grab(m, "rubble", T, (14, 28, 270, 264), 4, 4, cap=10)
    grab(m, "cliff_a", T, (294, 28, 614, 264), 5, 4, walk="wall", cap=18)
    grab(m, "cliff_b", T, (640, 28, 898, 264), 4, 4, walk="wall", cap=16)
    grab(m, "spire", T, (988, 28, 1108, 264), 2, 4, walk=lambda c, r: c == 0 and r >= 2 or c == 1 and r >= 2, cap=8)
    grab(m, "hanging_lamp", T, (1236, 28, 1404, 264), 3, 4, walk=lambda c, r: r == 0, cap=10)
    grab(m, "puddle", T, (14, 326, 270, 506), 4, 3, walk=lambda c, r: r == 1 and 1 <= c <= 2, cap=10)
    grab(m, "plates", T, (294, 298, 524, 514), 4, 4, cap=10)
    grab(m, "pipe_wall", T, (546, 298, 908, 514), 6, 4, walk="wall", cap=22)
    grab(m, "vault_door", T, (924, 278, 1246, 552), 5, 4, walk=lambda c, r: not (c == 2 and r >= 2), cap=22)
    grab(m, "tube_full", T, (1294, 274, 1472, 540), 3, 4, walk="wall", cap=14)
    grab(m, "tube_empty", T, (52, 536, 234, 788), 3, 4, walk="wall", cap=14)
    grab(m, "console", T, (286, 568, 614, 782), 6, 4, walk="wall", cap=24)
    grab(m, "wires", T, (646, 546, 860, 784), 4, 4, walk="wall", cap=16)
    grab(m, "workbench", T, (890, 574, 1226, 788), 6, 4, walk="wall", cap=22)
    grab(m, "servers", T, (1272, 552, 1512, 782), 4, 4, walk="wall", cap=20)
    grab(m, "alarm", T, (98, 842, 204, 952), 2, 2, walk=lambda c, r: r == 0, cap=5)
    grab(m, "crates", T, (360, 806, 574, 992), 3, 3, walk="wall", cap=14)
    grab(m, "lab_table", T, (640, 806, 994, 992), 6, 3, walk="wall", cap=22)
    m.add("rock_top", rock_top(m, 2, 0), walk="wall", cap=6)
    m.add("rock_top_s", rock_top(m, 1, 1), walk="wall", cap=3)
    m.add("steel_top", steel_top(m), walk="wall", cap=3)
    m.add("lab_exit_w", lab_exit(m), cap=8)


def farm(m: Maker):
    T = "T-farm"
    m.add("grass0", seam(m, T, (1074, 742, 1114, 782)), cap=5)
    m.add("grass1", seam(m, T, (1182, 742, 1222, 782)), cap=5)
    m.add("grass_s", seam(m, T, (1074, 742, 1114, 782)).crop((0, 0, CELL, CELL)), cap=2)
    m.add("dirt_s", seam(m, T, (930, 90, 994, 154)), cap=4)
    for n, b, c, r in (("crop_green", (14, 34, 232, 258), 4, 4), ("crop_brown", (248, 34, 460, 258), 4, 4),
                       ("crop_wheat", (472, 34, 680, 258), 4, 4), ("crop_veg", (690, 34, 884, 258), 3, 4)):
        grab(m, n, T, b, c, r, cap=12)
    grab(m, "dirt", T, (890, 34, 1056, 258), 3, 4, cap=8)
    grab(m, "dirt_corner", T, (1074, 34, 1292, 258), 4, 4, cap=10)
    grab(m, "dirt_cross", T, (1306, 34, 1520, 258), 4, 4, cap=10)
    grab(m, "fence_h", T, (14, 358, 232, 436), 4, 1, walk="wall", cap=6)
    grab(m, "fence_corner", T, (272, 340, 392, 494), 2, 3, walk=lambda c, r: c == 0 and r >= 1 or r == 1, cap=8)
    for n, b, c, r in (("barn", (446, 276, 680, 498), 4, 4), ("farmhouse", (690, 298, 900, 498), 4, 3),
                       ("dome_house", (912, 306, 1124, 506), 3, 3), ("windmill", (1138, 270, 1306, 508), 3, 4)):
        img = trimmed(m.sh, T, b).resize((c * CELL, r * CELL), Image.LANCZOS)
        doored(m, n, img, [(c // 2, r - 1)], cap=18)
    grab(m, "water_tower", T, (1352, 306, 1496, 496), 2, 3, walk=lambda c, r: not (r == 2 and c == 0), cap=10)
    grab(m, "haystack", T, (18, 572, 182, 746), 3, 3, walk="wall", cap=8)
    grab(m, "wagon", T, (204, 612, 392, 746), 3, 2, walk="wall", cap=8)
    grab(m, "pond", T, (418, 558, 646, 792), 4, 4, walk="wall", cap=12)
    grab(m, "stream", T, (676, 548, 846, 822), 3, 5, walk=lambda c, r: c == 1, cap=12)
    grab(m, "stream_bridge", T, (864, 580, 1042, 800), 3, 4, walk=lambda c, r: c == 1 and r not in (1, 2), cap=12)
    grab(m, "tree", T, (1062, 588, 1232, 792), 3, 3, walk=lambda c, r: c == 1 and r >= 1, cap=12)
    grab(m, "forest", T, (1256, 552, 1522, 826), 5, 5, walk="wall", cap=24)
    grab(m, "flowers", T, (22, 814, 186, 996), 3, 3, cap=8)


def lookout(m: Maker):
    T = "T-lookout"
    m.add("marble0", seam(m, T, (60, 100, 120, 160)), cap=5)
    m.add("marble_s", seam(m, T, (290, 110, 350, 170)).crop((0, 0, CELL, CELL)), cap=2)
    grab(m, "marble_a", T, (30, 76, 244, 296), 4, 4, cap=8, inset=3)
    grab(m, "marble_b", T, (258, 76, 470, 296), 4, 4, cap=8, inset=3)
    grab(m, "railing", T, (484, 118, 752, 242), 4, 2, walk=lambda c, r: r == 1, cap=8)
    grab(m, "railing_corner", T, (770, 66, 934, 292), 3, 4, walk=lambda c, r: c == 0 and r >= 2 or r == 2, cap=12)
    grab(m, "railing_long", T, (28, 800, 326, 940), 5, 2, walk=lambda c, r: r == 1, cap=10)
    grab(m, "railing_corner2", T, (352, 768, 476, 962), 2, 3, walk=lambda c, r: c == 1 or r == 1, cap=10)
    img = trimmed(m.sh, T, (952, 56, 1280, 364)).resize((5 * CELL, 5 * CELL), Image.LANCZOS)
    doored(m, "temple", img, [(2, 4)], cap=26)
    grab(m, "palm", T, (1294, 66, 1512, 360), 4, 5, walk=lambda c, r: c in (1, 2) and r >= 1, cap=14)
    grab(m, "palm_b", T, (1080, 752, 1286, 982), 3, 4, walk=lambda c, r: c == 1 and r >= 1, cap=12)
    grab(m, "planter_a", T, (28, 402, 188, 632), 2, 3, walk=lambda c, r: r >= 1, cap=8)
    grab(m, "planter_b", T, (918, 780, 1054, 956), 2, 3, walk=lambda c, r: r >= 1, cap=8)
    grab(m, "stairs", T, (214, 402, 462, 632), 4, 4, cap=10)
    garden = trimmed(m.sh, T, (482, 374, 818, 716)).resize((6 * CELL, 6 * CELL), Image.LANCZOS)
    trees = [(1.3, 1.2, .9), (4.9, 1.0, .9), (1.0, 4.0, .9), (4.2, 3.4, .6), (4.75, 4.75, .7)]
    m.add("garden", garden, cap=26, qwalk=lambda qc, qr: any(((qc + .5) / 2 - tx) ** 2 + ((qr + .5) / 2 - ty) ** 2 < tr ** 2 for tx, ty, tr in trees))
    img = trimmed(m.sh, T, (842, 374, 1226, 726)).resize((6 * CELL, 6 * CELL), Image.LANCZOS)
    m.add("clouds", img, walk="wall", high=True, cap=14)
    img = trimmed(m.sh, T, (1248, 390, 1510, 662)).resize((4 * CELL, 4 * CELL), Image.LANCZOS)
    m.add("sky", img, walk="wall", high=True, cap=10)
    img = trimmed(m.sh, T, (1304, 750, 1512, 960)).resize((3 * CELL, 3 * CELL), Image.LANCZOS)
    m.add("sky_b", img, walk="wall", high=True, cap=8)

    # the rim of the disc: four diagonal corners (the south ones are the north ones turned half round, the sky replaced
    # by the sea of clouds), the parapet's straight block, and a small piece of the sea of clouds
    L = "T-lookout-b"
    sea = next(st for st in m.stamps if st.name == "clouds").img

    def rim(box, grid):
        el = m.sh.get(L).crop(box).crop((3, 3, box[2] - box[0] - 3, box[3] - box[1] - 3)).resize((3 * CELL, 3 * CELL), Image.LANCZOS)
        return el, grid

    def to_clouds(el: Image.Image, mirror: bool) -> Image.Image:
        """The sky above the parapet (the corner as drawn, sky to the north) becomes clouds."""
        a = np.array(el).astype(int)
        h, w = a.shape[:2]
        yy, xx = np.mgrid[0:h, 0:w]
        d = (w - 1 - xx if mirror else xx) + yy  # a diagonal measure: small on the sky side
        bluish = (a[:, :, 2] - a[:, :, 0]) > 28
        sky = ((d < 0.78 * (w + h) / 2) | (bluish & (d < 0.93 * (w + h) / 2)))
        mask = Image.fromarray((sky * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(1.2))
        out = el.copy()
        out.paste(sea.crop((96, 96, 96 + w, 96 + h)), (0, 0), mask)
        return out

    def cells(rows):
        return lambda c, r: rows[r].split()[c] != "free"

    pieces = {
        "rim_nw": ((110, 756, 312, 971), ["high_wall high_wall wall", "high_wall wall free", "wall free free"]),
        "rim_ne": ((339, 756, 535, 972), ["wall high_wall high_wall", "free wall high_wall", "free free wall"]),
        "rim_sw": ((1224, 756, 1435, 972), ["wall free free", "high_wall wall free", "high_wall high_wall wall"]),
        "rim_se": ((951, 756, 1174, 972), ["free free wall", "free wall high_wall", "wall high_wall high_wall"]),
    }
    for name, (box, rows) in pieces.items():
        el, _ = rim(box, rows)
        if name in ("rim_sw", "rim_se"):  # the sheet's second pair, turned half round, with clouds for sky
            el = to_clouds(el, mirror=(name == "rim_sw")).rotate(180)
        m.add(name, el, walk=cells(rows), high=True, cap=14)
    post = m.sh.get(L).crop((584, 814, 640, 900)).resize((CELL, CELL), Image.LANCZOS)
    m.add("rim_curb", post, walk="wall", high=True, cap=4)
    # pieces of the same sea for the edges of the map: no sheet card (the 3 x 3 one is a piece of the 6 x 6), so the scale is the same
    m.add("cloud_b", sea.crop((96, 96, 96 + 3 * CELL, 96 + 3 * CELL)), walk="wall", high=True, cap=8)
    m.add("cloud_w", sea.crop((0, 100, 6 * CELL, 100 + 2 * CELL)), walk="wall", high=True, cap=8)
    m.add("cloud_w3", sea.crop((150, 200, 150 + 3 * CELL, 200 + 2 * CELL)), walk="wall", high=True, cap=5)
    for n, at in (("cloud_s", (0, 0)), ("cloud_t", (CELL * 3, CELL)), ("cloud_u", (CELL * 5 - 8, CELL * 4 - 8))):
        m.add(n, sea.crop((at[0], at[1], at[0] + CELL, at[1] + CELL)), walk="wall", high=True, cap=3)  # one-cell fillers


# The painted rooms of the later chapters (16 x 16 cells each, the walk drawn over the furniture): Goku's house, the general
# store and the capsule house's round room.
ROOM_SHEETS.update({
    "goku": ("I-goku", (0, 0, 1024, 1024), [
        ("r", 0, 0, 1024, 175), ("r", 0, 0, 50, 1024), ("r", 985, 0, 1024, 1024), ("r", 0, 893, 415, 1024),
        ("r", 605, 893, 1024, 1024), ("r", 60, 175, 258, 425), ("r", 403, 175, 592, 228), ("r", 600, 175, 740, 228),
        ("r", 785, 175, 948, 318), ("r", 900, 230, 962, 318), ("r", 284, 420, 358, 482), ("r", 240, 482, 388, 618),
        ("r", 172, 543, 245, 618), ("r", 377, 562, 452, 640), ("r", 612, 470, 808, 695), ("r", 48, 628, 140, 897),
        ("r", 880, 730, 976, 897)]),
    "store": ("I-store", (0, 0, 1024, 1024), [
        ("r", 0, 0, 1024, 175), ("r", 0, 0, 36, 1024), ("r", 990, 0, 1024, 1024), ("r", 0, 905, 415, 1024),
        ("r", 603, 905, 1024, 1024), ("r", 35, 175, 165, 238), ("r", 333, 175, 468, 208), ("r", 478, 175, 625, 208),
        ("r", 638, 175, 840, 244), ("r", 843, 175, 990, 238), ("r", 910, 238, 980, 290), ("r", 175, 243, 830, 412),
        ("r", 35, 445, 136, 650), ("r", 35, 650, 136, 892), ("r", 918, 315, 990, 690), ("r", 890, 690, 990, 922)]),
    "capsule": ("I-capsule", (0, 0, 1024, 1024), [
        ("out_ellipse", 512, 545, 448, 412), ("r", 165, 45, 326, 228), ("r", 60, 225, 312, 450), ("r", 310, 35, 376, 178),
        ("r", 668, 62, 742, 178), ("r", 728, 78, 846, 272), ("r", 835, 190, 926, 336), ("r", 918, 390, 972, 512),
        ("r", 750, 330, 920, 612), ("r", 620, 400, 722, 562), ("r", 690, 650, 872, 822), ("r", 866, 640, 936, 748),
        ("r", 124, 655, 268, 852), ("r", 44, 478, 158, 642), ("r", 254, 758, 332, 882)], ("r", 425, 892, 590, 1024)),
})


def room_goku(m): room(m, "goku")
def room_store(m): room(m, "store")
def room_capsule(m): room(m, "capsule")


def export_designer(m: Maker, dest: Path) -> None:
    """The designer's folder of the set: `<name>.hd.png` at 64 pixels a cell for every stamp and `stamps.json`, one entry
    with `name`, `file`, `cols`, `rows` and `walk` (a string of `free`, `wall` or `high_wall` words for each row of cells; a
    cell is a wall when half or more of its quarters are) and, for a building with a doorway, `doors` (the cells of its bottom
    row). A building is listed once, as its scenery (the doorway is shut) unless it has no twin."""
    dest.mkdir(parents=True, exist_ok=True)
    for old in dest.glob("*.png"):
        old.unlink()
    names = {s.name for s in m.stamps}
    out = []
    for s in m.stamps:
        if s.name.endswith("_solid"):
            continue
        solid = m.stamps[[t.name for t in m.stamps].index(s.name + "_solid")] if s.name + "_solid" in names else None
        walls = []
        for r in range(s.rows):
            words = []
            for c in range(s.cols):
                n = sum(bool(s.quarter(2 * c + a, 2 * r + b)) for a in (0, 1) for b in (0, 1))
                words.append(("high_wall" if s.high else "wall") if n >= 2 else "free")
            walls.append(" ".join(words))
        if solid:
            walls = [" ".join(["wall"] * s.cols)] * s.rows
        s.img.save(dest / f"{s.name}.hd.png", optimize=True)
        entry = {"name": s.name, "file": f"{s.name}.hd.png", "cols": s.cols, "rows": s.rows, "walk": walls}
        if solid:
            entry["doors"] = sorted({c for c, r in s.doors})
        out.append(entry)
    (dest / "stamps.json").write_text(json.dumps(out, indent=1), encoding="utf-8")
    print(f"designer folder {dest}: {len(out)} stamps")


SETS = {"city": city, "ruins": ruins, "room_shop": room_shop, "room_ship": room_ship, "room_house": room_house,
        "room_clinic": room_clinic, "rocks": rocks, "cavelab": cavelab, "farm": farm, "lookout": lookout,
        "room_goku": room_goku, "room_store": room_store, "room_capsule": room_capsule}

# ---------------------------------------------------------------------------------------------------------------------
# Kame House: the island (set `island`, sheet `T-island`) and the room inside (set `room_kame`, sheet `I-kame`).

def sand_cut(sh: Sheets, box) -> Image.Image:
    """An element of the island sheet that stands on its own square of sand: the sand and the sheet's grey that touch the
    box's border are cut away, and the largest piece is kept."""
    a = np.array(sh.get("T-island").crop(box)).astype(int)
    r, g, b = a[..., 0], a[..., 1], a[..., 2]
    bg = background(a) | ((r > 200) & (g > 140) & (g < 235) & (b < 170) & (r - b > 70) & (r >= g))
    lab, _ = ndi.label(bg)
    edge = set(lab[0, :]) | set(lab[-1, :]) | set(lab[:, 0]) | set(lab[:, -1])
    edge.discard(0)
    fg = ndi.binary_opening(~np.isin(lab, list(edge)), iterations=1)
    lab, k = ndi.label(fg)
    fg = lab == 1 + int(np.argmax(ndi.sum(fg, lab, range(1, k + 1))))
    ys, xs = np.where(fg)
    rgba = np.dstack([a, fg * 255]).astype(np.uint8)
    return Image.fromarray(rgba[ys.min():ys.max() + 1, xs.min():xs.max() + 1], "RGBA")


def standing(el: Image.Image, cols: int, rows: int) -> Image.Image:
    """The element scaled into `cols` x `rows` cells without stretching it, standing on the bottom edge, as RGBA."""
    k = min(cols * CELL / el.width, rows * CELL / el.height)
    el = el.resize((round(el.width * k), round(el.height * k)), Image.LANCZOS)
    out = Image.new("RGBA", (cols * CELL, rows * CELL))
    out.paste(el, ((out.width - el.width) // 2, out.height - el.height), el)
    return out


def on(ground: Image.Image, el: Image.Image) -> Image.Image:
    base = tiled(ground, el.width // CELL, el.height // CELL).convert("RGBA")
    base.alpha_composite(el)
    return base


def body_cells(el: Image.Image, share: float):
    """The cells of which the element covers at least `share`."""
    a = np.asarray(el)[..., 3] > 128
    return {(c, r) for r in range(el.height // CELL) for c in range(el.width // CELL)
            if a[r * CELL:(r + 1) * CELL, c * CELL:(c + 1) * CELL].mean() >= share}


def island(m: Maker):
    T = "T-island"
    sh = m.sh.get(T)

    def patch(box, size):
        return seamless(sh.crop(box).resize((size, size), Image.LANCZOS))

    sand = [patch((62, 92, 182, 212), 128), patch((70, 70, 190, 190), 128)]
    sea = [patch((488, 58, 658, 228), 128), patch((480, 66, 650, 236), 128)]
    for i in range(2):
        m.add(f"sand{i}", sand[i], cap=14)
        m.add(f"sea{i}", sea[i], walk="wall", cap=14)
    m.add("sand_s", sand[0].crop((0, 0, CELL, CELL)), cap=3)
    m.add("sea2", sea[0].crop((0, 0, CELL, CELL)), walk="wall", cap=3)

    def thing(name, el, ground, walls, cap):
        m.add(name, on(ground, el), walk=lambda c, r, walls=walls: (c, r) in walls, cap=cap)

    # Kame House, 8 x 6 cells: the door in the middle of the front (columns 3 and 4), the step under it
    house = standing(sand_cut(m.sh, (432, 540, 935, 975)), 8, 6)
    door = {(3, 4), (4, 4), (3, 5), (4, 5)}
    walls = body_cells(house, 0.3) - door
    picture = on(sand[0], house)
    m.add("kamehouse_solid", picture, walk="wall", cap=40)
    st = m.add("kamehouse", picture, walk=lambda c, r: (c, r) in walls, doors=[(3, 4), (4, 4)], cap=40)
    st.doors = [(3, 4), (4, 4)]
    for name, box, cols, rows, cap in (("palm", (830, 285, 1015, 497), 3, 3, 22), ("palms", (1058, 280, 1285, 497), 4, 3, 26),
                                       ("umbrella", (1336, 312, 1522, 497), 2, 2, 12)):
        el = standing(sand_cut(m.sh, box), cols, rows)
        # the trunk and the leaves are walls; the thin tips of the leaves and the shadow are walked under
        trunk = {(c, rows - 1) for c in range(cols) if (c, rows - 1) in body_cells(el, 0.16)}
        thing(name, el, sand[0], body_cells(el, 0.4) | trunk, cap)
    # the shells and the starfish of the second sand square, and a tuft of grass and stones of the first (walked over)
    shells = sh.crop((258, 52, 438, 232)).resize((2 * CELL, 2 * CELL), Image.LANCZOS)
    m.add("shells", shells, cap=10)
    thing("tuft", standing(sand_cut(m.sh, (28, 42, 84, 92)), 1, 1), sand[0], set(), 4)

    # a rock of the house's garden, set in the sea with a ring of foam, and mirrored
    a = np.array(sh.crop((466, 750, 522, 806))).astype(int)
    grey = ((a.max(2) - a.min(2)) < 85) & (a[..., 0] >= a[..., 1] - 6)
    grey = ndi.binary_fill_holes(ndi.binary_closing(ndi.binary_opening(grey, iterations=2), iterations=6))
    lab, k = ndi.label(grey)
    grey = lab == 1 + int(np.argmax(ndi.sum(grey, lab, range(1, k + 1))))
    ys, xs = np.where(grey)
    el = Image.fromarray(np.dstack([a, grey * 255]).astype(np.uint8)[ys.min():ys.max() + 1, xs.min():xs.max() + 1], "RGBA")
    el = el.resize((CELL - 14, min(CELL - 10, round(el.height * (CELL - 14) / el.width))), Image.LANCZOS)
    for name, rock in (("searock", el), ("searock_b", el.transpose(Image.FLIP_LEFT_RIGHT))):
        base = tiled(sea[0], 1, 1).convert("RGBA")
        foam = Image.new("L", base.size, 0)
        ImageDraw.Draw(foam).ellipse([3, CELL // 2 - 6, CELL - 3, CELL - 2], fill=210)
        base.paste(Image.new("RGB", base.size, (222, 244, 250)), (0, 0), foam.filter(ImageFilter.GaussianBlur(3)))
        base.alpha_composite(rock, (7, CELL - 6 - rock.height))
        m.add(name, base, walk="wall", cap=4)
    # the jetty: the planks and posts of the sheet's, 2 cells wide and 4 long, on the water
    a = np.array(sh.crop((138, 620, 276, 868))).astype(int)
    r, g, b = a[..., 0], a[..., 1], a[..., 2]
    wood = (r > g) & (g > b) & (r - b > 35) & ((g < 165) | (r < 228))
    wood = ndi.binary_fill_holes(ndi.binary_closing(wood, iterations=3))
    lab, k = ndi.label(wood)
    wood = lab == 1 + int(np.argmax(ndi.sum(wood, lab, range(1, k + 1))))
    ys, xs = np.where(wood)
    el = Image.fromarray(np.dstack([a, wood * 255]).astype(np.uint8)[ys.min():ys.max() + 1, xs.min():xs.max() + 1], "RGBA")
    base = tiled(sea[0], 2, 4).convert("RGBA")
    base.alpha_composite(el.resize((2 * CELL - 4, 4 * CELL - 4), Image.LANCZOS), (2, 0))
    m.add("pier", base, cap=24)


ROOM_SHEETS["kame"] = ("I-kame", (0, 0, 1024, 1024), [
    ("r", 0, 0, 1024, 218), ("r", 0, 0, 46, 1024), ("r", 980, 0, 1024, 1024), ("r", 0, 930, 420, 1024),
    ("r", 605, 930, 1024, 1024),
    ("r", 44, 218, 172, 340),  # the stairs
    ("r", 228, 218, 300, 300),  # the potted palm
    ("r", 370, 218, 614, 290),  # the shelf of magazines
    ("r", 756, 218, 824, 290), ("r", 836, 218, 972, 430),  # the lamp's table and the bed
    ("r", 46, 376, 136, 672),  # the television
    ("r", 258, 434, 374, 600), ("r", 432, 356, 556, 648),  # the coffee table and the sofa
    ("r", 724, 502, 808, 662), ("r", 806, 532, 976, 662), ("r", 912, 662, 980, 836),  # the kitchen
    ("r", 256, 696, 484, 868),  # the table and its chairs
])


def room_kame(m): room(m, "kame")


SETS["island"] = island
SETS["room_kame"] = room_kame


if __name__ == "__main__":
    sys.exit(main())
