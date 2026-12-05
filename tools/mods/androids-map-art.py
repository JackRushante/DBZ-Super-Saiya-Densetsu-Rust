#!/usr/bin/env python3
"""Rebuilds the HD art of every map of the story pack that has a layout or a field set of its own.

    python tools/mods/androids-map-art.py [--pack examples/story-trunks] [--quality 38]
                                          [--textures D:/dbz-build/story-art-androids/textures] [--only 64,65,...]

The outdoor maps (64 to 72, 76 to 81 and 83 to 85) are composed from their layouts (`tools/mods/layouts/`) by
`androids-m2t9-maps.py`, `androids-villages-maps.py` and `androids-end-maps.py`, and 86, 89 and 90 by `trunks-maps.py`,
which write the map file again: the command refuses to go on if that changes a byte of it (the layout and the map have drifted apart). The insides (73 to 75, 82, 87, 88
and 120 to 126) are a painted room each, composed from the map file's stamps by
`xtask mod-map-art --composed` (it needs `SSD_ROM_PATH`). A map's old tiles are deleted first. The stamps' pictures
(`tiles/<set>/*.png`) must be in the pack (`docs/mods/art.md`). Check the result with `map-verify.py`.
"""

import subprocess
import sys
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
OUTDOOR = [64, 65, 66, 67, 68, 69, 70, 71, 72, 76, 77, 78, 81]
INSIDE = [73, 74, 75, 82, 87, 88, 120, 121, 122, 123, 124, 125, 126]
# The villages, Karin's tower, her room and the woods, and the rework of the first chapter, have builders of their own.
OWN = {"androids-villages-maps.py": [79, 80], "androids-end-maps.py": [83, 84, 85], "trunks-maps.py": [86, 89, 90]}
TEXTURES = "D:/dbz-build/story-art-androids/textures"


def option(argv, name, default):
    return argv[argv.index(name) + 1] if name in argv else default


def main(argv):
    pack = Path(option(argv, "--pack", "examples/story-trunks")).resolve()
    quality = option(argv, "--quality", "38")
    textures = Path(option(argv, "--textures", TEXTURES))
    all_maps = OUTDOOR + sorted(m for maps in OWN.values() for m in maps) + INSIDE
    only = [int(x) for x in option(argv, "--only", ",".join(map(str, all_maps))).split(",")]
    unknown = sorted(set(only) - set(all_maps))
    if unknown:
        sys.exit(f"no builder for map(s) {unknown}")
    if not textures.is_dir():
        sys.exit(f"no textures folder {textures} (--textures)")
    manifest = tomllib.loads((pack / "pack.toml").read_text(encoding="utf-8"))
    builders = {"androids-m2t9-maps.py": OUTDOOR, **OWN}
    runs = {script: [m for m in only if m in maps_of] for script, maps_of in builders.items()}
    outdoor = [m for maps_of in runs.values() for m in maps_of]
    inside = [m for m in only if m in INSIDE]
    maps = sorted((pack / "maps").glob("*.tmj"))
    before = {path: path.read_bytes() for path in maps}
    for script, mine in runs.items():
        if mine:
            run = [sys.executable, str(HERE / script), "--pack", str(pack), "--only", ",".join(map(str, mine)),
                   "--art", quality, "--textures", str(textures)]
            subprocess.run(run, check=True, stdout=subprocess.DEVNULL)
    changed = [path.name for path in maps if path.read_bytes() != before[path]]
    if changed:
        sys.exit(f"the builders changed the map file(s) {', '.join(changed)}: the layout and the map differ")
    for mid in inside:
        entry = next(e for e in manifest["map_art"] if e["map"] == mid)
        for old in (pack / entry["tiles"].replace("{x}", "0").replace("{y}", "0")).parent.glob("*.webp"):
            old.unlink()
        run = ["cargo", "run", "--release", "-q", "-p", "xtask", "--", "mod-map-art", str(pack), "--composed", "--map", str(mid),
               "--quality", quality]
        subprocess.run(run, check=True, cwd=REPO)
    print(f"HD art rebuilt for maps {', '.join(map(str, outdoor + inside))}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
