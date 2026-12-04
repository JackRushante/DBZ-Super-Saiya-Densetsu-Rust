#!/usr/bin/env python3
"""Builds the maps of "The Androids" from the designers' approved layouts (`tools/mods/layouts/<name>.json`).

    python tools/mods/androids-m2t8-maps.py [--pack examples/story-trunks] [--render DIR] [--only 66,69,72,76,77,78]

66 the ruined city (set `ruins`), 69 Doctor Gero's lab (`cavelab`), 72 the old town (`ruins`), 76 Kami's Lookout (`lookout`),
77 and 78 the lab's lower floors (`cavelab`).
A map is a whole number of blocks of 16 x 16 cells, so a layout that is not one is set inside a bigger canvas: the cells
around it are filled with the setting's own surround (the trees, the rock, the sea of clouds) and the layout's spots move with
it. `layout-to-map.py` writes the map; this script then puts the map's people, zones and start where the layouts say and
prints every spot in the map's pixels, ready for `triggers.toml`, `pack.toml` and the scenes.
"""

import importlib.util
import json
import random
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("layout_to_map", HERE / "layout-to-map.py")
l2m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(l2m)

# id: (layout, set, map file, canvas in cells, the layout's place in it, fill regions)
# A region is (x, y, w, h, stamps): its empty cells are filled with those stamps, the bigger ones first where they fit.
MAPS = {
    66: ("ruins-66", "ruins", "ruined-city.tmj", (64, 48), (0, 0), []),
    69: ("lab-interior-69", "cavelab", "lab-interior.tmj", (48, 32), (5, 2),
         [(0, 0, 48, 32, ["rock_top", "rock_top_s"])]),
    72: ("ruined-town-72", "ruins", "ruined-town.tmj", (48, 48), (0, 3),
         [(0, 0, 48, 3, ["bushes_3"]), (0, 43, 48, 5, ["bushes", "bushes_f", "bushes_g"])]),
    76: ("lookout-76", "lookout", "lookout.tmj", (48, 32), (6, 0),
         [(0, 0, 48, 3, ["sky_b"]), (0, 3, 48, 29, ["clouds", "cloud_b", "cloud_w", "cloud_w3", "cloud_s", "cloud_t", "cloud_u"])]),
    77: ("lab-floor-1-77", "cavelab", "lab-floor-1.tmj", (48, 32), (0, 0), []),
    78: ("lab-floor-2-78", "cavelab", "lab-floor-2.tmj", (48, 32), (0, 0), []),
}

TEXTURES = [None]  # the folder of the seamless textures a ground class may name (`--textures`)


def _load_ground_blend():
    spec2 = importlib.util.spec_from_file_location("ground_blend", HERE / "ground-blend.py")
    mod = importlib.util.module_from_spec(spec2)
    spec2.loader.exec_module(mod)
    return mod


HOOKS = {}  # map: function(layout, stamps, kit) that adds to the layout before it is built
ART = [None]  # the WebP quality of the HD art to write, or None


ZONES = {  # map: [(cells x, y, w, h in the layout, groups)] ; level 1 for all
    66: [((9, 0, 33, 48), "135,119,121,136,136,138,138,140"), ((42, 0, 22, 48), "134,121,122,137,137,139,139,141")],
    72: [((17, 5, 27, 5), "134,121,128,136,137,138,139,141"), ((17, 26, 11, 9), "134,121,128,136,137,138,139,141")],
    # The lab's floors. A zone is the blocks of the camera, not of the leader: the cells are the layouts' `battle_zones`.
    77: [(None, "149,150,150,151,152,153,153,154")],
    78: [(None, "149,150,150,151,152,153,153,154")] * 3,
}

# Maps whose `start` object is the leader's own place (the first arrival), not the cell beside the arrival.
STARTS = {77: (40, 264), 78: (40, 264)}


def shifted(layout: dict, ox: int, oy: int, size) -> dict:
    """The layout inside a canvas of `size` cells, at (ox, oy); its spots move with it."""
    def pt(v):
        return [v[0] + ox, v[1] + oy] + list(v[2:])

    sp = layout["spots"]
    spots = {}
    for key, v in sp.items():
        if key in ("people", "objects", "battle_zones"):
            spots[key] = [pt(c) for c in v]
        elif isinstance(v, dict):
            spots[key] = {k: pt(c) if isinstance(c, list) and isinstance(c[0], int) else c for k, c in v.items()}
        else:
            spots[key] = v
    out = dict(layout, width=size[0], height=size[1], spots=spots)
    out["pieces"] = [dict(p, x=p["x"] + ox, y=p["y"] + oy) for p in layout["pieces"]]
    return out


