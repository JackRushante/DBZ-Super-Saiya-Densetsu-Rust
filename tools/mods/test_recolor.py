#!/usr/bin/env python3
"""Tests of `recolor-variants.py` on drawn pictures: `python tools/mods/test_recolor.py`."""

import colorsys
import importlib.util
import json
import tempfile
import unittest
from pathlib import Path

from PIL import Image

spec = importlib.util.spec_from_file_location("recolor", Path(__file__).with_name("recolor-variants.py"))
recolor = importlib.util.module_from_spec(spec)
spec.loader.exec_module(recolor)

GREEN = (80, 140, 60)  # the guard robot's armour
METAL = (170, 175, 190)
RED = (220, 20, 20)  # its eye
LINE = (20, 20, 20)


def picture():
    """4 x 4: a row of each colour, each column with its own alpha."""
    image = Image.new("RGBA", (4, 4))
    for y, colour in enumerate((GREEN, METAL, RED, LINE)):
        for x, alpha in enumerate((0, 64, 200, 255)):
            image.putpixel((x, y), (*colour, alpha))
    return image


def hsv(pixel):
    h, s, v = colorsys.rgb_to_hsv(*(c / 255 for c in pixel[:3]))
    return h * 360, s, v


class Recolor(unittest.TestCase):
    def test_green_turns_rust_red_and_metal_gunmetal_with_the_alpha_kept(self):
        source = picture()
        before = source.tobytes()
        out = recolor.recolor(source)
        self.assertEqual(source.tobytes(), before, "the source is untouched")
        self.assertEqual(out.getchannel("A").tobytes(), source.getchannel("A").tobytes())
        rust = hsv(out.getpixel((3, 0)))
        self.assertTrue(5 <= rust[0] <= 25 and rust[1] > 0.5, rust)
        metal = hsv(out.getpixel((3, 1)))
        self.assertLess(metal[2], hsv((*METAL, 255))[2] - 0.2, "gunmetal is darker")
        self.assertLess(metal[1], 0.3)
        self.assertEqual(out.getpixel((3, 2)), (*RED, 255), "the red eye stays")
        self.assertEqual(out.getpixel((3, 3)), (*LINE, 255), "the outline stays")

    def test_each_variant_of_the_unit_is_copied_under_the_other_unit(self):
        with tempfile.TemporaryDirectory() as tmp:
            folder = Path(tmp) / "variants"
            folder.mkdir()
            picture().save(folder / "pose-u116.png")
            picture().save(folder / "closeup-u115.png")
            index = [
                {"art": "pose", "file": "variants/pose-u116.png", "set": "guard-robot", "when": "unit 116"},
                {"art": "closeup", "file": "variants/closeup-u115.png", "set": "prototype", "when": "unit 115"},
            ]
            (folder / "index.json").write_text(json.dumps(index), encoding="utf-8")
            source = (folder / "pose-u116.png").read_bytes()
            out = Path(tmp) / "out"
            for _ in range(2):  # a second run replaces what the first wrote
                self.assertEqual(recolor.run(folder, 116, 122, out), 1)
            written = json.loads((out / "index.json").read_text(encoding="utf-8"))
            self.assertEqual(
                written,
                [{"art": "pose", "file": "variants/pose-u122.png", "set": "unit-122", "when": "unit 122"}],
            )
            self.assertTrue((out / "pose-u122.png").is_file())
            self.assertEqual((folder / "pose-u116.png").read_bytes(), source)
            # into the source folder: the other entries are kept
            recolor.run(folder, 116, 122, folder)
            whens = [e["when"] for e in json.loads((folder / "index.json").read_text(encoding="utf-8"))]
            self.assertEqual(whens, ["unit 116", "unit 115", "unit 122"])

    def test_a_pale_green_highlight_is_armour_not_metal(self):
        out = recolor.recolor(Image.new("RGBA", (1, 1), (140, 160, 125, 255)))
        hue, saturation, _ = hsv(out.getpixel((0, 0)))
        self.assertTrue(5 <= hue <= 25 and saturation > 0.2, (hue, saturation))

    def test_a_blue_grey_shadow_is_metal_not_armour(self):
        out = recolor.recolor(Image.new("RGBA", (1, 1), (110, 125, 165, 255)))
        hue, saturation, _ = hsv(out.getpixel((0, 0)))
        self.assertTrue(200 <= hue <= 240 and saturation < 0.3, (hue, saturation))

    def test_white_stays_white(self):
        white = (250, 250, 250, 255)  # the letters of the mark
        self.assertEqual(recolor.recolor(Image.new("RGBA", (1, 1), white)).getpixel((0, 0)), white)


if __name__ == "__main__":
    unittest.main()
