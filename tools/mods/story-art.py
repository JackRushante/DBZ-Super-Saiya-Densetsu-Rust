#!/usr/bin/env python3
"""Brings the art of `examples/story-trunks` into the pack: `python tools/mods/story-art.py <art folder>`.

Usage: `python tools/mods/story-art.py <art folder> [<androids folder> [<cell folder> [<cell 2 folder> [<base Trunks folder>
[<walkers folder>]]]]]`.

The art folder holds `variants/` (the pictures and `index.json`: a list of {art, file, set, when} and optionally
`margin`: art pixels the picture is grown by on each side of the pose's box, `docs/mods/art.md`), `faces/150.png` to
`155.png`, `159.png` and `objects/40.png` to `42.png` (all 128 x 128, with the black frame) and `props/*.png` (the pictures
of the map's props; some are placed larger, `PROP_SCALE`). Bulma's figure on the wasteland is made from the art store's
own (`SSD_DATA_DIR`, `BULMA`). The pictures are derived from the game's art: they are copied into the pack's `art/` folder, which git
ignores. The `[[pose_variant]]` entries at the end of `pack.toml` are written again from the index.

The optional second folder holds the Androids chapter's art, laid out as the pack's own `art/` folder
(`art/hd/...`, or `hd/...` directly): `faces/160.png` to `185.png` (172 to 174, the random enemies'
faces, are cut from their close-up variants when missing), `objects/medicine.png`, `remote.png`, `parts.png`,
`cape.png`, `stills/*.png`, `props/*.png` and `battle/*.webp` (the `[[battle_background]]` pictures), and, beside `art/`, `variants/` (pictures and `index.json`, as the Trunks
folder's, each entry naming its `chapters`): the chapter's pose variants. A picture named as a different one of the Trunks
folder's is placed as `<name>-<set>.png`. What it lacks is skipped, so the Trunks art is placed the same with or without it.
Trunks fights in every chapter, so his variants are written for all of them. The art folder's set of Trunks in the party
(`when` "unit 105", and his close-up) is the Super Saiyan's: it is given to his form, unit 145 (`trunks_forms`). "Perfect
Cell" takes the variants of "The Androids", and those of unit 120 again for unit 125 (`perfect_cell`).

The optional third folder holds the art of "Perfect Cell" itself, with `variants/` (and `index.json`), `faces/186.png` to
`191.png`, `stills/*.png`, `props/*.png` and `battle/*.webp` at its top. Where it draws a pose or a figure that "The
Androids" draws under the same condition, its picture is the chapter's. The failed prototype (unit 130) wears the
pictures of the Proto Android (unit 123); the faces of the three creatures (units 127 to 129) are cut from their
pictures, Cell and the creatures take their close-up from `variants/closeup-u126.png` to `u129.png` (a pose seen from the front when a file is missing), the figures thrown far away are a front pose shrunk, and the picture of Gero's plans (object 47) from the still of the computer. Its map textures stay where they
are (`androids-map-art.py --textures`).

The optional fourth folder holds the art of the second slice of "Perfect Cell", laid out as the third: its variants,
`faces/192.png` to `195.png`, `stills/*.png`, `props/*.png` and `battle/*.webp`. Some of its units wear the pictures of
others (`WEARS`), and Frieza's face (unit 134) is cut from the HD art's own figure of him in the art store.

The optional fifth folder holds Trunks in his base form (unit 105), laid out as an art folder: `variants/` with
`index.json`, the set `trunks-base-party`, `when` "unit 105", the arts and margins of the Super Saiyan's set (its cut
poses made by `xtask mod-pose-cuts` as for the others) and a close-up. While the folder is not given, is absent, or lacks a
pose of the Super Saiyan's set, unit 105 has the Super Saiyan's picture for that pose, and the script says how many.

The optional sixth folder, the walkers folder, holds walking figures of our own in `variants/`: for each character of
`DRAWN_WALKERS` fourteen pictures `field-<name>-<frame>.png`, numbered as Gohan's, and for Vegeta and Tien the ones of
`WALK_EXTRAS`, used where they borrowed Gohan's frames. The take-offs, flights and landings the HD art has no picture
for (`FLIGHT_POSES`) take the character's drawing of the gesture, `field-<name>-<gesture>.png` (`GESTURES`), or a stand-in
from his own pictures. Each is redrawn over the frames of the figure the character walks
as (`leader_walks`, pack.toml), on the foot line and centred. Without the folder those characters keep the game's figure.

No map tile is copied, whatever an art folder holds: the HD art of a map is made from the map itself, by
`tools/mods/androids-map-art.py` (a tile kept from an older design would draw roofs where the collision is a street).
"""

import json
import os
import shutil
import sys
from pathlib import Path

PACK = Path(__file__).resolve().parents[2] / "examples" / "story-trunks"
BEGIN = "# BEGIN pose variants (tools/mods/story-art.py)\n"
END = "# END pose variants\n"
OBJECTS = {40: "senzu", 41: "medkit", 42: "armor"}
ANDROID_FACES = range(160, 186)
# The faces of the random enemies (units 115 to 117) of the shops' clerk (175) and of the towns' people (176 to 180). Until the art folder has a painted
# picture, each is cut from a variant (a placeholder): face number -> (the variant, the square of the head in it).
CUT_FACES = {
    172: ("closeup-u115.png", (97, 0, 247, 150)),
    173: ("closeup-u116.png", (105, 0, 255, 150)),
    174: ("closeup-u117.png", (100, 0, 245, 145)),
    175: ("field-frieza-force-001.png", (8, 2, 52, 46)),
    # The people of the towns: a farm woman, a city woman, the nurse, a city man, Mr. Popo.
    176: ("field-frieza-force-010.png", (8, 0, 52, 44)),
    177: ("field-frieza-force-010.png", (9, 1, 51, 43)),
    178: ("field-frieza-force-010.png", (10, 2, 50, 42)),
    179: ("field-frieza-force-001.png", (9, 3, 51, 45)),
    180: ("field-frieza-force-001.png", (10, 4, 50, 44)),
}
CUT_BACKGROUND = (232, 24, 16, 255)
CELL_FACES = range(186, 192)
# The creatures' battle faces: unit -> (the variant, the square of the head in it).
CELL_CUT_FACES = {
    127: ("battle-dodoria-000-u127.png", (120, 20, 280, 180)),
    128: ("battle-saibaman-000-u128.png", (42, 4, 106, 68)),
    129: ("battle-frieza4-000-u129.png", (84, 0, 148, 64)),
}
# The close-ups of Cell and the creatures when the folder delivers none: a pose seen from the front.
CELL_CLOSEUPS = {
    126: "battle-frieza3-907-u126.png",
    127: "battle-dodoria-015-u127.png",
    128: "battle-saimen-000-u128.png",
    129: "battle-frieza4-000-u129.png",
}
# The small figures thrown far away, which no crop can give: (unit, pose) -> the picture shrunk into the pose's box.
CELL_SMALL = {
    (127, "battle-dodoria-802"): "battle-dodoria-015-u127.png",
    (127, "battle-dodoria-803"): "battle-dodoria-015-u127.png",
    (128, "battle-jsaibaman-801"): "battle-saimen-000-u128.png",
    (128, "battle-jsaibaman-802"): "battle-saimen-000-u128.png",
}
# Gero's plans: the square of the computer's screen in its still.
PLANS = ("computer.png", (256, 128, 768, 640))
ANDROID_OBJECTS = ["medicine", "remote", "parts", "cape"]


