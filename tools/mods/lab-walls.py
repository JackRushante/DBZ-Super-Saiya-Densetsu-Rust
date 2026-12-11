#!/usr/bin/env python3
"""Gives the walls and the ways of Gero's lab the pieces of `lab-pieces.py`, in the layouts, without laying the maps again.

    python tools/mods/lab-walls.py [--pack examples/story-trunks]      # then the map builders (cell-lab-maps.py, ...)

The layouts of maps 69, 77, 78 and 94 are changed in place; a second run changes nothing. No floor of a room is taken.

- **Ways.** The old striped thresholds are doorways (`door_w`) and the basement's stair (`stair_up_w`) in the same
  footprint; the vault door in the east of the two floors is a lit doorway (`door_n`, with a second open cell); the way south
  out of the embryo's room is `door_s`.
- **North walls.** A run of two cells or more of partition tops (`steel_top`) with ground below shows its front. A run whose two rows above are wall,
  and rock further up, takes the two-row face (`wall_face`, ends against a side wall, now and then a lamp or a vent) with
  the lip (`wall_cap`) above; any other takes the one-row face, with the lip above where that row is wall.
"""

import importlib.util
import json
import random
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("m2t8", HERE / "androids-m2t8-maps.py")
m8 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m8)
l2m = m8.l2m

# map: (layout, canvas, the layout's place in it, fill regions), as the builders have them
LAYOUTS = {mid: (name, size, at, regions) for mid, (name, _, _, size, at, regions) in m8.MAPS.items() if mid in (69, 77, 78)}
LAYOUTS[94] = ("basement-94", (48, 48), (0, 0), [])

ROCK = {"rock_top", "rock_top_s"}
TOPS = ROCK | {"steel_top"}
# What stands in a wall: no front above it.
SOLID = TOPS | {"pipe_wall", "vault_door", "cliff_a", "cliff_b", "spire", "door_n", "door_s", "wall_end_l", "wall_end_r",
                "wall_face_lamp", "wall_face_vent"} | {f"wall_{kind}_{half}" for kind in ("cap", "face", "face_low") for half in "ab"}
LONG = 6  # a face this long takes a lamp or a vent, one each so many cells


def ways(mid: int, grid: list):
    """The ways of map `mid`, on the canvas grid of (stamp, index)."""
    def put(stamp, x, y, cols, rows):
        for r in range(rows):
            for c in range(cols):
                grid[y + r][x + c] = (stamp, r * cols + c)

    for y, row in enumerate(grid):
        for x, (stamp, index) in enumerate(row):
            if stamp == "lab_exit_w" and index == 0:
                put("stair_up_w" if mid == 94 else "door_w", x, y, 2, 3)
    if mid in (77, 78) and grid[11][43][0] == "vault_door":
        for x in range(43, 48):
            grid[11][x] = ("rock_top_s", 0)
        for y in range(12, 15):
            grid[y][43] = ("steel_top", 0)
        put("door_n", 44, 12, 4, 3)
    if mid == 94:
        put("door_s", 22, 14, 4, 3)


def runs(cells):
    """The horizontal runs of a set of (x, y)."""
    out = []
    for x, y in sorted(cells, key=lambda c: (c[1], c[0])):
        if out and out[-1][-1] == (x - 1, y):
            out[-1].append((x, y))
        else:
            out.append([(x, y)])
    return out


