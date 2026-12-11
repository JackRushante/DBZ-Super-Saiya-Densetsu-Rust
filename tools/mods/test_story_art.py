#!/usr/bin/env python3
"""Tests of the walking figures of `story-art.py` on drawn shapes: `python tools/mods/test_story_art.py`."""

import importlib.util
import tempfile
import unittest
from pathlib import Path
from unittest import mock

from PIL import Image, ImageDraw

spec = importlib.util.spec_from_file_location("story_art", Path(__file__).with_name("story-art.py"))
story = importlib.util.module_from_spec(spec)
spec.loader.exec_module(story)

SKIN = (240, 190, 150, 255)
BOOT = (200, 60, 30, 255)
SHADOW = (4, 4, 4, 255)
PINK = (230, 40, 160, 255)
RED = (220, 30, 30, 255)
CLEAR = (0, 0, 0, 0)


def frame(size, boxes=(), ellipses=()):
    image = Image.new("RGBA", size, CLEAR)
    draw = ImageDraw.Draw(image)
    for box, colour in ellipses:
        draw.ellipse(box, fill=colour)
    for box, colour in boxes:
        draw.rectangle(box, fill=colour)
    return image


def figure():
    return frame((40, 100), boxes=[((0, 0, 39, 99), SKIN)])


class WrongView(unittest.TestCase):
    def test_a_drawing_from_the_wrong_side_is_left_out_for_every_unit_that_wears_it(self):
        wrong = Path("variants/battle-frieza3-904-u126.png")
        right = Path("variants/battle-frieza3-903-u126.png")
        index = [{"source": wrong, "when": "unit 126"}, {"source": wrong, "when": "unit 142"},
                 {"source": right, "when": "unit 126"}]
        self.assertEqual(story.right_view(index), [{"source": right, "when": "unit 126"}])


class Shadow(unittest.TestCase):
    def test_a_shadow_apart_stays_and_the_figure_stands_above_the_gap(self):
        original = frame((64, 160), boxes=[((20, 20, 40, 119), BOOT)], ellipses=[((4, 134, 59, 159), SHADOW)])
        canvas, margin = story.on_figure(figure(), original, "apart")
        self.assertEqual(canvas.getpixel((margin + 32, margin + 147)), SHADOW)
        self.assertEqual(canvas.getpixel((margin + 32, margin + 119)), SKIN)
        self.assertEqual(canvas.getpixel((margin + 32, margin + 121))[3], 0)

    def test_a_shadow_the_feet_touch_stays_whole(self):
        # The boot reaches into the top of the ellipse: no empty row between them.
        original = frame((64, 140), ellipses=[((4, 114, 59, 139), SHADOW)], boxes=[((20, 20, 30, 117), BOOT)])
        canvas, margin = story.on_figure(figure(), original, "touching")
        for point in [(8, 127), (55, 127), (32, 138), (54, 121)]:
            colour = canvas.getpixel((margin + point[0], margin + point[1]))
            self.assertEqual(colour[3], 255, point)
            self.assertLess(max(colour[:3]), 40, point)
        # The figure's feet are where the boot's were, the outline's width under it.
        self.assertEqual(canvas.getpixel((margin + 32, margin + 121)), SKIN)
        self.assertLess(max(canvas.getpixel((margin + 32, margin + 123))[:3]), 40)
        # Nothing of the original's boot is left.
        self.assertNotIn(BOOT, [colour for _, colour in canvas.getcolors(1 << 16)])

    def test_dark_hair_at_the_bottom_is_no_shadow(self):
        # A figure seen head down: a wide dark shape well above the bottom edge, then a face.
        original = frame((64, 100), ellipses=[((4, 50, 59, 79), SHADOW)], boxes=[((24, 76, 40, 99), SKIN)])
        canvas, margin = story.on_figure(frame((10, 10)), original, "head down")
        self.assertIsNone(canvas.getbbox())

    def test_two_dark_boots_apart_are_no_shadow(self):
        original = frame((64, 100), boxes=[((20, 0, 40, 80), SKIN), ((2, 81, 16, 99), SHADOW), ((48, 81, 62, 99), SHADOW)])
        canvas, _ = story.on_figure(frame((10, 10)), original, "boots")
        self.assertIsNone(canvas.getbbox())

    def test_a_figure_with_no_shadow_gets_none(self):
        original = frame((64, 100), boxes=[((20, 0, 40, 99), BOOT)])
        canvas, _ = story.on_figure(frame((10, 10)), original, "no shadow")
        self.assertIsNone(canvas.getbbox())