# Props of the Trunks folder that would read too small beside the figures: how much larger each is placed.
# Slice 2 of "Perfect Cell": units that wear another unit's pictures, as unit: the unit worn. King Cold and the androids
# of the Room, Trunks and Vegeta as its last trial's opponents, the first Cell of the islands, and the second as Tien meets him.
WEARS = {135: 108, 136: 113, 137: 119, 140: 145, 141: 131, 142: 126, 143: 126, 144: 138}
# Trunks in the party: his base form (the cast's unit) and his Super Saiyan form (tables.toml, form 2).
TRUNKS, SUPER_TRUNKS = 105, 145
CELL2_FACES = range(192, 196)
# Frieza's face for the Room's phantom (unit 134): the square of the head in the HD art's figure of his last form.
FRIEZA_FACE = ("battle-frieza4-000", (84, 0, 148, 64))
PROP_SCALE = {"frieza-tent.png": 2.5, "frieza-crates.png": 2.0, "bulma-plane.png": 2.0, "town-bus.png": 2.5,
    "goku-pod-crater.png": 2.0, "trunks-time-machine.png": 2.0}
# Bulma's figure on the first chapter's wasteland: the original's picture of her (the shared HD pack) in the frame of the
# figure it is drawn over there, record 18's (pack.toml, "M11 wasteland"), her feet on its bottom edge.
BULMA_FRAME = "field-frieza-force-003"
BULMA = ("field-bulma-000.png", BULMA_FRAME + ".png", "art/hd/variants/field-bulma-wasteland.png")


def scale_props() -> None:
    for name, factor in PROP_SCALE.items():
        path = PACK / "art" / "hd" / "props" / name
        if not path.is_file():
            continue
        from PIL import Image

        image = Image.open(path).convert("RGBA")
        # Each side a multiple of 4 (a whole game pixel).
        size = tuple(max(4, round(side * factor / 4) * 4) for side in image.size)
        image.resize(size, Image.LANCZOS).save(path)


