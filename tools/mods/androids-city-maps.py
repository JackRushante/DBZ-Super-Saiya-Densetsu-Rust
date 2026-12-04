#!/usr/bin/env python3
"""Builds the Tiled maps of the island city (65), the ruined city (66) and the four insides (120 to 123) of "The Androids".

    python tools/mods/androids-city-maps.py <work folder> <maps folder> [--preview DIR] [--render DIR]

`<work folder>` holds, for each set, `<set>-src/<set>.stamps.json` (from `androids-city-stamps.py`) and `<set>/out/<stamp>.png`
and `<stamp>@4x.png` (from `field-stamps.py`). Each map is laid out here in cells of 16 x 16 pixels, cut into blocks and written
as a Tiled map whose new blocks name `stamp:cell` metatiles. The objects of a map are kept from the file being replaced, except
the ones this script places (`PEOPLE`), and the walk values come from the stamps. `--preview` draws every map with its walls;
`--render` draws the 1x picture and, if the HD art is made, the HD one (half size).

The city is designed, not scattered: a street grid of 5-cell streets (a coast road, a main avenue and a southern street,
crossed by three avenues), with blocks between them. A block holds up to two rows of buildings that face south, each row with
its own pavement lane in front (3 cells), so that no door looks at a lawn; the places between and behind them are parks,
gardens and plazas filled with palms, bushes, benches, lamps and planters. The ruined city (66) is the same streets
and blocks after the attack: `Layout.slot` puts a standing building in the city and, in the ruins, a standing one, a shell or a
heap of rubble, worse the nearer the arena in the east.
"""

import json
import random
import sys
from pathlib import Path

from PIL import Image, ImageDraw

W, H = 128, 96
BLOCK = 16
V1, V2, V3 = 40, 84, 112  # the x of the avenues (each 5 cells wide)
H0, H1, H2 = 20, 47, 70  # the y of the streets (each 5 cells high): the coast road, the main avenue, the southern street
WEST_END = 4  # the turning circles of the three streets in the west


