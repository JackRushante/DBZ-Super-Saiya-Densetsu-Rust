#!/usr/bin/env python3
"""Builds a pack map from a designer's layout of stamps.

    python tools/mods/layout-to-map.py <layout.json> <set> <map.tmj> [--pack examples/story-trunks] [--render DIR] [--hd N]

`layout.json` is what the map's designer hands in (made from the folder `designer/<set>/` of stamp pictures and `stamps.json`):

    {"width": 64, "height": 48,                      # in cells (16 x 16 pixels; a multiple of 16 each way)
     "pieces": [{"stamp": "sea0", "x": 0, "y": 0}],  # stamps by their top left cell
     "spots": {"start": [33, 19], "attack_square": [50, 20, 8, 6], "exit": [63, 29],
               "doors": {"shop": [32, 15]}, "capsules": [[7, 1]], "people": [[36, 17]]}}

The set's own table (`<pack>/tiles/<set>/<set>.toml`) gives the size and the walk of each stamp. The tool refuses a stamp the
set does not have, a piece that leaves the map or covers another, and a cell left empty. A building has two stamps in the
set, `<name>_solid` (scenery) and `<name>` (its doorway open); a piece takes the open one only when one of the layout's
`doors` is a cell of it. Then it writes the map: the map file's other layers (objects, zones, start) are kept from the file
being replaced, and its blocks and new metatiles are the layout's. The spots are printed as JSON in the map's pixel
coordinates (a cell is 16 pixels; points are the middle of their cell), ready for triggers, doors and objects:
`start`, `attack_square` (x, y, w, h), `exit`, `doors` (each the doorway of its building and the cell in front, x, y, w, h), `capsules`,
`people`, and `walk`, the share of cells a leader can stand on. `--render DIR` also draws the map's picture (the stamps'
pictures at 1x, 16 pixels a cell, and `<name>-design.png` at 16 pixels a cell from the HD pictures, with the walls shaded);
`--hd N` adds `<name>-hd.png` at N pixels a cell (64 is the full HD picture).

A layout may also have a `terrain` (free-form ground, drawn as a mask of cells and resolved into the pieces of the set's kit,
`tools/mods/terrain-kit.py`); the `pieces` are then laid on top of it (they may cover terrain, not each other) and no cell
has to be left empty:

    "terrain": {"base": "ground",                     # the set's base ground, the cells no layer holds
                "layers": {"plateau": ["..####..", ...],   # one string a row, one character a cell: "#" is the terrain
                           "path": ["....#...", ...]}}

The kit's table is `<pack>/tiles/<set>/terrains.json`. A cell takes the highest layer (by the kit's `z`) that holds it; a
prop's stamp (a tree, a house) is chosen by the phase of its place (`name~ab`) so that the ground under it goes on.
"""

import importlib.util
import json
import sys
import tomllib
from collections import deque
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

BLOCK = 16
MAX_NEW_BLOCKS = 120


class Refusal(Exception):
    pass


def load_set(pack: Path, name: str) -> dict:
    """The stamps of a set: name -> {cols, rows, walk (rows of quarter words), picture, hd}."""
    path = pack / "tiles" / name / f"{name}.toml"
    if not path.is_file():
        raise Refusal(f"no field set {name!r}: {path} is missing")
    out = {}
    for s in tomllib.loads(path.read_text(encoding="utf-8")).get("stamp", []):
        walk = [row.split() for row in s["walk"]]
        out[s["name"]] = {"cols": len(walk[0]) // 2, "rows": len(walk) // 2, "walk": walk,
                          "picture": s["picture"], "hd": s.get("hd")}
    return out


def has(stamps: dict, name: str) -> bool:
    """A stamp of the set, or a prop that has a stamp for every phase of the kit's texture (`name~ab`)."""
    return name in stamps or f"{name}~00" in stamps


def info_of(stamps: dict, name: str) -> dict:
    return stamps[name] if name in stamps else stamps[f"{name}~00"]


