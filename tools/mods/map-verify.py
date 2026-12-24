#!/usr/bin/env python3
"""Checks that the HD art, the collision and the spots of a pack's maps agree.

    python tools/mods/map-verify.py <pack> [--maps 64,65,...] [--out DIR] [--textures DIR]
    python tools/mods/map-verify.py <pack> --stamps <set> [--out DIR]
    python tools/mods/map-verify.py --selftest

It reads what the game reads: the map files (`.tmj`: blocks of `stamp:cell` metatiles), the walk table of each field set
(`tiles/<set>/<set>.toml`), `pack.toml`, the triggers and chapters files, the scenes' `gomap`s and the art tiles. It never
reads the layouts the maps were made from. A line is printed for each failure (map, cell, reason) and a summary line for each
map with a `[[map_art]]` entry; the exit status is 1 when anything fails. The checks (`docs/mods/art.md`, "Checking a map"):

C1 the art tiles are the map's block grid, each 1024 x 1024; C2 the art is the picture of the map; C3 the walk agrees with
what is drawn; C4 every spot is on open ground the party can walk to; C5 `<out>/<id>-check.png` shows it all; C6 the streets
of a set whose `ground.json` has `roads` go on from each cell to the next without a seam.
"""

import importlib.util
import json
import re
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage as ndi

BLOCK = 16          # cells of a block's side
CELL = 16           # game pixels of a cell
QUARTER = 8         # game pixels of a quarter
# The farthest a talk reaches across a counter (field attribute `$44`) on a pack map.
COUNTER_REACH = 56
HD = 64             # art pixels of a cell
TEXTURES = "C:/dbz-build/story-art-androids/textures"
if Path("C:/dbz-build/story-art-cell/textures").is_dir():  # the grounds of "Perfect Cell"
    TEXTURES += ",C:/dbz-build/story-art-cell/textures"
if Path("C:/dbz-build/story-art-cell2/textures").is_dir():
    TEXTURES += ",C:/dbz-build/story-art-cell2/textures"

# C2: a cell's colour difference (mean over the cell of the blurred pictures' per-channel difference, 0 to 255) above which the
# art is not the map's picture, unless the edges round the cell still agree (`KEEP_CORRELATION`). Calibrated on the story pack:
# art made from the map differs by at most 2 (the reference is composed as the art is) and by at most 18 on a set with a terrain
# kit (a prop's ground comes from the terrain, not from its stamp). On a plateau's top the art scatters decor the map file does
# not name (up to 43, a cell here and there): such a cell fails past `DECOR_LIMIT`, or when much of the top round it differs too
# (`DECOR_SHARE`). Tiles of an older design of the same maps fail on most cells.
COLOUR_LIMIT = 10.0
KIT_LIMIT = 20.0
DECOR_LIMIT = 48.0
DECOR_SHARE = 0.4
KEEP_CORRELATION = 0.45
DECORATED = re.compile(r"^plateau_t255")
# C6: on the two sides of a border between two cells of a street, where the same material lies on both, the art's colour is
# compared line by line (the median of a strip of `SEAM_STRIP` pixels each side). A line is broken when its two sides differ by
# more than `SEAM_STEP` (mean over the channels; a kerb or a lane mark that does not go on); the border fails when more than
# `SEAM_BROKEN` of its lines are broken, or when the mean colour of the two sides differs by more than `SEAM_TONE`. Calibrated
# on the story pack: art of the road stamps pasted piece by piece fails on 40 to 200 borders a map (the s-bend, the cul-de-sac and the avenue of the island city among them), the
# network on none.
SEAM_STRIP = 12
SEAM_GAP = 2        # pixels left out on each side of the border: a slab's joint and its lit edge lie on it
SEAM_STEP = 28.0
SEAM_BROKEN = 0.25
SEAM_TONE = 14.0
SEAM_LINES = 12     # a border with fewer lines of one material on both sides is not judged
# C3: the share of a cell a prop's picture must cover (opaque, not its shadow) for the cell to be the prop's body.
BODY = 0.85
# A set of pale floors (marble) keys a prop out with the floor round it: pixels this close to such a floor are not the prop.
PALE = 180
FLOOR_NEAR = 20
TOOLS = {}

# Ground that stops the party, and ground that is walked on (names without phase, edge mask and `_solid`).
SOLID_GROUND = re.compile(r"^(sea\d*|water|sky(_b)?|clouds?(_\w+)?|void|rock(_low)?|rock_top(_s)?|plateau|forest|bushes(_[fg])?|"
                          r"cliff_[ab]|steel_top|pipe_wall|"
                          r"wall_(cap|face|face_low|end)_\w+)$")
OPEN_GROUND = re.compile(r"^(pave\d*(_s)?|grass\d*(_s)?|sand\d*(_s)?|marble(\d|_s|_a|_b)?|metal(_s)?|floor(\d|_s)?|road_[hv]\d|"
                         r"road_(sbend|cracked)|avenue(_cap_[ns])?|cross|tee_\w|curve_\w\w|cul_\w|dirt(_h|_w)?|ground\d*|path|"
                         r"scorch\d*|parking)$")
# Props the party is meant to walk over, under or into.
WALKABLE_PROPS = re.compile(r"^(flowers|meadow|crater(_\w+)?|puddle|plates|bridge|plank_bridge|rope_bridge|pier|stairs|park|garden|"
                            r"fire\d|burnt|field_trampled|shells|tuft|hanging_lamp|vault_door|cave_mouth(_w)?|lab_exit_w|alarm|dust|rubble|shore|dirt|"
                            r"door_[nsw]|stair_down|stair_up_w)$")
# Stamps a door may stand on besides a building's doorway: ways into rock and steel.
DOOR_FEATURES = re.compile(r"^(cave_mouth(_w)?|vault_door|lab_exit_w|door_[nsw]|stair_down|stair_up_w)$")
# Props of `pack.toml` that are part of a piece of furniture or a parked vehicle, over walls of their own, not a figure
# standing on the ground.
FURNITURE = {"goku-bed.png", "goku-bed-kame.png", "town-bus.png", "tube_empty.ov.png",
             "rubble.ov.png", "stair_down.hd.png"}
# Props that draw a way in where the stamps have none: a hatch or a threshold on a floor.
DOOR_PROPS = {"stair_down.hd.png"}
# Props that show what the map file holds and its HD picture does not (a picture two chapters share): C2 lays them first.
LAID_PROPS = {"stair_down.hd.png"}
# Props that are the scenery figures stand before: they may be overlapped.
SCENERY = FURNITURE | {"ship.png"}
# C4: two figures overlap when their pictures share more than this share of the smaller one's opaque pixels.
OVERLAP = 0.2


def root(name: str) -> str:
    """A stamp's name without its phase (`~ab`), its edge mask and `_solid`."""
    name = name.split("~")[0].removesuffix("_solid")
    return re.sub(r"((_f\d)?_\d+(_\d\d)?|_t\d+f(_\d\d)?)$", "", name)


