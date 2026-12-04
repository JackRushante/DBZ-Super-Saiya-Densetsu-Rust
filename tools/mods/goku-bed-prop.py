#!/usr/bin/env python3
"""Makes the map prop of Goku ill in his bed (map 73): `python tools/mods/goku-bed-prop.py <P-goku-bed.png> <out.png>`.

The sheet is the bed with Goku in it on a magenta background. The picture is cut out of the magenta, fitted over the bed that
is painted in Goku's room (`I-goku`: the bed spans x 58 to 258 and y 76 to 424 of the room's 1024 x 1024 picture; the room's
top left is at 512, 512 in the map's HD pixels) and written at 4 x the game's size, so that `pack.toml`'s prop
(`at = [167, 234]`, the middle of its bottom edge) puts it exactly on the painted one.

With `--kame` the same bed is fitted over the one of Kame House's room (`I-kame`, map 82: `goku-bed-kame.png`, `at = [354, 236]`).
"""

import sys

import numpy as np
from PIL import Image
from scipy import ndimage as ndi

BED = (58, 76, 258, 424)  # the painted bed in the room picture
KAME_BED = (838, 176, 970, 432)  # the bed of Kame House's room (`I-kame`), map 82


def main(sheet: str, out: str, bed_box=BED) -> None:
    a = np.array(Image.open(sheet).convert("RGB")).astype(int)
    magenta = (a[:, :, 0] > 170) & (a[:, :, 2] > 170) & (a[:, :, 1] < 110) & (a[:, :, 0] - a[:, :, 1] > 90)
    magenta = ndi.binary_dilation(magenta, iterations=1)  # the fringe of the cut
    ys, xs = np.where(~magenta)
    box = (xs.min(), ys.min(), xs.max() + 1, ys.max() + 1)
    alpha = Image.fromarray(((~magenta) * 255).astype(np.uint8)).filter(__import__("PIL.ImageFilter").ImageFilter.GaussianBlur(0.8))
    rgba = Image.fromarray(a.astype(np.uint8)).convert("RGBA")
    rgba.putalpha(alpha)
    bed = rgba.crop(box).resize((bed_box[2] - bed_box[0], bed_box[3] - bed_box[1]), Image.LANCZOS)
    bed.save(out, optimize=True)
    print(f"{out}: {bed.size}, over the room's {bed_box}")


if __name__ == "__main__":
    kame = "--kame" in sys.argv
    args = [a for a in sys.argv[1:] if a != "--kame"]
    if len(args) != 2:
        sys.exit(__doc__)
    main(args[0], args[1], KAME_BED if kame else BED)