class Tidy(unittest.TestCase):
    def test_the_key_colours_remains_take_the_colours_beside_them(self):
        picture = frame((12, 12), boxes=[((0, 0, 11, 11), SKIN), ((4, 4, 7, 7), PINK), ((0, 0, 1, 1), RED)])
        tidied = story.tidy(picture)
        self.assertEqual(tidied.getpixel((5, 5)), SKIN)
        self.assertEqual(tidied.getpixel((0, 0)), RED)
        self.assertEqual(tidied.getpixel((10, 10)), SKIN)

    def test_a_faint_trace_goes_and_skin_stays(self):
        mauve = (170, 105, 128, 255)
        tidied = story.tidy(frame((12, 12), boxes=[((0, 0, 11, 11), SKIN), ((4, 4, 7, 7), mauve)]))
        self.assertEqual(tidied.getcolors(), [(144, SKIN)])

    def test_a_masked_box_is_cleared(self):
        picture = frame((12, 12), boxes=[((0, 0, 11, 11), SKIN)])
        tidied = story.tidy(picture, [(0, 4, 3, 8)])
        self.assertEqual(tidied.getpixel((2, 5))[3], 0)
        self.assertEqual(tidied.getpixel((3, 5)), SKIN)
        self.assertEqual(tidied.getpixel((2, 8)), SKIN)

    def test_a_patch_with_nothing_beside_it_loses_the_key_colours_hue(self):
        tidied = story.tidy(frame((8, 8), boxes=[((2, 2, 5, 5), PINK)]))
        r, g, b, a = tidied.getpixel((3, 3))
        self.assertEqual((r, b, a), (g, g, 255))


def drawing(folder, name, size, colour):
    (folder / "variants").mkdir(parents=True, exist_ok=True)
    frame(size, boxes=[((0, 0, size[0] - 1, size[1] - 1), colour)]).save(folder / "variants" / f"field-{name}.png")


class Flights(unittest.TestCase):
    """The take-offs, flights and landings the HD art has no picture for, and those it matched to the wrong one."""

    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.folder = Path(temporary.name)
        patched = mock.patch.object(story, "PACK", self.folder / "pack")
        patched.start()
        self.addCleanup(patched.stop)

    def numbered(self, number):
        # A frame of the member's own set: its colour is its number, a mark at its top left.
        picture = frame((40, 64), boxes=[((0, 0, 39, 63), (int(number[:3]), 100, 100, 255))])
        picture.putpixel((0, 0), RED)
        return picture

    def test_every_pose_with_no_art_gets_an_entry_of_its_own_key_over_its_box(self):
        entries = story.pose_entries("krillin", 3, "gohan", None, self.numbered)
        self.assertEqual({e["art"] for e in entries}, {f"field-key-{key}" for key in story.FLIGHT_POSES["gohan"]})
        for entry in entries:
            self.assertEqual(entry["when"], "leader 3")
            width, height = story.pose_box(entry["art"])
            margin = entry["margin"]
            self.assertEqual(Image.open(entry["source"]).size, (width + 2 * margin, height + 2 * margin))
            self.assertIsNotNone(Image.open(entry["source"]).getbbox(), "never an invisible figure")

    def test_a_dive_with_no_drawing_is_the_front_turned_head_down(self):
        picture = story.gesture_picture(None, "krillin", "fly-down", self.numbered)
        self.assertEqual(picture.getpixel((39, 63)), RED)

    def test_a_drawing_of_the_walkers_folder_wins_over_the_stand_in(self):
        drawing(self.folder, "krillin-fly-down", (30, 50), PINK)
        picture = story.gesture_picture(self.folder, "krillin", "fly-down", self.numbered)
        self.assertEqual((picture.size, picture.getpixel((0, 0))), ((30, 50), PINK))

    def test_the_right_facing_pose_is_the_drawing_mirrored(self):
        drawing(self.folder, "krillin-takeoff-side", (30, 50), PINK)
        left = Image.open(self.folder / "variants" / "field-krillin-takeoff-side.png").convert("RGBA")
        left.putpixel((0, 49), RED)
        left.save(self.folder / "variants" / "field-krillin-takeoff-side.png")
        keys = story.FLIGHT_POSES["gohan"]
        right = next(k for k, (gesture, mirrored, _) in keys.items() if gesture == "takeoff-side" and mirrored)
        entries = story.pose_entries("krillin", 3, "gohan", self.folder, self.numbered)
        entry = next(e for e in entries if e["art"] == f"field-key-{right}")
        made = Image.open(entry["source"])
        box = made.getbbox()
        self.assertEqual(made.getpixel((box[2] - 1, box[3] - 1)), RED)

    def test_gokus_frames_with_art_of_their_own_for_the_other_side_are_redrawn_mirrored(self):
        frames = {number: (drawn, mirrored) for number, drawn, mirrored in story.figure_frames("goku")}
        for number in ("000", "005", "006", "011"):
            self.assertEqual(frames[f"{number}m0"], (frames[number][0], True), number)
            self.assertFalse(frames[number][1])

    def test_a_frame_matched_to_another_gesture_takes_the_gestures_picture(self):
        # Goku's head-down flight (007) was drawn standing upright.
        picture = story.frame_gesture(None, "trunks", "goku", "007", self.numbered, "001")
        self.assertEqual(picture.getpixel((39, 63)), RED)
        self.assertEqual(story.frame_gesture(None, "trunks", "goku", "002", self.numbered, "002").getpixel((0, 0)), RED)

    def test_vegeta_and_tien_fly_away_seen_from_behind(self):
        # Gohan's 004, 009 and 011 fly away from the viewer.
        for name in ("vegeta", "tien"):
            for number in ("004", "009", "011"):
                self.assertIn("back", story.WALK_EXTRAS[name].get(number, ""), f"{name} {number}")


if __name__ == "__main__":
    unittest.main()
