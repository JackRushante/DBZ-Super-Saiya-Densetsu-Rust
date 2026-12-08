#!/usr/bin/env python3
"""Tests of `figure-check.py` on drawn shapes: `python tools/mods/test_figures.py`."""

import importlib.util
import unittest
from pathlib import Path

from PIL import Image, ImageDraw

spec = importlib.util.spec_from_file_location("figures", Path(__file__).with_name("figure-check.py"))
figures = importlib.util.module_from_spec(spec)
spec.loader.exec_module(figures)

SKIN = (240, 190, 150, 255)
CLEAR = (0, 0, 0, 0)


def blob(box, size=(200, 200)):
    """A picture of `size` with a bright ellipse in `box`."""
    image = Image.new("RGBA", size, CLEAR)
    ImageDraw.Draw(image).ellipse(box, fill=SKIN)
    return image


def block(box, size=(200, 200), colour=SKIN):
    image = Image.new("RGBA", size, CLEAR)
    ImageDraw.Draw(image).rectangle(box, fill=colour)
    return image


class Check(unittest.TestCase):
    def test_a_figure_that_fits_has_no_fault(self):
        original = blob((0, 0, 199, 199))
        self.assertEqual(figures.faults(original, original, 1.0), [])

    def test_a_picture_of_another_size_is_a_fault(self):
        faults = figures.faults(blob((0, 0, 99, 99), (100, 100)), blob((0, 0, 199, 199)), 1.0)
        self.assertEqual([f.kind for f in faults], ["size"])

    def test_a_straight_bare_edge_is_a_cut(self):
        painting = blob((20, 0, 180, 199))
        ImageDraw.Draw(painting).rectangle((0, 0, 199, 40), fill=CLEAR)  # the head sliced off
        faults = figures.faults(painting, blob((0, 0, 199, 199)), 1.0)
        self.assertIn("cut", [f.kind for f in faults])

    def test_a_dark_straight_edge_is_an_outline(self):
        painting = block((50, 20, 150, 199), colour=(10, 10, 10, 255))
        faults = figures.faults(painting, blob((0, 0, 199, 199)), 1.0)
        self.assertNotIn("cut", [f.kind for f in faults])

    def test_the_side_the_original_is_cropped_on_may_be_straight(self):
        original = block((0, 60, 120, 140))  # a figure leaving the screen on the left
        faults = figures.faults(original, original, 1.0)
        self.assertNotIn("cut", [f.kind for f in faults if f.side == "left"])

    def test_a_figure_over_its_sets_size_is_too_big(self):
        faults = figures.faults(blob((0, 0, 199, 199)), blob((0, 0, 199, 199)), 0.8)
        self.assertEqual([f.kind for f in faults], ["big"])

    def test_a_figure_far_under_its_sets_size_is_too_small(self):
        faults = figures.faults(blob((70, 90, 130, 199)), blob((0, 0, 199, 199)), 1.0)
        self.assertEqual([f.kind for f in faults], ["small"])


class Margin(unittest.TestCase):
    original = blob((0, 0, 199, 199))

    def painting(self, box):
        return blob(tuple(v + 24 for v in box), (248, 248))

    def test_a_body_in_place_with_a_crest_past_the_box_has_no_fault(self):
        painting = self.painting((0, 0, 199, 199))
        ImageDraw.Draw(painting).polygon(((112, 30), (124, 2), (136, 30)), fill=SKIN)
        self.assertEqual(figures.faults(painting, self.original, 1.0, 24), [])

    def test_the_picture_is_the_box_grown_by_the_margin(self):
        faults = figures.faults(self.original, self.original, 1.0, 24)
        self.assertEqual([f.kind for f in faults], ["size"])

    def test_a_figure_stretched_into_the_margin_is_too_big(self):
        faults = figures.faults(self.painting((-24, -24, 223, 223)), self.original, 1.0, 24)
        self.assertIn("big", [f.kind for f in faults])

    def test_a_small_figure_is_still_too_small(self):
        faults = figures.faults(self.painting((70, 90, 130, 199)), self.original, 1.0, 24)
        self.assertEqual([f.kind for f in faults], ["small"])

    def test_a_head_cut_at_the_margins_edge_is_a_cut(self):
        painting = self.painting((0, -60, 199, 199))
        self.assertIn(("cut", "top"), [(f.kind, f.side) for f in figures.faults(painting, self.original, 1.0, 24)])

    def test_fit_shrinks_to_the_share(self):
        fitted = figures.fit(self.painting((0, 0, 199, 199)), self.original, 0.5, 24)
        self.assertEqual(figures.faults(fitted, self.original, 0.5, 24), [])


class Fit(unittest.TestCase):
    def test_the_figure_is_scaled_with_its_feet_in_place(self):
        painting = blob((20, 0, 180, 189))
        fitted = figures.fit(painting, blob((0, 0, 199, 199)), 0.5)
        self.assertEqual(fitted.size, (200, 200))
        left, top, right, bottom = figures.bbox(fitted)
        self.assertEqual(bottom, 190)
        self.assertAlmostEqual(bottom - top, 100, delta=2)  # half the frame
        self.assertAlmostEqual((left + right) / 2, 100.5, delta=2)

    def test_scale_one_changes_nothing(self):
        painting = blob((20, 0, 180, 189))
        self.assertEqual(figures.fit(painting, painting, 1.0).tobytes(), painting.tobytes())

    def test_a_figure_leaving_the_screen_stays_on_that_side(self):
        original = block((0, 60, 120, 190))
        fitted = figures.fit(original, original, 0.5)
        self.assertEqual(figures.bbox(fitted)[0], 0)

    def test_a_close_up_in_a_corner_of_the_frame_is_not_scaled(self):
        original = block((60, 60, 199, 199))  # cropped on the right and at the bottom
        self.assertEqual(figures.fit(original, original, 0.5).tobytes(), original.tobytes())

    def test_a_close_up_cropped_on_opposite_sides_is_not_scaled(self):
        original = block((0, 0, 199, 199))
        self.assertEqual(figures.fit(original, original, 0.5).tobytes(), original.tobytes())


class Shares(unittest.TestCase):
    def test_the_extensions_enemies_have_a_size(self):
        self.assertEqual(figures.SHARES[122], figures.SHARES[116])  # a recolour of the guard robot
        self.assertLess(figures.SHARES[124], figures.SHARES[123])  # an ordinary man under a tall android
        self.assertLess(figures.SHARES[123], 1.0)  # Nappa's body is bigger than both


if __name__ == "__main__":
    unittest.main()
