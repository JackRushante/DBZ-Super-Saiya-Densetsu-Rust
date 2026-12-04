#!/usr/bin/env python3
"""Builds the two villages of "The Androids" extension from their layouts: 79 the farm village (set `farm`) and 80 the
market town (set `ruins`).

    python tools/mods/androids-villages-maps.py [--pack examples/story-trunks] [--render DIR] [--art 38]
        [--textures DIR] [--only 79,80]

It is `androids-m2t8-maps.py` with these two maps added: their people, their zones and the start, which is the leader's
own spot on arrival. The old town's shop doorway and passer-by are in that script (`--only 72`).
"""

import importlib.util
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("androids_maps", HERE / "androids-m2t8-maps.py")
m8 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m8)

m8.MAPS.update({
    79: ("farm-village-79", "farm", "farm-village.tmj", (48, 48), (0, 0), []),
    80: ("market-town-80", "ruins", "market-town.tmj", (48, 48), (0, 0), []),
})


def people(*who):
    """`who`: (name, sprite record, message), in the order of the layout's spots."""
    return lambda s: [m8.prop(name, *s["people"][i], message=message, record=record)
                      for i, (name, record, message) in enumerate(who)]


m8.PEOPLE.update({
    79: people(("farmer", 16, 1043), ("woman", 17, 1044), ("mother", 17, 1045)),
    80: people(("shopper", 17, 1046), ("old man", 16, 1047), ("guard", 16, 1048)),
})
# No battles on the square by the shop (the first rectangle that holds the camera's block wins); the countryside's groups
# elsewhere.
ZONES = [([0, 0, 256, 256], 0, ""), ([0, 0, 768, 768], 1, "134,121,128,136,137,138,139,141")]
m8.ZONES.update({79: ZONES, 80: ZONES})


def main(argv):
    pack = Path(argv[argv.index("--pack") + 1]) if "--pack" in argv else Path("examples/story-trunks")
    shots = Path(argv[argv.index("--render") + 1]) if "--render" in argv else None
    only = [int(x) for x in argv[argv.index("--only") + 1].split(",")] if "--only" in argv else [79, 80]
    m8.ART[0] = int(argv[argv.index("--art") + 1]) if "--art" in argv else None
    m8.TEXTURES[0] = Path(argv[argv.index("--textures") + 1]) if "--textures" in argv else None
    if shots:
        shots.mkdir(parents=True, exist_ok=True)
    result = {}
    for mid in only:
        try:
            result[mid] = m8.build(mid, pack, shots)
        except m8.l2m.Refusal as e:
            print(f"map {mid} refused: {e}", file=sys.stderr)
            return 1
        # A map of the story: its start is where the leader arrives, not a chapter's camera.
        path = pack / "maps" / m8.MAPS[mid][2]
        data = json.loads(path.read_text(encoding="utf-8"))
        x, y = result[mid]["arrivals"]["81" if mid == 79 else "79"]
        for layer in data["layers"]:
            if layer["name"] == "start":
                layer["objects"] = [dict(o, x=x, y=y) for o in layer["objects"]]
        path.write_text(json.dumps(data, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(json.dumps(result, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