def fill(layout: dict, stamps: dict, region, rng: random.Random) -> None:
    """Fills the empty cells of `region` with stamps (the bigger ones first where they fit, at random among equals)."""
    x0, y0, w, h, names = region
    taken = set()
    for p in layout["pieces"]:
        info = stamps[p["stamp"]] if p["stamp"] in stamps else stamps[p["stamp"] + "_solid"]
        for r in range(info["rows"]):
            for c in range(info["cols"]):
                taken.add((p["x"] + c, p["y"] + r))
    ordered = sorted(names, key=lambda n: -stamps[n]["cols"] * stamps[n]["rows"])
    for y in range(y0, y0 + h):
        for x in range(x0, x0 + w):
            if (x, y) in taken:
                continue
            fits = []
            for n in ordered:
                c, r = stamps[n]["cols"], stamps[n]["rows"]
                if x + c <= x0 + w and y + r <= y0 + h and all((x + i, y + j) not in taken for j in range(r) for i in range(c)):
                    fits.append(n)
            if not fits:
                raise l2m.Refusal(f"nothing fits the empty cell {x}, {y}")
            biggest = stamps[fits[0]]["cols"] * stamps[fits[0]]["rows"]
            pick = rng.choice([n for n in fits if stamps[n]["cols"] * stamps[n]["rows"] == biggest] if biggest > 1 else fits)
            info = stamps[pick]
            layout["pieces"].append({"stamp": pick, "x": x, "y": y})
            for j in range(info["rows"]):
                for i in range(info["cols"]):
                    taken.add((x + i, y + j))


def px(cell):
    return l2m.centre(cell)


def rect_px(r):
    return [r[0] * 16, r[1] * 16, r[2] * 16, r[3] * 16]


def prop(name, x, y, message=None, record=None, extra=None):
    props = []
    if record is not None:
        props.append({"name": "object", "type": "int", "value": record})
    if message is not None:
        props.append({"name": "message", "type": "int", "value": message})
    props += [{"name": key, "type": "int", "value": value} for key, value in extra or []]
    return {"name": name, "point": True, "x": x, "y": y, "width": 0, "height": 0, "properties": props}