def bulma_figure(originals: Path) -> None:
    """Writes `BULMA`'s picture from the art store's field figures; nothing when the store has none."""
    figure_name, frame_name, target = BULMA
    if not (originals / figure_name).is_file() or not (originals / frame_name).is_file():
        print(f"note: no {figure_name} in {originals}: Bulma is not drawn on the wasteland", file=sys.stderr)
        return
    from PIL import Image

    figure = Image.open(originals / figure_name).convert("RGBA")
    frame = Image.new("RGBA", Image.open(originals / frame_name).size, (0, 0, 0, 0))
    frame.paste(figure, ((frame.width - figure.width) // 2, frame.height - figure.height))
    destination = PACK / target
    destination.parent.mkdir(parents=True, exist_ok=True)
    frame.save(destination)


def copy(source: Path, target: str) -> None:
    destination = PACK / target
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, destination)


def androids(source: Path) -> str:
    """Places the Androids chapter's art from `source`; returns a count for the summary."""
    root = source / "art" / "hd"
    if not root.is_dir():
        root = source / "hd"
    count = {"faces": 0, "objects": 0, "stills": 0, "props": 0, "battle": 0}

    def place(kind: str, files, folder: str) -> None:
        for file in files:
            if file.is_file():
                copy(file, f"art/hd/{folder}/{file.name}")
                count[kind] += 1

    place("faces", [root / "faces" / f"{n}.png" for n in ANDROID_FACES], "faces")
    place("objects", [root / "objects" / f"{n}.png" for n in ANDROID_OBJECTS], "objects")
    place("stills", sorted((root / "stills").glob("*.png")), "stills")
    place("props", sorted((root / "props").glob("*.png")), "props")
    place("battle", sorted((root / "battle").glob("*.webp")), "battle")  # the [[battle_background]] pictures
    count["faces"] += cut_faces(source, root / "faces")
    return ", ".join(f"{n} {k}" for k, n in count.items())


def cut_faces(source: Path, painted: Path) -> int:
    """Makes the placeholder faces of `CUT_FACES` that `painted` lacks (needs Pillow); returns how many."""
    made = 0
    for number, (name, box) in CUT_FACES.items():
        closeup = source / "variants" / name
        if not closeup.is_file():  # the townspeople's figures may be in the pack alone
            closeup = PACK / "art" / "hd" / "variants" / name
        if (painted / f"{number}.png").is_file() or not closeup.is_file():
            continue
        from PIL import Image

        framed(closeup, box, f"art/hd/faces/{number}.png")
        made += 1
    return made


def framed(source: Path, box: tuple, target: str) -> None:
    """The square `box` of `source` as a 128 x 128 picture with the black frame, at `target` of the pack."""
    from PIL import Image

    head = Image.open(source).convert("RGBA").crop(box).resize((120, 120), Image.LANCZOS)
    inner = Image.new("RGBA", (120, 120), CUT_BACKGROUND)
    inner.alpha_composite(head)
    face = Image.new("RGBA", (128, 128), (0, 0, 0, 255))
    face.paste(inner, (4, 4))
    destination = PACK / target
    destination.parent.mkdir(parents=True, exist_ok=True)
    face.save(destination)


# Vegeta on his ledge in the canyon (map 95): the sparring's own standing picture (placed in the pack with the pose
# variants of "The Androids"), as large on the map as the other fighters who stand on one.
TRAINING = ("art/hd/variants/battle-super-vegeta-000-u75.png", "art/hd/props/vegeta-training.png", (104, 124))


def standing(source: str, target: str, size: tuple) -> None:
    from PIL import Image

    figure = Image.open(PACK / source).convert("RGBA")
    figure = figure.crop(figure.getbbox())
    figure.thumbnail(size, Image.LANCZOS)
    picture = Image.new("RGBA", size, (0, 0, 0, 0))
    picture.paste(figure, ((size[0] - figure.width) // 2, size[1] - figure.height))
    (PACK / target).parent.mkdir(parents=True, exist_ok=True)
    picture.save(PACK / target)


def cell(source: Path) -> str:
    """Places the pictures of "Perfect Cell" that are no pose variants; returns a count for the summary."""
    files = {"faces": [source / "faces" / f"{n}.png" for n in CELL_FACES],
             "stills": sorted((source / "stills").glob("*.png")),
             "props": sorted((source / "props").glob("*.png")),
             "battle": sorted((source / "battle").glob("*.webp"))}
    for folder, found in files.items():
        for file in found:
            copy(file, f"art/hd/{folder}/{file.name}")
    for unit, (name, box) in CELL_CUT_FACES.items():
        framed(source / "variants" / name, box, f"art/hd/faces/{unit}.png")
    framed(source / "stills" / PLANS[0], PLANS[1], "art/hd/objects/plans.png")
    standing(*TRAINING)
    return ", ".join(f"{len(found)} {kind}" for kind, found in files.items())


def small_figures(own: list[dict], store: Path) -> None:
    """Writes `CELL_SMALL`'s pictures into the pack and adds their entries to `own`: each at the foot of the box of its
    pose, which is the size of the pose's picture in the art store."""
    from PIL import Image

    for (unit, art), name in CELL_SMALL.items():
        original = next((p for p in (store / kind / f"{art}.png" for kind in ("class2", "class3")) if p.is_file()), None)
        if original is None:
            print(f"note: no {art} in {store}: unit {unit} has no small figure for it", file=sys.stderr)
            continue
        box = Image.open(original).size
        source = next(entry["source"] for entry in own if entry["source"].name == name)
        figure = Image.open(source).convert("RGBA")
        figure = figure.crop(figure.getbbox())
        figure.thumbnail(box, Image.LANCZOS)
        picture = Image.new("RGBA", box, (0, 0, 0, 0))
        picture.paste(figure, ((box[0] - figure.width) // 2, box[1] - figure.height))
        made = PACK / "art" / "hd" / "small" / f"{art}-u{unit}.png"
        made.parent.mkdir(parents=True, exist_ok=True)
        picture.save(made)
        own.append({"art": art, "when": f"unit {unit}", "file": made.name, "set": "cell-small", "margin": 0,
                    "chapters": ["cell"], "source": made})


# The walking figure of a fighter who leads and is none of the game's three (`leader_walks`, pack.toml): Gohan's figure
# (he has a picture for every frame, flight included), redrawn. For each of its frames the picture of the character that
# stands for it, as (view, mirrored). Frames 000 and 006 lie, 001 and 005 face the viewer, 002, 003 show a back, 004,
# 009 and 011 fly seen from behind, 007 and 008 face right (007m0, 008m0 left), 010 flies left. Neither character has a
# picture of a back: a side view stands in.
WALK_BASE = "field-gohan"
WALKERS = {
    # Character 7, Vegeta: the pictures of "The Androids" (the field's Vegeta). `side` faces left, `other` and `step`
    # right, `climb` and `fly` fly left.
    ("vegeta", 7): {"front": "field-vegeta-000", "front2": "field-vegeta-001", "side": "field-vegeta-002",
                    "step": "field-vegeta-003", "climb": "field-vegeta-004", "fly": "field-vegeta-005",
                    "lying": "field-vegeta-006"},
    # Character 4, Tien: the art store's pictures; the front one is the right half of his picture with Chiaotzu.
    # `side` and `step` face right.
    ("tien", 4): {"front": "field-tien-chiaotzu-000", "side": "field-tien-chiaotzu-004",
                  "step": "field-tien-chiaotzu-007"},
}
WALK_VIEWS = {
    "vegeta": {"000": ("lying", False), "001": ("front", False), "002": ("side", False), "003": ("side", False),
               "004": ("climb", False), "005": ("front2", False), "006": ("lying", False), "007": ("step", False),
               "007m0": ("step", True), "008": ("side", True), "008m0": ("side", False), "009": ("fly", False),
               "010": ("climb", False), "011": ("fly", False)},
    "tien": {"000": ("side", True), "001": ("front", False), "002": ("side", True), "003": ("side", True),
             "004": ("step", True), "005": ("front", False), "006": ("side", True), "007": ("step", False),
             "007m0": ("step", True), "008": ("side", False), "008m0": ("side", True), "009": ("step", True),
             "010": ("step", True), "011": ("step", True)},
}


# The walkers folder's whole sets (`field-<name>-<frame>`, numbered as Gohan's): the character and the figure he walks as.
DRAWN_WALKERS = {"krillin": (3, "gohan"), "yamcha": (6, "goku"), "android16": (8, "piccolo"), "trunks": (9, "goku")}
GOHAN_FRAMES = ("000", "001", "002", "003", "004", "005", "006", "007", "007m0", "008", "008m0", "009", "010", "011")


def _stand_in(**views) -> dict[str, str]:
    """A figure's frames by the drawn frame that stands for each: `{frame number: drawn frame}`."""
    return {f"{number:03}": drawn.removeprefix("f") for drawn, numbers in views.items() for number in numbers}


# The frames of Goku's and Piccolo's figures, and the drawn frame (Gohan's numbering) that shows the same view. Goku's
# 012 and 013 are left: they are also the pictures of a person on the pack maps (docs/mods/art.md, "Figures to borrow").
FIGURE_FRAMES = {
    "gohan": {frame: frame for frame in GOHAN_FRAMES},
    "goku": _stand_in(
        f007m0=(0, 44, 58, 59, 60, 61, 62), f008m0=(6, 26, 55, 56, 57),
        f001=(1, 7, 10, 17, 22, 24, 42, 46, 48, 63), f005=(9, 14, 21, 23, 32, 33, 34, 41, 43, 45, 47, 49, 64),
        f002=(2, 16, 20, 27, 29, 31, 52, 54), f003=(3, 18, 25, 28, 30, 53),
        f000=(5,), f009=(15, 37, 39), f011=(4, 8, 35, 36, 38, 40), f010=(11, 19, 50, 51),
    ),
    "piccolo": _stand_in(f002=(0,), f001=(1,), f007m0=(2,), f003=(3,), f008m0=(4,), f007=(5,))
    # Piccolo's standing view from the front is a picture of its own in the art store.
    | {"field-fg-a9c8bea3cc": "001"},
}
# The walkers folder's single pictures for Vegeta and Tien, by the frames of Gohan's they show.
WALK_EXTRAS = {
    "vegeta": {"002": "back-a", "003": "back-b", "004": "fly-back", "009": "fly-back", "011": "fly-back"},
    "tien": {"000": "lying", "002": "back-a", "003": "back-b", "004": "back-a", "006": "lying", "009": "back-a",
             "011": "back-a"},
}


# The art store's pictures of Tien were redrawn on a magenta ground: traces of the key stay along their edges and between
# the feet. His costume has no magenta or purple, so every pixel of that hue takes the colours beside it. The front view
# also holds a faded hand: the original has one arm up and one down by the hip, the redraw has both fists up and left the
# low hand as a stain beside the trousers. Its box, in the picture's own pixels (`field-tien-chiaotzu-000`, which is
# Chiaotzu's too):
STORE_REMAINS = {"field-tien-chiaotzu-000": [(58, 47, 70, 64)]}
# How much red and blue are over green in a trace of the key colour. Skin and the red sash have no more blue than green.
KEY_RED, KEY_BLUE = 25, 8


def tidy(picture, boxes=()):
    """`picture` with each of `boxes` (left, top, right, bottom) cleared and every trace of the key colour given the mean
    of the colours beside it, its alpha kept; one with nothing beside it turns grey."""
    out = picture.convert("RGBA")
    for box in boxes:
        out.paste((0, 0, 0, 0), box)
    px = out.load()

    def keyed(r, g, b):
        return r - g > KEY_RED and b - g > KEY_BLUE

    left = {(x, y) for y in range(out.height) for x in range(out.width) if px[x, y][3] and keyed(*px[x, y][:3])}
    while left:
        found = {}
        for x, y in left:
            beside = [px[u, v] for u in range(max(x - 1, 0), min(x + 2, out.width))
                      for v in range(max(y - 1, 0), min(y + 2, out.height)) if (u, v) not in left and px[u, v][3] > 32]
            if beside:
                found[x, y] = (*(sum(p[i] for p in beside) // len(beside) for i in range(3)), px[x, y][3])
        if not found:
            break
        for at, colour in found.items():
            px[at] = colour
        left -= found.keys()
    for at in left:
        green = px[at][1]
        px[at] = (green, green, green, px[at][3])
    return out


# A shadow the feet touch: an ellipse of near black at the bottom of the frame, at least this share of its width, its
# widest row within this many rows of the lowest; the figure's outline under its lowest colour, in art pixels.
SHADOW_SHARE, SHADOW_ROWS, OUTLINE = 0.65, 16, 4


def touching_shadow(original):
    """The shadow of a frame whose feet reach into it, and the figure's foot line; `None` when the frame has no such
    shadow. The upper half is hidden by the feet: it is the lower half mirrored."""
    from PIL import Image

    px = original.load()
    width, height = original.size

    def dark(x, y):
        return px[x, y][3] > 32 and max(px[x, y][:3]) < 40

    spans = {}
    for y in range(height):
        found = [x for x in range(width) if dark(x, y)]
        if found:
            spans[y] = (found[0], found[-1])
    opaque = original.getchannel("A").point(lambda a: 255 if a > 32 else 0).getbbox()
    if opaque is None:
        return None
    bottom = opaque[3] - 1
    def run(y):
        return max(map(len, "".join("x" if dark(x, y) else " " for x in range(width)).split()), default=0)

    wide = {y: run(y) for y in spans if y > bottom - SHADOW_ROWS}
    widest = max(wide.values(), default=0)
    if widest < SHADOW_SHARE * width:
        return None
    rows = [y for y, w in wide.items() if w >= widest - 2]
    middle = (min(rows) + max(rows)) // 2
    fill = max((px[x, middle] for x in range(width) if dark(x, middle) and px[x, middle][3] == 255),
               key=lambda colour: -sum(colour[:3]), default=(0, 0, 0, 255))
    shadow = Image.new("RGBA", original.size, (0, 0, 0, 0))
    out = shadow.load()
    for y in range(middle, bottom + 1):
        if y not in spans:
            continue
        lo, hi = spans[y]
        for x in range(lo, hi + 1):
            colour = px[x, y] if dark(x, y) else fill
            out[x, y] = colour
            if 2 * middle - y >= 0:
                out[x, 2 * middle - y] = colour
    lowest = max((y for y in range(height) if any(px[x, y][3] > 128 and not dark(x, y) for x in range(width))),
                 default=bottom)
    return shadow, min(lowest + 1 + OUTLINE, bottom + 1)


def on_figure(picture, original, name: str):
    """The walking `picture` on the box of the `original` frame, on its foot line and centred, the box grown by a margin
    where the picture is larger. A frame of a flight has its shadow under the figure, apart or touching its feet: the
    shadow stays, and the foot line is the figure's. Gives the canvas and the margin."""
    from PIL import Image

    alpha = original.getchannel("A").point(lambda a: 255 if a > 32 else 0)
    rows = [bool(alpha.crop((0, y, alpha.width, y + 1)).getbbox()) for y in range(alpha.height)]
    # The first empty rows under the figure, with something below them.
    gap = next((y for y in range(1, len(rows)) if rows[y - 1] and not rows[y] and any(rows[y:])), None)
    foot = original.height if gap is None else gap
    touching = touching_shadow(original) if gap is None else None
    if touching is not None:
        foot = touching[1]
    over = max(picture.width - original.width, 2 * (picture.height - foot), 0)
    margin = min(96, -(-over // 8) * 4)
    canvas = Image.new("RGBA", (original.width + 2 * margin, original.height + 2 * margin), (0, 0, 0, 0))
    if gap is not None:
        canvas.paste(original.crop((0, gap, original.width, original.height)), (margin, margin + gap))
    elif touching is not None:
        canvas.paste(touching[0], (margin, margin))
    if picture.height > margin + foot:
        sys.exit(f"{name}: {picture.height} art pixels high, over what a margin of 96 holds")
    canvas.alpha_composite(picture, ((canvas.width - picture.width) // 2, margin + foot - picture.height))
    return canvas, margin


def walker_entry(name: str, character: int, art: str, picture, original) -> dict:
    """The entry of `picture` over the frame `art` while `character` leads, written in the pack's `art/hd/walkers`."""
    canvas, margin = on_figure(picture, original, f"{name} {art}")
    made = PACK / "art" / "hd" / "walkers" / f"{name}-{art}.png"
    made.parent.mkdir(parents=True, exist_ok=True)
    canvas.save(made)
    return {"art": art, "when": f"leader {character}", "file": made.name, "set": f"walker-{name}", "margin": margin,
            "chapters": ["trunks", "androids", "cell"], "source": made}


def own_walker(folder: Path, picture: str):
    """The walkers folder's `field-<picture>.png`, cut to what it holds."""
    from PIL import Image

    source = folder / "variants" / f"field-{picture}.png"
    if not source.is_file():
        sys.exit(f"{source}: not in the walkers folder")
    image = Image.open(source).convert("RGBA")
    return image.crop(image.getbbox())


# The take-offs, flights and landings of the three figures that the HD art has no picture for: a variant names each by the
# key of its pixels (`field-key-<key>`, docs/mods/art.md), or the game shows the console's sprite. Each key: the gesture,
# whether it faces right (the gesture's picture faces left), and the sprite's box in game pixels.
FLIGHT_POSES = {
    "goku": {
        "551a37da1866ea9e": ("takeoff-side", False, (15, 31)),
        "adb63a836a308ddf": ("takeoff-front", False, (19, 29)),
    },
    "gohan": {
        "28f035351cd35921": ("takeoff-side", False, (12, 22)),
        "ca68bcf27e04ae7a": ("takeoff-side", True, (12, 22)),
        "ff5ff61dc529c144": ("takeoff-front", False, (15, 21)),
        "71cb755c9c9c2c36": ("fly-down", False, (19, 19)),
        "6b2ed6ff4f0d4f2b": ("landing-front", False, (15, 23)),
    },
    "piccolo": {
        "ef079291843d99b1": ("takeoff-front", False, (20, 30)),
        "2b96f8c55feec206": ("takeoff-front", False, (20, 30)),
        "9cba6f2560b7502f": ("takeoff-side", False, (18, 31)),
        "b9da81699b1f5684": ("takeoff-side", False, (20, 31)),
        "42ee82bca5290950": ("takeoff-side", True, (18, 31)),
        "c0ab36016c63a335": ("takeoff-side", True, (20, 31)),
        "44abe05ec9df4af1": ("takeoff-back", False, (20, 31)),
        "b99723489c9ed8d5": ("takeoff-back", False, (19, 31)),
        "c1ce0710a5da4a4d": ("fly-up", False, (23, 26)),
        "ded27110c9ae1d07": ("fly-up", False, (23, 26)),
        "6a6ac670cadd10fe": ("fly-down", False, (19, 26)),
        "ee42ddbfe59e6dcc": ("fly-down", False, (19, 26)),
        "93832c101a6456a8": ("fly-side", False, (35, 19)),
        "b4ad8f5febeac389": ("fly-side", False, (35, 16)),
        "94a33935fe615069": ("fly-side", True, (35, 16)),
        "9ddda4706077a947": ("fly-side", True, (35, 19)),
        # Hovering sideways, the cape out, as the map menu offers to land.
        "5eb9d41819879991": ("takeoff-side", True, (26, 32)),
        "f6c095065715e2e3": ("takeoff-side", False, (26, 32)),
        "912620ebff9f0539": ("landing-front", False, (32, 30)),
        "7a132a3d8e0393df": ("landing-back", False, (26, 32)),
    },
}
# The frame of Gohan's numbering that stands for each gesture while the character has no drawing of it.
GESTURES = {"takeoff-front": "001", "takeoff-side": "010", "takeoff-back": "011", "fly-up": "011", "fly-down": "001",
            "fly-side": "000", "landing-front": "001", "landing-back": "009"}
# The frames with HD art that are one of these gestures: the gesture's own drawing wins over the frame's numbered one,
# and a dive (Goku's head-down figure) with none is the front turned.
FIGURE_GESTURES = {"goku": {"005": "fly-side", "007": "fly-down", "008": "fly-up", "011": "takeoff-side"},
                   "gohan": {"004": "fly-up"}, "piccolo": {}}


# The frames the HD art has a picture of its own for as they face the other way, `field-<figure>-<frame>m0`: Gohan's
# are in his numbering already.
MIRRORED_FRAMES = {"goku": ("000", "005", "006", "011")}


def figure_frames(figure: str) -> list[tuple[str, str, bool]]:
    """The frames of `figure`: each with the drawn frame that stands for it and whether that picture is mirrored."""
    frames = FIGURE_FRAMES[figure]
    own = [(number, drawn, False) for number, drawn in frames.items()]
    return own + [(f"{number}m0", frames[number], True) for number in MIRRORED_FRAMES.get(figure, ())]


def pose_box(art: str) -> tuple[int, int]:
    """The box, in art pixels, of the pose a `field-key-` art names."""
    key = art.removeprefix("field-key-")
    width, height = next(poses[key][2] for poses in FLIGHT_POSES.values() if key in poses)
    return width * 4, height * 4


def drawn_gesture(folder: Path | None, name: str, gesture: str):
    """The walkers folder's drawing of `gesture`, cut to what it holds; `None` while it has none."""
    if folder is None or not (folder / "variants" / f"field-{name}-{gesture}.png").is_file():
        return None
    return own_walker(folder, f"{name}-{gesture}")


def stand_in(gesture: str, picture):
    """The stand-in `picture` as `gesture` shows it: a dive is head down."""
    from PIL import Image

    return picture.transpose(Image.Transpose.ROTATE_180) if gesture == "fly-down" else picture


def gesture_picture(folder: Path | None, name: str, gesture: str, frame_picture):
    """`gesture` of `name`: his drawing of it, else his picture of the frame that stands for it (`frame_picture` gives
    the picture of a frame of Gohan's numbering)."""
    own = drawn_gesture(folder, name, gesture)
    return own if own is not None else stand_in(gesture, frame_picture(GESTURES[gesture]))


def frame_gesture(folder: Path | None, name: str, figure: str, number: str, frame_picture, drawn: str):
    """The picture over the frame `number` of `figure`, which the frame `drawn` stands for."""
    gesture = FIGURE_GESTURES[figure].get(number)
    if gesture is None:
        return frame_picture(drawn)
    own = drawn_gesture(folder, name, gesture)
    return own if own is not None else stand_in(gesture, frame_picture(drawn))


def pose_entries(name: str, character: int, figure: str, folder: Path | None, frame_picture) -> list[dict]:
    """The entries of the poses of `figure` with no HD art (`FLIGHT_POSES`), as `character` leads."""
    from PIL import Image, ImageOps

    out = []
    for key, (gesture, mirrored, _) in FLIGHT_POSES[figure].items():
        picture = gesture_picture(folder, name, gesture, frame_picture)
        art = f"field-key-{key}"
        blank = Image.new("RGBA", pose_box(art), (0, 0, 0, 0))
        out.append(walker_entry(name, character, art, ImageOps.mirror(picture) if mirrored else picture, blank))
    return out


def drawn_walkers(folder: Path, store: Path) -> list[dict]:
    """The entries of the walking figures of `DRAWN_WALKERS`, from the walkers folder."""
    from PIL import Image, ImageOps

    out = []
    for name, (character, figure) in DRAWN_WALKERS.items():
        def numbered(drawn, name=name):
            return own_walker(folder, f"{name}-{drawn}")

        for number, drawn, mirrored in figure_frames(figure):
            art = number if number.startswith("field-") else f"field-{figure}-{number}"
            original = store / "class3" / f"{art}.png"
            if not original.is_file():
                print(f"note: no {art} in the art store: {name} keeps the game's figure there", file=sys.stderr)
                continue
            picture = frame_gesture(folder, name, figure, number.removesuffix("m0") if mirrored else number, numbered,
                                    drawn)
            if mirrored:
                picture = ImageOps.mirror(picture)
            out.append(walker_entry(name, character, art, picture, Image.open(original).convert("RGBA")))
        out += pose_entries(name, character, figure, folder, numbered)
    return out


def walkers(androids_folder: Path, store: Path, own: Path | None = None) -> list[dict]:
    """The entries of the walking figures of `WALKERS`, their pictures made in the pack's `art/hd/walkers`: each on the
    foot line and in the middle of its frame's box, which a margin grows where the picture is larger."""
    from PIL import Image, ImageOps

    out = []
    originals = store / "class3"
    for (name, character), views in WALKERS.items():
        pictures = {}
        for view, art in views.items():
            drawn = androids_folder / "variants" / f"{art}.png"
            source = drawn if drawn.is_file() else originals / f"{art}.png"
            if not source.is_file():
                print(f"note: no {art}: {name} has no walking figure", file=sys.stderr)
                break
            picture = Image.open(source).convert("RGBA")
            if name == "tien" and source != drawn:
                picture = tidy(picture, STORE_REMAINS.get(art, ()))
            if art == "field-tien-chiaotzu-000":
                picture = picture.crop((picture.width // 2, 0, picture.width, picture.height))
            pictures[view] = picture.crop(picture.getbbox())
        else:
            def numbered(frame, name=name, views=WALK_VIEWS[name], pictures=pictures):
                view, mirrored = views[frame]
                extra = WALK_EXTRAS[name].get(frame) if own is not None else None
                if extra is not None:
                    return own_walker(own, f"{name}-{extra}")
                return ImageOps.mirror(pictures[view]) if mirrored else pictures[view]

            for frame in WALK_VIEWS[name]:
                art = f"{WALK_BASE}-{frame}"
                if not (originals / f"{art}.png").is_file():
                    print(f"note: no {art} in {originals}: no walking figures", file=sys.stderr)
                    return []
                figure = frame_gesture(own, name, "gohan", frame, numbered, frame)
                original = Image.open(originals / f"{art}.png").convert("RGBA")
                out.append(walker_entry(name, character, art, figure, original))
            out += pose_entries(name, character, "gohan", own, numbered)
    return out


def with_cell(index: list[dict], own: list[dict], folder: Path) -> list[dict]:
    """`index` with the entries of the cell folder. The failed prototype is drawn as the Proto Android; an entry of
    `index` for a pose and condition the folder draws itself leaves the chapter."""
    drawn = {(entry["art"], entry["when"]) for entry in own}
    out = []
    for entry in index:
        if (entry["art"], entry["when"]) in drawn and "cell" in entry["chapters"]:
            entry = dict(entry, chapters=[c for c in entry["chapters"] if c != "cell"])
        if entry["chapters"]:
            out.append(entry)
        if entry["when"] == "unit 123":
            out.append(dict(entry, when="unit 130", chapters=["cell"]))
    for unit, name in CELL_CLOSEUPS.items():
        if ("closeup", f"unit {unit}") in drawn:
            continue
        # The close-up the folder delivers, with the face at the middle of the plane; else the figure's picture.
        source = folder / "variants" / f"closeup-u{unit}.png"
        if not source.is_file():
            source = next(entry["source"] for entry in own if entry["source"].name == name)
        out.append({"art": "closeup", "when": f"unit {unit}", "file": f"closeup-u{unit}.png", "set": "closeups",
                    "margin": 0, "chapters": ["cell"], "source": source})
    return out + own


def wearers(index: list[dict]) -> list[dict]:
    """`index` with, for each unit of `WEARS`, the pictures of the unit it wears, in "Perfect Cell"."""
    out = list(index)
    for unit, worn in WEARS.items():
        found = [entry for entry in index if entry["when"] == f"unit {worn}"]
        if not found:
            print(f"note: no pictures of unit {worn}: unit {unit} has none", file=sys.stderr)
        for entry in found:
            entry = dict(entry, when=f"unit {unit}", chapters=["cell"])
            if entry["art"] == "closeup":
                entry.update(file=f"closeup-u{unit}.png")
            out.append(entry)
    return out


# The Super Saiyan Vegeta (unit 75, the card's; 131 and 141 wear him in "Perfect Cell") looks like the Super Vegeta
# (unit 132) in every pose of Vegeta's sets he has no picture of: the beams' close-ups and back views (numbered from
# 800), the frames of the Final Buster (the power-up, the flight, the face) and the black-haired Vegeta's battle poses.
# Their pixels are the black-haired Vegeta's, so without a picture of their own the HD art shows him with black hair, and
# the poses a fade's stripes or a cut are looked for among are the unit's own: without the battle poses facing the enemy,
# the stripes of his flash were drawn as a piece of a close-up.
SSJ_VEGETAS = (75, 131, 141)


def super_saiyan_beams(index: list[dict]) -> list[dict]:
    """`index` with the Super Vegeta's picture for each pose a unit of `SSJ_VEGETAS` has none of, in the chapters the
    unit has pictures in ("Perfect Cell" when it has none)."""
    drawn = {(entry["art"], entry["when"]) for entry in index}
    chapters = {unit: sorted({c for entry in index if entry["when"] == f"unit {unit}" for c in entry["chapters"]})
                for unit in SSJ_VEGETAS}
    out = list(index)
    for entry in index:
        if entry["when"] != "unit 132" or entry["art"] == "closeup":
            continue
        for unit in SSJ_VEGETAS:
            if (entry["art"], f"unit {unit}") not in drawn:
                out.append(dict(entry, when=f"unit {unit}", chapters=chapters[unit] or ["cell"]))
    return out


def cell2(source: Path, store: Path) -> str:
    """Places the pictures of the second slice of "Perfect Cell" that are no pose variants."""
    files = {"faces": [source / "faces" / f"{n}.png" for n in CELL2_FACES],
             "stills": sorted((source / "stills").glob("*.png")),
             "props": sorted((source / "props").glob("*.png")),
             "battle": sorted((source / "battle").glob("*.webp"))}
    for folder, found in files.items():
        for file in found:
            copy(file, f"art/hd/{folder}/{file.name}")
    name, box = FRIEZA_FACE
    figure = next((p for p in (store / kind / f"{name}.png" for kind in ("class2", "class3")) if p.is_file()), None)
    if figure is None:
        print(f"note: no {name} in {store}: no face for unit 134", file=sys.stderr)
    else:
        framed(figure, box, "art/hd/faces/frieza.png")
    return ", ".join(f"{len(found)} {kind}" for kind, found in files.items())


def variants(folder: Path, chapters: list[str]) -> list[dict]:
    """The index of `folder/variants`, each entry with its `chapters` (the given ones when it names none)."""
    index = folder / "variants" / "index.json"
    if not index.is_file():
        return []
    entries = json.loads(index.read_text(encoding="utf-8"))
    for entry in entries:
        entry.setdefault("chapters", chapters)
        entry["source"] = folder / "variants" / Path(entry["file"]).name
    return entries


# Drawings that show the figure from the wrong side, by the name of their file: the first Cell faces the viewer in
# these poses (Frieza's third form's 904 to 906) and is drawn from behind. They are left out, so that the pack's
# stand-ins, which face the right way, draw the poses. Take a name out when its picture is drawn again.
WRONG_VIEW = frozenset(f"battle-frieza3-{n}-u126.png" for n in (904, 905, 906))


def right_view(index: list[dict]) -> list[dict]:
    """`index` without the entries of the pictures of `WRONG_VIEW`, whichever unit wears them."""
    return [entry for entry in index if entry["source"].name not in WRONG_VIEW]


def check_margins(index: list[dict], store: Path) -> None:
    """Ends with a message when an entry's `margin` (art pixels, 0 when absent) is not one the pack takes, or its picture
    is not the object's box (its picture in the art store) grown by it. An object the store lacks is not measured."""
    wrong = []
    for entry in index:
        margin = entry.setdefault("margin", 0)
        if not isinstance(margin, int) or not 0 <= margin <= 96 or margin % 4:
            wrong.append(f"{entry['file']}: margin {margin} is not a multiple of 4 up to 96")
            continue
        found = (store / kind / f"{entry['art']}.png" for kind in ("class2", "class3"))
        original = next((path for path in found if path.is_file()), None)
        keyed = entry["art"].startswith("field-key-")
        if not keyed and (original is None or entry["art"] == "closeup"):
            if margin:
                print(f"note: {entry['file']}: no original to measure its margin against", file=sys.stderr)
            continue
        from PIL import Image

        box = pose_box(entry["art"]) if keyed else Image.open(original).size
        wanted = (box[0] + 2 * margin, box[1] + 2 * margin)
        size = Image.open(entry["source"]).size
        if size != wanted:
            wrong.append(f"{entry['file']}: {size} for a box of {box} and a margin of {margin} ({wanted})")
    if wrong:
        sys.exit("\n".join(wrong))


def targets(index: list[dict]) -> None:
    """Gives each entry its `target` in the pack. Both folders' pictures go into one: a picture whose name another picture
    has already taken (the two chapters redraw the same field figures) gets its set in its name."""
    taken = {}
    for entry in index:
        name = Path(Path(entry["file"]).name)
        target = f"art/hd/variants/{name}"
        if taken.setdefault(target, entry["source"].read_bytes()) != entry["source"].read_bytes():
            target = f"art/hd/variants/{name.stem}-{entry['set']}{name.suffix}"
        entry["target"] = target


def townsfolk(index: list[dict]) -> list[dict]:
    """The civilians' pictures (records 16 and 17 of map 9's sprites) are for both chapters: the Trunks chapter has a town too, and
    its Mecha Frieza and King Cold are props of the map, so their field pictures of those records are left out."""
    civilians = {entry["art"] for entry in index if entry["set"] == "civilians"}
    out = []
    for entry in index:
        if entry["set"] == "civilians":
            # Record 18 is Bulma's on the Trunks wasteland (`BULMA`): her picture is the manifest's own entry.
            entry["chapters"] = ["androids"] if entry["art"] == BULMA_FRAME else ["trunks", "androids"]
        elif entry["art"] in civilians and "trunks" in entry["chapters"]:
            continue
        out.append(entry)
    return out


def perfect_cell(index: list[dict]) -> list[dict]:
    """"Perfect Cell" has the figures of "The Androids", and its Android 16 in the party (unit 125) is drawn as that
    chapter's enemy Sixteen (unit 120)."""
    out = []
    for entry in index:
        if "androids" in entry["chapters"]:
            entry["chapters"] = [*entry["chapters"], "cell"]
        out.append(entry)
        if entry["when"] == "unit 120":
            out.append(dict(entry, when="unit 125", chapters=["cell"]))
    return out


def trunks_forms(index: list[dict], base_art: Path | None) -> list[dict]:
    """`index` with the art folder's pictures of Trunks in the party given to his Super Saiyan (unit 145), and his base
    form (unit 105) drawn from the base folder's set, or, for a pose it lacks, from the Super Saiyan's picture."""
    out, ssj = [], []
    for entry in index:
        if entry["when"] == f"unit {TRUNKS}":
            entry = dict(entry, when=f"unit {SUPER_TRUNKS}", chapters=["trunks", "androids"])
            if entry["art"] == "closeup":
                entry["file"] = f"closeup-u{SUPER_TRUNKS}.png"
            ssj.append(entry)
        out.append(entry)
    base = []
    if base_art is not None and (base_art / "variants" / "index.json").is_file():
        base = [entry for entry in variants(base_art, ["trunks", "androids"]) if entry["when"] == f"unit {TRUNKS}"]
    else:
        print(f"note: no base Trunks folder ({base_art}): unit {TRUNKS} wears the Super Saiyan's pictures", file=sys.stderr)
    drawn = {entry["art"] for entry in base}
    for entry in base:
        entry["chapters"] = ["trunks", "androids"]
    lent = [entry for entry in ssj if entry["art"] not in drawn]
    for entry in lent:
        name = f"closeup-u{TRUNKS}.png" if entry["art"] == "closeup" else entry["file"]
        base.append(dict(entry, when=f"unit {TRUNKS}", set="trunks-base-party", file=name))
    if lent:
        print(f"note: unit {TRUNKS} has the Super Saiyan's picture for {len(lent)} of {len(ssj)} poses "
              f"({len(ssj) - len(lent)} of its own)", file=sys.stderr)
    return out + base


def main(art: Path, android_art: Path | None = None, cell_art: Path | None = None,
         cell2_art: Path | None = None, base_art: Path | None = None, walkers_art: Path | None = None) -> None:
    index = trunks_forms(variants(art, ["trunks"]), base_art)
    if android_art is not None:
        index += variants(android_art, ["androids"])
    index = perfect_cell(townsfolk(index))
    if cell_art is not None:
        own = variants(cell_art, ["cell"])
        data = Path(os.environ.get("SSD_DATA_DIR") or Path(os.environ.get("LOCALAPPDATA", ".")) / "dbz-ssd-recompiled")
        small_figures(own, data / "hd")
        index = with_cell(index, own, cell_art)
    if cell2_art is not None:
        index += variants(cell2_art, ["cell"])
        index = super_saiyan_beams(wearers(index))
    data = Path(os.environ.get("SSD_DATA_DIR") or Path(os.environ.get("LOCALAPPDATA", ".")) / "dbz-ssd-recompiled")
    if android_art is not None:
        index += walkers(android_art, data / "hd", walkers_art)
    if walkers_art is not None:
        index += drawn_walkers(walkers_art, data / "hd")
    index = right_view(index)
    check_margins(index, data / "hd")
    targets(index)
    blocks = []
    shown = None
    for entry in sorted(index, key=lambda e: (e["set"], e["art"])):
        target = entry["target"]
        copy(entry["source"], target)
        if entry["set"] != shown:
            shown = entry["set"]
            blocks.append(f"# {shown}\n")
        blocks.append(
            f'[[pose_variant]]\nart = "{entry["art"]}"\nwhen = "{entry["when"]}"\nfile = "{target}"\n'
            f'margin = {entry["margin"]}\nchapters = {json.dumps(entry["chapters"])}\n'
        )
    for face in [*range(150, 156), 159]:
        copy(art / "faces" / f"{face}.png", f"art/hd/faces/{face}.png")
    for number, name in OBJECTS.items():
        copy(art / "objects" / f"{number}.png", f"art/hd/objects/{name}.png")
    props = sorted((art / "props").glob("*.png"))
    for prop in props:
        copy(prop, f"art/hd/props/{prop.name}")
    scale_props()
    bulma_figure(data / "hd" / "class3")

    manifest = PACK / "pack.toml"
    text = manifest.read_text(encoding="utf-8")
    block = BEGIN + "\n".join(blocks) + END
    if BEGIN in text:
        head, rest = text.split(BEGIN, 1)
        text = head + block + rest.split(END, 1)[1]
    else:
        text = text.rstrip("\n") + "\n\n" + block
    manifest.write_text(text, encoding="utf-8", newline="\n")
    print(f"{len(index)} pose variants, 7 faces, {len(OBJECTS)} object pictures, {len(props)} props into {PACK}")
    if android_art is not None:
        print(f"Androids: {androids(android_art)}")
    if cell_art is not None:
        print(f"Perfect Cell: {cell(cell_art)}")
    if cell2_art is not None:
        print(f"Perfect Cell, slice 2: {cell2(cell2_art, data / 'hd')}")


if __name__ == "__main__":
    if len(sys.argv) not in range(2, 8):
        sys.exit(__doc__)
    main(*map(Path, sys.argv[1:]))
