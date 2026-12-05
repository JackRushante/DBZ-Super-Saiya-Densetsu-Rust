#!/usr/bin/env python3
"""Writes a labelled placeholder for each still of the rework of "The Boy from the Future" (26 to 33) that is not in the
pack, so that the pack can be checked and built before the pictures are drawn. A picture that is there is left alone.

    python tools/mods/trunks-placeholders.py [--pack examples/story-trunks]
"""

import sys
import tomllib
from pathlib import Path

from PIL import Image, ImageDraw


def main(argv):
    pack = Path(argv[argv.index("--pack") + 1]) if "--pack" in argv else Path("examples/story-trunks")
    manifest = tomllib.loads((pack / "pack.toml").read_text(encoding="utf-8"))
    for entry in manifest["still"]:
        path = pack / entry["file"]
        if not 26 <= entry["id"] <= 33 or path.is_file():
            continue
        # A gradient, not a flat colour: long runs of equal bytes can match the ROM's by chance and refuse the pack.
        image = Image.linear_gradient("L").resize((1024, 896)).convert("RGB")
        draw = ImageDraw.Draw(image)
        draw.text((80, 360), f"still {entry['id']}: {path.stem}", fill=(255, 220, 60), font_size=64)
        path.parent.mkdir(parents=True, exist_ok=True)
        image.save(path)
        print(f"placeholder {path}")


if __name__ == "__main__":
    main(sys.argv[1:])