def build(mid: int, pack: Path, shots):
    name, field_set, file, size, (ox, oy), regions = MAPS[mid]
    layout = json.loads((HERE / "layouts" / f"{name}.json").read_text(encoding="utf-8"))
    stamps = l2m.load_set(pack, field_set)
    layout = shifted(layout, ox, oy, size)
    rng = random.Random(mid)
    for region in regions:
        fill(layout, stamps, region, rng)
    kit = l2m.load_kit(pack, field_set)
    if mid in HOOKS:  # scenery the maker adds (decor over the terrain)
        HOOKS[mid](layout, stamps, kit)
    cell, owner, problems = l2m.build(layout, stamps, kit)
    for line in problems:
        print(f"warning: map {mid}: {line}", file=sys.stderr)
    w, h = layout["width"], layout["height"]
    walk = l2m.walkable_cells(stamps, cell, w, h)
    sp = layout["spots"]
    arrival = next(iter(sp["arrivals"].values())) if sp.get("arrivals") else sp["start"]
    seen = l2m.reachable(walk, tuple(arrival))
    for key in ("people", "objects"):
        for c in sp.get(key, []):  # a spot on a tree or a wall moves to the nearest cell the leader can stand on
            if tuple(c[:2]) not in seen:
                near = min(seen, key=lambda q: (q[0] - c[0]) ** 2 + (q[1] - c[1]) ** 2)
                print(f"note: {key} {c} cannot be reached from the arrival, moved to {list(near)}", file=sys.stderr)
                c[0], c[1] = near
    for k, r in sp["exits"].items():
        if (r[0], r[1]) not in seen:
            print(f"warning: exit {k} {r} cannot be reached from the arrival", file=sys.stderr)
    path = pack / "maps" / file
    info = l2m.write_map(path, cell, w, h, field_set)
    spots = l2m.spots_px(layout, stamps, cell, owner, walk)
    out = {"map": info, "walk": spots["walk"], "doors": spots["doors"],
           "arrivals": {k: px(v) for k, v in sp["arrivals"].items()},
           "exits": {k: rect_px(v) for k, v in sp["exits"].items()},
           "story": {k: rect_px(v) for k, v in sp["story"].items()},
           "people": [px(c) for c in sp["people"]], "objects": [px(c) for c in sp["objects"]],
           "zones": [rect_px(r) for r in sp.get("battle_zones", [])]}
    # the layers: people, zones, the follower's start
    data = json.loads(path.read_text(encoding="utf-8"))
    follower = next((c for c in ((arrival[0] + dx, arrival[1] + dy) for dx, dy in ((-1, 0), (-1, -1), (-1, 1), (0, -1), (0, 1)))
                     if c in seen), tuple(arrival))
    out["follower"] = px(follower)
    if sp.get("start"):  # a chapter starts here: its `follower` is the camera's spot, 128 left of and 120 above the leader
        leader = px(sp["start"])
        out["follower"] = (max(leader[0] - 128, 0), max(leader[1] - 120, 0))
    out["follower"] = STARTS.get(mid, out["follower"])
    if sp.get("start_at"):  # the map's start is a place a scene lands the party on, in pixels
        out["follower"] = tuple(sp["start_at"])
    next_id = [100]

    def oid():
        next_id[0] += 1
        return next_id[0]

    for layer in data["layers"]:
        if layer["name"] == "objects":
            layer["objects"] = [dict(o, id=oid()) for o in PEOPLE.get(mid, lambda s: [])(out)]
        elif layer["name"] == "zones":
            zones = []
            for entry, z in zip(ZONES.get(mid, []), out["zones"] + [None] * len(ZONES.get(mid, []))):
                if len(entry) == 3:  # (rectangle in pixels, level, groups): a level 0 zone has no groups and no battles
                    z, level, groups = entry
                else:
                    (cells, groups), level = entry, 1
                props = [{"name": "level", "type": "int", "value": level}]
                props.append({"name": "groups", "type": "string", "value": groups or "112"})
                zones.append({"id": oid(), "name": "", "x": z[0], "y": z[1], "width": z[2], "height": z[3], "rotation": 0,
                              "visible": True, "properties": props})
            layer["objects"] = zones
        elif layer["name"] == "start":
            layer["objects"] = [dict(o, x=out["follower"][0], y=out["follower"][1]) for o in layer["objects"]]
    data["nextobjectid"] = next_id[0] + 1
    path.write_text(json.dumps(data, indent=1) + "\n", encoding="utf-8", newline="\n")
    if shots:
        l2m.render(layout, stamps, cell, walk, pack, field_set, shots, f"map{mid}", 32)
        gb = _load_ground_blend()
        if gb.load_table(pack, field_set):  # the HD picture with a continuous ground (`ground-blend.py`)
            gb.compose(layout, stamps, pack, field_set, 32, TEXTURES[0]).save(shots / f"map{mid}-hd.png")
    if ART[0]:  # the HD art: the tiles of the map's [[map_art]] entry, props laid over the ground with their alpha outlines
        gb = _load_ground_blend()
        if gb.load_table(pack, field_set):
            image = gb.compose(layout, stamps, pack, field_set, 64, TEXTURES[0])
        else:
            image = l2m.compose_hd(layout, stamps, kit, pack, field_set, 64) if kit and kit.get("overlays") else None
        if image is not None:
            out["art_tiles"] = l2m.write_art(image, pack, mid, ART[0])
    return out


# Who stands on a map: the sprite records are the original's (never record 19, which starts a battle). The chapter redraws
# 16 as a townsman, 17 as a townswoman and 18 as Chi-Chi (`docs/mods/art.md`); 12 and 13 stay Kami and Mr. Popo.
PEOPLE = {
    69: lambda s: [],
    77: lambda s: [],
    78: lambda s: [],
    66: lambda s: [],
    72: lambda s: [prop("mechanic", *s["people"][0], message=631, record=16),
                   prop("passer-by", *s["people"][1], message=1049, record=16)],
    76: lambda s: [prop("kami", *s["people"][0], message=642, record=12, extra=[("hidden_if", 35)]), prop("popo", *s["people"][1], message=925, record=13)],
}


def main(argv):
    pack = Path(argv[argv.index("--pack") + 1]) if "--pack" in argv else Path("examples/story-trunks")
    shots = Path(argv[argv.index("--render") + 1]) if "--render" in argv else None
    only = [int(x) for x in argv[argv.index("--only") + 1].split(",")] if "--only" in argv else list(MAPS)
    if "--textures" in argv:
        TEXTURES[0] = Path(argv[argv.index("--textures") + 1])
    result = {}
    for mid in only:
        try:
            result[mid] = build(mid, pack, shots)
        except l2m.Refusal as e:
            print(f"map {mid} refused: {e}", file=sys.stderr)
            return 1
    print(json.dumps(result, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
