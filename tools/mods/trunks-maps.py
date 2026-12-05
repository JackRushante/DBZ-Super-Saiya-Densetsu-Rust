#!/usr/bin/env python3
"""Builds the outdoor maps of the rework of "The Boy from the Future": the town (86, set `city`), the cave (89, `cave`) and
the crater (90, `wild`). Its rooms (87, 88) are painted rooms, as the other insides (`androids-map-art.py`).

    python tools/mods/trunks-maps.py [--pack examples/story-trunks] [--render DIR] [--only 86,89,90] [--art QUALITY]
                                     [--textures DIR]

Each map is a layout of `tools/mods/layouts/`, built as the maps of `androids-m2t8-maps.py` (which does the work). What the
other builders keep in their script is in the layout here, so that each map is changed in its own file:

    "fill": [[x, y, w, h, [stamps]]]    the empty cells of each region, in order (cells)
    "folk": [{"name", "at": [x, y], "record", "message", "shown_if", "hidden_if"}]    the map's people, in pixels
    "zones": [{"rect": [x, y, w, h], "level", "groups"}]    the random battles, in pixels
    "map_start": [x, y]    the map's `start` in pixels, where it is not 128 left of and 120 above the cell `spots.start`
"""

import importlib.util
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("m2t8", HERE / "androids-m2t8-maps.py")
m8 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m8)

# id: (layout, set, map file)
MAPS = {
    86: ("trunks-town-86", "city", "trunks-town.tmj"),
    89: ("trunks-cave-89", "cave", "trunks-cave.tmj"),
    90: ("trunks-crater-90", "wild", "trunks-crater.tmj"),
}


def option(argv, name, default=None):
    return argv[argv.index(name) + 1] if name in argv else default


def person(entry: dict) -> dict:
    flags = [(key, entry[key]) for key in ("shown_if", "hidden_if") if key in entry]
    return m8.prop(entry["name"], *entry["at"], message=entry.get("message"), record=entry["record"], extra=flags)


def register(mid: int) -> None:
    """Gives the map builder what the map's layout says about it."""
    name, field_set, file = MAPS[mid]
    layout = json.loads((HERE / "layouts" / f"{name}.json").read_text(encoding="utf-8"))
    size = (layout["width"], layout["height"])
    m8.MAPS[mid] = (name, field_set, file, size, (0, 0), [tuple(region) for region in layout.get("fill", [])])
    m8.PEOPLE[mid] = lambda _: [person(entry) for entry in layout.get("folk", [])]
    m8.ZONES[mid] = [(z["rect"], z["level"], z.get("groups")) for z in layout.get("zones", [])]
    if "map_start" in layout:
        m8.STARTS[mid] = tuple(layout["map_start"])


def main(argv):
    pack = Path(option(argv, "--pack", "examples/story-trunks"))
    shots = Path(option(argv, "--render")) if "--render" in argv else None
    only = [int(x) for x in option(argv, "--only", ",".join(map(str, MAPS))).split(",")]
    m8.ART[0] = int(option(argv, "--art")) if "--art" in argv else None
    m8.TEXTURES[0] = Path(option(argv, "--textures")) if "--textures" in argv else None
    result = {}
    for mid in only:
        try:
            register(mid)
            result[mid] = m8.build(mid, pack, shots)
        except m8.l2m.Refusal as e:
            print(f"map {mid} refused: {e}", file=sys.stderr)
            return 1
    print(json.dumps(result, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
