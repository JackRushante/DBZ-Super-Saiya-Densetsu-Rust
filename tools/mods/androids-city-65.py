#!/usr/bin/env python3
"""Builds the island city (map 65) of "The Androids" from its designed layout.

    python tools/mods/androids-city-65.py [--pack examples/story-trunks] [--render DIR]

`tools/mods/layouts/city-65.json` is the designer's layout (stamps of the `city` set placed on a 64 x 48 cell map, and the
spots of the story); `layout-to-map.py` writes the map from it. This script then puts the map's people where the layout
says (Bulma and three townspeople) and the camera's start (the follower's spot), and prints the spots in pixels for
`triggers.toml`, `pack.toml` (the capsules' props) and `chapters.toml`.
"""

import importlib.util
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("layout_to_map", HERE / "layout-to-map.py")
l2m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(l2m)

# The townspeople: (sprite record of the original, message). Bulma stands on the first spot of the layout's `people`; record 11
# is her figure, hers alone. The chapter redraws 16 as a townsman and 17 as a townswoman (`docs/mods/art.md`).
TOWNSPEOPLE = [(16, 468), (17, 469), (16, 489)]


def main(argv):
    pack = Path(argv[argv.index("--pack") + 1]) if "--pack" in argv else Path("examples/story-trunks")
    shots = Path(argv[argv.index("--render") + 1]) if "--render" in argv else None
    layout = json.loads((HERE / "layouts" / "city-65.json").read_text(encoding="utf-8"))
    map_path = pack / "maps" / "island-city.tmj"
    stamps = l2m.load_set(pack, "city")
    cell, owner, _ = l2m.build(layout, stamps)
    w, h = layout["width"], layout["height"]
    walk = l2m.walkable_cells(stamps, cell, w, h)
    seen = l2m.reachable(walk, tuple(layout["spots"]["start"]))
    info = l2m.write_map(map_path, cell, w, h, "city")
    spots = l2m.spots_px(layout, stamps, cell, owner, walk)
    # the follower is the camera's spot, not a figure: 128 left of and 120 above the leader (the map's `start`)
    leader = l2m.centre(layout["spots"]["start"])
    spots["follower"] = [max(leader[0] - 128, 0), max(leader[1] - 120, 0)]
    spots["arrival"] = l2m.centre((layout["spots"]["exit"][0] - 7, layout["spots"]["exit"][1]))
    ex, ey = layout["spots"]["exit"]
    spots["exit_zone"] = [(ex - 2) * 16, (ey - 2) * 16, 3 * 16, 5 * 16]
    spots["start_zone"] = [spots["start"][0] - 96, spots["start"][1] - 64, 192, 128]
    assert tuple(layout["spots"]["exit"]) in seen and tuple(l2m.centre((ex - 7, ey))) and (ex - 7, ey) in seen
    data = json.loads(map_path.read_text(encoding="utf-8"))
    people = spots["people"]
    objects = [{"id": 1, "name": "bulma", "point": True, "x": people[0][0], "y": people[0][1], "width": 0, "height": 0,
                "properties": [{"name": "object", "type": "int", "value": 11}, {"name": "message", "type": "int", "value": 467},
                               {"name": "hidden_if", "type": "int", "value": 21}]}]
    for k, ((record, message), at) in enumerate(zip(TOWNSPEOPLE, people[1:])):
        objects.append({"id": k + 2, "name": f"townsperson{k + 1}", "point": True, "x": at[0], "y": at[1], "width": 0,
                        "height": 0, "properties": [{"name": "object", "type": "int", "value": record},
                                                    {"name": "message", "type": "int", "value": message}]})
    for layer in data["layers"]:
        if layer["name"] == "objects":
            layer["objects"] = objects
        elif layer["name"] == "start":
            layer["objects"] = [dict(o, x=spots["follower"][0], y=spots["follower"][1]) for o in layer["objects"]]
    map_path.write_text(json.dumps(data, indent=1) + "\n", encoding="utf-8", newline="\n")
    spots["map"] = info
    print(json.dumps(spots))
    if shots:
        l2m.render(layout, stamps, cell, walk, pack, "city", shots, "map65")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
