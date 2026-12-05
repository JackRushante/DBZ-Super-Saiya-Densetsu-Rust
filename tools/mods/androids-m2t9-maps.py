#!/usr/bin/env python3
"""Builds the natural maps of "The Androids" (and the wasteland of "The Boy from the Future") from the designers' layouts.

    python tools/mods/androids-m2t9-maps.py [--pack examples/story-trunks] [--render DIR] [--only 64,67,...] [--art QUALITY] [--textures DIR]

64 the wasteland (set `wild`), 67 the mountains (`wild`), 68 the cave (`cave`), 70 the mountain road (`wild`), 71 the countryside
(`country`). Each is a layout of terrains (`terrain`) with props on top and `decor` over the terrain
(`tools/mods/layouts/<name>.json`, `docs/mods/art.md`, "Terrain kits"). `androids-m2t8-maps.py` does the work map by map
(`layout-to-map.py` writes the map file); this script adds the maps' people and battle zones and prints every spot in the map's
pixels. `--art` also writes the maps' HD art (`layout-to-map.py`, `compose_hd`: the props are laid over the ground with their
alpha outlines), into the pack's `art/hd/maps/<id>/` (never tracked).
"""

import importlib.util
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("m2t8", HERE / "androids-m2t8-maps.py")
m8 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m8)
l2m = m8.l2m

# id: (layout, set, map file, canvas in cells, the layout's place in it, fill regions)
m8.MAPS.update({
    64: ("wasteland-64", "wild", "wasteland.tmj", (64, 48), (0, 0), []),
    67: ("mountains-67", "wild", "mountains.tmj", (48, 48), (0, 0), []),
    68: ("lab-cave-68-kit", "cave", "lab-cave.tmj", (48, 32), (0, 0), []),
    70: ("mountain-road-70", "wild", "mountain-road.tmj", (48, 32), (0, 0), []),
    71: ("countryside-71", "country", "countryside.tmj", (64, 48), (0, 0), []),
})

# Zones in pixels (a block is 256 x 256; the first rectangle that holds the camera's block decides): [x, y, w, h], level, groups.
ZONES = {
    64: [([0, 0, 256, 256], 0, ""), ([768, 0, 256, 256], 0, ""), ([0, 512, 256, 256], 0, ""),
         ([256, 0, 512, 256], 1, "145,146,146,114,114,147,147,148"), ([512, 256, 512, 256], 1, "145,146,146,113,114,147,147,148"),
         ([256, 256, 256, 512], 1, "142,112,112,113,113,143,143,144"), ([480, 448, 256, 224], 1, "142,112,146,113,113,143,147,144"),
         ([208, 544, 144, 128], 1, "142,112,112,113,113,143,143,144")],
    67: [([256, 0, 512, 256], 1, "134,127,129,137,137,139,139,141"), ([0, 256, 768, 256], 1, "135,119,128,136,137,138,138,140"),
         ([0, 512, 768, 256], 1, "135,119,120,136,136,138,138,140")],
    71: [([80, 192, 96, 256], 1, "135,119,120,136,136,138,138,140"), ([784, 336, 144, 96], 1, "135,119,120,136,136,138,138,140"),
         ([192, 592, 336, 96], 1, "135,119,120,136,136,138,138,140")],
}

PEOPLE = {
    # "The Boy from the Future": Bulma by her plane among the rocks above the start, from her landing (scene 149, flag 66)
    # until the chapter is over (69). Record 18 wears her picture there (pack.toml, "M11 wasteland").
    64: lambda s: [m8.prop("bulma", 216, 424, message=1274, record=18, extra=[("shown_if", 66), ("hidden_if", 69)])],
    67: lambda s: [],
    68: lambda s: [],
    70: lambda s: [],
    # the old man of the farm road (object 2, scene 109), the farmer's wife (object 1, scene 110), the gardener (flavour):
    # slots 1 and 2 are named by `[[machine]]` in triggers.toml
    71: lambda s: [m8.prop("gardener", *s["people"][2], message=620, record=16), m8.prop("wife", *s["people"][1], message=642, record=17),
                   m8.prop("old man", *s["people"][0], message=642, record=16)],
}
m8.PEOPLE.update(PEOPLE)


# Kame House's island (the extension): Master Roshi on the eastern beach, by his umbrella.
m8.MAPS[81] = ("kame-island-81", "island", "kame-island.tmj", (48, 32), (0, 0), [])
m8.PEOPLE[81] = lambda s: [m8.prop("roshi", *s["people"][0], message=1070, record=34)]


