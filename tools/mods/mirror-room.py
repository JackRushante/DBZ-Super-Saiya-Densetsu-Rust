#!/usr/bin/env python3
"""Makes a field set that is another painted room mirrored left to right: `python tools/mods/mirror-room.py <set> <new set>`.

    python tools/mods/mirror-room.py room_store room_store_m [--pack examples/story-trunks]

Writes `tiles/<new set>/`: the set's table (`<new set>.toml`, the walk and the palette rows of each 8 x 8 quarter mirrored)
and palette, and the stamps' pictures flipped (derived from the art: never tracked). A map of the new set puts what stood at
x pixels of a 512 pixel room at 512 - x.
"""

import json
import re
import shutil
import sys
from pathlib import Path

from PIL import Image


def flip_walk(match: re.Match) -> str:
    strings = json.loads(match.group(1))
    return "walk = " + json.dumps([" ".join(reversed(s.split())) for s in strings])


def mirror(pack: Path, source: str, target: str) -> None:
    old, new = pack / "tiles" / source, pack / "tiles" / target
    new.mkdir(parents=True, exist_ok=True)
    table = (old / f"{source}.toml").read_text(encoding="utf-8").replace(f"{source}/", f"{target}/")
    table = table.replace(f"{source}.pal.toml", f"{target}.pal.toml")
    parts = table.split("[[stamp]]")
    for k, part in enumerate(parts[1:], 1):
        rows = re.search(r"^row = \[(.*)\]$", part, re.M)
        walk = re.search(r"^walk = (\[.*\])$", part, re.M)
        if rows and walk:
            width = len(json.loads(walk.group(1))[0].split())
            values = [v.strip() for v in rows.group(1).split(",")]
            flipped = [v for y in range(0, len(values), width) for v in reversed(values[y:y + width])]
            part = part[:rows.start()] + f"row = [{', '.join(flipped)}]" + part[rows.end():]
        parts[k] = re.sub(r"^walk = (\[.*\])$", flip_walk, part, flags=re.M)
    (new / f"{target}.toml").write_text("[[stamp]]".join(parts), encoding="utf-8", newline="\n")
    shutil.copyfile(old / f"{source}.pal.toml", new / f"{target}.pal.toml")
    for picture in old.glob("*.png"):
        Image.open(picture).transpose(Image.Transpose.FLIP_LEFT_RIGHT).save(new / picture.name)


def main(argv):
    if len(argv) < 2:
        sys.exit(__doc__)
    pack = Path(argv[argv.index("--pack") + 1]) if "--pack" in argv else Path("examples/story-trunks")
    mirror(pack, argv[0], argv[1])
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
