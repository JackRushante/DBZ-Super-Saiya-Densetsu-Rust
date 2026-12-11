#!/usr/bin/env python3
"""Builds the two towns of "Perfect Cell": Gingertown (map 91) and the airfield town (map 96), on the set `town`.

    python tools/mods/cell-town-maps.py [--pack examples/story-trunks] [--render DIR] [--only 91,96] [--art QUALITY] [--textures DIR]

First the set's own pictures are made (`cell-town-art.py`), then the maps from `tools/mods/layouts/gingertown-91.json` and
`airfield-96.json`, with the people of the airfield town, and with `--art` their HD pictures. Prints the spots in pixels for
`triggers-cell-towns.toml` and `pack.toml`.
"""

import importlib.util
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent


def load(name, file):
    spec = importlib.util.spec_from_file_location(name, HERE / file)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


m8 = load("m2t8", "androids-m2t8-maps.py")
art = load("cell_town_art", "cell-town-art.py")

m8.MAPS.clear()
m8.MAPS.update({
    91: ("gingertown-91", "town", "cell-gingertown.tmj", (48, 48), (0, 0), []),
    96: ("airfield-96", "airtown", "cell-airfield.tmj", (48, 48), (0, 0), []),
})
# Record 16 is a townsman and 17 a townswoman (the chapter's pose variants). They hide in the doorways of the airfield town.
m8.PEOPLE.clear()


def townspeople(s):
    """Three at their doors, each with one line while Cell is on the field and another once he is gone (flag 104)."""
    out = []
    for flag, first in (("hidden_if", 2700), ("shown_if", 2710)):
        for k, (name, record) in enumerate((("neighbour", 17), ("old man", 16), ("mother", 17))):
            out.append(m8.prop(name, *s["people"][k], message=first + k, record=record, extra=[(flag, 104)]))
    return out


m8.PEOPLE[96] = townspeople


def main(argv):
    pack = Path(argv[argv.index("--pack") + 1]) if "--pack" in argv else Path("examples/story-trunks")
    textures = argv[argv.index("--textures") + 1] if "--textures" in argv else art.TEXTURES
    only = [x for x in (argv[argv.index("--only") + 1].split(",") if "--only" in argv else ["91", "96"])]
    m8.ART[0] = int(argv[argv.index("--art") + 1]) if "--art" in argv else None
    art.main(["--pack", str(pack), "--textures", textures])
    folder = art.texture_folders.folder(textures)
    rest = [a for k, a in enumerate(argv) if a not in ("--textures", "--only") and argv[k - 1] not in ("--textures", "--only")]
    return m8.main(rest + ["--textures", str(folder), "--only", ",".join(only)])


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
