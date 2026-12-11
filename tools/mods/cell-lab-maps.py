#!/usr/bin/env python3
"""Builds the maps of "Perfect Cell" round Gero's lab: the basement (94, set `cavelab`) and the canyon in the storm (95,
set `wild`) from their layouts, and the chapter's copies of the maps of "The Androids" it crosses again (67, 68, 77, 78).

    python tools/mods/cell-lab-maps.py [--pack examples/story-trunks] [--render DIR] [--only 94,95] [--art QUALITY]
                                       [--textures DIR]

A copy is the other chapter's map with the chapter's own random battles and nobody on it: its picture (`[[map_art]]`) is
the same. The copies are written when `--only` is not given or names them. The look of 94 and 95 is `cell_skin.py`'s.
"""

import importlib.util
import json
import sys
from pathlib import Path

import cell_skin
import textures as texture_folders

HERE = Path(__file__).resolve().parent


def load(name: str, file: str):
    spec = importlib.util.spec_from_file_location(name, HERE / file)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


trunks = load("trunks_maps", "trunks-maps.py")
m8 = trunks.m8
l2m = m8.l2m

trunks.MAPS.update({94: ("basement-94", "cavelab", "cell-basement.tmj"), 95: ("canyon-95", "wild", "cell-canyon.tmj")})

# The stairwell down to the basement, in the tank room of map 78 (cells): this chapter's only.
HATCHES = {78: [("stair_down", 32, 27)]}
LAB = "162,163,164,165,166,167,168,169"
# id: (the map of "The Androids", the copy). One zone covers each copy whole: while the party walks, the game takes the
# encounter level at the map's load and a block outside every zone clears it until the next load (docs/mods/maps.md).
COPIES = {
    67: ("mountains.tmj", "cell-mountains.tmj"),
    68: ("lab-cave.tmj", "cell-lab-cave.tmj"),
    77: ("lab-floor-1.tmj", "cell-lab-floor-1.tmj"),
    78: ("lab-floor-2.tmj", "cell-lab-floor-2.tmj"),
}


def copy(pack: Path, mid: int) -> None:
    source, target = COPIES[mid]
    data = json.loads((pack / "maps" / source).read_text(encoding="utf-8"))
    zones = [[0, 0, data["width"] * data["tilewidth"], data["height"] * data["tileheight"]]]
    layers = {layer["name"]: layer for layer in data["layers"]}
    if "objects" in layers:
        layers["objects"]["objects"] = []
    if "zones" not in layers:
        ids = [layer["id"] for layer in data["layers"]]
        data["layers"].append({"id": max(ids) + 1, "name": "zones", "type": "objectgroup", "objects": [], "opacity": 1,
                               "visible": True, "x": 0, "y": 0, "draworder": "topdown"})
        layers["zones"] = data["layers"][-1]
        data["nextlayerid"] = max(ids) + 2
    layers["zones"]["objects"] = [
        {"id": 101 + i, "name": "", "x": x, "y": y, "width": w, "height": h, "rotation": 0, "visible": True,
         "properties": [{"name": "level", "type": "int", "value": 1}, {"name": "groups", "type": "string", "value": LAB}]}
        for i, (x, y, w, h) in enumerate(zones)]
    data["nextobjectid"] = 101 + len(zones)
    (pack / "maps" / target).write_text(json.dumps(data, indent=1) + "\n", encoding="utf-8", newline="\n")
    for stamp, x, y in HATCHES.get(mid, []):
        lay(pack / "maps" / target, stamp, x, y, l2m.load_set(pack, "cavelab")[stamp])


def lay(path: Path, stamp: str, x: int, y: int, info: dict) -> None:
    """Puts a stamp's cells into a map file: what a copy has and the other chapter's map does not. The shared HD picture does
    not show it: a `[[map_prop]]` of the chapter draws it there."""
    data = json.loads(path.read_text(encoding="utf-8"))
    side = l2m.BLOCK
    tiles = {t["id"] + data["tilesets"][1]["firstgid"]: next(p["value"] for p in t["properties"] if p["name"] == "metatiles")
             for t in data["tilesets"][1]["tiles"]}
    width, height = data["width"] * side, data["height"] * side
    grid = next(layer["data"] for layer in data["layers"] if layer["name"] == "blocks")
    cell = [[None] * width for _ in range(height)]
    for k, gid in enumerate(grid):
        for i, entry in enumerate(tiles[gid].split(", ")):
            name, index = entry.split(":")
            cell[k // data["width"] * side + i // side][k % data["width"] * side + i % side] = (name, int(index))
    for r in range(info["rows"]):
        for c in range(info["cols"]):
            cell[y + r][x + c] = (stamp, r * info["cols"] + c)
    l2m.write_map(path, cell, width, height, "cavelab")


def art(pack: Path, mid: int, quality: int, textures: Path) -> int:
    name, field_set, _ = trunks.MAPS[mid]
    layout = json.loads((HERE / "layouts" / f"{name}.json").read_text(encoding="utf-8"))
    stamps = l2m.load_set(pack, field_set)
    kit = l2m.load_kit(pack, field_set)
    if mid == cell_skin.BASEMENT:
        image = cell_skin.ground(mid, m8._load_ground_blend(), layout, stamps, pack, field_set, 64, textures)
    else:
        image = l2m.compose_hd(layout, stamps, kit, pack, field_set, 64)
    craters = [(p["x"], p["y"]) for p in layout["pieces"] if p["stamp"] == "crater"]
    cell, _, _ = l2m.build(layout, stamps, kit)
    walls = [(x, y) for y, row in enumerate(cell) for x, (stamp, _) in enumerate(row) if stamp.startswith("plateau_")]
    return l2m.write_art(cell_skin.finish(mid, image, craters, textures, walls), pack, mid, quality)


def option(argv, name, default=None):
    return argv[argv.index(name) + 1] if name in argv else default


def main(argv):
    pack = Path(option(argv, "--pack", "examples/story-trunks"))
    shots = Path(option(argv, "--render")) if "--render" in argv else None
    only = [int(x) for x in option(argv, "--only", "67,68,77,78,94,95").split(",")]
    quality = int(option(argv, "--art")) if "--art" in argv else None
    textures = texture_folders.folder(option(argv, "--textures")) if "--textures" in argv else None
    result = {}
    for mid in only:
        if mid in COPIES:
            copy(pack, mid)
            continue
        try:
            trunks.register(mid)
            result[mid] = m8.build(mid, pack, shots)
        except l2m.Refusal as e:
            print(f"map {mid} refused: {e}", file=sys.stderr)
            return 1
        if quality:
            result[mid]["art_tiles"] = art(pack, mid, quality, textures)
    print(json.dumps(result, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