def walls(grid: list, rng: random.Random):
    """The fronts of the north walls, on the canvas grid."""
    h, w = len(grid), len(grid[0])
    name = [[stamp for stamp, _ in row] for row in grid]

    def at(x, y):
        return name[y][x] if 0 <= x < w and 0 <= y < h else "rock_top_s"

    fronts = [(x, y) for y in range(h - 1) for x in range(w) if at(x, y) == "steel_top" and at(x, y + 1) not in SOLID]
    half = lambda stamp, x, y, rows=1: [grid[y + r].__setitem__(x, (f"{stamp}_{'ab'[x % 2]}", r)) for r in range(rows)]
    for run in runs(fronts):
        if len(run) < 2:  # a corner or a step of a side wall: a front of one cell reads as a loose block
            continue
        y = run[0][1]
        tall = all(at(x, y - 1) in TOPS and at(x, y - 2) in ROCK for x, _ in run)
        face = 2 if tall else 1
        for x, _ in run:
            if at(x, y - face) in TOPS:
                half("wall_cap", x, y - face)
        for x, _ in run:
            half("wall_face" if tall else "wall_face_low", x, y - face + 1, face)
        if not tall:
            continue
        xs = [x for x, _ in run]
        # the ends against a side wall
        for x, stamp in ((xs[0], "wall_end_l"), (xs[-1], "wall_end_r")):
            side = x - 1 if stamp == "wall_end_l" else x + 1
            if len(xs) >= 3 and at(side, y) == "steel_top" and at(x, y - 2) in TOPS:
                for r in range(3):
                    grid[y - 2 + r][x] = (stamp, r)
                xs.remove(x)
        if len(xs) < LONG:
            continue
        for i, x in enumerate(range(xs[0] + 2, xs[-1] - 1, 8)):
            x += x % 2
            stamp = ("wall_face_lamp", "wall_face_vent")[(i + rng.randrange(2)) % 2]
            for r in range(2):
                for c in range(2):
                    grid[y - 1 + r][x + c] = (stamp, r * 2 + c)


def rewrite(layout: dict, stamps: dict, before: list, after: list, offset) -> None:
    """Makes the pieces of `layout` give the grid `after`: a piece with a changed cell goes, what it still covers and every
    changed cell come back as pieces."""
    ox, oy = offset
    changed = {(x, y) for y, row in enumerate(after) for x, cell in enumerate(row) if cell != before[y][x]}
    keep, left = [], []
    for p in layout["pieces"]:
        info = stamps[p["stamp"]]
        cover = {(p["x"] + ox + c, p["y"] + oy + r) for r in range(info["rows"]) for c in range(info["cols"])}
        if not cover & changed:
            keep.append(p)
            continue
        rest = cover - changed
        if rest:
            assert p["stamp"] in ROCK, f"{p['stamp']} at {p['x']}, {p['y']} is partly covered"
            left += [{"stamp": "rock_top_s", "x": x - ox, "y": y - oy} for x, y in sorted(rest, key=lambda c: (c[1], c[0]))]
    done = set()
    new = []
    for x, y in sorted(changed, key=lambda c: (c[1], c[0])):
        if (x, y) in done:
            continue
        stamp, index = after[y][x]
        cols = stamps[stamp]["cols"]
        px, py = x - index % cols, y - index // cols
        done |= {(px + c, py + r) for r in range(stamps[stamp]["rows"]) for c in range(cols)}
        new.append({"stamp": stamp, "x": px - ox, "y": py - oy})
    layout["pieces"] = keep + left + new


def convert(mid: int, pack: Path) -> int:
    name, size, offset, regions = LAYOUTS[mid]
    path = HERE / "layouts" / f"{name}.json"
    layout = json.loads(path.read_text(encoding="utf-8"))
    stamps = l2m.load_set(pack, "cavelab")
    canvas = m8.shifted(layout, *offset, size)
    rng = random.Random(mid)
    for region in regions:
        m8.fill(canvas, stamps, region, rng)
    before, _, _ = l2m.build(canvas, stamps)
    after = [list(row) for row in before]
    ways(mid, after)
    walls(after, random.Random(mid))
    changed = sum(a != b for ra, rb in zip(after, before) for a, b in zip(ra, rb))
    if not changed:
        return 0
    rewrite(layout, stamps, before, after, offset)
    if mid in (77, 78):
        layout["spots"]["exits"]["78" if mid == 77 else "69"] = [45, 13, 2, 2]
    head = {k: v for k, v in layout.items() if k != "pieces"}
    pieces = ",\n  ".join(json.dumps(p) for p in layout["pieces"])
    text = json.dumps(head, indent=1)[:-2] + f',\n "pieces": [\n  {pieces}\n ]\n}}\n'
    path.write_text(text, encoding="utf-8", newline="\n")
    return changed


def main(argv):
    pack = Path(argv[argv.index("--pack") + 1]) if "--pack" in argv else Path("examples/story-trunks")
    for mid in LAYOUTS:
        print(f"map {mid}: {convert(mid, pack)} cells changed")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