class Set:
    """A field set: its stamps (walk, pictures) and the pictures of its props."""

    def __init__(self, pack: Path, name: str):
        self.pack, self.name = pack, name
        self.folder = pack / "tiles" / name
        table = tomllib.loads((self.folder / f"{name}.toml").read_text(encoding="utf-8"))
        self.stamps = {}
        for s in table["stamp"]:
            walk = [row.split() for row in s["walk"]]
            self.stamps[s["name"]] = dict(s, walk=walk, cols=len(walk[0]) // 2, rows=len(walk) // 2)
        ground = self.folder / "ground.json"
        self.ground = json.loads(ground.read_text(encoding="utf-8")) if ground.is_file() else None
        self.cache = {}
        self.floors = None

    def pale_floors(self) -> list:
        """The mean colours of the set's pale walked-on stamps."""
        if self.floors is None:
            means = [np.asarray(self.picture(n, "hd" if s.get("hd") else "picture"), np.float32).reshape(-1, 3).mean(0)
                     for n, s in self.stamps.items() if OPEN_GROUND.match(root(n))]
            self.floors = [m for m in means if m.mean() > PALE]
        return self.floors

    def picture(self, stamp: str, key: str = "picture") -> Image.Image:
        if (stamp, key) not in self.cache:
            self.cache[stamp, key] = Image.open(self.pack / self.stamps[stamp][key]).convert("RGB")
        return self.cache[stamp, key]

    def overlay(self, stamp: str):
        """The alpha (0 to 1, 64 pixels a cell) of a prop's picture, or None."""
        for name in (stamp.split("~")[0].removesuffix("_solid"), root(stamp)):
            path = self.folder / f"{name}.ov.png"
            if path.is_file():
                if path not in self.cache:
                    rgba = np.asarray(Image.open(path).convert("RGBA"), np.float32)
                    alpha = rgba[..., 3] / 255.0
                    for floor in self.pale_floors():
                        alpha[np.abs(rgba[..., :3] - floor).mean(-1) < FLOOR_NEAR] = 0.0
                    self.cache[path] = alpha
                return self.cache[path]
        return None

    def walk_of(self, stamp: str, index: int) -> list[str]:
        """The four quarters (top left, top right, bottom left, bottom right) of a stamp's cell."""
        s = self.stamps[stamp]
        row, col = index // s["cols"] * 2, index % s["cols"] * 2
        return [s["walk"][row + b][col + a] for b in (0, 1) for a in (0, 1)]

    def twin(self, stamp: str):
        """The scenery twin of a building with an open doorway, or None."""
        base, _, phase = stamp.partition("~")
        name = f"{base}_solid" + (f"~{phase}" if phase else "")
        return name if not base.endswith("_solid") and name in self.stamps else None

    def doorway(self, stamp: str, index: int) -> bool:
        """Whether a cell is a doorway: open in the building's stamp where its scenery twin is a wall."""
        twin = self.twin(stamp)
        if twin is None:
            return False
        return any(a == "free" != b for a, b in zip(self.walk_of(stamp, index), self.walk_of(twin, index)))


class Map:
    def __init__(self, mid: int, path: Path, sets: dict, pack: Path):
        data = json.loads(path.read_text(encoding="utf-8"))
        self.id, self.data = mid, data
        name = next(p["value"] for p in data["properties"] if p["name"] == "field_set")
        self.set = sets.setdefault(name, Set(pack, name))
        self.bw, self.bh = data["width"], data["height"]
        self.w, self.h = self.bw * BLOCK, self.bh * BLOCK
        new = data["tilesets"][1]
        blocks = {t["id"] + new["firstgid"]: next(p["value"] for p in t["properties"] if p["name"] == "metatiles").split(", ")
                  for t in new["tiles"]}
        grid = next(layer["data"] for layer in data["layers"] if layer["name"] == "blocks")
        self.cells = [[None] * self.w for _ in range(self.h)]
        for k, gid in enumerate(grid):
            for i, entry in enumerate(blocks[gid]):
                stamp, index = entry.split(":")
                self.cells[k // self.bw * BLOCK + i // BLOCK][k % self.bw * BLOCK + i % BLOCK] = (stamp, int(index))
        # the walk of each quarter
        self.quarters = np.empty((2 * self.h, 2 * self.w), dtype=object)
        for y in range(self.h):
            for x in range(self.w):
                walk = self.set.walk_of(*self.cells[y][x])
                for k, (a, b) in enumerate(((0, 0), (1, 0), (0, 1), (1, 1))):
                    self.quarters[2 * y + b, 2 * x + a] = walk[k]
        self.free = self.quarters == "free"

    def piece(self, x: int, y: int):
        """The stamp of a cell and the cell its picture starts at."""
        stamp, index = self.cells[y][x]
        cols = self.set.stamps[stamp]["cols"]
        return stamp, x - index % cols, y - index // cols

    def footprint(self, px: float, py: float):
        """The quarters a leader standing at (px, py) covers: 16 x 16 pixels around the point."""
        xs = range(int(px - QUARTER) // QUARTER, int(px + QUARTER - 1) // QUARTER + 1)
        ys = range(int(py - QUARTER) // QUARTER, int(py + QUARTER - 1) // QUARTER + 1)
        return [(x, y) for y in ys for x in xs]

    def stands(self, px: float, py: float) -> bool:
        h, w = self.free.shape
        return all(0 <= x < w and 0 <= y < h and self.free[y, x] for x, y in self.footprint(px, py))

    def regions(self):
        """The walkable places: label[j, i] of the leader's position (8 i, 8 j), 0 where it cannot stand."""
        f = self.free
        body = np.zeros((f.shape[0] + 1, f.shape[1] + 1), bool)
        body[1:-1, 1:-1] = f[:-1, :-1] & f[1:, :-1] & f[:-1, 1:] & f[1:, 1:]
        return ndi.label(body)[0]

    def region_at(self, labels, px: float, py: float) -> int:
        """The region of the position nearest (px, py), 0 when the leader cannot stand there."""
        if not self.stands(px, py):
            return 0
        for i in (round(px / QUARTER), int(px // QUARTER), int(px // QUARTER) + 1):
            for j in (round(py / QUARTER), int(py // QUARTER), int(py // QUARTER) + 1):
                if 0 <= j < labels.shape[0] and 0 <= i < labels.shape[1] and labels[j, i]:
                    return int(labels[j, i])
        return 0

    def over_a_counter(self, labels, px: float, py: float, region: int) -> bool:
        """Whether someone at (px, py) is talked to from `region` across a counter: in one of the four directions there is
        counter, no other wall, and then a position of the region, within the reach of a talk."""
        for dx, dy in ((0, 1), (0, -1), (1, 0), (-1, 0)):
            countered = False
            for step in range(QUARTER, COUNTER_REACH + 1, QUARTER):
                x, y = px + dx * step, py + dy * step
                i, j = int(x // QUARTER), int(y // QUARTER)
                if not (0 <= j < self.quarters.shape[0] and 0 <= i < self.quarters.shape[1]):
                    break
                if self.quarters[j, i] == "counter":
                    countered = True
                elif self.quarters[j, i] != "free":
                    break
                elif countered and self.region_at(labels, x, y) == region:
                    return True
        return False

    def regions_in(self, labels, rect) -> set:
        """The regions with a position inside a rectangle of pixels (the leader's position is in it)."""
        x, y, w, h = rect
        cut = labels[-(-y // QUARTER):-(-(y + h) // QUARTER), -(-x // QUARTER):-(-(x + w) // QUARTER)]
        return set(int(v) for v in np.unique(cut) if v)


def in_session(entry, chapter) -> bool:
    """Whether a pack entry is part of the session of `chapter` (`docs/mods/README.md`, "Chapter scope"); `None`: of the
    pack as a whole."""
    return chapter is None or not entry.get("chapters") or chapter in entry["chapters"]


def sessions(folder: Path, chapter):
    """The sessions to verify: the one asked for. Without it the pack as a whole, unless two maps or two scenes of the pack
    share an id: then each chapter's session."""
    if chapter:
        return [chapter]
    manifest = tomllib.loads((folder / "pack.toml").read_text(encoding="utf-8"))
    ids = [[e["id"] for e in manifest.get(kind, [])] for kind in ("map", "scene")]
    if all(len(set(found)) == len(found) for found in ids):
        return [None]
    return sorted({c for kind in ("map", "scene") for e in manifest.get(kind, []) for c in e.get("chapters", [])})


class Pack:
    def __init__(self, folder: Path, chapter=None):
        self.folder = folder
        self.manifest = tomllib.loads((folder / "pack.toml").read_text(encoding="utf-8"))
        for kind in ("map", "map_art", "map_prop", "scene", "triggers"):
            if isinstance(self.manifest.get(kind), list):
                self.manifest[kind] = [e for e in self.manifest[kind] if in_session(e, chapter)]
        self.sets = {}
        self.files = {m["id"]: folder / m["file"] for m in self.manifest.get("map", [])}
        self.maps = {}
        self.art = {e["map"]: e["tiles"] for e in self.manifest.get("map_art", []) if not chapter or e["map"] in self.files}
        self.triggers, self.doors, self.starts, self.gomaps = [], [], [], []
        for entry in self.listed("triggers"):
            table = tomllib.loads((folder / entry["file"]).read_text(encoding="utf-8"))
            self.triggers += table.get("trigger", [])
            self.doors += table.get("door", [])
        for entry in self.listed("chapters"):
            for c in tomllib.loads((folder / entry["file"]).read_text(encoding="utf-8")).get("chapter", []):
                if chapter in (None, c["id"]):
                    self.starts.append((c["map"], c["id"], c["leader"], c["follower"]))
        for entry in self.manifest.get("scene", []):
            text = (folder / entry["file"]).read_text(encoding="utf-8")
            for figure, m, x, y in re.findall(r"^\s*gomap\s+\$([0-9A-Fa-f]+),\s*(\d+),\s*(\d+),\s*(\d+)", text, re.M):
                if int(figure, 16) & 0x80:  # a hidden figure stands nowhere
                    self.gomaps.append((int(m), entry["id"], int(x) + 128, int(y) + 120))

    def listed(self, key):
        value = self.manifest.get(key, [])
        return value if isinstance(value, list) else [value]

    def map(self, mid: int) -> Map:
        if mid not in self.maps:
            self.maps[mid] = Map(mid, self.files[mid], self.sets, self.folder)
        return self.maps[mid]


class Report:
    def __init__(self, mid):
        self.mid = mid
        self.lines = []
        self.cells = set()

    def fail(self, check, cell, reason):
        where = f"cell ({cell[0]}, {cell[1]})" if cell else "map"
        self.lines.append((check, f"map {self.mid} {where}: {check} {reason}"))
        if cell:
            self.cells.add(cell)

    def count(self, check):
        return sum(c == check for c, _ in self.lines)


# ---------------------------------------------------------------------------------------------------------------- C1, C2

def check_extent(pack: Pack, m: Map, report: Report):
    """C1; returns the art put together (64 pixels a cell), a missing or wrong tile left black."""
    pattern = pack.art[m.id]
    wanted = {pack.folder / pattern.replace("{x}", str(x)).replace("{y}", str(y)): (x, y)
              for y in range(m.bh) for x in range(m.bw)}
    image = Image.new("RGB", (m.w * HD, m.h * HD))
    folder = next(iter(wanted)).parent
    found = set(folder.glob("*.webp")) | set(folder.glob("*.png"))
    for path in sorted(found - set(wanted)):
        report.fail("C1", None, f"extra tile {path.name}: the map is {m.bw} x {m.bh} blocks")
    for path, (x, y) in wanted.items():
        cell = (x * BLOCK, y * BLOCK)
        if not path.is_file():
            report.fail("C1", cell, f"missing tile {path.name}")
            continue
        tile = Image.open(path).convert("RGB")
        if tile.size != (BLOCK * HD, BLOCK * HD):
            report.fail("C1", cell, f"tile {path.name} is {tile.width} x {tile.height}, not 1024 x 1024")
            continue
        image.paste(tile, (x * BLOCK * HD, y * BLOCK * HD))
    return image


def tool(name: str):
    """A sibling build tool as a module (`ground-blend.py`, the composer of a continuous ground)."""
    if name not in TOOLS:
        spec = importlib.util.spec_from_file_location(name.replace("-", "_"), Path(__file__).with_name(f"{name}.py"))
        TOOLS[name] = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(TOOLS[name])
    return TOOLS[name]


def reference(m: Map, textures: Path) -> Image.Image:
    """The map's picture drawn from its `.tmj` metatiles and the set's pictures, 64 pixels a cell. A set with a continuous ground
    (`ground.json`) is composed as `ground-blend.py` composes it, from the pieces the map's cells name; else each cell takes its
    stamp's HD picture (the 1x one where there is none) and each prop's alpha picture is laid over."""
    pieces = [{"stamp": m.cells[y][x][0], "x": x, "y": y} for y in range(m.h) for x in range(m.w) if m.cells[y][x][1] == 0]
    if m.set.ground:
        layout = {"width": m.w, "height": m.h, "pieces": pieces}
        image = tool("cell_skin").ground(m.id, tool("ground-blend"), layout, m.set.stamps, m.set.pack, m.set.name, HD,
                                         textures)
        return tool("cell_skin").finish(m.id, image, [], textures)
    image = Image.new("RGB", (m.w * HD, m.h * HD))
    for y in range(m.h):
        for x in range(m.w):
            stamp, index = m.cells[y][x]
            s = m.set.stamps[stamp]
            picture = m.set.picture(stamp, "hd" if s.get("hd") else "picture")
            px = picture.width // s["cols"]
            sx, sy = index % s["cols"] * px, index // s["cols"] * px
            cell = picture.crop((sx, sy, sx + px, sy + px))
            image.paste(cell if px == HD else cell.resize((HD, HD), Image.LANCZOS), (x * HD, y * HD))
    for p in pieces:  # a terrain's pieces (`forest_255`) keep their own name: only a prop has an overlay
        path = m.set.folder / f"{p['stamp'].split('~')[0].removesuffix('_solid')}.ov.png"
        if path.is_file():
            over = Image.open(path).convert("RGBA")
            image.paste(over, (p["x"] * HD, p["y"] * HD), over)
    craters = [(p["x"], p["y"]) for p in pieces if p["stamp"].split("~")[0] == "crater"]
    walls = [(x, y) for y in range(m.h) for x in range(m.w) if m.cells[y][x][0].startswith("plateau_")]
    return tool("cell_skin").finish(m.id, image, craters, textures, walls)


def differences(m: Map, art: Image.Image, textures: Path):
    """Per cell, at 16 pixels a cell: the colour difference between the art and the map's picture, and the correlation of
    their edges over the cell and its neighbours."""
    size = (m.w * CELL, m.h * CELL)
    a = np.asarray(reference(m, textures).resize(size, Image.BOX), np.float32)
    b = np.asarray(art.resize(size, Image.BOX), np.float32)
    blurred = [ndi.gaussian_filter(v, (5, 5, 0)) for v in (a, b)]
    colour = np.abs(blurred[0] - blurred[1]).reshape(m.h, CELL, m.w, CELL, 3).mean((1, 3, 4))

    def edges(v):
        g = ndi.gaussian_filter(v.mean(-1), 1.2)
        return np.hypot(ndi.sobel(g, 0), ndi.sobel(g, 1))

    ea, eb = edges(a), edges(b)

    def mean(v):
        return ndi.uniform_filter(v, 3 * CELL)

    cov = mean(ea * eb) - mean(ea) * mean(eb)
    var = (mean(ea * ea) - mean(ea) ** 2) * (mean(eb * eb) - mean(eb) ** 2)
    correlation = (cov / np.sqrt(np.maximum(var, 1.0)))[CELL // 2::CELL, CELL // 2::CELL]
    return colour, correlation


def lay_props(pack: Pack, m: Map, art: Image.Image) -> Image.Image:
    """The art with the `LAID_PROPS` of the map on it, each with the middle of its bottom edge at its place."""
    art = art.copy()
    for p in pack.manifest.get("map_prop", []):
        if p["map"] == m.id and Path(p["file"]).name in LAID_PROPS:
            prop = Image.open(pack.folder / p["file"]).convert("RGBA")
            art.paste(prop, (p["at"][0] * 4 - prop.width // 2, p["at"][1] * 4 - prop.height), prop)
    return art


def check_picture(m: Map, art: Image.Image, report: Report, textures: Path):
    """C2."""
    colour, correlation = differences(m, art, textures)
    kit = (m.set.folder / "terrains.json").is_file()
    bad = colour > (KIT_LIMIT if kit else COLOUR_LIMIT)
    top = np.array([[bool(DECORATED.match(stamp)) for stamp, _ in row] for row in m.cells])
    if top.any():
        near = ndi.uniform_filter((bad & top).astype(float), 9) / np.maximum(ndi.uniform_filter(top.astype(float), 9), 1e-6)
        bad &= ~top | (colour > DECOR_LIMIT) | (near > DECOR_SHARE)
    bad &= correlation < KEEP_CORRELATION
    for y, x in zip(*np.nonzero(bad)):
        report.fail("C2", (int(x), int(y)), f"the art is not the map's picture ({m.cells[y][x][0]}: colour difference "
                                           f"{colour[y, x]:.0f}, edge correlation {correlation[y, x]:.2f})")


# -------------------------------------------------------------------------------------------------------------------- C3

def covered(field_set: Set, stamp: str, index: int) -> float:
    """The share of a cell the prop's own picture covers (opaque pixels: a contact shadow does not count)."""
    alpha = field_set.overlay(stamp)
    if alpha is None:
        return 0.0
    cols = field_set.stamps[stamp]["cols"]
    sx, sy = index % cols * HD, index // cols * HD
    cut = alpha[sy:sy + HD, sx:sx + HD]
    return float((cut > 0.8).mean()) if cut.size else 0.0


def body_walk(field_set: Set, stamp: str, index: int):
    """Why a cell of a stamp walks wrongly by its own picture, or None."""
    walk = field_set.walk_of(stamp, index)
    base = root(stamp)
    mask = re.search(r"(?<!_f\d)_(\d+)(_\d\d)?$", stamp)  # a terrain's edge piece may be mostly the ground beside it
    if SOLID_GROUND.match(base) and (not mask or mask[1] == "255") and all(w == "free" for w in walk):
        return f"{base} is free ground"
    if OPEN_GROUND.match(base) or SOLID_GROUND.match(base) or WALKABLE_PROPS.match(base):
        return None
    if all(w == "free" for w in walk) and not field_set.doorway(stamp, index):
        cols = field_set.stamps[stamp]["cols"]
        # the cell in front of a doorway is walked to the door
        if index >= cols and field_set.doorway(stamp, index - cols):
            return None
        share = covered(field_set, stamp, index)
        if share >= BODY:
            return f"free on the body of {base} ({share:.0%} of the cell is its picture)"
    return None


def check_walk(m: Map, report: Report):
    """C3."""
    for y in range(m.h):
        for x in range(m.w):
            stamp, index = m.cells[y][x]
            reason = body_walk(m.set, stamp, index)
            if reason:
                report.fail("C3", (x, y), reason)
                continue
            if OPEN_GROUND.match(root(stamp)) and all(w != "free" for w in m.set.walk_of(stamp, index)):
                near = [root(m.cells[j][i][0]) for j in range(max(0, y - 1), min(m.h, y + 2))
                        for i in range(max(0, x - 1), min(m.w, x + 2))]
                if all(OPEN_GROUND.match(n) for n in near):
                    report.fail("C3", (x, y), f"a wall on plain {root(stamp)} with no prop near")


# -------------------------------------------------------------------------------------------------------------------- C4

def spots(pack: Pack, m: Map):
    """The map's points (kind, label, x, y) and rectangles (kind, label, [x, y, w, h])."""
    points, rects = [], []
    # A chapter's `follower` is the camera's spot (128 left of and 120 above the leader), not a figure: not a spot.
    for mid, chapter, leader, _follower in pack.starts:
        if mid == m.id:
            points.append(("start", f"start {chapter}", *leader))
    for layer in m.data["layers"]:
        if layer["name"] == "objects":
            points += [("person", o["name"], o["x"], o["y"]) for o in layer["objects"]]
    for p in pack.manifest.get("map_prop", []):
        name = Path(p["file"]).name
        if p["map"] == m.id and name not in FURNITURE:
            points.append(("prop", Path(name).stem, *p["at"]))
    for d in pack.doors:
        if d.get("to") == m.id and "x" in d:
            points.append(("arrival", f"from map {d['map']}", d["x"], d["y"]))
        if d["map"] == m.id:
            rects.append(("door", "back" if d.get("back") else f"to {d['to']}", d["rect"]))
    for mid, scene, x, y in pack.gomaps:
        if mid == m.id:
            points.append(("arrival", f"gomap scene {scene}", x, y))
    for t in pack.triggers:
        if t["map"] == m.id:
            rects.append(("trigger", f"scene {t.get('scene', '?')}", t["rect"]))
    return points, rects


def check_spots(pack: Pack, m: Map, report: Report):
    """C4."""
    points, rects = spots(pack, m)
    labels = m.regions()

    def cell_of(x, y):
        return (min(m.w - 1, max(0, int(x) // CELL)), min(m.h - 1, max(0, int(y) // CELL)))

    # the ground the party is on: the region most of the ways in lead to
    ways = [m.region_at(labels, x, y) for kind, _, x, y in points if kind in ("start", "arrival")]
    ways = [r for r in ways if r]
    if not ways:
        ways = [r for kind, _, rect in rects if kind == "door" for r in m.regions_in(labels, rect)]
    if not ways:  # only hidden loads lead here: the largest ground
        sizes = np.bincount(labels.ravel())[1:]
        ways = [int(sizes.argmax()) + 1] if sizes.size else []
    main = max(set(ways), key=ways.count) if ways else 0
    # a door of the map that leads to the map itself joins the ground on its two sides
    joined = True
    while joined:
        joined = False
        for d in pack.doors:
            if d["map"] != m.id or d.get("to") != m.id:
                continue
            there = m.region_at(labels, d["x"], d["y"])
            if there and there != main and main in m.regions_in(labels, d["rect"]):
                labels[labels == there] = main
                joined = True
    for kind, label, x, y in points:
        region = m.region_at(labels, x, y)
        if kind == "person" and region != main and m.over_a_counter(labels, x, y, main):
            continue
        if not region:
            report.fail("C4", cell_of(x, y), f"{kind} {label} at ({x}, {y}) stands on a wall")
        elif region != main:
            report.fail("C4", cell_of(x, y), f"{kind} {label} at ({x}, {y}) cannot be reached on foot")
    taken = {}
    for name, _mask, (left, top), shown in figures(pack, m):
        if name.startswith("prop "):
            continue
        at = cell_of(left + QUARTER, top + QUARTER)
        for other, when in taken.get(at, []):
            if together(shown, when):  # two that take turns (a flag shows one and hides the other) are one person
                report.fail("C4", at, f"two people on one cell: {other} and {name}")
        taken.setdefault(at, []).append((name, shown))
    for kind, label, rect in rects:
        regions = m.regions_in(labels, rect)
        at = cell_of(rect[0] + rect[2] / 2, rect[1] + rect[3] / 2)
        if not regions:
            report.fail("C4", at, f"{kind} {label} {rect} holds no open ground")
        elif main not in regions:
            report.fail("C4", at, f"{kind} {label} {rect} cannot be reached on foot")
    check_figures(pack, m, report)
    check_doors(pack, m, report)
    check_mouths(pack, m, report)


def together(a, b) -> bool:
    """Whether two figures may be on the map at once: no chapter or flag keeps one of them away from the other."""
    (chapters_a, when_a), (chapters_b, when_b) = a, b
    if chapters_a and chapters_b and not set(chapters_a) & set(chapters_b):
        return False
    wanted = set(when_a) | set(when_b)
    return not any(f"not {w}" in wanted for w in wanted)


def figures(pack: Pack, m: Map):
    """The people and figure props of a map: label, mask (game pixels), its left top, (chapters, flags)."""
    out = []
    for layer in m.data["layers"]:
        if layer["name"] != "objects":
            continue
        for o in layer["objects"]:
            props = {p["name"]: p["value"] for p in o.get("properties", [])}
            when = [f"flagx {props['shown_if']}"] if "shown_if" in props else []
            when += [f"not flagx {props['hidden_if']}"] if "hidden_if" in props else []
            out.append((o["name"], np.ones((CELL, CELL), bool), (o["x"] - QUARTER, o["y"] - QUARTER), ([], when)))
    for p in pack.manifest.get("map_prop", []):
        name = Path(p["file"]).name
        if p["map"] != m.id or name in SCENERY:
            continue
        path = pack.folder / p["file"]
        if path.is_file():  # four pixels of the file to a game pixel, the bottom's middle at `at`
            alpha = Image.open(path).convert("RGBA").getchannel("A")
            mask = np.asarray(alpha.resize((max(1, alpha.width // 4), max(1, alpha.height // 4)), Image.BOX)) > 127
        else:
            mask = np.ones((CELL, CELL), bool)
        at = (p["at"][0] - mask.shape[1] // 2, p["at"][1] - mask.shape[0])
        out.append((f"prop {Path(name).stem} at ({p['at'][0]}, {p['at'][1]})", mask, at, (p.get("chapters", []), p.get("when", []))))
    return out


def check_figures(pack: Pack, m: Map, report: Report):
    """C4: no two figures over one another at the same time."""
    found = figures(pack, m)
    for k, (label, mask, (x, y), shown) in enumerate(found):
        for other, mask_b, (bx, by), shown_b in found[:k]:
            if not together(shown, shown_b):
                continue
            left, top = max(x, bx), max(y, by)
            right = min(x + mask.shape[1], bx + mask_b.shape[1])
            bottom = min(y + mask.shape[0], by + mask_b.shape[0])
            if right <= left or bottom <= top:
                continue
            both = mask[top - y:bottom - y, left - x:right - x] & mask_b[top - by:bottom - by, left - bx:right - bx]
            share = both.sum() / max(1, min(mask.sum(), mask_b.sum()))
            if share > OVERLAP:
                report.fail("C4", (min(m.w - 1, left // CELL), min(m.h - 1, top // CELL)),
                            f"{other} and {label} overlap ({share:.0%} of the smaller)")


def rect_cells(m: Map, rect):
    x, y, w, h = rect
    return [(cx, cy) for cy in range(max(0, y // CELL), min(m.h, (y + h - 1) // CELL + 1))
            for cx in range(max(0, x // CELL), min(m.w, (x + w - 1) // CELL + 1))]


def check_mouths(pack: Pack, m: Map, report: Report):
    """A way in holds the whole of its doorway, and no one is set down inside a door."""
    def open_cell(cx, cy):
        return bool(m.free[2 * cy:2 * cy + 2, 2 * cx:2 * cx + 2].any())

    def mouth_cell(cx, cy):
        stamp, index = m.cells[cy][cx]
        return open_cell(cx, cy) and bool(m.set.doorway(stamp, index) or DOOR_FEATURES.match(root(stamp)))

    points, _ = spots(pack, m)
    for d in [d for d in pack.doors if d["map"] == m.id]:
        x, y, w, h = d["rect"]
        for kind, label, px, py in points:
            if kind in ("start", "arrival") and x <= px < x + w and y <= py < y + h:
                report.fail("C4", (px // CELL, py // CELL), f"{kind} {label} at ({px}, {py}) is inside the door {d['rect']}")
        if d.get("back"):
            continue
        # The doorway's width is the run of mouth cells in the highest row the door reaches (below it a building's apron may be
        # wider, as the ship's); its depth is what lies open under that run. The ground in front is not asked for: the leader's
        # point is the middle of the figure, so a door that reached it would open before the figure is at the door.
        seeds = [c for c in rect_cells(m, d["rect"]) if mouth_cell(*c)]
        columns, mouth = set(), set()
        if seeds:
            top = min(cy for _, cy in seeds)
            for cx, cy in seeds:
                if cy != top:
                    continue
                for step in (-1, 1):
                    nx = cx
                    while 0 <= nx < m.w and mouth_cell(nx, top):
                        columns.add(nx)
                        nx += step
        for cx in columns:
            cy = top
            while cy > 0 and mouth_cell(cx, cy - 1):
                cy -= 1
            while cy < m.h and mouth_cell(cx, cy):
                mouth.add((cx, cy))
                cy += 1
        missing = sorted((cx, cy) for cx, cy in mouth
                         if not (x <= cx * CELL + CELL // 2 < x + w and y <= cy * CELL + CELL // 2 < y + h))
        if missing:
            report.fail("C4", missing[0], f"door to {d['to']} {d['rect']} leaves out {len(missing)} cell(s) of its doorway")


def check_doors(pack: Pack, m: Map, report: Report):
    """Every way in is at a doorway, every way out reaches a border, every open building has a door."""
    doors = [d for d in pack.doors if d["map"] == m.id]
    used = set()
    for d in doors:
        x, y, w, h = d["rect"]
        edge = x <= CELL or y <= CELL or x + w >= m.w * CELL - CELL or y + h >= m.h * CELL - CELL
        around = rect_cells(m, [x, y - CELL, w, h + CELL])
        buildings = {m.piece(cx, cy) for cx, cy in around if m.set.doorway(*m.cells[cy][cx])}
        used |= buildings
        drawn = any(p["map"] == m.id and Path(p["file"]).name in DOOR_PROPS and x <= p["at"][0] <= x + w
                    and y <= p["at"][1] <= y + h + CELL for p in pack.manifest.get("map_prop", []))
        if buildings or edge or drawn or any(DOOR_FEATURES.match(root(m.cells[cy][cx][0])) for cx, cy in around):
            continue
        wider = rect_cells(m, [x - CELL, y - CELL, w + 2 * CELL, h + 2 * CELL])
        # A way out of a room. With a `back` door on the same mat, a door that names its map is the same way out.
        if d.get("back") or any(b.get("back") and b["rect"] == d["rect"] for b in doors):
            if not any(not m.free[2 * cy:2 * cy + 2, 2 * cx:2 * cx + 2].all() for cx, cy in wider):
                report.fail("C4", (x // CELL, y // CELL), f"the way out {d['rect']} is in the middle of open ground")
        else:
            report.fail("C4", (x // CELL, y // CELL), f"door to {d['to']} {d['rect']} is at no doorway and no border")
    seen = set()
    for y in range(m.h):
        for x in range(m.w):
            piece = m.piece(x, y)
            if m.set.doorway(*m.cells[y][x]) and piece not in used and piece not in seen:
                seen.add(piece)
                report.fail("C4", (x, y), f"{root(piece[0])} has an open doorway and no door trigger")


# -------------------------------------------------------------------------------------------------------------------- C6

def seam(art: np.ndarray, labels: np.ndarray):
    """One border, as two strips (lines along it first, then the strip's width, then RGB) and their pixels' material labels (0 no
    street): the share of broken lines and the step of tone, or None where there is too little of one material to say. A line is
    judged when all of its pixels, on both sides, are of one material: a kerb or a stripe that crosses the strips slantwise is not."""
    (a, b), (la, lb) = art, labels
    one = (la == la[:, :1]).all(1) & (lb == la[:, :1]).all(1) & (la[:, 0] != 0)
    sides = [np.median(v, axis=1) for v in (a, b)]
    green = [(v[:, 1] > v[:, 0] + 8) & (v[:, 1] > v[:, 2] + 20) for v in sides]  # grass and plants have no seams to keep
    same = one & ~green[0] & ~green[1]
    if same.sum() < SEAM_LINES:
        return None
    va, vb = (ndi.gaussian_filter1d(v, 1.0, axis=0)[same] for v in sides)
    step = np.abs(va - vb).mean(1)
    whole = step <= SEAM_STEP
    tone = float(np.abs((va[whole] - vb[whole]).mean(0)).mean()) if whole.sum() >= SEAM_LINES else 0.0
    return float((~whole).mean()), tone


def check_seams(m: Map, art: Image.Image, report: Report):
    """C6."""
    if not (m.set.ground or {}).get("roads"):
        return
    kit = tool("road-kit")
    pieces = [{"stamp": m.cells[y][x][0], "x": x, "y": y} for y in range(m.h) for x in range(m.w) if m.cells[y][x][1] == 0]
    labels = kit.judged({"width": m.w, "height": m.h, "pieces": pieces}, m.set.stamps, HD)
    a = np.asarray(art, np.float32)
    w, g = SEAM_STRIP, SEAM_GAP
    for flip in (False, True):  # the borders between columns, then (the picture transposed) between rows
        pixels = a.swapaxes(0, 1) if flip else a
        marks = labels.T if flip else labels
        for y in range(m.h):
            for x in range(m.w):
                nx, ny = (x, y + 1) if flip else (x + 1, y)
                if nx >= m.w or ny >= m.h:
                    continue
                if not (kit.is_road(m.cells[y][x][0]) and kit.is_road(m.cells[ny][nx][0])):
                    continue
                line, at = (x, (y + 1) * HD) if flip else (y, (x + 1) * HD)  # the border's cell along it, and its pixel
                rows = slice(line * HD, (line + 1) * HD)
                sides = (slice(at - g - w, at - g), slice(at + g, at + g + w))
                found = seam(tuple(pixels[rows, side] for side in sides), tuple(marks[rows, side] for side in sides))
                if found and (found[0] > SEAM_BROKEN or found[1] > SEAM_TONE):
                    report.fail("C6", (x, y), f"a seam with cell ({nx}, {ny}): {found[0]:.0%} of the lines of one material "
                                              f"are broken, tone step {found[1]:.1f}")


# -------------------------------------------------------------------------------------------------------------------- C5

def tint(image: Image.Image, m: Map, px: int):
    over = Image.new("RGBA", image.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(over)
    q = px // 2
    for j, i in zip(*np.nonzero(~m.free)):
        colour = (150, 0, 255, 90) if m.quarters[j, i] == "high_wall" else (255, 0, 0, 70)
        d.rectangle([i * q, j * q, i * q + q - 1, j * q + q - 1], fill=colour)
    return Image.alpha_composite(image.convert("RGBA"), over)


def draw_check(pack: Pack, m: Map, art: Image.Image, report: Report, out: Path):
    px = 32
    image = tint(art.resize((m.w * px, m.h * px), Image.LANCZOS), m, px)
    d = ImageDraw.Draw(image)
    k = px / CELL
    for x, y in report.cells:
        d.rectangle([x * px, y * px, x * px + px - 1, y * px + px - 1], outline=(255, 255, 0, 255), width=2)
    points, rects = spots(pack, m)
    colours = {"start": (0, 255, 0), "person": (0, 255, 255), "prop": (255, 160, 0), "arrival": (255, 255, 255),
               "door": (0, 90, 255), "trigger": (255, 0, 255)}

    def text(x, y, label, colour):
        box = d.textbbox((x, y), label)
        d.rectangle(box, fill=(0, 0, 0, 255))
        d.text((x, y), label, fill=colour)

    for kind, label, rect in rects:
        x, y, w, h = (v * k for v in rect)
        d.rectangle([x, y, x + w - 1, y + h - 1], outline=colours[kind], width=3)
        text(x + 4, y + 4, f"{kind} {label}", colours[kind])
    for kind, label, x, y in points:
        cx, cy = x * k, y * k
        d.ellipse([cx - 7, cy - 7, cx + 7, cy + 7], outline=colours[kind], width=3)
        text(cx + 9, cy - 6, f"{kind} {label}" if kind != "person" else label, colours[kind])
    out.mkdir(parents=True, exist_ok=True)
    image.convert("RGB").save(out / f"{m.id}-check.png")


def stamp_sheet(pack: Pack, name: str, out: Path) -> int:
    """C3 on a set's own stamps: a sheet of every stamp with its walk drawn over it, the suspect cells boxed."""
    field_set = pack.sets.setdefault(name, Set(pack.folder, name))
    chosen = {}
    for stamp in field_set.stamps:  # one picture of a prop's phases
        chosen.setdefault((stamp.split("~")[0]), stamp)
    panels, failures = [], 0
    for stamp in chosen.values():
        s = field_set.stamps[stamp]
        pic = field_set.picture(stamp, "hd" if s.get("hd") else "picture").resize((s["cols"] * 32, s["rows"] * 32), Image.LANCZOS)
        over = Image.new("RGBA", pic.size, (0, 0, 0, 0))
        d = ImageDraw.Draw(over)
        for r, row in enumerate(s["walk"]):
            for c, walk in enumerate(row):
                if walk != "free":
                    colour = (150, 0, 255, 90) if walk == "high_wall" else (255, 0, 0, 70)
                    d.rectangle([c * 16, r * 16, c * 16 + 15, r * 16 + 15], fill=colour)
        for index in range(s["cols"] * s["rows"]):
            reason = body_walk(field_set, stamp, index)
            if reason:
                x, y = index % s["cols"], index // s["cols"]
                d.rectangle([x * 32, y * 32, x * 32 + 31, y * 32 + 31], outline=(255, 255, 0, 255), width=2)
                print(f"set {name} stamp {stamp} cell ({x}, {y}): C3 {reason}")
                failures += 1
        panel = Image.new("RGBA", (max(pic.width, 6 * len(stamp) + 6), pic.height + 14), (0, 0, 0, 255))
        panel.alpha_composite(Image.alpha_composite(pic.convert("RGBA"), over), (0, 14))
        ImageDraw.Draw(panel).text((2, 1), stamp, fill=(255, 255, 255))
        panels.append(panel)
    width, x, y, row, at = 1600, 0, 0, 0, []
    for panel in panels:
        if x + panel.width > width:
            x, y, row = 0, y + row + 8, 0
        at.append((x, y))
        x, row = x + panel.width + 8, max(row, panel.height)
    sheet = Image.new("RGB", (width, y + row), (40, 40, 40))
    for panel, place in zip(panels, at):
        sheet.paste(panel, place)
    out.mkdir(parents=True, exist_ok=True)
    sheet.save(out / f"stamps-{name}.png")
    print(f"set {name}: {len(chosen)} stamps, {failures} suspect cells, {out / f'stamps-{name}.png'}")
    return failures


# ------------------------------------------------------------------------------------------------------------------ main

def verify(pack: Pack, mid: int, out: Path | None, textures: Path) -> Report:
    report = Report(mid)
    m = pack.map(mid)
    art = check_extent(pack, m, report)
    check_picture(m, lay_props(pack, m, art), report, textures)
    check_walk(m, report)
    check_spots(pack, m, report)
    check_seams(m, art, report)
    if out:
        draw_check(pack, m, art, report, out)
    return report


class SelfTest(unittest.TestCase):
    """A pack of one block made here: grass, a rock and a house with a doorway, our own pictures."""

    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.pack = Path(self.temp.name)
        tiles = self.pack / "tiles" / "t"
        tiles.mkdir(parents=True)
        pictures = {"grass0": (2, 2, (60, 140, 50)), "rock": (2, 2, (130, 100, 80)), "house": (2, 2, (220, 60, 40))}
        rng = np.random.default_rng(1)
        table = ""
        for name, (cols, rows, colour) in pictures.items():
            a = np.clip(np.array(colour) + rng.integers(-25, 25, (rows * 16, cols * 16, 1)), 0, 255).astype(np.uint8)
            Image.fromarray(a).save(tiles / f"{name}.png")
        for name, walk in (("grass0", ["free free free free"] * 4), ("rock", ["wall wall wall wall"] * 4),
                           ("house", ["wall wall wall wall"] * 2 + ["free free wall wall"] * 2),
                           ("house_solid", ["wall wall wall wall"] * 4)):
            picture = f"tiles/t/{name.removesuffix('_solid')}.png"
            table += f'[[stamp]]\nname = "{name}"\npicture = "{picture}"\nwalk = {json.dumps(walk)}\n'
        (tiles / "t.toml").write_text(table, encoding="utf-8")
        alpha = np.zeros((128, 128, 4), np.uint8)
        alpha[..., 3] = 255
        Image.fromarray(alpha, "RGBA").save(tiles / "house.ov.png")
        self.entries = []
        for y in range(16):
            for x in range(16):
                name, ox, oy = "grass0", x // 2 * 2, y // 2 * 2
                if x >= 12:
                    name = "rock"
                if 4 <= x < 6 and 4 <= y < 6:
                    name = "house"
                self.entries.append(f"{name}:{(y - oy) * 2 + (x - ox)}")
        self.write(self.entries)
        self.paint()

    def tearDown(self):
        self.temp.cleanup()

    def write(self, entries, door="[64, 80, 32, 32]", person=(24, 24)):
        (self.pack / "maps").mkdir(exist_ok=True)
        data = {"width": 1, "height": 1, "properties": [{"name": "field_set", "value": "t"}],
                "tilesets": [{}, {"firstgid": 121, "tiles": [{"id": 0, "properties": [
                    {"name": "metatiles", "value": ", ".join(entries)}]}]}],
                "layers": [{"name": "blocks", "data": [121]},
                           {"name": "objects", "objects": [{"name": "man", "x": person[0], "y": person[1]}]}]}
        (self.pack / "maps" / "a.tmj").write_text(json.dumps(data), encoding="utf-8")
        (self.pack / "triggers.toml").write_text(f"[[door]]\nmap = 64\nrect = {door}\nto = 65\nx = 8\ny = 8\n", encoding="utf-8")
        (self.pack / "pack.toml").write_text(
            '[[map]]\nid = 64\nfile = "maps/a.tmj"\n[[map_art]]\nmap = 64\ntiles = "art/64/t{x}_{y}.webp"\n'
            '[triggers]\nfile = "triggers.toml"\n', encoding="utf-8")

    def paint(self):
        """The art of the map as it is now."""
        m = Pack(self.pack).map(64)
        art = self.pack / "art" / "64"
        art.mkdir(parents=True, exist_ok=True)
        reference(m, self.pack).resize((1024, 1024), Image.LANCZOS).save(art / "t0_0.webp", quality=90)

    def failures(self, check):
        report = verify(Pack(self.pack), 64, self.pack / "out", self.pack)
        return [line for c, line in report.lines if c == check]

    def test_a_map_whose_art_walk_and_spots_agree_passes(self):
        report = verify(Pack(self.pack), 64, self.pack / "out", self.pack)
        self.assertEqual(report.lines, [])
        self.assertTrue((self.pack / "out" / "64-check.png").is_file())

    def test_a_chapter_takes_its_own_map_of_an_id(self):
        (self.pack / "maps" / "b.tmj").write_text("{}", encoding="utf-8")
        (self.pack / "pack.toml").write_text(
            "".join(f'[[map]]\nid = 64\nfile = "maps/{c}.tmj"\nchapters = ["{c}"]\n' for c in "ab")
            + '[[map]]\nid = 65\nfile = "maps/a.tmj"\nchapters = ["b"]\n'
            + "".join(f'[[map_art]]\nmap = {m}\ntiles = "art/{m}/t{{x}}_{{y}}.webp"\n' for m in (64, 65))
            + '[[triggers]]\nfile = "triggers.toml"\nchapters = ["a"]\n', encoding="utf-8")
        a, b = Pack(self.pack, "a"), Pack(self.pack, "b")
        self.assertEqual((a.files[64].name, b.files[64].name), ("a.tmj", "b.tmj"))
        self.assertEqual((sorted(a.art), sorted(b.art)), ([64], [64, 65]))
        self.assertEqual((len(a.doors), len(b.doors)), (1, 0))
        self.assertEqual(sessions(self.pack, None), ["a", "b"])
        self.assertEqual(sessions(self.pack, "b"), ["b"])

    def test_an_extra_tile_and_a_missing_one_are_found(self):
        art = self.pack / "art" / "64"
        (art / "t0_0.webp").rename(art / "t1_0.webp")
        self.assertEqual(len(self.failures("C1")), 2)

    def test_art_of_another_design_is_not_the_maps_picture(self):
        moved = list(self.entries)
        for y in range(16):
            moved[y * 16:y * 16 + 16] = moved[y * 16:y * 16 + 16][::-1]
        self.write(moved)
        self.paint()
        self.write(self.entries)
        found = self.failures("C2")
        self.assertGreater(len(found), 64)  # the half where grass and rock changed places

    def test_a_free_cell_on_a_house_and_a_wall_on_open_grass_are_found(self):
        table = self.pack / "tiles" / "t" / "t.toml"
        text = table.read_text(encoding="utf-8")
        text = text.replace('["wall wall wall wall", "wall wall wall wall", "free free wall wall", "free free wall wall"]',
                            '["free free wall wall", "free free wall wall", "free free wall wall", "free free wall wall"]')
        text = text.replace('name = "house_solid"', 'name = "house_solid"', 1)
        text = text.replace('name = "grass0"\npicture = "tiles/t/grass0.png"\nwalk = ["free free free free"',
                            'name = "grass0"\npicture = "tiles/t/grass0.png"\nwalk = ["wall wall free free"')
        text = text.replace('["wall wall free free", "free free free free"', '["wall wall free free", "wall wall free free"')
        table.write_text(text, encoding="utf-8")
        found = " ".join(self.failures("C3"))
        self.assertIn("wall on plain grass", found)

    def test_a_person_on_a_rock_a_door_on_the_grass_and_a_house_without_a_door_are_found(self):
        self.write(self.entries, door="[128, 128, 16, 16]", person=(216, 24))
        found = " ".join(self.failures("C4"))
        self.assertIn("person man at (216, 24) stands on a wall", found)
        self.assertIn("at no doorway", found)
        self.assertIn("house has an open doorway and no door trigger", found)

    def test_a_way_in_holds_its_whole_doorway(self):
        self.write(self.entries, door="[64, 80, 8, 16]")
        self.assertIn("leaves out 1 cell(s)", " ".join(self.failures("C4")))
        self.write(self.entries, door="[64, 80, 16, 16]")
        self.assertNotIn("leaves out", " ".join(self.failures("C4")))

    def test_nobody_is_set_down_inside_a_door(self):
        door = "[64, 80, 32, 32]"
        self.write(self.entries, door=door)
        triggers = self.pack / "triggers.toml"
        extra = f"[[door]]\nmap = 64\nrect = {door}\nto = 64\nx = 72\ny = 104\n"
        triggers.write_text(triggers.read_text(encoding="utf-8") + extra, encoding="utf-8")
        self.assertIn("is inside the door", " ".join(self.failures("C4")))

    def test_a_spot_behind_a_wall_cannot_be_reached(self):
        walled = list(self.entries)
        for y in range(16):
            walled[y * 16 + 2] = walled[y * 16 + 3] = "rock:0"
        self.write(walled)
        self.assertTrue(any("cannot be reached" in line for line in self.failures("C4")))

    def test_a_person_behind_a_counter_is_talked_to_over_it(self):
        walled = list(self.entries)
        for x in range(16):
            walled[2 * 16 + x] = "rock:0"
        self.write(walled, person=(120, 24))
        self.assertTrue(any("man" in line and "cannot be reached" in line for line in self.failures("C4")))
        table = self.pack / "tiles" / "t" / "t.toml"
        text = table.read_text(encoding="utf-8")
        table.write_text(text.replace(json.dumps(["wall wall wall wall"] * 4), json.dumps(["counter " * 3 + "counter"] * 4)),
                         encoding="utf-8")
        self.assertFalse(any("man" in line for line in self.failures("C4")), self.failures("C4"))

    def test_a_map_with_no_way_in_judges_its_spots_by_its_largest_ground(self):
        self.write(self.entries, door="[0, 240, 16, 16]")
        self.assertFalse(any("cannot be reached" in line for line in self.failures("C4")))

    def test_a_street_of_another_tone_or_with_a_moved_kerb_is_a_seam(self):
        rng = np.random.default_rng(3)
        labels = np.full((64, 6), 1)
        road = np.full((64, 6, 3), 90.0)
        road[20:30] = 220.0  # a kerb
        noisy = road + rng.normal(0, 2, road.shape)
        self.assertEqual(seam((road, noisy), (labels, labels))[0], 0.0)
        self.assertGreater(seam((road, noisy + 14), (labels, labels))[1], SEAM_TONE)
        self.assertGreater(seam((road, np.roll(noisy, 9, axis=0)), (labels, labels))[0], SEAM_BROKEN)
        self.assertIsNone(seam((road, noisy), (labels, labels * 0)))

    def test_two_figures_that_overlap_at_the_same_time_are_found(self):
        picture = np.full((128, 96, 4), 255, np.uint8)
        Image.fromarray(picture, "RGBA").save(self.pack / "figure.png")
        self.write(self.entries, person=(40, 200))

        def props(second, when, chapters=""):
            text = (self.pack / "pack.toml").read_text(encoding="utf-8").split("[[map_prop]]")[0]
            for at, flags, extra in (([96, 64], ["flagx 1"], ""), (second, when, chapters)):
                text += f"""[[map_prop]]
map = 64
at = {at}
file = "figure.png"
when = {json.dumps(flags)}
{extra}
"""
            (self.pack / "pack.toml").write_text(text, encoding="utf-8")
            return [line for line in self.failures("C4") if "overlap" in line]

        self.assertEqual(len(props([104, 72], ["flagx 1"])), 1)
        self.assertEqual(len(props([104, 72], [])), 1)
        self.assertEqual(props([104, 72], ["not flagx 1"]), [])  # never together
        self.assertEqual(props([128, 64], ["flagx 1"]), [])  # side by side
        # a person under a prop
        self.assertEqual(len(props([40, 208], [])), 1)

    def test_the_free_cell_of_a_body_is_named_and_the_doorway_is_not(self):
        field_set = Set(self.pack, "t")
        self.assertIsNone(body_walk(field_set, "house", 2))
        field_set.stamps["house"]["walk"][0] = ["free"] * 4
        field_set.stamps["house"]["walk"][1] = ["free"] * 4
        field_set.stamps["house_solid"]["walk"][0] = ["free"] * 4
        field_set.stamps["house_solid"]["walk"][1] = ["free"] * 4
        self.assertIn("free on the body of house", body_walk(field_set, "house", 1))


def option(argv, name, default=None):
    return argv[argv.index(name) + 1] if name in argv else default


def main(argv) -> int:
    if argv and argv[0] == "--selftest":
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(SelfTest)
        return 0 if unittest.TextTestRunner(verbosity=1).run(suite).wasSuccessful() else 1
    if not argv or argv[0].startswith("-"):
        print(__doc__)
        return 2
    folder = Path(argv[0])
    chapters = sessions(folder, option(argv, "--chapter"))
    pack = Pack(folder, chapters[0])
    out = Path(option(argv, "--out")) if "--out" in argv else None
    textures = tool("textures").folder(option(argv, "--textures", TEXTURES))
    if "--stamps" in argv:
        return 1 if stamp_sheet(pack, option(argv, "--stamps"), out or Path(".work/map-check")) else 0
    if not textures.is_dir():
        print(f"warning: no textures folder {textures}: a ground laid from a texture file is judged by the stamps alone",
              file=sys.stderr)
    failed = 0
    for chapter in chapters:
        pack = Pack(folder, chapter)
        wanted = [int(v) for v in option(argv, "--maps").split(",")] if "--maps" in argv else sorted(pack.art)
        if len(chapters) > 1:
            print(f"== {chapter}")
            wanted = [mid for mid in wanted if mid in pack.files]
        elif any(mid not in pack.files for mid in wanted):
            print(f"no such map in the session of {chapter}: {[mid for mid in wanted if mid not in pack.files]}", file=sys.stderr)
            return 2
        # a session's pictures go to a folder of their own when there are several
        to = out / chapter if out and len(chapters) > 1 else out
        summary, bad = [], 0
        for mid in wanted:
            report = verify(pack, mid, to, textures)
            for _, line in report.lines:
                print(line)
            counts = " ".join(f"{c}={report.count(c)}" for c in ("C1", "C2", "C3", "C4", "C6"))
            m = pack.map(mid)
            summary.append(f"map {mid}: {'FAIL' if report.lines else 'ok'} ({counts}, {m.w * m.h} cells)")
            bad += bool(report.lines)
        print("\n".join(summary))
        print(f"{len(wanted) - bad} of {len(wanted)} maps pass")
        failed += bad
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
