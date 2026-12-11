#!/usr/bin/env python3
"""Builds the places of the second part of "Perfect Cell": the Room's entrance (99) and its white void (100), the two
island fields (101, 102), the rocky coast (103), and the chapter's own Lookout (104) and Kame House (105).

    python tools/mods/cell-place-maps.py [--pack examples/story-trunks] [--render DIR] [--only 99,...] [--art QUALITY]
                                         [--textures DIR]

First each map's field set is made (`tiles/<set>/`: the tables are tracked, the pictures are not) from the textures and
props of the chapter's art folder and from the pictures of the sets of "The Androids" (the island, the Lookout, the
canyon's rocks), then the map itself from the design below, and with `--art` its HD tiles. The two copies of "The
Androids" places keep their ground and add what the chapter needs: the Room's door and Mr. Popo on the Lookout, Master
Roshi and the closed house on the island. Popo and Roshi are part of the picture: the chapter has no free figure for
them. The look that a set alone does not give (the haze of the void, the cliffs) is `cell_skin.py`'s.
"""

import importlib.util
import json
import sys
import tomllib
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter
from scipy import ndimage as ndi

import cell_skin
import textures as texture_folders

HERE = Path(__file__).resolve().parent
HD = 64
ART_FOLDER = Path("D:/dbz-build/story-art-cell2")
TEXTURES = "D:/dbz-build/story-art-androids/textures,D:/dbz-build/story-art-cell2/textures"


def load(name: str, file: str):
    spec = importlib.util.spec_from_file_location(name, HERE / file)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


m8 = load("m2t8", "androids-m2t8-maps.py")
town = load("cell_town_art", "cell-town-art.py")
l2m = m8.l2m

FILES = {99: "cell-room.tmj", 100: "cell-void.tmj", 101: "cell-islands-west.tmj", 102: "cell-islands-east.tmj",
         103: "cell-coast.tmj", 104: "cell-lookout.tmj", 105: "cell-kame-house.tmj"}
SETS = {99: "roomin", 100: "roomout", 101: "isles", 102: "isles2", 103: "coast", 104: "lookoutc", 105: "kamec"}


# ---------------------------------------------------------------------------------------------------------- field sets

def texture_crop(textures: Path, file: str, source: int, size, at=(0, 0)) -> Image.Image:
    """A piece of a texture resized to `source` pixels a side."""
    img = Image.open(textures / file).convert("RGB").resize((source, source), Image.LANCZOS)
    return img.crop((at[0], at[1], at[0] + size[0], at[1] + size[1]))