def root(name: str) -> str:
    return name.split("~")[0]


def at_phase(stamps: dict, name: str, x: int, y: int, period: int) -> str:
    """The stamp of a piece at the cell (x, y): a prop's phase picture where the set has them."""
    if name in stamps or not period:
        return name
    return f"{name}~{x % period}{y % period}"


def open_name(stamps: dict, name: str, opened: bool) -> str:
    """The stamp a piece uses: a building with a twin is scenery unless a door opens in it."""
    if has(stamps, f"{name}_solid"):
        return name if opened else f"{name}_solid"
    return name


def load_kit(pack: Path, name: str):
    """The set's terrain kit (`terrains.json` next to the set's table), or None."""
    path = pack / "tiles" / name / "terrains.json"
    return json.loads(path.read_text(encoding="utf-8")) if path.is_file() else None


def terrain_module():
    spec = importlib.util.spec_from_file_location("terrain_kit", Path(__file__).with_name("terrain-kit.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def check(layout: dict, stamps: dict, terrain=False) -> tuple[list, dict]:
    """Places the pieces on a grid of cells; returns the grid of (piece index) and the pieces' sizes."""
    w, h = layout["width"], layout["height"]
    if w % BLOCK or h % BLOCK:
        raise Refusal(f"the map is {w} x {h} cells: a map is a whole number of blocks of {BLOCK} x {BLOCK}")
    owner = [[None] * w for _ in range(h)]
    problems = []
    for i, p in enumerate(layout["pieces"]):
        name, x, y = p["stamp"], p["x"], p["y"]
        base = name[:-6] if name.endswith("_solid") else name
        if not has(stamps, name) and not has(stamps, base):
            problems.append(f"piece {i}: unknown stamp {name!r}")
            continue
        info = info_of(stamps, name) if has(stamps, name) else info_of(stamps, base)
        cols, rows = info["cols"], info["rows"]
        if x < 0 or y < 0 or x + cols > w or y + rows > h:
            problems.append(f"piece {i}: {name} at {x}, {y} ({cols} x {rows}) leaves the {w} x {h} map")
            continue
        for r in range(rows):
            for c in range(cols):
                o = owner[y + r][x + c]
                if o is not None:
                    q = layout["pieces"][o]
                    problems.append(f"overlap at {x + c}, {y + r}: {name} ({x}, {y}) and {q['stamp']} ({q['x']}, {q['y']})")
                owner[y + r][x + c] = i
    holes = [] if terrain else [(x, y) for y in range(h) for x in range(w) if owner[y][x] is None]
    if holes:
        problems.append(f"{len(holes)} empty cells, the first: {holes[:10]}")
    if problems:
        raise Refusal("\n".join(problems[:40]))
    return owner, {}


def build(layout: dict, stamps: dict, kit=None):
    """The cells of the map: cell[y][x] = (stamp name, index in its stamp). Returns (cell, owner, problems)."""
    terrain = layout.get("terrain")
    if terrain and not kit:
        raise Refusal("the layout has a terrain, but the set has no kit (tiles/<set>/terrains.json)")
    owner, _ = check(layout, stamps, bool(terrain))
    w, h = layout["width"], layout["height"]
    doors = [tuple(v) for v in layout.get("spots", {}).get("doors", {}).values()]
    opened = set()
    for dx, dy in doors:
        if 0 <= dx < w and 0 <= dy < h:
            opened.add(owner[dy][dx])
    problems = []
    if terrain:
        cell, problems = terrain_module().resolve(kit, w, h, terrain, have=set(stamps))
    else:
        cell = [[None] * w for _ in range(h)]
    period = kit["period"] if kit else 0
    for i, p in enumerate(layout["pieces"]):
        name = at_phase(stamps, open_name(stamps, p["stamp"], i in opened), p["x"], p["y"], period)
        info = stamps[name]
        if terrain and "~" in name and root(name) not in (kit.get("overlays") or {}):
            # a prop without an overlay picture is laid on the base ground: over a terrain its patch of ground shows
            names = sorted((t["name"] for t in kit["terrains"]), key=len, reverse=True)
            under = {next((n for n in names if cell[p["y"] + r][p["x"] + c][0].startswith(n + "_")), None)
                     for r in range(info["rows"]) for c in range(info["cols"])}
            under.discard(None)
            if under:
                problems.append(f"{p['stamp']} at ({p['x']}, {p['y']}) covers terrain ({', '.join(sorted(under))}): the ground "
                                f"under the prop is the base ground")
        for r in range(info["rows"]):
            for c in range(info["cols"]):
                cell[p["y"] + r][p["x"] + c] = (name, r * info["cols"] + c)
    return cell, owner, problems


def quarter_wall(stamps, cell, qc, qr):
    name, idx = cell[qr // 2][qc // 2]
    info = stamps[name]
    row = (idx // info["cols"]) * 2 + qr % 2
    col = (idx % info["cols"]) * 2 + qc % 2
    return info["walk"][row][col] != "free"


def walkable_cells(stamps, cell, w, h):
    """Cells where all four quarters are free (a leader can stand on)."""
    return [[not any(quarter_wall(stamps, cell, 2 * x + a, 2 * y + b) for a in (0, 1) for b in (0, 1)) for x in range(w)]
            for y in range(h)]


def reachable(walk, start):
    h, w = len(walk), len(walk[0])
    seen = {start}
    q = deque([start])
    while q:
        x, y = q.popleft()
        for nx, ny in ((x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)):
            if 0 <= nx < w and 0 <= ny < h and walk[ny][nx] and (nx, ny) not in seen:
                seen.add((nx, ny))
                q.append((nx, ny))
    return seen


def blocks_of(cell, w, h):
    defs, grid = {}, []
    for by in range(h // BLOCK):
        for bx in range(w // BLOCK):
            entries = [f"{cell[by * BLOCK + r][bx * BLOCK + c][0]}:{cell[by * BLOCK + r][bx * BLOCK + c][1]}"
                       for r in range(BLOCK) for c in range(BLOCK)]
            text = ", ".join(entries)
            defs.setdefault(text, len(defs))
            grid.append(defs[text])
    return grid, list(defs)


def write_map(path: Path, cell, w, h, field_set: str) -> dict:
    """Writes the map file: the layers other than `blocks` and the first tileset are kept from the file being replaced."""
    old = json.loads(path.read_text(encoding="utf-8"))
    grid, defs = blocks_of(cell, w, h)
    if len(defs) > MAX_NEW_BLOCKS:
        raise Refusal(f"{len(defs)} new blocks: a map takes at most {MAX_NEW_BLOCKS}")
    tilesets = [old["tilesets"][0], {
        "firstgid": 121, "name": "new", "tilecount": len(defs), "tilewidth": 256, "tileheight": 256,
        "tiles": [{"id": i, "properties": [{"name": "metatiles", "type": "string", "value": t}]} for i, t in enumerate(defs)]}]
    props = [p for p in old["properties"] if p["name"] != "field_set"]
    props.append({"name": "field_set", "type": "string", "value": field_set})
    layers = [dict(layer, width=w // BLOCK, height=h // BLOCK, data=[121 + g for g in grid]) if layer["name"] == "blocks"
              else layer for layer in old["layers"]]
    out = dict(old, tilesets=tilesets, properties=props, layers=layers, width=w // BLOCK, height=h // BLOCK)
    path.write_text(json.dumps(out, indent=1) + "\n", encoding="utf-8", newline="\n")
    return {"new_blocks": len(defs), "blocks": [w // BLOCK, h // BLOCK]}


def centre(c):
    return [c[0] * 16 + 8, c[1] * 16 + 8]


def spots_px(layout, stamps, cell, owner, walk):
    sp = layout.get("spots", {})
    out = {"walk": round(sum(map(sum, walk)) / (len(walk) * len(walk[0])), 3)}
    if "start" in sp:
        out["start"] = centre(sp["start"])
    if "attack_square" in sp:
        x, y, w, h = sp["attack_square"]
        out["attack_square"] = [x * 16, y * 16, w * 16, h * 16]
    if "exit" in sp:
        out["exit"] = centre(sp["exit"])
    doors = {}
    for key, (dx, dy) in sp.get("doors", {}).items():
        p = layout["pieces"][owner[dy][dx]]
        info = info_of(stamps, p["stamp"]) if has(stamps, p["stamp"]) else info_of(stamps, p["stamp"] + "_solid")
        top = p["y"] + info["rows"] - 2  # the doorway row, above the steps
        free = [c for c in range(info["cols"]) if root(cell[top][p["x"] + c][0]) == p["stamp"]
                and not quarter_wall(stamps, cell, 2 * (p["x"] + c), 2 * top)
                and not quarter_wall(stamps, cell, 2 * (p["x"] + c) + 1, 2 * top + 1)]
        run = {dx - p["x"]}  # the doorway cells next to the door's own column
        for step in (-1, 1):
            c = dx - p["x"] + step
            while c in free:
                run.add(c)
                c += step
        x0 = p["x"] + min(run)
        # the whole doorway's width: its row, the step under it and the cell in front of the building
        doors[key] = [x0 * 16, top * 16, (max(run) - min(run) + 1) * 16, 48]
    out["doors"] = doors
    out["capsules"] = [centre(c) for c in sp.get("capsules", [])]
    out["people"] = [centre(c) for c in sp.get("people", [])]
    return out


def render(layout, stamps, cell, walk, pack: Path, field_set: str, folder: Path, name: str, hd_px: int = 0):
    folder.mkdir(parents=True, exist_ok=True)
    w, h = layout["width"], layout["height"]
    one, hd = {}, {}
    img1 = Image.new("RGB", (w * 16, h * 16))
    img2 = Image.new("RGB", (w * 16, h * 16))
    img3 = Image.new("RGB", (w * hd_px, h * hd_px)) if hd_px else None
    kit = load_kit(pack, field_set)
    if hd_px and kit and kit.get("overlays"):
        img3 = compose_hd(layout, stamps, kit, pack, field_set, hd_px)
    for y in range(h):
        for x in range(w):
            n, idx = cell[y][x]
            info = stamps[n]
            if n not in one:
                one[n] = Image.open(pack / info["picture"]).convert("RGB")
                hd[n] = Image.open(pack / info["hd"]).convert("RGB") if info["hd"] else None
            cols = info["cols"]
            sx, sy = (idx % cols) * 16, (idx // cols) * 16
            img1.paste(one[n].crop((sx, sy, sx + 16, sy + 16)), (x * 16, y * 16))
            if hd[n]:
                sx, sy = (idx % cols) * 64, (idx // cols) * 64
                tile = hd[n].crop((sx, sy, sx + 64, sy + 64))
                img2.paste(tile.resize((16, 16), Image.LANCZOS), (x * 16, y * 16))
                if img3 is not None and not (kit and kit.get("overlays")):
                    img3.paste(tile if hd_px == 64 else tile.resize((hd_px, hd_px), Image.LANCZOS), (x * hd_px, y * hd_px))
    img1.save(folder / f"{name}-1x.png")
    img2.save(folder / f"{name}-design.png")
    if img3 is not None:
        img3.save(folder / f"{name}-hd.png")
    over = Image.new("RGBA", img2.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(over)
    for y in range(h):
        for x in range(w):
            if not walk[y][x]:
                d.rectangle([x * 16, y * 16, x * 16 + 15, y * 16 + 15], fill=(255, 0, 0, 70))
    base = img2.convert("RGBA")
    base.alpha_composite(over)
    base.convert("RGB").save(folder / f"{name}-walls.png")


def overlay_picture(pack: Path, field_set: str, name: str):
    """The RGBA picture (4x) a prop of the set is laid over the ground with in the HD art, or None."""
    path = pack / "tiles" / field_set / f"{name}.ov.png"
    return Image.open(path).convert("RGBA") if path.is_file() else None


def compose_hd(layout, stamps, kit, pack: Path, field_set: str, hd_px: int = 64):
    """The map's HD picture. The ground is made of the stamps' pictures (the terrain, and the pieces that have no overlay);
    a prop that has an overlay picture (`tiles/<set>/<name>.ov.png`, an alpha-cut outline with a contact shadow) is laid over
    that ground, whatever the ground is (not the patch of ground its stamp carries), and so is each `decor` of the layout
    ({"prop": name, "x", "y", "scale", "flip"}: scenery with no walk, over a plateau's top or a road)."""
    w, h = layout["width"], layout["height"]
    overlays = (kit or {}).get("overlays") or {}
    ground = dict(layout, pieces=[p for p in layout["pieces"] if root(p["stamp"]).replace("_solid", "") not in overlays])
    cell, _, _ = build(ground, stamps, kit)
    img = Image.new("RGBA", (w * hd_px, h * hd_px))
    cache = {}
    for y in range(h):
        for x in range(w):
            n, idx = cell[y][x]
            info = stamps[n]
            if n not in cache:
                cache[n] = Image.open(pack / info["hd"]).convert("RGB") if info["hd"] else None
            if cache[n] is None:
                continue
            cols = info["cols"]
            sx, sy = (idx % cols) * 64, (idx // cols) * 64
            tile = cache[n].crop((sx, sy, sx + 64, sy + 64))
            img.paste(tile if hd_px == 64 else tile.resize((hd_px, hd_px), Image.LANCZOS), (x * hd_px, y * hd_px))
    scale = hd_px / 64

    def lay(name, x, y, k=1.0, flip=False):
        ov = overlay_picture(pack, field_set, name)
        if ov is None:
            return
        if flip:
            ov = ov.transpose(Image.FLIP_LEFT_RIGHT)
        size = (max(1, round(ov.width * scale * k)), max(1, round(ov.height * scale * k)))
        if size != ov.size:
            ov = ov.resize(size, Image.LANCZOS)
        img.paste(ov, (round(x * hd_px), round(y * hd_px)), ov)

    for p in layout["pieces"]:
        r = root(p["stamp"]).replace("_solid", "")
        if r in overlays:
            lay(r, p["x"], p["y"])
    for d in layout.get("decor", []):
        if d["prop"] not in overlays:
            raise Refusal(f"decor {d['prop']!r}: the set has no such overlay")
        k = d.get("scale", 1.0)
        # a scaled decor is centred on its cell box
        ov = overlays[d["prop"]]
        x = d["x"] + ov["cols"] * (1 - k) / 2
        y = d["y"] + ov["rows"] * (1 - k) / 2
        lay(d["prop"], x, y, k, d.get("flip", False))
    return img.convert("RGB")


def write_art(image, pack: Path, map_id: int, quality: int = 85, chapter: str | None = None) -> int:
    """Writes the map's HD art as the tiles of the pack's `[[map_art]]` entry (one a block, a lossy WebP). The `.webp` files the
    map's folder already holds are deleted first: a map that changed size would otherwise keep tiles of its old picture.
    `chapter`: the entry of that chapter's session; without it every entry of the map (one, unless two chapters each have a
    map of that id)."""
    manifest = tomllib.loads((pack / "pack.toml").read_text(encoding="utf-8"))
    entries = [e for e in manifest.get("map_art", []) if e["map"] == map_id
               and (chapter is None or not e.get("chapters") or chapter in e["chapters"])]
    if not entries:
        raise Refusal(f"the pack has no [[map_art]] entry of map {map_id}")
    return sum(write_tiles(image, pack, map_id, entry["tiles"], quality) for entry in entries)


def write_tiles(image, pack: Path, map_id: int, tiles: str, quality: int) -> int:
    block = BLOCK * 64
    count = 0
    for old in (pack / tiles.replace("{x}", "0").replace("{y}", "0")).parent.glob("*.webp"):
        old.unlink()
    for by in range(image.height // block):
        for bx in range(image.width // block):
            to = pack / tiles.replace("{x}", str(bx)).replace("{y}", str(by))
            to.parent.mkdir(parents=True, exist_ok=True)
            tile = np.asarray(image.crop((bx * block, by * block, (bx + 1) * block, (by + 1) * block)), dtype=np.float32)
            # a flat sky or floor would encode to long runs of equal bytes that can match the ROM's by chance (the pack is refused): a
            # grain of one level, which the eye does not see, keeps them apart
            rng = np.random.default_rng(map_id * 1000 + by * 10 + bx)
            from scipy import ndimage as ndi
            soft = ndi.gaussian_filter(rng.normal(0, 1, tile.shape[:2]), 14)
            soft = soft / (np.abs(soft).max() + 1e-6) * 4.0  # a slow drift of about 4 levels, the flat sky's only texture
            grain = (rng.normal(0, 0.9, tile.shape[:2]) + soft)[..., None]
            Image.fromarray(np.clip(tile + grain, 0, 255).astype(np.uint8)).save(to, "WEBP", quality=quality)
            count += 1
    return count


class SelfTest(__import__("unittest").TestCase):
    """The terrain layer of a layout, on an in-memory set (the pictures are not needed)."""

    def setUp(self):
        self.tk = terrain_module()
        self.kit = self.tk.synthetic_meta()
        self.kit["stamps"] = []
        names = self.tk.reachable_names(self.kit, trials=1500)
        walk = [["free"] * 4] * 4
        self.stamps = {n: dict(cols=2, rows=2, walk=walk, picture="", hd=None) for n in names}
        one = [["free", "free"], ["free", "free"]]
        for a in range(2):
            for b in range(2):
                self.stamps[f"tree~{a}{b}"] = dict(cols=1, rows=1, walk=[["wall", "wall"], ["wall", "wall"]], picture="", hd=None)

    def layout(self, pieces, w=16, h=16, layers=None):
        rows = ["#" * 6 + "." * 10 if 3 <= y < 9 else "." * 16 for y in range(h)]
        return {"width": w, "height": h, "pieces": pieces,
                "terrain": {"base": "g", "layers": layers or {"sand": rows}}}

    def test_terrain_fills_every_cell_and_pieces_go_on_top_with_the_phase_of_their_place(self):
        cell, owner, problems = build(self.layout([{"stamp": "tree", "x": 3, "y": 3}, {"stamp": "tree", "x": 5, "y": 4}]),
                                      self.stamps, self.kit)
        self.assertEqual(cell[3][3][0], "tree~11")
        self.assertEqual(cell[4][5][0], "tree~10")
        self.assertTrue(cell[3][4][0].startswith("sand_"))
        self.assertEqual(cell[10][10][0], "g")
        self.assertEqual(cell[0][0][1], 0)
        self.assertEqual(cell[1][3][1], 1 * 2 + 1)
        self.assertEqual(len([p for p in problems if "covers terrain (sand)" in p]), 2)  # trees on the sand say so

    def test_without_a_terrain_a_hole_is_still_refused_and_pieces_still_may_not_overlap(self):
        flat = {"width": 16, "height": 16, "pieces": []}
        with self.assertRaises(Refusal):
            build(flat, self.stamps, None)
        both = self.layout([{"stamp": "tree", "x": 12, "y": 12}, {"stamp": "tree", "x": 12, "y": 12}])
        with self.assertRaises(Refusal):
            build(both, self.stamps, self.kit)
        with self.assertRaises(Refusal):
            build(self.layout([]), self.stamps, None)

    def test_a_prop_on_the_base_ground_says_nothing(self):
        _, _, problems = build(self.layout([{"stamp": "tree", "x": 12, "y": 12}]), self.stamps, self.kit)
        self.assertEqual(problems, [])


class ArtTest(__import__("unittest").TestCase):
    """`write_art` leaves the map's folder holding exactly the picture's tiles."""

    def test_the_tiles_of_an_older_and_bigger_map_are_deleted(self):
        import tempfile
        with tempfile.TemporaryDirectory() as folder:
            pack = Path(folder)
            (pack / "pack.toml").write_text('[[map_art]]\nmap = 65\ntiles = "art/hd/maps/65/t{x}_{y}.webp"\n', encoding="utf-8")
            art = pack / "art" / "hd" / "maps" / "65"
            art.mkdir(parents=True)
            (art / "t9_6.webp").write_bytes(b"old")
            self.assertEqual(write_art(Image.new("RGB", (2048, 1024), (40, 90, 40)), pack, 65), 2)
            self.assertEqual(sorted(p.name for p in art.iterdir()), ["t0_0.webp", "t1_0.webp"])


    def test_a_chapter_writes_the_art_entry_of_its_own_session(self):
        import tempfile
        with tempfile.TemporaryDirectory() as folder:
            pack = Path(folder)
            (pack / "pack.toml").write_text(
                "".join(f'[[map_art]]\nmap = 65\ntiles = "{c}/t{{x}}_{{y}}.webp"\nchapters = ["{c}"]\n' for c in "ab"),
                encoding="utf-8")
            image = Image.new("RGB", (1024, 1024), (40, 90, 40))
            self.assertEqual(write_art(image, pack, 65, chapter="b"), 1)
            self.assertEqual(sorted(p.name for p in pack.iterdir()), ["b", "pack.toml"])
            self.assertEqual(write_art(image, pack, 65), 2)
            self.assertTrue((pack / "a" / "t0_0.webp").is_file())


def main(argv):
    if argv and argv[0] == "--self-test":
        load = __import__("unittest").defaultTestLoader.loadTestsFromTestCase
        suite = __import__("unittest").TestSuite([load(SelfTest), load(ArtTest)])
        return 0 if __import__("unittest").TextTestRunner(verbosity=1).run(suite).wasSuccessful() else 1
    if len(argv) < 3:
        print(__doc__)
        return 2
    layout_path, field_set, map_path = Path(argv[0]), argv[1], Path(argv[2])
    pack = Path(argv[argv.index("--pack") + 1]) if "--pack" in argv else Path("examples/story-trunks")
    shots = Path(argv[argv.index("--render") + 1]) if "--render" in argv else None
    hd_px = int(argv[argv.index("--hd") + 1]) if "--hd" in argv else 0
    layout = json.loads(layout_path.read_text(encoding="utf-8"))
    try:
        stamps = load_set(pack, field_set)
        cell, owner, problems = build(layout, stamps, load_kit(pack, field_set))
        for line in problems:
            print(f"warning: {line}", file=sys.stderr)
    except Refusal as e:
        print(f"refused: {e}", file=sys.stderr)
        return 1
    w, h = layout["width"], layout["height"]
    walk = walkable_cells(stamps, cell, w, h)
    sp = layout.get("spots", {})
    seen = reachable(walk, tuple(sp["start"])) if "start" in sp else None
    if seen is not None:
        for key in ("exit",):
            if key in sp and tuple(sp[key]) not in seen:
                print(f"warning: {key} {sp[key]} cannot be reached from the start", file=sys.stderr)
        for key in ("capsules", "people"):
            for c in sp.get(key, []):
                if tuple(c) not in seen:
                    print(f"warning: a spot of {key} {c} cannot be reached from the start", file=sys.stderr)
    info = write_map(map_path, cell, w, h, field_set)
    spots = spots_px(layout, stamps, cell, owner, walk)
    spots["map"] = info
    print(json.dumps(spots))
    if shots:
        render(layout, stamps, cell, walk, pack, field_set, shots, map_path.stem, hd_px)
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