class Canvas:
    def __init__(self, set_name: str, stamps: dict, w=W, h=H, seed=1):
        self.w, self.h = w, h
        self.set = set_name
        self.stamps = stamps
        self.cell = [[None] * w for _ in range(h)]
        self.placed = []  # (name, x, y)
        self.rng = random.Random(seed)
        self.occ = [[False] * w for _ in range(h)]  # cells of placed buildings and props
        self.keep = []  # rectangles (x, y, w, h) that decoration leaves free
        self.count = {}  # buildings of each kind placed
        self.ground_kind = [[""] * w for _ in range(h)]

    def put(self, name: str, x: int, y: int, record=True):
        info = self.stamps[name]
        cols, rows = info["cols"], info["rows"]
        assert 0 <= x and x + cols <= self.w and 0 <= y and y + rows <= self.h, f"{name} at {x}, {y} leaves the map"
        for r in range(rows):
            for c in range(cols):
                self.cell[y + r][x + c] = (name, r * cols + c)
        if not record:  # a street, the sea, a lane: no decoration goes there
            for r in range(rows):
                for c in range(cols):
                    self.ground_kind[y + r][x + c] = "road"
        if record:
            self.placed.append((name, x, y))
            for r in range(rows):
                for c in range(cols):
                    self.occ[y + r][x + c] = True

    def ground(self, x0, y0, w, h, kinds):
        """Ground in the rectangle: 2 x 2 stamps of the given kinds' variants on the global even grid, so that
        neighbouring regions join without a seam inside a stamp."""
        variants = [n for n in self.stamps if any(n.startswith(k) and n[len(k):].isdigit() for k in kinds)]
        for r in range(y0, y0 + h):
            for c in range(x0, x0 + w):
                if not (0 <= c < self.w and 0 <= r < self.h):
                    continue
                key = (c // 2) * 7919 + (r // 2) * 104729
                name = variants[random.Random(key).randrange(len(variants))]
                self.cell[r][c] = (name, (r % 2) * 2 + (c % 2))
                self.ground_kind[r][c] = kinds[0]

    def free(self, x, y, cols, rows, ground=None, margin=1) -> bool:
        if x < 0 or y < 0 or x + cols > self.w or y + rows > self.h:
            return False
        for yy in range(y - margin, y + rows + margin):
            for xx in range(x - margin, x + cols + margin):
                if not (0 <= xx < self.w and 0 <= yy < self.h):
                    continue
                if self.occ[yy][xx]:
                    return False
                if any(kx <= xx < kx + kw and ky <= yy < ky + kh for kx, ky, kw, kh in self.keep):
                    return False
                if ground and self.ground_kind[yy][xx] != ground:
                    return False
        return True

    def wall_at(self, c, r) -> bool:
        cell = self.cell[r][c]
        if cell is None:
            return False
        name, idx = cell
        info = self.stamps[name]
        return bool(info["wall"][idx // info["cols"]][idx % info["cols"]])

    def qwall_at(self, qc, qr) -> bool:
        cell = self.cell[qr // 2][qc // 2]
        if cell is None:
            return False
        name, idx = cell
        info = self.stamps[name]
        cols = info["cols"]
        return bool(info["qwall"][(idx // cols) * 2 + qr % 2][(idx % cols) * 2 + qc % 2])

    # --- streets
    def vstreet(self, x, y0, y1, craters=()):
        """A street of road_v pieces from row y0 up to (not including) y1; `craters` rows get a crater (5 rows)."""
        y = y0
        while y < y1:
            if (x, y) in craters:
                self.put(craters[(x, y)], x, y, record=False)
                y += 5
                continue
            n = min(3, y1 - y)
            self.put(f"road_v{n}", x, y, record=False)
            y += n

    def hstreet(self, y, x0, x1, craters=()):
        x = x0
        while x < x1:
            if (x, y) in craters:
                self.put(craters[(x, y)], x, y, record=False)
                x += 5
                continue
            n = min(3, x1 - x)
            self.put(f"road_h{n}", x, y, record=False)
            x += n


def blocks_of(canvas: Canvas):
    """The grid and the distinct block definitions: block (bx, by) is the 16 x 16 cells' `stamp:cell` entries."""
    defs, grid = {}, []
    for by in range(canvas.h // BLOCK):
        for bx in range(canvas.w // BLOCK):
            entries = []
            for r in range(BLOCK):
                for c in range(BLOCK):
                    cell = canvas.cell[by * BLOCK + r][bx * BLOCK + c]
                    assert cell is not None, f"cell {bx * BLOCK + c}, {by * BLOCK + r} is empty"
                    entries.append(f"{cell[0]}:{cell[1]}")
            text = ", ".join(entries)
            if text not in defs:
                defs[text] = len(defs)
            grid.append(defs[text])
    return grid, list(defs)


def write_dict(canvas: Canvas, old: dict, field_set: str) -> dict:
    grid, defs = blocks_of(canvas)
    assert len(defs) <= 120, f"{len(defs)} new blocks"
    tilesets = [old["tilesets"][0]]
    tilesets.append({
        "firstgid": 121, "name": "new", "tilecount": len(defs), "tilewidth": 256, "tileheight": 256,
        "tiles": [{"id": i, "properties": [{"name": "metatiles", "type": "string", "value": t}]}
                  for i, t in enumerate(defs)],
    })
    props = [p for p in old["properties"] if p["name"] != "field_set"]
    props.append({"name": "field_set", "type": "string", "value": field_set})
    layers = []
    for layer in old["layers"]:
        if layer["name"] == "blocks":
            layer = dict(layer, width=canvas.w // BLOCK, height=canvas.h // BLOCK, data=[121 + g for g in grid])
        layers.append(layer)
    return dict(old, tilesets=tilesets, properties=props, layers=layers,
                width=canvas.w // BLOCK, height=canvas.h // BLOCK)


def preview(canvas: Canvas, folder: Path, out: Path, scale=12, overlay=None):
    big = {}
    img = Image.new("RGB", (canvas.w * scale, canvas.h * scale))
    for name in {cell[0] for row in canvas.cell for cell in row if cell}:
        im = Image.open(folder / f"{name}@4x.png").convert("RGB")
        big[name] = im.resize((im.width * scale // 64, im.height * scale // 64), Image.LANCZOS)
    for r in range(canvas.h):
        for c in range(canvas.w):
            name, idx = canvas.cell[r][c]
            im = big[name]
            cols = im.width // scale
            sx, sy = (idx % cols) * scale, (idx // cols) * scale
            img.paste(im.crop((sx, sy, sx + scale, sy + scale)), (c * scale, r * scale))
    d = ImageDraw.Draw(img, "RGBA")
    for kind, rect in overlay or []:
        x, y, w, h = rect
        colour = {"wall": (255, 0, 0, 70), "door": (255, 255, 0, 160), "trig": (0, 255, 255, 60),
                  "npc": (255, 0, 255, 200)}[kind]
        d.rectangle([x * scale / 16, y * scale / 16, (x + w) * scale / 16, (y + h) * scale / 16], fill=colour)
    img.save(out)


def render_1x(canvas: Canvas, folder: Path, out: Path):
    """The map as the SNES picture draws it: each cell from the 1x picture of its stamp (16 pixels a cell)."""
    pics = {}
    img = Image.new("RGB", (canvas.w * 16, canvas.h * 16))
    for r in range(canvas.h):
        for c in range(canvas.w):
            name, idx = canvas.cell[r][c]
            if name not in pics:
                pics[name] = Image.open(folder / f"{name}.png").convert("RGB")
            pic = pics[name]
            cols = pic.width // 16
            x, y = (idx % cols) * 16, (idx // cols) * 16
            img.paste(pic.crop((x, y, x + 16, y + 16)), (c * 16, r * 16))
    img.save(out)


def render_hd(tiles: Path, width: int, height: int, out: Path, scale: int = 2):
    """The map's composed HD tiles (`t<x>_<y>.webp`, 1024 pixels a block) in one picture, 1/`scale` of full size."""
    side = 1024 // scale
    img = Image.new("RGB", (width * side, height * side))
    for y in range(height):
        for x in range(width):
            tile = Image.open(tiles / f"t{x}_{y}.webp").convert("RGB")
            img.paste(tile.resize((side, side), Image.LANCZOS) if scale > 1 else tile, (x * side, y * side))
    img.save(out)


def wall_overlay(canvas: Canvas):
    return [("wall", (c * 8, r * 8, 8, 8)) for r in range(canvas.h * 2) for c in range(canvas.w * 2)
            if canvas.qwall_at(c, r)]


# ---------------------------------------------------------------------------------------------------------------------
# The streets and the blocks. Cells; the leader starts at (704, 512) = cell (44, 32), on the east edge of the first avenue
# (V1), the play test walks down it to y 790 = the main avenue (H1), then east. The party comes back from the wasteland
# at (1760, 776), and leaves for it at the east end of the main avenue.

# What each kind of building is: (cols, rows). Filled from the stamps.
SKY = ["sky_white", "sky_office", "glass_tower", "sky_twin", "sky_green", "sky_orange", "sky_blue"]
HOMES = ["house_red", "townhouses", "bungalow", "dome_yellow", "dome", "apartments"]
QUOTA = {"shop": 1, "ship": 1, "kiosk": 3, "gas": 2}


class Layout:
    def __init__(self, c: Canvas, ruined: bool):
        self.c = c
        self.ruined = ruined
        self.slots = []  # (kind, x, y, cols, rows)
        self.kinds_used = {}

    def size(self, kind):
        info = self.c.stamps[kind if kind in self.c.stamps else kind + "_solid"]
        return info["cols"], info["rows"]

    def left(self, kind):
        return QUOTA.get(kind, 3) - self.kinds_used.get(kind, 0)

    def slot(self, kind: str, x: int, y: int, enter=False):
        """A building of `kind` with its top left cell at (x, y): in the city the building; in the ruins a standing building,
        a shell or rubble, worse towards the east."""
        if kind in ("ship", "shop", "clinic", "house_red") and not enter and not self.ruined:
            pass
        cols, rows = self.size(kind)
        if self.ruined and x >= 98 and y >= 22:
            return
        self.kinds_used[kind] = self.kinds_used.get(kind, 0) + 1
        self.slots.append((kind, x, y, cols, rows))
        c = self.c
        if not self.ruined:
            name = kind if (enter or kind in ("kiosk",)) else kind + "_solid"
            c.put(name, x, y)
            return
        # the damage grows with x and with a little luck
        score = (x + cols / 2) / W + c.rng.random() * 0.22
        standing = [k for k in ("house_red", "townhouses", "apartments", "sky_office", "clinic", "bungalow", "dome", "glass_tower",
                                "sky_white", "diner") if k + "_solid" in c.stamps]
        if score < 0.30 and kind in standing:
            c.put(kind + "_solid", x, y)
            return
        if score < 0.30 and kind not in standing:
            score = 0.31
        shells = ["ruin_grey", "ruin_red", "ruin_grey2"]
        heaps = ["rubble0", "collapse", "bricks", "rubble1", "bricks2", "burnt"]
        top, left = y, x
        if score < 0.62:
            shell = shells[(x + y) % 3]
            sx = max(0, min(W - 4, x + (cols - 4) // 2))
            c.put(shell, sx, y + rows - 4)
            # the rest of the footprint: heaps above the shell
            for k, yy in enumerate(range(y + rows - 8, y - 1, -4)):
                if yy < y:
                    break
                c.put(heaps[(x + k * 3) % len(heaps)], sx, max(0, yy))
            return
        n = 0
        for yy in range(y + rows - 4, y - 1, -4):
            for xx in range(x, x + cols, 4):
                sx = min(xx, x + cols - 4) if cols >= 4 else x + (cols - 4) // 2
                sx = max(0, min(W - 4, sx))
                c.put(heaps[(x * 3 + y + n) % len(heaps)], sx, max(0, yy))
                n += 1

    def row(self, x0, x1, bottom, pool, maxh=9, force=(), shift=0, enter=()):
        """A row of buildings between x0 and x1 (inclusive), their bottom row at `bottom`: `force` first, then the pool in turn,
        a kind at most `QUOTA` times in all and never twice in a row; what is left of the width is shared in gaps."""
        chosen = []
        width = x1 - x0 + 1
        used = 0
        pool = list(pool)
        i = shift
        for kind in force:
            cols, rows = self.size(kind)
            chosen.append(kind)
            used += cols
            self.kinds_used[kind + "#"] = self.kinds_used.get(kind + "#", 0)
        guard = 0
        while guard < 60:
            guard += 1
            kind = pool[i % len(pool)]
            i += 1
            cols, rows = self.size(kind)
            if self.left(kind) - chosen.count(kind) <= 0 or rows > maxh:
                continue
            if chosen and chosen[-1] == kind:
                continue
            if used + cols + (len(chosen) + 1) > width:
                if all(self.size(k)[0] + used + len(chosen) + 1 > width or self.left(k) - chosen.count(k) <= 0
                       for k in pool):
                    break
                continue
            chosen.append(kind)
            used += cols
        slack = width - used
        gaps = len(chosen) + 1
        base, extra = divmod(slack, gaps)
        x = x0
        spots = []
        for k, kind in enumerate(chosen):
            x += base + (1 if k < extra else 0)
            cols, rows = self.size(kind)
            self.slot(kind, x, bottom - rows + 1, enter=kind in enter)
            spots.append((kind, x, bottom - rows + 1, cols, rows))
            x += cols
        return spots


def sprinkle(c: Canvas, rect, kinds, ground, tries, seed, margin=1, skip=()):
    """Decoration into the free part of `rect` (x, y, w, h): `kinds` are (stamp, weight); only on `ground`."""
    rng = random.Random(seed)
    x0, y0, w, h = rect
    names = [k for k, wt in kinds for _ in range(wt)]
    for _ in range(tries):
        name = names[rng.randrange(len(names))]
        info = c.stamps[name]
        x = rng.randrange(x0, max(x0 + 1, x0 + w - info["cols"] + 1))
        y = rng.randrange(y0, max(y0 + 1, y0 + h - info["rows"] + 1))
        if x + info["cols"] > x0 + w or y + info["rows"] > y0 + h:
            continue
        if c.free(x, y, info["cols"], info["rows"], ground, margin):
            c.put(name, x, y)


def forest(c: Canvas, x0, y0, x1, y1, names, seed):
    """Dense bushes over the rectangle (inclusive corners), every cell of it covered: stamps of 4 x 5 from the north west."""
    rng = random.Random(seed)
    for y in range(y0, y1 + 1, 5):
        for x in range(x0, x1 + 1, 4):
            name = names[rng.randrange(len(names))]
            info = c.stamps[name]
            xx = min(x, x1 + 1 - info["cols"])
            yy = min(y, y1 + 1 - info["rows"])
            c.put(name, xx, yy, record=False)
            for r in range(info["rows"]):
                for k in range(info["cols"]):
                    c.occ[yy + r][xx + k] = True


STREET_PIECES = {"cross": ("cross", None), "tee_n": ("tee_n", None)}


def streets(L: Layout, craters=None):
    c = L.c
    craters = craters or {}
    # the avenues and the streets between the crossings
    for x in (V1, V2, V3):
        c.vstreet(x, H0 + 5, H1, {k: v for k, v in craters.items() if k[0] == x and H0 + 5 <= k[1] < H1})
        c.vstreet(x, H1 + 5, H2, {k: v for k, v in craters.items() if k[0] == x and H1 + 5 <= k[1] < H2})
    c.hstreet(H0, WEST_END + 5, V1, {k: v for k, v in craters.items() if k[1] == H0 and k[0] < V1})
    c.hstreet(H0, V1 + 5, V2, {k: v for k, v in craters.items() if k[1] == H0 and V1 < k[0] < V2})
    c.hstreet(H0, V2 + 5, V3, {k: v for k, v in craters.items() if k[1] == H0 and V2 < k[0] < V3})
    c.hstreet(H1, WEST_END + 5, V1)
    c.hstreet(H1, V1 + 5, V2)
    c.hstreet(H1, V2 + 5, V3)
    c.hstreet(H2, WEST_END + 5, V1, {k: v for k, v in craters.items() if k[1] == H2 and k[0] < V1})
    c.hstreet(H2, V1 + 5, V2, {k: v for k, v in craters.items() if k[1] == H2 and V1 < k[0] < V2})
    c.hstreet(H2, V2 + 5, V3, {k: v for k, v in craters.items() if k[1] == H2 and V2 < k[0] < V3})
    # the crossings
    c.put("roundabout", V1, H0, record=False)
    c.put("tee_n", V2, H0, record=False)
    c.put("curve_sw", V3, H0, record=False)
    for x in (V1, V2, V3):
        c.put("cross", x, H1, record=False)
    c.put("tee_s", V1, H2, record=False)
    c.put("tee_s", V2, H2, record=False)
    c.put("curve_nw", V3, H2, record=False)
    for y in (H0, H1, H2):
        c.put("cul_e", WEST_END, y, record=False)
    c.put("cul_s", V1, H0 - 5, record=False)


# ---------------------------------------------------------------------------------------------------------------------
def city_layout(c: Canvas, ruined: bool, craters=None) -> Layout:
    L = Layout(c, ruined)
    ground_a = "scorch" if ruined else "grass"
    pave = "pave"
    block = ground_a if ruined else pave
    c.ground(0, 0, W, H, [ground_a])
    if not ruined:
        # the sea in the north, the shore (its top row is the invisible wall), the beach
        c.ground(0, 0, W, 10, ["sea"])
        for x in range(0, W, 2):
            c.put("shore", x, 10, record=False)
        c.ground(0, 12, W, 2, ["sand"])
    # the pavements: the promenade, the lanes, the plaza, the downtown blocks
    c.ground(WEST_END, 14, W - 2 * WEST_END, 6, [pave])
    for by, lane in ((25, 34), (52, 60)):
        c.ground(9, lane, 108, 3, [pave])
    c.ground(V2 + 5, 25, V3 - V2 - 5, 22, [block])  # downtown, east of the middle avenue
    c.ground(V2 + 5, 52, V3 - V2 - 5, 18, [block])
    c.ground(V1 + 5, 52, V2 - V1 - 5, 18, [block])  # the middle block, south
    if not ruined:
        c.ground(V1 + 5, 52, V2 - V1 - 5, 8, [ground_a])  # its back is a lawn
    c.ground(V1 + 5, 34, 22, 13, [block])  # the plaza of the ship
    c.ground(V1 + 5, 25, 22, 9, [block])
    for lane_y in (34, 60):
        c.keep.append((9, lane_y, 108, 1))
    streets(L, craters)
    return L



SIZES = {"shop": (6, 5), "house_red": (5, 6), "dome": (7, 6), "apartments": (4, 6), "glass_tower": (4, 7),
         "dome_yellow": (5, 6), "diner": (5, 6), "gas": (5, 6), "bungalow": (5, 6), "clinic": (5, 6),
         "townhouses": (5, 5), "sky_white": (3, 9), "sky_green": (3, 9), "sky_orange": (3, 8), "sky_office": (5, 8),
         "sky_blue": (2, 9), "sky_twin": (4, 8), "ship": (6, 5), "kiosk": (5, 3)}


def size_of(self, kind):
    return SIZES[kind]


Layout.size = size_of


def row_of(L: Layout, x0, x1, bottom, kinds, enter=()):
    """Exactly these buildings in a row between x0 and x1 (inclusive), bottom row at `bottom`, the slack shared in gaps."""
    width = x1 - x0 + 1
    used = sum(SIZES[k][0] for k in kinds)
    slack = width - used
    assert slack >= len(kinds) + 1, f"row {kinds} does not fit {width} cells (needs {used + len(kinds) + 1})"
    base, extra = divmod(slack, len(kinds) + 1)
    x = x0
    out = []
    for k, kind in enumerate(kinds):
        x += base + (1 if k < extra else 0)
        cols, rows = SIZES[kind]
        L.slot(kind, x, bottom - rows + 1, enter=kind in enter)
        out.append((kind, x, bottom - rows + 1))
        x += cols
    return out


def populate(L: Layout):
    """The rows of buildings: the same in the city and, destroyed, in the ruins."""
    at = {}
    at["beach_a"] = row_of(L, 9, 38, 19, ["kiosk", "diner", "kiosk", "townhouses"])
    at["beach_b"] = row_of(L, 46, 116, 19, ["shop", "kiosk", "apartments", "dome", "diner", "glass_tower", "dome_yellow",
                                              "bungalow", "apartments", "house_red"], enter=("shop",))
    at["w1a"] = row_of(L, 9, 39, 33, ["house_red", "townhouses", "bungalow", "dome_yellow"])
    at["w1b"] = row_of(L, 9, 39, 46, ["bungalow", "house_red", "dome", "townhouses"], enter=("house_red",))
    at["m1a"] = row_of(L, 45, 66, 33, ["sky_green", "sky_office", "sky_white", "glass_tower"])
    at["m1b"] = row_of(L, 45, 66, 46, ["dome", "clinic", "ship"], enter=("ship", "clinic"))
    at["e1a"] = row_of(L, 89, 111, 33, ["sky_orange", "sky_twin", "sky_blue", "sky_office", "sky_white"])
    at["e1b"] = row_of(L, 89, 111, 46, ["sky_white", "glass_tower", "sky_orange", "sky_twin", "sky_blue"])
    at["w2b"] = row_of(L, 9, 39, 69, ["diner", "gas", "clinic", "apartments"])
    at["m2b"] = row_of(L, 45, 83, 69, ["gas", "clinic", "sky_green", "sky_orange"][:3])
    at["e2a"] = row_of(L, 89, 111, 59, ["sky_green", "sky_office", "sky_twin", "sky_orange"])
    at["e2b"] = row_of(L, 89, 111, 69, ["apartments", "sky_blue", "dome_yellow", "sky_green"][:3])
    return at


def build_city(stamps: dict) -> tuple[Canvas, dict]:
    c = Canvas("city", stamps, seed=65)
    L = city_layout(c, False)
    at = populate(L)
    # the plaza: the ship's pad has a bench, planters and lamps; the park with its fountain east of it
    c.put("park", 72, 34, record=True) if False else None
    c.put("park", 70, 30)
    c.put("park", 14, 54)
    c.put("park", 61, 76)
    c.put("park", 26, 54)
    # decoration: lawns of the homes and the park, the promenade, the pavements of downtown and the plaza
    sprinkle(c, (9, 12, 108, 8), [("palm", 3), ("bench", 3), ("lamp", 4), ("planter", 3), ("hydrant", 1)], "pave", 400, 1, 1)
    sprinkle(c, (9, 25, 31, 9), [("palm", 3), ("bushes", 2), ("planter", 3)], "grass", 200, 2, 1)
    sprinkle(c, (9, 37, 31, 10), [("palm", 3), ("bushes", 2), ("planter", 3)], "grass", 200, 3, 1)
    sprinkle(c, (45, 25, 22, 22), [("palm", 4), ("bench", 3), ("lamp", 4), ("planter", 6), ("hydrant", 1)], "pave", 900, 4, 1)
    for lane_y in (34, 60):
        sprinkle(c, (9, lane_y + 1, 108, 2), [("lamp", 1), ("planter", 3)], "pave", 150, lane_y, 2)
    sprinkle(c, (67, 25, 17, 22), [("palm", 4), ("bushes", 3), ("meadow", 1)], "grass", 400, 5, 1)
    sprinkle(c, (89, 25, 23, 22), [("planter", 4), ("bench", 2), ("lamp", 4), ("palm", 1)], "pave", 300, 6, 1)
    sprinkle(c, (9, 52, 31, 18), [("palm", 3), ("bushes", 2), ("planter", 3)], "grass", 300, 7, 1)
    sprinkle(c, (45, 52, 39, 8), [("palm", 4), ("bushes", 2), ("meadow", 1)], "grass", 300, 18, 1)
    c.put("parking", 52, 60)
    sprinkle(c, (45, 60, 39, 10), [("planter", 4), ("bench", 2), ("lamp", 3), ("palm", 2), ("hydrant", 1)], "pave", 300, 8, 1)
    sprinkle(c, (89, 52, 23, 18), [("planter", 4), ("bench", 2), ("lamp", 4), ("palm", 1)], "pave", 300, 9, 1)
    # the south: lawns, parks, groves, then the forest where the city fades into green
    sprinkle(c, (9, 75, 108, 9), [("palm", 6), ("bushes", 4), ("meadow", 2)], "grass", 700, 10, 1)
    forest_names = ["bushes", "bushes_f", "bushes_g"]
    forest(c, 0, 84, W - 1, H - 1, forest_names, 11)
    forest(c, 0, 12, 3, 83, forest_names, 12)
    forest(c, 117, 25, W - 1, 46, forest_names, 13)
    forest(c, 117, 53, W - 1, 83, forest_names, 14)
    forest(c, 117, 12, W - 1, 24, forest_names, 15)
    # the way east: the main avenue turns into a dirt path
    c.put("dirt", V3 + 5, H1, record=False)
    for x in range(V3 + 10, W, 2):
        c.put("dirt_h", x, H1, record=False)
    # the forest meets the dirt path: bushes above and below it
    return c, at


def build_ruins(stamps: dict) -> tuple[Canvas, dict]:
    c = Canvas("ruins", stamps, seed=66)
    craters = {(V1, 31): "crater_v0", (V2, 58): "crater_v1", (V3, 31): "crater_v1", (V3, 58): "crater_v0",
               (V2, 28): "crater_v0", (V1, 61): "crater_v1", (60, H0): "crater_h0", (98, H0): "crater_h1",
               (60, H2): "crater_h1", (95, H2): "crater_h0"}
    L = city_layout(c, True, craters)
    at = populate(L)
    # the east end of the main avenue and of the others: a collapse across the road
    c.hstreet(H1, V3 + 5, 120)
    c.put("collapse", 120, H1)
    c.put("rubble1", 120, H0)
    c.put("collapse", 120, H2)
    names = ["bushes", "bushes_f", "bushes_g"]
    forest(c, 0, 0, W - 1, 6, names, 21)
    forest(c, 0, 84, W - 1, H - 1, names, 22)
    forest(c, 0, 7, 3, 83, names, 23)
    forest(c, 124, 7, W - 1, 83, names, 24)
    # the arena: open scorched ground with fires, heaps and rubble round its edge
    c.keep.append((104, 42, 16, 16))
    c.keep.append((33, 48, 7, 10))  # where the party lands from the city: the lot south of the main avenue
    sprinkle(c, (98, 36, 26, 28), [("fire0", 2), ("fire1", 2), ("fire2", 2), ("rubble0", 2), ("bricks", 2), ("burnt", 3),
                                   ("collapse", 2), ("bricks2", 1)], "scorch", 300, 31, 2)
    # the rest: rubble, burnt patches, fires and broken lamps, thicker towards the east
    sprinkle(c, (9, 7, 90, 80), [("rubble0", 2), ("bricks2", 2), ("burnt", 3), ("fire1", 1), ("bricks", 1), ("rubble1", 1)], "scorch", 1500, 32, 2)
    sprinkle(c, (98, 12, 26, 82), [("rubble1", 2), ("bricks", 2), ("burnt", 2), ("fire2", 3), ("collapse", 2), ("fire0", 3)],
             "scorch", 1500, 33, 1)
    sprinkle(c, (9, 12, 108, 80), [("lamp_broken", 3)], "pave", 120, 34, 0)
    return c, at


# ---------------------------------------------------------------------------------------------------------------------
# The insides (maps 120 to 123): one painted room of 16 x 16 cells in the middle of a 32 x 32 cell map (2 x 2 blocks), the
# rest dark. The way out is the door mat in the south wall; the party comes in on the floor in front of it.

ROOM_AT = (8, 8)  # the room's top left cell in the map
EXIT_RECT = [240, 352, 32, 32]  # the mat and the step (x, y, w, h in pixels)
ENTRY = (256, 328)  # where the way in lands, facing up


def room_canvas(stamps: dict, key: str) -> Canvas:
    c = Canvas(f"room_{key}", stamps, 32, 32)
    for y in range(32):
        for x in range(32):
            c.put("void", x, y, record=False)
    c.put("room", *ROOM_AT)
    return c


def pt(name, cell, down=0, **props):
    """An object point of the `objects` layer (the middle of a cell of the map, `down` pixels lower; `cell` is in the
    room's cells)."""
    x, y = cell[0] + ROOM_AT[0], cell[1] + ROOM_AT[1]
    return {"name": name, "point": True, "x": x * 16 + 8, "y": y * 16 + 8 + down, "width": 0, "height": 0,
            "properties": [{"name": k, "type": "int", "value": v} for k, v in props.items()]}


# Who stands in each room (record of the original, message of the pack): the room's cell they stand on. The shopkeeper
# behind the counter, the operator in front of the gravity column, a civilian on the floor of the house, the
# nurse in the nook of her desk. The records are redrawn by the chapter (`docs/mods/art.md`): 16 a townsman, 17 a
# townswoman, 18 Chi-Chi.
INSIDE_OBJECTS = {
    120: ("shop", [pt("shopkeeper", (6, 3), down=6, object=16, message=900)]),
    121: ("ship", [pt("operator", (7, 10), object=16, message=903)]),
    122: ("house", [pt("neighbour", (9, 7), object=17, message=901)]),
    123: ("clinic", [pt("nurse", (3, 8), object=17, message=642)]),
    # Slice 3's insides, the same way: Chi-Chi by the bed, the shopkeeper behind the counter, a woman in the round house.
    73: ("goku", [pt("chichi", (6, 6), object=18, message=640, hidden_if=41)]),  # she goes with Goku to Kame House
    74: ("store", [pt("shopkeeper", (8, 3), down=4, object=16, message=642)]),
    75: ("capsule", [pt("woman", (6, 9), object=17, message=904)]),
}
# The map file of each room whose name is not `inside-<key>.tmj`.
INSIDE_FILES = {73: "goku-house.tmj", 74: "shop.tmj", 75: "capsule-house.tmj"}
SLICE3_ROOMS = (73, 74, 75)


def tmj_interior(mid: int, canvas: Canvas, template: dict) -> dict:
    key = INSIDE_OBJECTS[mid][0]
    out = write_dict(canvas, template, f"room_{key}")
    layers = []
    for layer in out["layers"]:
        if layer["name"] == "objects":
            layer = dict(layer, objects=[dict(o, id=k + 1) for k, o in enumerate(INSIDE_OBJECTS[mid][1])])
        elif layer["name"] == "zones":
            layer = dict(layer, objects=[])
        elif layer["name"] == "start":
            layer = dict(layer, objects=[{"id": 1, "name": "", "point": True, "x": ENTRY[0], "y": ENTRY[1], "width": 0,
                                          "height": 0}])
        layers.append(layer)
    out["layers"] = layers
    props = [p for p in out["properties"] if p["name"] not in ("music_like", "palette_like", "sprites_like")]
    props += [{"name": "music_like", "type": "int", "value": 5}, {"name": "palette_like", "type": "int", "value": 5},
              {"name": "sprites_like", "type": "int", "value": 9}]
    out["properties"] = props
    out["width"] = out["height"] = canvas.w // BLOCK
    return out


def load(work: Path, kind: str):
    return json.loads((work / f"{kind}-src" / f"{kind}.stamps.json").read_text(encoding="utf-8"))


def main():
    args = sys.argv[1:]
    work, maps_dir = Path(args[0]), Path(args[1])
    prev = Path(args[args.index("--preview") + 1]) if "--preview" in args else None
    shots = Path(args[args.index("--render") + 1]) if "--render" in args else None
    only = args[args.index("--only") + 1].split(",") if "--only" in args else ["ruins", "rooms"]
    # `rooms` is the city's four insides (120 to 123), `rooms3` slice 3's three (73 to 75).
    room_ids = [m for m in INSIDE_OBJECTS if (m in SLICE3_ROOMS) == ("rooms3" in only)] if ("rooms" in only or "rooms3" in only) else []
    if "city" in only:  # the island city is laid out from a designer's plan now
        sys.exit("the island city (65) is built by tools/mods/androids-city-65.py from tools/mods/layouts/city-65.json")
    report = {}
    for kind, mid, file, build in (("city", 65, "island-city.tmj", build_city), ("ruins", 66, "wasteland-outskirts.tmj", build_ruins)):
        if kind not in only:
            continue
        canvas, at = build(load(work, kind))
        old = json.loads((maps_dir / file).read_text(encoding="utf-8"))
        out = write_dict(canvas, old, kind)
        out = finish_outdoor(out, canvas, kind)
        (maps_dir / file).write_text(json.dumps(out, indent=1) + "\n", encoding="utf-8")
        print(f"map {mid}: {len(out['tilesets'][1]['tiles'])} new blocks, {len(canvas.placed)} placed")
        report[kind] = {"placed": canvas.placed, "counts": canvas.count}
        folder = work / kind / "out"
        if prev:
            prev.mkdir(parents=True, exist_ok=True)
            preview(canvas, folder, prev / f"{kind}.png", overlay=wall_overlay(canvas) + extra_overlay(kind, canvas))
            preview(canvas, folder, prev / f"{kind}-plain.png", scale=16)
        if shots:
            shots.mkdir(parents=True, exist_ok=True)
            render_1x(canvas, folder, shots / f"map{mid}-1x.png")
            hd = maps_dir.parent / "art" / "hd" / "maps" / str(mid)
            if hd.is_dir():
                render_hd(hd, canvas.w // BLOCK, canvas.h // BLOCK, shots / f"map{mid}-hd.png")
    if room_ids:
        template = json.loads((maps_dir / "island-city.tmj").read_text(encoding="utf-8"))
        for mid in room_ids:
            key = INSIDE_OBJECTS[mid][0]
            canvas = room_canvas(load(work, f"room_{key}"), key)
            out = tmj_interior(mid, canvas, template)
            (maps_dir / INSIDE_FILES.get(mid, f"inside-{key}.tmj")).write_text(json.dumps(out, indent=1) + "\n", encoding="utf-8")
            print(f"map {mid} ({key}): {len(out['tilesets'][1]['tiles'])} new blocks")
            folder = work / f"room_{key}" / "out"
            if prev:
                prev.mkdir(parents=True, exist_ok=True)
                preview(canvas, folder, prev / f"inside-{key}.png", scale=16,
                        overlay=wall_overlay(canvas) + [("npc", (o["x"] - 8, o["y"] - 8, 16, 16)) for o in INSIDE_OBJECTS[mid][1]]
                        + [("door", tuple(EXIT_RECT))])
            if shots:
                shots.mkdir(parents=True, exist_ok=True)
                render_1x(canvas, folder, shots / f"map{mid}-1x.png")
                hd = maps_dir.parent / "art" / "hd" / "maps" / str(mid)
                if hd.is_dir():
                    render_hd(hd, 2, 2, shots / f"map{mid}-hd.png", 1)
    (work / "report.json").write_text(json.dumps(report), encoding="utf-8")


def extra_overlay(kind, canvas):
    return []


def finish_outdoor(out: dict, canvas: Canvas, kind: str) -> dict:
    """The map's people, start and zones for its new size (the rest is kept from the file being replaced)."""
    for layer in out["layers"]:
        if kind == "city" and layer["name"] == "objects":
            for o in layer["objects"]:
                if o["name"] == "bulma":
                    o["x"], o["y"] = 792, 632
        if kind == "city" and layer["name"] == "start":
            for o in layer["objects"]:
                o["x"], o["y"] = 576, 392
        if kind == "ruins" and layer["name"] == "zones":
            for o in layer["objects"]:
                if o["name"] == "west":
                    o["x"], o["y"], o["width"], o["height"] = 0, 0, 1536, canvas.h * 16
                else:
                    o["x"], o["y"], o["width"], o["height"] = 1536, 0, canvas.w * 16 - 1536, canvas.h * 16
    return out


if __name__ == "__main__":
    main()