def make_rows(pictures: list) -> list:
    """Four palette rows of 15 colours for pictures at 1x: their 8 x 8 quarters in four groups by mean colour."""
    quarters = []
    for picture in pictures:
        a = np.asarray(picture.convert("RGB"), np.float32)
        a = a[:a.shape[0] // 8 * 8, :a.shape[1] // 8 * 8]
        quarters += list(a.reshape(a.shape[0] // 8, 8, a.shape[1] // 8, 8, 3).swapaxes(1, 2).reshape(-1, 64, 3))
    q = np.array(quarters)
    means = q.mean(1)
    order = np.argsort(means @ np.array([0.5, 0.1, -0.5]))
    centres = means[order[[len(order) * k // 8 for k in (1, 3, 5, 7)]]]
    for _ in range(12):
        group = ((means[:, None] - centres[None]) ** 2).sum(2).argmin(1)
        centres = np.array([means[group == k].mean(0) if (group == k).any() else centres[k] for k in range(4)])
    rows = []
    for k in range(4):
        pixels = q[group == k].reshape(-1, 3) if (group == k).any() else q.reshape(-1, 3)
        strip = Image.fromarray(pixels.astype(np.uint8)[None])
        pal = strip.quantize(15, method=Image.MEDIANCUT).getpalette()[:45]
        colours = [tuple(pal[i:i + 3]) for i in range(0, len(pal), 3)]
        words = [(r >> 3) | (g >> 3) << 5 | (b >> 3) << 10 for r, g, b in colours]
        rows.append([0] + (words + [words[-1]] * 15)[:15])
    return rows


def rows_rgb(rows: list) -> list:
    return [np.array([((c & 31) << 3 | (c & 31) >> 2, (c >> 5 & 31) << 3 | (c >> 5 & 31) >> 2,
                       (c >> 10 & 31) << 3 | (c >> 10 & 31) >> 2) for c in r], float) for r in rows]


class FieldSet:
    """The stamps of one map's set, collected and then written."""

    def __init__(self, pack: Path, name: str):
        self.pack, self.name = pack, name
        self.folder = pack / "tiles" / name
        self.folder.mkdir(parents=True, exist_ok=True)
        self.stamps = []  # (name, hd picture, overlay or None, cols, rows, wall cells)
        self.classes, self.props, self.table = {}, {}, {}

    def ground(self, name, picture: Image.Image, wall=False):
        cols, rows = picture.width // HD, picture.height // HD
        walls = {(x, y) for x in range(cols) for y in range(rows)} if wall else set()
        self.stamps.append((name, picture.convert("RGB"), None, cols, rows, walls))

    def prop(self, name, element: Image.Image, cols, rows, under: Image.Image, walls=None, box=None, ground=None,
             shadow=True):
        """`element` standing on `under`; its walls are the cells it covers, unless given."""
        if shadow:
            overlay = town.on_canvas(element, cols, rows, box)
        else:
            x, y, w, h = box or (0, 0, cols, rows)
            overlay = Image.new("RGBA", (cols * HD, rows * HD))
            overlay.alpha_composite(element.resize((w * HD, h * HD), Image.LANCZOS), (x * HD, y * HD))
        hd = Image.new("RGBA", overlay.size)
        for y in range(0, hd.height, under.height):
            for x in range(0, hd.width, under.width):
                hd.paste(under, (x, y))
        hd.alpha_composite(overlay)
        if walls is None:
            alpha = np.asarray(overlay.getchannel("A"))
            walls = {(x, y) for x in range(cols) for y in range(rows)
                     if (alpha[y * HD:(y + 1) * HD, x * HD:(x + 1) * HD] > 204).mean() >= 0.4}
        self.stamps.append((name, hd.convert("RGB"), overlay, cols, rows, set(walls)))
        self.props[name] = {"mode": "key", **({"ground": ground} if ground else {})}

    def building(self, name, element, cols, rows, under, walls, doorway):
        """A prop with a way in: `<name>_solid` is the same with its doorway shut, which tells the doorway."""
        self.prop(f"{name}_solid", element, cols, rows, under, walls=walls)
        self.prop(name, element, cols, rows, under, walls=walls - doorway)
        self.props.pop(f"{name}_solid")

    def write(self, palette_file=None, inherit=None, extra=None):
        """Writes the set. `inherit` is a set of "The Androids" whose stamps and palette this one keeps."""
        if inherit:
            palette_file = f"tiles/{inherit}/{inherit}.pal.toml"
            rows = tomllib.loads((self.pack / palette_file).read_text(encoding="utf-8"))["rows"]
        else:
            rows = make_rows([hd.resize((hd.width // 4, hd.height // 4), Image.LANCZOS) for _, hd, *_ in self.stamps])
            palette_file = f"tiles/{self.name}/{self.name}.pal.toml"
            text = "# Palette rows 2 to 5, BGR15 (tools/mods/cell-place-maps.py writes this file).\nrows = [\n"
            text += "".join(f"    {json.dumps(r)},\n" for r in rows) + "]\n"
            (self.pack / palette_file).write_text(text, encoding="utf-8", newline="\n")
        colours = rows_rgb(rows)
        if inherit:
            body = (self.pack / "tiles" / inherit / f"{inherit}.toml").read_text(encoding="utf-8").rstrip()
        else:
            body = f'palette = "{palette_file}"'
        entries = []
        for name, hd, overlay, cols, nrows, walls in self.stamps:
            one, picked = town.quantise(hd, colours)
            hd.save(self.folder / f"{name}.hd.png")
            one.save(self.folder / f"{name}.png")
            if overlay is not None:
                overlay.save(self.folder / f"{name}.ov.png")
            entries.append(f'\n[[stamp]]\nname = "{name}"\npicture = "tiles/{self.name}/{name}.png"\n'
                           f'hd = "tiles/{self.name}/{name}.hd.png"\nrow = {json.dumps(picked)}\n'
                           f'walk = {json.dumps(town.walk_rows(cols, nrows, walls))}\nground = "plain"\n')
        head = "# The set of one place of \"Perfect Cell\" (tools/mods/cell-place-maps.py writes this file).\n"
        (self.folder / f"{self.name}.toml").write_text(head + body + "\n" + "".join(entries), encoding="utf-8",
                                                       newline="\n")
        if inherit:
            source = self.pack / "tiles" / inherit
            table = json.loads((source / "ground.json").read_text(encoding="utf-8"))
            for overlay in source.glob("*.ov.png"):
                (self.folder / overlay.name).write_bytes(overlay.read_bytes())
            table["props"].update(self.props)
            table["classes"].update(self.classes)
        else:
            table = {"classes": self.classes, "props": self.props}
        table.update(extra or {})
        (self.folder / "ground.json").write_text(json.dumps(table, indent=1) + "\n", encoding="utf-8", newline="\n")


def art_prop(name: str) -> Image.Image:
    return Image.open(ART_FOLDER / "props" / f"{name}.png").convert("RGBA")


def rounded(picture: Image.Image, radius=18) -> Image.Image:
    """A piece cut out of a painted room, its corners rounded."""
    out = picture.convert("RGBA")
    mask = Image.new("L", out.size)
    ImageDraw.Draw(mask).rounded_rectangle((1, 1, out.width - 2, out.height - 2), radius, fill=255)
    out.putalpha(mask)
    return out


def popo(pack: Path) -> Image.Image:
    """Mr. Popo as a small standing figure: the head of his portrait on a body of our own."""
    face = Image.open(pack / "art/hd/faces/180.png").convert("RGB")
    face = face.resize((128, 128), Image.LANCZOS)
    a = np.asarray(face).astype(float)
    yellow = (a[..., 0] > 200) & (a[..., 1] > 170) & (a[..., 2] < 120)
    labels, _ = ndi.label(yellow)
    outside = np.unique(np.concatenate([labels[0], labels[:, 0], labels[:, -1]]))
    alpha = np.where(np.isin(labels, outside[outside > 0]), 0, 255).astype(np.uint8)
    alpha[96:] = 0  # the shoulders of the portrait: the body below is drawn
    head = face.convert("RGBA")
    head.putalpha(Image.fromarray(alpha))
    head = head.crop((16, 0, 112, 98))
    img = Image.new("RGBA", (96, 156))
    d = ImageDraw.Draw(img)
    ink, black = (26, 20, 36, 255), (24, 22, 40, 255)
    for x in (22, 52):
        d.ellipse((x - 3, 138, x + 26, 154), fill=(122, 72, 40, 255), outline=ink, width=3)
    d.polygon([(24, 112), (72, 112), (78, 144), (52, 146), (48, 132), (44, 146), (18, 144)], fill=(244, 242, 236, 255),
              outline=ink)
    d.rounded_rectangle((22, 78, 74, 118), 14, fill=black, outline=ink, width=3)
    for side in ((22, 82, 40, 116), (56, 82, 74, 116)):
        d.rounded_rectangle(side, 6, fill=(164, 34, 66, 255), outline=(232, 186, 60, 255), width=3)
    for x in (10, 70):
        d.ellipse((x, 88, x + 16, 116), fill=black, outline=ink, width=2)
    d.rectangle((22, 112, 74, 120), fill=(232, 186, 60, 255), outline=ink, width=2)
    img.alpha_composite(head, (0, 0))
    return img


def figure(element: Image.Image, height=104) -> Image.Image:
    """A standing figure of the picture at the size of the walking ones, on 2 x 2 cells with a shadow."""
    element = element.resize((round(element.width * height / element.height), height), Image.LANCZOS)
    out = Image.new("RGBA", (2 * HD, 2 * HD))
    shadow = Image.new("RGBA", out.size)
    ImageDraw.Draw(shadow).ellipse((34, 110, 94, 126), fill=(20, 16, 40, 90))
    out.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(3)))
    out.alpha_composite(element, ((out.width - element.width) // 2, out.height - 8 - height))
    return out


def room_wall(width_cells: int, textures: Path, arch=False) -> Image.Image:
    """The back wall of the entrance, three cells high: plaster, a cornice, a plinth; `arch` is the way into the void."""
    w, h = width_cells * HD, 3 * HD
    img = texture_crop(textures, "X-room-void.png", 512, (w, h), (40, 40)).convert("RGBA")
    shade = Image.new("RGBA", img.size, (176, 158, 130, 90))
    img.alpha_composite(shade)
    d = ImageDraw.Draw(img)
    ink, trim = (126, 112, 98, 255), (228, 214, 186, 255)
    d.rectangle((0, 0, w, 18), fill=trim, outline=ink, width=3)
    d.rectangle((0, h - 26, w, h - 1), fill=(206, 192, 168, 255), outline=ink, width=3)
    if arch:
        d.rounded_rectangle((8, 20, w - 8, h + 40), 56, fill=(255, 255, 255, 255), outline=ink, width=7)
        d.rounded_rectangle((22, 36, w - 22, h + 40), 44, fill=(226, 240, 255, 255))
        d.rounded_rectangle((34, 52, w - 34, h + 40), 34, fill=(255, 255, 255, 255))
    else:
        d.rounded_rectangle((w // 2 - 12, 40, w // 2 + 12, h - 44), 8, outline=ink, width=3, fill=trim)
        d.rectangle((w // 2 - 20, 34, w // 2 + 20, 50), fill=trim, outline=ink, width=3)
        d.rectangle((w // 2 - 20, h - 52, w // 2 + 20, h - 28), fill=trim, outline=ink, width=3)
    return img.convert("RGB")


def room_trim(textures: Path) -> Image.Image:
    img = texture_crop(textures, "X-room-void.png", 512, (HD, HD), (200, 200)).convert("RGBA")
    img.alpha_composite(Image.new("RGBA", img.size, (160, 138, 108, 140)))
    ImageDraw.Draw(img).rectangle((6, 6, HD - 7, HD - 7), outline=(126, 112, 98, 255), width=4)
    return img.convert("RGB")


def haze(textures: Path, at, size, tint, amount) -> Image.Image:
    img = texture_crop(textures, "X-room-void.png", 768, size, at).convert("RGB")
    return Image.blend(img, Image.new("RGB", size, tint), amount)


def sea_rocks(s: FieldSet, overlay, sea: Image.Image) -> None:
    for name in ("searock", "searock_b"):
        # a group of rocks: the island set's own sea rock reads as a tied sack
        rocks = overlay("wild", "boulders")
        if name.endswith("_b"):
            rocks = rocks.transpose(Image.FLIP_LEFT_RIGHT)
        s.prop(name, rocks, 2, 2, sea, walls={(0, 0), (1, 0), (0, 1), (1, 1)}, ground="sea", shadow=False)


def build_set(mid: int, pack: Path, textures: Path) -> None:
    s = FieldSet(pack, SETS[mid])
    if mid == 99:
        floor = texture_crop(textures, "X-room-floor.png", 768, (128, 128))
        s.ground("floor0", floor)
        s.ground("floor_s", floor.crop((0, 0, HD, HD)))
        outside = Image.new("RGB", (128, 128), (232, 238, 250))
        s.ground("void", outside, wall=True)
        s.ground("void_s", outside.crop((0, 0, HD, HD)), wall=True)
        s.ground("room_wall", room_wall(2, textures), wall=True)
        s.ground("room_trim", room_trim(textures), wall=True)
        # The way into the void: its lower row is walked into.
        s.stamps.append(("vault_door", room_wall(2, textures, arch=True), None, 2, 3, {(0, 0), (1, 0), (0, 1), (1, 1)}))
        clinic = Image.open(pack / "tiles/room_clinic/room.hd.png").convert("RGB")
        house = Image.open(pack / "tiles/room_goku/room.hd.png").convert("RGB")
        capsule = Image.open(pack / "tiles/room_capsule/room.hd.png").convert("RGB")
        store = Image.open(pack / "tiles/room_store/room.hd.png").convert("RGB")
        s.prop("bed", rounded(clinic.crop((108, 198, 230, 432))), 2, 4, floor)
        s.prop("larder_shelf", rounded(house.crop((600, 56, 742, 224)), 10), 2, 3, floor)
        s.prop("larder_box", rounded(capsule.crop((730, 84, 840, 268)), 30), 2, 3, floor)
        s.prop("larder_sacks", rounded(store.crop((846, 70, 988, 250)), 14), 2, 3, floor)
        glass = art_prop("room-building").crop((0, 0, 88, 160))
        glass = glass.crop(glass.getchannel("A").getbbox())
        s.prop("hourglass", glass, 2, 4, floor)
        mat = Image.new("RGBA", (128, 128))
        d = ImageDraw.Draw(mat)
        d.rounded_rectangle((8, 6, 120, 58), 8, fill=(190, 72, 66, 255), outline=(98, 40, 44, 255), width=4)
        d.rounded_rectangle((18, 16, 110, 48), 5, outline=(244, 210, 150, 255), width=3)
        s.prop("lab_exit_w", mat, 2, 2, floor, walls=set(), shadow=False)
        s.prop("larder_table", rounded(house.crop((238, 474, 390, 618)), 70), 2, 2, floor)
        s.classes = {
            "floor": {"stamps": ["floor0", "floor_s"], "file": "X-room-floor.png", "wrap": True, "period": 12},
            # The walls are in no class: they are laid as they are, over the ground.
            "void": {"stamps": ["void", "void_s"], "file": "X-room-void.png", "scale": 0.5, "period": 8,
                     "contrast": 0.3},
        }
        s.write(extra={"blend": {"sigma": 2, "noise": 0.0, "sharp": 40}})
    elif mid == 100:
        ground = texture_crop(textures, "X-room-void.png", 768, (128, 128))
        s.ground("ground0", ground)
        s.ground("ground1", texture_crop(textures, "X-room-void.png", 768, (128, 128), (300, 220)))
        s.ground("ground_s", ground.crop((0, 0, HD, HD)))
        s.ground("void", haze(textures, (100, 300), (128, 128), (214, 228, 252), 0.6), wall=True)
        s.ground("void_s", haze(textures, (400, 90), (HD, HD), (214, 228, 252), 0.6), wall=True)
        building = art_prop("room-building")
        building = building.crop(building.getchannel("A").getbbox())
        body = {(x, y) for x in range(12) for y in range(2, 6)}
        s.building("lab_house", building, 12, 6, ground, body, {(5, 5), (6, 5)})
        s.classes = {
            "ground": {"stamps": ["ground0", "ground1", "ground_s"], "file": "X-room-void.png", "scale": 0.6,
                       "period": 10},
            "void": {"stamps": ["void", "void_s"], "file": "X-room-void.png", "scale": 0.6, "period": 10},
        }
        s.write()
    elif mid in (101, 102, 103):
        island = pack / "tiles" / "island"
        sea = Image.open(island / "sea0.hd.png").convert("RGB")
        s.ground("sea0", sea, wall=True)
        s.ground("sea1", Image.open(island / "sea1.hd.png").convert("RGB").crop((0, 0, HD, HD)), wall=True)
        s.classes["sea"] = {"stamps": ["sea0", "sea1"], "tex": ["sea0"], "period": 6}

        def overlay(folder, name):
            img = Image.open(pack / "tiles" / folder / f"{name}.ov.png").convert("RGBA")
            if folder == "wild":  # the canyon's yellow rocks, grey-brown by the sea
                a = np.asarray(img).astype(float)
                grey = a[..., :3] @ np.array([0.3, 0.55, 0.15])
                a[..., :3] = a[..., :3] * 0.2 + grey[..., None] * np.array([0.78, 0.70, 0.63])
                img = Image.fromarray(np.clip(a, 0, 255).astype(np.uint8), "RGBA")
            return img.crop(img.getchannel("A").getbbox())

        if mid == 103:
            rock = texture_crop(textures, "X-coast-rock.png", 512, (128, 128))
            light = Image.blend(rock, Image.new("RGB", rock.size, (190, 170, 140)), 0.5)
            dark = Image.blend(rock, Image.new("RGB", rock.size, (40, 32, 36)), 0.45)
            s.ground("ground0", rock)
            s.ground("ground_s", rock.crop((0, 0, HD, HD)))
            s.ground("cliff_a", light, wall=True)
            s.ground("cliff_b", light.crop((0, 0, HD, HD)), wall=True)
            s.ground("rock_low", dark.crop((0, 0, HD, HD)), wall=True)
            s.classes["ground"] = {"stamps": ["ground0", "ground_s"], "file": "X-coast-rock.png", "scale": 0.5,
                                   "period": 8}
            s.classes["cliff"] = {"stamps": ["cliff_a", "cliff_b", "rock_low"], "file": "X-coast-rock.png",
                                  "scale": 0.5, "period": 8}
            for name, source, cols, rows in (("boulders", "boulders", 4, 4), ("spire", "spire", 3, 5),
                                             ("mesa", "mesa", 5, 5), ("dead_tree", "dead_tree", 3, 4)):
                s.prop(name, overlay("wild", source), cols, rows, rock)
                # the same on a cliff's top, where no cell of it is walked
                every = {(x, y) for x in range(cols) for y in range(rows)}
                s.prop(f"{name}_up", overlay("wild", source), cols, rows, light, walls=every, ground="cliff")
            sea_rocks(s, overlay, sea)
        else:
            sand = texture_crop(textures, "X-island-sand.png", 512, (128, 128))
            grass = texture_crop(textures, "X-island-grass.png", 512, (128, 128))
            s.ground("sand0", sand)
            s.ground("sand_s", sand.crop((0, 0, HD, HD)))
            s.ground("grass0", grass)
            s.ground("grass_s", grass.crop((0, 0, HD, HD)))
            s.classes["sand"] = {"stamps": ["sand0", "sand_s"], "file": "X-island-sand.png", "scale": 0.5, "period": 8}
            s.classes["grass"] = {"stamps": ["grass0", "grass_s"], "file": "X-island-grass.png", "scale": 0.4,
                                  "period": 8}
            s.prop("palm", overlay("island", "palm"), 3, 4, grass)
            s.prop("palms", overlay("island", "palms"), 4, 4, grass)
            s.prop("tree", overlay("country", "tree"), 3, 3, grass)
            s.prop("boulders", overlay("wild", "boulders"), 3, 4, sand)
            s.prop("tuft", overlay("island", "tuft"), 2, 2, sand, walls=set())
            s.prop("shells", overlay("island", "shells"), 2, 2, sand, walls=set(), shadow=False)
            sea_rocks(s, overlay, sea)
        s.write(extra={"foam": {"water": "sea"}, "blend": {"sigma": 18, "noise": 0.2, "sharp": 12}})
    elif mid == 104:
        marble = Image.open(pack / "tiles/lookout/marble0.hd.png").convert("RGB")
        door = art_prop("room-door")
        door = door.crop(door.getchannel("A").getbbox())
        s.building("room_door", door, 3, 4, marble, {(x, y) for x in range(3) for y in range(4)}, {(1, 3)})
        s.prop("popo", figure(popo(pack)), 2, 2, marble, walls={(0, 0), (1, 0), (0, 1), (1, 1)}, shadow=False)
        s.write(inherit="lookout")
        cell_skin.rim_overlays(pack, "lookout", s.name)
    else:
        sand = Image.open(pack / "tiles/island/sand0.hd.png").convert("RGB")
        roshi = Image.open(pack / "art/hd/variants/field-frieza-force-018.png").convert("RGBA")
        roshi = roshi.crop(roshi.getchannel("A").getbbox())
        s.prop("roshi", figure(roshi), 2, 2, sand, walls={(0, 0), (1, 0), (0, 1), (1, 1)}, ground="sand", shadow=False)
        s.write(inherit="island")


# ---------------------------------------------------------------------------------------------------------------- maps

class Plan:
    """A map as a grid of ground classes with props on it; the cells no prop covers take ground stamps."""

    def __init__(self, w, h, base):
        self.w, self.h = w, h
        self.ground = np.full((h, w), base, dtype=object)
        self.pieces = []

    def rect(self, name, x, y, w, h):
        self.ground[max(0, y):y + h, max(0, x):x + w] = name

    def blob(self, name, cx, cy, rx, ry, seed, rough=0.16, only=None):
        rng = np.random.default_rng(seed)
        noise = ndi.gaussian_filter(rng.standard_normal((self.h, self.w)), 2.0)
        noise /= np.abs(noise).max()
        ys, xs = np.mgrid[0:self.h, 0:self.w]
        inside = np.hypot((xs + 0.5 - cx) / rx, (ys + 0.5 - cy) / ry) + rough * 2 * noise < 1.0
        if only:
            inside &= self.ground == only
        self.ground[inside] = name

    def line(self, name, a, b, width, only=None):
        for t in np.linspace(0, 1, 80):
            x, y = a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t
            x0, y0 = int(round(x - width / 2)), int(round(y - width / 2))
            part = self.ground[y0:y0 + width, x0:x0 + width]
            part[(part == only) if only else np.ones(part.shape, bool)] = name

    def put(self, stamp, x, y):
        self.pieces.append({"stamp": stamp, "x": x, "y": y})

    def close_pockets(self, stamps, kinds, start, classes) -> None:
        """Ground no one can reach from `start` becomes the blocking class beside it (`classes`)."""
        for _ in range(4):
            cell, _, _ = l2m.build(self.layout(stamps, kinds), stamps, None)
            walk = l2m.walkable_cells(stamps, cell, self.w, self.h)
            seen = l2m.reachable(walk, start)
            lost = [(x, y) for y in range(self.h) for x in range(self.w) if walk[y][x] and (x, y) not in seen]
            for x, y in lost:
                near = [self.ground[j, i] for j in range(max(0, y - 2), min(self.h, y + 3))
                        for i in range(max(0, x - 2), min(self.w, x + 3)) if self.ground[j, i] in classes]
                if near and not any(p["x"] <= x < p["x"] + stamps[p["stamp"]]["cols"]
                                    and p["y"] <= y < p["y"] + stamps[p["stamp"]]["rows"] for p in self.pieces):
                    self.ground[y, x] = max(set(near), key=near.count)

    def layout(self, stamps, kinds) -> dict:
        """`kinds` maps a ground class to (its 2 x 2 stamps, its 1 x 1 stamp)."""
        taken = np.zeros((self.h, self.w), bool)
        for p in self.pieces:
            info = stamps[p["stamp"]]
            part = taken[p["y"]:p["y"] + info["rows"], p["x"]:p["x"] + info["cols"]]
            if part.shape != (info["rows"], info["cols"]) or part.any():
                raise l2m.Refusal(f"{p['stamp']} at {p['x']}, {p['y']} leaves the map or covers another piece")
            part[:] = True
        pieces = list(self.pieces)
        for y in range(0, self.h):
            for x in range(0, self.w):
                if taken[y, x]:
                    continue
                name = self.ground[y, x]
                big, small = kinds[name]
                if (x % 2 == 0 and y % 2 == 0 and big and not taken[y:y + 2, x:x + 2].any()
                        and (self.ground[y:y + 2, x:x + 2] == name).all()):
                    pieces.append({"stamp": big[(x * 3 + y * 5) // 2 % len(big)], "x": x, "y": y})
                    taken[y:y + 2, x:x + 2] = True
                else:
                    pieces.append({"stamp": small, "x": x, "y": y})
                    taken[y, x] = True
        return {"width": self.w, "height": self.h, "pieces": pieces}


def plan_room() -> Plan:
    p = Plan(32, 32, "void")
    p.rect("floor", 6, 8, 20, 15)
    for x in (6, 8, 10, 12, 18, 20, 22, 24):
        p.put("room_wall", x, 8)
    p.put("room_trim", 14, 8), p.put("room_trim", 14, 9), p.put("room_trim", 14, 10)
    p.put("vault_door", 15, 8)
    p.put("room_trim", 17, 8), p.put("room_trim", 17, 9), p.put("room_trim", 17, 10)
    for y in range(11, 23):
        p.put("room_trim", 6, y), p.put("room_trim", 25, y)
    for x in range(7, 25):
        if x not in (15, 16):
            p.put("room_trim", x, 22)
    p.put("bed", 8, 11), p.put("bed", 11, 11)
    p.put("hourglass", 13, 11), p.put("hourglass", 17, 11)
    p.put("larder_shelf", 20, 11), p.put("larder_box", 22, 11)
    p.put("larder_sacks", 23, 15)
    p.put("larder_table", 8, 17)
    p.put("lab_exit_w", 15, 21)
    return p


def plan_void() -> Plan:
    p = Plan(48, 48, "void")
    p.blob("ground", 24, 25, 19, 17, 100, rough=0.03)
    p.put("lab_house", 18, 12)
    return p


def plan_islands_west() -> Plan:
    """Map 101: the landing island in the south, the big island with the clearing, two islets."""
    p = Plan(48, 48, "sea")
    for args in ((23, 39, 11, 6.5, 1), (24, 20, 14, 10, 2), (39, 33, 6, 5, 3), (10, 11, 6, 5.5, 4), (9, 32, 5, 5, 5)):
        p.blob("sand", *args)
    p.line("sand", (23, 36), (24, 28), 4)
    p.line("sand", (33, 24), (39, 31), 3)
    p.line("sand", (16, 15), (11, 12), 3)
    p.line("sand", (15, 38), (10, 33), 3)
    for args in ((24, 18, 11, 7.5, 6), (10, 10, 3.5, 3.5, 7), (23, 40, 6, 3, 8), (40, 33, 3, 2.5, 9)):
        p.blob("grass", *args, only="sand")
    p.rect("sand", 20, 40, 6, 5)
    p.rect("grass", 18, 15, 13, 9)
    for stamp, x, y in (("palms", 13, 15), ("palm", 33, 16), ("palm", 16, 24), ("tree", 14, 21), ("tree", 31, 23),
                        ("boulders", 29, 11), ("palms", 19, 10), ("palm", 8, 7), ("palm", 40, 31), ("palm", 7, 30),
                        ("palms", 28, 38), ("palm", 15, 37), ("tuft", 26, 27), ("shells", 18, 42), ("shells", 38, 35),
                        ("tuft", 12, 33), ("boulders", 11, 9),
                        ("searock", 4, 22), ("searock_b", 42, 12), ("searock", 36, 43), ("searock_b", 4, 43),
                        ("searock", 30, 3), ("searock_b", 43, 24)):
        p.put(stamp, x, y)
    return p


def plan_islands_east() -> Plan:
    """Map 102: the landing island in the west, a chain eastwards, the big island with the clearing."""
    p = Plan(48, 48, "sea")
    for args in ((10, 33, 7, 7, 11), (20, 40, 6, 4.5, 12), (31, 24, 13, 11, 13), (13, 14, 7, 6, 14), (39, 41, 5, 4, 15)):
        p.blob("sand", *args)
    p.line("sand", (12, 37), (19, 40), 4)
    p.line("sand", (22, 39), (27, 31), 4)
    p.line("sand", (21, 21), (15, 16), 3)
    p.line("sand", (36, 32), (39, 40), 3)
    for args in ((31, 22, 10, 8, 16), (13, 13, 5, 4, 17), (21, 40, 3, 2.5, 18), (40, 41, 2.5, 2, 19), (11, 31, 4, 3, 20)):
        p.blob("grass", *args, only="sand")
    p.rect("sand", 5, 31, 6, 5)
    p.rect("grass", 25, 20, 13, 9)
    for stamp, x, y in (("palms", 33, 14), ("palm", 39, 20), ("tree", 21, 22), ("palm", 23, 29), ("tree", 37, 29),
                        ("boulders", 25, 13), ("palms", 8, 10), ("palm", 15, 11), ("palm", 12, 27), ("palm", 19, 37),
                        ("palm", 40, 38), ("tuft", 8, 37), ("shells", 30, 32), ("shells", 11, 17), ("tuft", 38, 24),
                        ("searock", 3, 6), ("searock_b", 24, 5), ("searock", 43, 9), ("searock_b", 5, 43),
                        ("searock", 30, 43), ("searock_b", 3, 22)):
        p.put(stamp, x, y)
    return p


def plan_coast() -> Plan:
    """Map 103: cliffs close the north and the west, the sea the east and the south; two clearings with a ridge between."""
    p = Plan(48, 48, "ground")
    rng = np.random.default_rng(103)

    def wave(n, low, high):
        v = ndi.gaussian_filter1d(rng.uniform(low, high, n), 1.6)
        return [int(round(a)) for a in v]

    for x, d in enumerate(wave(48, 3, 10)):
        p.rect("cliff", x, 0, 1, d)
    for y, d in enumerate(wave(48, 2, 8)):
        p.rect("cliff", 0, y, d, 1)
    for y, d in enumerate(wave(48, 3, 11)):
        p.rect("sea", 48 - d, y, d, 1)
    for x, d in enumerate(wave(48, 3, 8)):
        if x >= 6:
            p.rect("sea", x, 48 - d, 1, d)
    p.blob("cliff", 12, 27, 10, 3.6, 31)
    p.blob("cliff", 32, 20, 4, 5, 32)
    p.blob("sea", 40, 20, 6, 4, 33)
    p.rect("ground", 12, 11, 13, 9)   # clearing A
    p.rect("ground", 22, 28, 13, 9)   # clearing B
    p.rect("ground", 8, 38, 8, 7)     # the way out by flight
    # The cliff's face: its two lowest cells where open ground lies under it.
    cliff = p.ground == "cliff"
    for y in range(47):
        for x in range(48):
            if cliff[y, x] and (not cliff[y + 1, x] or (y + 2 < 48 and not cliff[y + 2, x])):
                p.ground[y, x] = "face"
    for stamp, x, y in (("mesa_up", 1, 10), ("spire_up", 20, 0), ("mesa_up", 37, 0), ("spire_up", 1, 30),
                        ("boulders_up", 7, 1), ("spire", 27, 12), ("boulders_up", 8, 24), ("dead_tree", 27, 3),
                        ("boulders", 32, 8), ("dead_tree", 6, 18), ("spire", 17, 33), ("boulders", 35, 32),
                        ("dead_tree", 21, 39), ("searock", 44, 6), ("searock_b", 43, 30), ("searock", 26, 45),
                        ("searock_b", 36, 44), ("searock", 45, 41)):
        p.put(stamp, x, y)
    return p


def plan_lookout() -> Plan:
    """Map 104: the Lookout of "The Androids" made wider, with the Room's door in the east and Mr. Popo by it."""
    p = Plan(64, 32, "sky")
    p.rect("cloud", 0, 3, 64, 29)
    left, right = 14, 50
    spans = {}
    for y in (3, 4, 5):
        spans[y] = (left + 6, right - 5)
    for y in (6, 7, 8):
        spans[y] = (left + 3, right - 2)
    for y in range(9, 18):
        spans[y] = (left + 1, right)
    for y in (18, 19, 20):
        spans[y] = (left + 3, right - 2)
    for y in (21, 22, 23):
        spans[y] = (left + 6, right - 5)
    for y, (a, b) in spans.items():
        p.rect("marble", a, y, b - a, 1)
    for stamp, x, y in (("rim_nw", left + 3, 3), ("rim_ne", right - 5, 3), ("rim_nw", left, 6), ("rim_ne", right - 2, 6),
                        ("rim_sw", left, 18), ("rim_se", right - 2, 18), ("rim_sw", left + 3, 21),
                        ("rim_se", right - 5, 21)):
        p.put(stamp, x, y)
    for x in range(left + 6, right - 5):
        p.put("rim_curb", x, 3), p.put("rim_curb", x, 23)
    for y in range(9, 18):
        p.put("rim_curb", left, y), p.put("rim_curb", right, y)
    for stamp, x, y in (("temple", 30, 4), ("palm_b", 22, 5), ("planter_a", 27, 6), ("planter_b", 36, 6),
                        ("palm_b", 18, 7), ("railing", 15, 11), ("railing", 19, 11), ("railing_long", 23, 11),
                        ("stairs", 30, 11), ("railing_long", 35, 11), ("garden", 19, 14), ("planter_a", 27, 14),
                        ("palm", 36, 14), ("planter_b", 45, 17), ("palm_b", 25, 19), ("palm_b", 38, 19),
                        ("palm", 44, 11), ("room_door", 42, 5), ("popo", 39, 8)):
        p.put(stamp, x, y)
    return p


def plan_kame(pack: Path, stamps) -> dict:
    """Map 105: Kame House's island as in "The Androids", the house shut, Master Roshi on the sand."""
    layout = json.loads((HERE / "layouts" / "kame-island-81.json").read_text(encoding="utf-8"))
    box = (18, 15, 2, 2)  # x, y, cols, rows of Roshi
    pieces, freed = [], set()
    for piece in layout["pieces"]:
        info = stamps[piece["stamp"]] if piece["stamp"] in stamps else stamps[piece["stamp"] + "_solid"]
        name = "kamehouse_solid" if piece["stamp"] == "kamehouse" else piece["stamp"]
        cells = {(piece["x"] + c, piece["y"] + r) for r in range(info["rows"]) for c in range(info["cols"])}
        if any(box[0] <= x < box[0] + box[2] and box[1] <= y < box[1] + box[3] for x, y in cells):
            freed |= cells
            continue
        pieces.append(dict(piece, stamp=name))
    pieces.append({"stamp": "roshi", "x": box[0], "y": box[1]})
    for x, y in sorted(freed):
        if not (box[0] <= x < box[0] + box[2] and box[1] <= y < box[1] + box[3]):
            pieces.append({"stamp": "sand_s", "x": x, "y": y})
    return {"width": layout["width"], "height": layout["height"], "seed": layout.get("seed", 7), "pieces": pieces}


def make_layout(mid: int, pack: Path, stamps: dict) -> dict:
    if mid == 105:
        return plan_kame(pack, stamps)
    if mid == 104:
        return dict(fill_lookout(plan_lookout(), stamps), spots={"doors": {"room": [43, 8]}})
    plans = {99: plan_room, 100: plan_void, 101: plan_islands_west, 102: plan_islands_east, 103: plan_coast}
    kinds = {
        99: {"void": (["void"], "void_s"), "floor": (["floor0"], "floor_s")},
        100: {"void": (["void"], "void_s"), "ground": (["ground0", "ground0", "ground1"], "ground_s")},
        101: {"sea": (["sea0"], "sea1"), "sand": (["sand0"], "sand_s"), "grass": (["grass0"], "grass_s")},
        103: {"sea": (["sea0"], "sea1"), "ground": (["ground0"], "ground_s"), "cliff": (["cliff_a"], "cliff_b"),
              "face": (None, "rock_low")},
    }
    kinds[102] = kinds[101]
    plan = plans[mid]()
    if mid == 100:
        return dict(plan.layout(stamps, kinds[mid]), spots={"doors": {"room": [23, 17]}})
    if mid in (101, 102, 103):
        start = (STARTS[mid][0] // 16, STARTS[mid][1] // 16)
        plan.close_pockets(stamps, kinds[mid], start, {101: ("sea",), 102: ("sea",), 103: ("sea", "cliff")}[mid])
    return plan.layout(stamps, kinds[mid])


def fill_lookout(p: Plan, stamps) -> dict:
    """The Lookout's marble inside its rim, and the sea of clouds and the sky round it."""
    covered = np.zeros((p.h, p.w), bool)
    for piece in p.pieces:
        info = stamps[piece["stamp"]]
        part = covered[piece["y"]:piece["y"] + info["rows"], piece["x"]:piece["x"] + info["cols"]]
        if part.any():
            raise l2m.Refusal(f"{piece['stamp']} at {piece['x']}, {piece['y']} covers another piece")
        part[:] = True
    pieces = list(p.pieces)
    for y in range(p.h):
        for x in range(p.w):
            if p.ground[y, x] == "marble" and not covered[y, x]:
                pieces.append({"stamp": "marble_s", "x": x, "y": y})
                covered[y, x] = True
    layout = {"width": p.w, "height": p.h, "pieces": pieces}
    rng = m8.random.Random(104)
    m8.fill(layout, stamps, (0, 0, p.w, 3, ["sky_b", "cloud_s"]), rng)
    m8.fill(layout, stamps, (0, 3, p.w, p.h - 3, ["clouds", "cloud_b", "cloud_w", "cloud_w3", "cloud_s", "cloud_t",
                                                   "cloud_u"]), rng)
    return layout


# Who stands on a map (the sprite records of `sprites_like` 9: 11 Bulma, 18 Chi-Chi).
PEOPLE = {105: [("bulma", 376, 280, 11, 3400), ("chichi", 424, 264, 18, 3401)]}
# The leader's first place on each map (its `start`), in pixels.
STARTS = {99: (256, 328), 100: (392, 312), 101: (360, 616), 102: (168, 536), 103: (184, 616), 104: (488, 296),
          105: (392, 408)}


def write_map(mid: int, pack: Path, layout: dict, stamps: dict, shots, textures: Path, quality):
    field_set = SETS[mid]
    cell, _, _ = l2m.build(layout, stamps, None)
    w, h = layout["width"], layout["height"]
    path = pack / "maps" / FILES[mid]
    if not path.is_file():
        source = json.loads((pack / "maps" / "lookout.tmj").read_text(encoding="utf-8"))
        path.write_text(json.dumps(source, indent=1) + "\n", encoding="utf-8", newline="\n")
    info = l2m.write_map(path, cell, w, h, field_set)
    data = json.loads(path.read_text(encoding="utf-8"))
    sx, sy = STARTS[mid]
    for layer in data["layers"]:
        if layer["name"] == "objects":
            layer["objects"] = [dict(m8.prop(n, x, y, message=msg, record=rec), id=101 + i)
                                for i, (n, x, y, rec, msg) in enumerate(PEOPLE.get(mid, []))]
        elif layer["name"] == "zones":
            layer["objects"] = []
        elif layer["name"] == "start":
            layer["objects"] = [{"id": 1, "name": "", "point": True, "x": sx, "y": sy, "width": 0, "height": 0}]
    data["nextobjectid"] = 120
    path.write_text(json.dumps(data, indent=1) + "\n", encoding="utf-8", newline="\n")
    walk = l2m.walkable_cells(stamps, cell, w, h)
    seen = l2m.reachable(walk, (sx // 16, sy // 16))
    lost = sum(row.count(True) for row in walk) - len(seen)
    info.update(free=len(seen), unreachable=lost)
    if shots or quality:
        blend = m8._load_ground_blend()
        image = cell_skin.ground(mid, blend, layout, stamps, pack, field_set, 64, textures)
        image = cell_skin.finish(mid, image, [], textures)
        if shots:
            shots.mkdir(parents=True, exist_ok=True)
            small = image.resize((w * 16, h * 16), Image.LANCZOS)
            small.save(shots / f"map{mid}-hd.png")
            over = small.convert("RGBA")
            shade = Image.new("RGBA", over.size)
            d = ImageDraw.Draw(shade)
            for y in range(h):
                for x in range(w):
                    if not walk[y][x]:
                        d.rectangle((x * 16, y * 16, x * 16 + 15, y * 16 + 15), fill=(255, 0, 0, 70))
            over.alpha_composite(shade)
            over.save(shots / f"map{mid}-walls.png")
        if quality:
            info["art_tiles"] = l2m.write_art(image, pack, mid, quality, "cell")
    return info


def option(argv, name, default=None):
    return argv[argv.index(name) + 1] if name in argv else default


def main(argv):
    pack = Path(option(argv, "--pack", "examples/story-trunks"))
    shots = Path(option(argv, "--render")) if "--render" in argv else None
    only = [int(x) for x in option(argv, "--only", "99,100,101,102,103,104,105").split(",")]
    quality = int(option(argv, "--art")) if "--art" in argv else None
    textures = texture_folders.folder(option(argv, "--textures", TEXTURES))
    result = {}
    for mid in only:
        try:
            build_set(mid, pack, textures)
            stamps = l2m.load_set(pack, SETS[mid])
            result[mid] = write_map(mid, pack, make_layout(mid, pack, stamps), stamps, shots, textures, quality)
        except l2m.Refusal as e:
            print(f"map {mid} refused: {e}", file=sys.stderr)
            return 1
    print(json.dumps(result))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