def scatter(layout, stamps, kit, seed, density=0.09, spacing=3, kinds=None):
    """Scenery on the tops of the plateaus: a deterministic scatter of `decor` (shrubs, small stones, a dead tree, patches of
    dusty earth) over the cells inside the plateau mask that are at least one cell from its edge and from any piece. The tops
    stay walls (the plateau's); this is what the HD art shows."""
    import random
    import numpy as np
    w, h = layout["width"], layout["height"]
    mask = np.array([[c == "#" for c in r] for r in layout["terrain"]["layers"]["plateau"]], bool)
    inner = mask.copy()
    for dy in (-1, 0, 1):
        for dx in (-1, 0, 1):
            sh = np.zeros_like(mask)
            ys, xs = slice(max(0, dy), h + min(0, dy)), slice(max(0, dx), w + min(0, dx))
            yd, xd = slice(max(0, -dy), h + min(0, -dy)), slice(max(0, -dx), w + min(0, -dx))
            sh[yd, xd] = mask[ys, xs]
            inner &= sh
    for p in layout["pieces"]:
        info = l2m.info_of(stamps, p["stamp"]) if l2m.has(stamps, p["stamp"]) else l2m.info_of(stamps, p["stamp"][:-6])
        inner[max(0, p["y"] - 2):p["y"] + info["rows"] + 2, max(0, p["x"] - 2):p["x"] + info["cols"] + 2] = False
    cells = [(x, y) for y in range(h) for x in range(w) if inner[y, x]]
    rng = random.Random(seed)
    rng.shuffle(cells)
    kinds = kinds or [("dust", 0.40, (1.0, 1.7), 3, 2), ("bush", 0.28, (0.55, 0.8), 2, 2), ("boulders", 0.20, (0.28, 0.42), 4, 5),
                      ("dead_tree", 0.06, (0.55, 0.75), 3, 4), ("spire", 0.04, (0.3, 0.42), 3, 5), ("crater", 0.02, (0.35, 0.5), 3, 3)]
    want = max(4, round(len(cells) * density))
    taken = []
    decor = []
    for x, y in cells:
        if len(decor) >= want:
            break
        if any(max(abs(x - a), abs(y - b)) < spacing for a, b in taken):
            continue
        roll, acc = rng.random(), 0.0
        for name, weight, (lo, hi), cols, rows in kinds:
            acc += weight
            if roll <= acc:
                break
        k = round(rng.uniform(lo, hi), 2)
        decor.append({"prop": name, "x": round(x + 0.5 - cols / 2, 2), "y": round(y + 0.5 - rows / 2, 2),
                      "scale": k, "flip": rng.random() < 0.5})
        taken.append((x, y))
    layout.setdefault("decor", []).extend(decor)


for _mid, _seed in ((64, 641), (67, 671), (70, 701)):
    m8.HOOKS[_mid] = (lambda seed: lambda layout, stamps, kit: scatter(layout, stamps, kit, seed))(_seed)


def zones_of(mid):
    return ZONES.get(mid, [])


def main(argv):
    pack = Path(argv[argv.index("--pack") + 1]) if "--pack" in argv else Path("examples/story-trunks")
    shots = Path(argv[argv.index("--render") + 1]) if "--render" in argv else None
    only = [int(x) for x in argv[argv.index("--only") + 1].split(",")] if "--only" in argv else [64, 67, 68, 70, 71]
    art_65 = 65 in only
    only = [m for m in only if m != 65]
    if "--textures" in argv:
        m8.TEXTURES[0] = Path(argv[argv.index("--textures") + 1])
    m8.ART[0] = int(argv[argv.index("--art") + 1]) if "--art" in argv else None
    result = {}
    for mid in only:
        if mid in ZONES:
            m8.ZONES[mid] = zones_of(mid)
        try:
            result[mid] = m8.build(mid, pack, shots)
        except l2m.Refusal as e:
            print(f"map {mid} refused: {e}", file=sys.stderr)
            return 1
    if art_65 and m8.ART[0]:  # the island city's map is made by androids-city-65.py: only its HD art is made here
        layout = m8.json.loads((HERE / "layouts" / "city-65.json").read_text(encoding="utf-8"))
        stamps = l2m.load_set(pack, "city")
        image = m8._load_ground_blend().compose(layout, stamps, pack, "city", 64, m8.TEXTURES[0])
        result[65] = {"art_tiles": l2m.write_art(image, pack, 65, m8.ART[0])}
    print(m8.json.dumps(result, indent=1))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
