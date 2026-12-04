#!/usr/bin/env python3
"""Builds the last maps of "The Androids": Karin's tower (83, set `wild`), Karin's room (84, `room_karin`) and the woods
with the time machine (85, `country`).

    python tools/mods/androids-end-maps.py [--pack examples/story-trunks] [--render DIR] [--only 83,84,85] [--art QUALITY]
                                           [--textures DIR]

Each is a layout of `tools/mods/layouts/`, built as the maps of `androids-m2t8-maps.py` (which does the work); this script
adds their people and the HD art (the pack's `[[map_art]]` entries, never tracked), and keeps each map's `start` on its
first arrival (`STARTS`). The stamps are `androids-end-stamps.py`'s.
"""

import importlib.util
import json
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("m2t8", HERE / "androids-m2t8-maps.py")
m8 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m8)
l2m = m8.l2m

# id: (layout, set, map file, canvas in cells, the layout's place in it, fill regions)
MAPS = {
    83: ("karin-foot-83", "wild", "karin-foot.tmj", (48, 32), (0, 0), []),
    84: ("karin-room-84", "room_karin", "karin-room.tmj", (32, 32), (0, 0), [(0, 0, 32, 32, ["sky"])]),
    85: ("woods-85", "country", "woods.tmj", (48, 32), (0, 0), []),
}
m8.MAPS.update(MAPS)

# The leader's first arrival on each map (the design's table), in pixels: the map's `start`.
STARTS = {83: (384, 392), 84: (256, 328), 85: (136, 264)}

# Karin is record 35 and Yajirobe record 33: figures of map 16 whose touch starts no scene of the game. Bulma (record 11)
# waits by the machine until the chapter's end (extended flag 50).
m8.PEOPLE.update({
    83: lambda s: [],
    84: lambda s: [m8.prop("karin", *s["people"][0], message=1126, record=35),
                   m8.prop("yajirobe", *s["people"][1], message=1127, record=33)],
    85: lambda s: [m8.prop("bulma", *s["objects"][0], message=1145, record=11, extra=[("hidden_if", 50)])],
})


def main(argv):
    pack = Path(argv[argv.index("--pack") + 1]) if "--pack" in argv else Path("examples/story-trunks")
    shots = Path(argv[argv.index("--render") + 1]) if "--render" in argv else None
    only = [int(x) for x in argv[argv.index("--only") + 1].split(",")] if "--only" in argv else list(MAPS)
    quality = int(argv[argv.index("--art") + 1]) if "--art" in argv else None
    m8.TEXTURES[0] = Path(argv[argv.index("--textures") + 1]) if "--textures" in argv else None
    result = {}
    for mid in only:
        layout_name, field_set, file = MAPS[mid][:3]
        path = pack / "maps" / file
        try:
            result[mid] = m8.build(mid, pack, shots)
            data = json.loads(path.read_text(encoding="utf-8"))
            for layer in data["layers"]:
                if layer["name"] == "start":
                    layer["objects"][0]["x"], layer["objects"][0]["y"] = STARTS[mid]
            path.write_text(json.dumps(data, indent=1) + "\n", encoding="utf-8", newline="\n")
            if quality or shots:
                layout = json.loads((HERE / "layouts" / f"{layout_name}.json").read_text(encoding="utf-8"))
                for region in MAPS[mid][5]:
                    m8.fill(layout, l2m.load_set(pack, field_set), region, m8.random.Random(mid))
                image = l2m.compose_hd(layout, l2m.load_set(pack, field_set), l2m.load_kit(pack, field_set), pack,
                                       field_set, 64)
                if shots:
                    image.resize((image.width // 2, image.height // 2)).save(shots / f"map{mid}-hd.png")
                if quality:
                    result[mid]["art_tiles"] = l2m.write_art(image, pack, mid, quality)
        except l2m.Refusal as e:
            print(f"map {mid} refused: {e}", file=sys.stderr)
            return 1
    print(json.dumps(result, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
