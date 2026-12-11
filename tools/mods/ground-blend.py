#!/usr/bin/env python3
"""HD art for maps of stamps with a continuous ground: classes of ground blended with natural edges, props laid over with alpha.

    python tools/mods/ground-blend.py overlays <pack> <set>     # writes tiles/<set>/<name>.ov.png of the set's props
    python tools/mods/ground-blend.py --self-test

A set of stamps whose pieces carry a patch of ground of their own (a house on a square of lawn, a ruin on a square of rubble, a plate
on a square of floor) shows hard square edges against its neighbours. `tiles/<set>/ground.json` says which stamps are ground
(`classes`: each a list of stamps whose pictures tile, or a `file` texture made seamless), which are props (`props`: the mode in which
the ground round them is keyed out: `key`, `ellipse`, `rect`) and leaves the rest (roads, walls) as they are. With a `roads`
entry the streets are painted by `road-kit.py` as one network instead of their stamps' pictures. The map's HD picture
(`layout-to-map.py` calls `compose`) is then made so:

* every class is a texture that runs over the whole map (the stamps' pictures laid in a mosaic of random variants);
* the class of each cell comes from the ground pieces of the layout; the cells of props and roads take the nearest class;
* the picture takes each pixel from the class whose blurred, noisy mask is highest, so two classes meet along a wavy, soft edge;
* with a `foam` entry ({"water": <class>}) that edge is a shore: shallows, foam and wet ground (`shore_foam`);
* the pieces that are neither ground nor props (roads) are laid as they are, then every prop's alpha picture (an outline, a feather
  of 2 to 4 pixels and a light contact shadow, `<name>.ov.png`) is laid over the ground, and so is each `decor` of the layout.

The stamps, the 1x picture and the walk of the map do not change.
"""

import importlib.util
import json
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage as ndi

HERE = Path(__file__).resolve().parent


def _load(name, file):
    spec = importlib.util.spec_from_file_location(name, HERE / file)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


TK = _load("terrain_kit_for_ground", "terrain-kit.py")
RK = _load("road_kit_for_ground", "road-kit.py")
CELL = 64
HD_PX = [64]  # the pixels a cell has in the picture being made (set by `compose`)


def load_table(pack: Path, field_set: str):
    path = pack / "tiles" / field_set / "ground.json"
    return json.loads(path.read_text(encoding="utf-8")) if path.is_file() else None


def unframe(img: Image.Image, trim: int = 0) -> Image.Image:
    """A stamp's picture without the pale frame of one or two pixels its outermost rows and columns carry (it showed as a thin line
    between two pieces laid side by side): each outer line takes the colour of the line inside it; with `trim` (the pieces that
    are laid side by side, roads) that many lines are cut off every side and the rest is stretched back to the full size."""
    img = img.convert("RGB")
    if trim:
        return img.crop((trim, trim, img.width - trim, img.height - trim)).resize(img.size, Image.LANCZOS)
    a = np.array(img)
    a[0], a[-1] = a[1], a[-2]
    a[:, 0], a[:, -1] = a[:, 1], a[:, -2]
    return Image.fromarray(a)


def root(name: str) -> str:
    return name[:-6] if name.endswith("_solid") else name


def class_of(table: dict) -> dict:
    return {s: c for c, d in table["classes"].items() for s in d["stamps"]}


def overlay_path(pack: Path, field_set: str, name: str) -> Path:
    return pack / "tiles" / field_set / f"{name}.ov.png"


def sky_alpha(img: Image.Image) -> np.ndarray:
    """The alpha of a corner piece of the parapet whose outside is sky: the blue that touches the picture's border is cut."""
    a = np.asarray(img.convert("RGB")).astype(float)
    sky = ndi.binary_opening(a[..., 2] - a[..., 0] > 14, iterations=1)
    lab, _ = ndi.label(sky)
    edge = np.zeros_like(sky)
    edge[0] = edge[-1] = True
    edge[:, 0] = edge[:, -1] = True
    ids = [i for i in np.unique(lab[edge & sky]) if i > 0]
    out = ndi.binary_dilation(np.isin(lab, ids), iterations=1)
    return np.clip(ndi.gaussian_filter(1.0 - out.astype(float), 1.5) * 1.4 - 0.2, 0, 1)


def make_overlays(pack: Path, field_set: str) -> int:
    """Writes `<name>.ov.png` for each prop: the picture with the ground round it cut out (`mode`: `key` the colour of its rim, `rect`
    a plate with rounded corners, `ellipse` a round thing, `sky` a piece with sky outside, `flipv:<other>` the alpha of another
    prop turned over), a feather of a few pixels and a light contact shadow."""
    table = load_table(pack, field_set)
    n = 0
    alphas = {}
    for name, spec in sorted(table["props"].items(), key=lambda kv: kv[1].get("mode", "").startswith("flipv")):
        pic = pack / "tiles" / field_set / f"{name}.hd.png"
        img = unframe(Image.open(pic))
        cols, rows = img.width // CELL, img.height // CELL
        mode = spec.get("mode", "key")
        if mode == "sky" or mode.startswith("flipv:"):
            rgba = np.dstack([np.asarray(img.convert("RGB"), dtype=np.float64), np.zeros((img.height, img.width))])
            al = sky_alpha(img) if mode == "sky" else np.flipud(alphas[mode.split(":")[1]])
            alphas[name] = al
            rgba[..., 3] = al * 255.0
            fade, shadow = 0.5, 0.0
        else:
            rgba = TK.picture_rgba(img, cols, rows, mode)
            fade, shadow = spec.get("fade", 6.0), spec.get("shadow", 0.26)
        out = np.clip(TK.with_shadow(rgba, fade=fade, strength=shadow), 0, 255).astype(np.uint8)
        Image.fromarray(out, "RGBA").save(overlay_path(pack, field_set, name), optimize=True)
        n += 1
    return n


def class_grid(layout, stamps, table):
    """The class of each cell: from the ground pieces; the cells of props and roads take the nearest class (by cell distance)."""
    w, h = layout["width"], layout["height"]
    names = list(table["classes"])
    owner = class_of(table)
    roads = table.get("roads")
    grid = np.full((h, w), -1, dtype=np.int16)
    covered = np.zeros((h, w), bool)
    for p in layout["pieces"]:
        r = root(p["stamp"])
        info = stamps[p["stamp"]] if p["stamp"] in stamps else stamps[r]
        covered[p["y"]:p["y"] + info["rows"], p["x"]:p["x"] + info["cols"]] = True
        if roads and RK.DIRT.match(r):  # a track runs through the verge
            grid[p["y"]:p["y"] + info["rows"], p["x"]:p["x"] + info["cols"]] = names.index(roads["verge"])
        elif r in owner:
            grid[p["y"]:p["y"] + info["rows"], p["x"]:p["x"] + info["cols"]] = names.index(owner[r])
        elif table["props"].get(r, {}).get("ground"):  # a forest belt stands on grass, whatever the cells round it are
            grid[p["y"]:p["y"] + info["rows"], p["x"]:p["x"] + info["cols"]] = names.index(table["props"][r]["ground"])
    if (grid < 0).any():
        _, (iy, ix) = ndi.distance_transform_edt(grid < 0, return_indices=True)
        grid = grid[iy, ix]
    return grid, names, covered


def class_layer(table, name, stamps, pack, field_set, W, H, rng, textures: Path | None):
    """The class as a texture that runs over the whole map: from a seamless file, from a crop of a stamp's picture, or from a mosaic
    of the stamps' pictures; made seamless by `terrain-kit.py`'s `load_texture`."""
    spec = table["classes"][name]
    size = spec.get("period", 4) * CELL
    if spec.get("gradient"):  # a plain gradient from top to bottom, the mean colour of each row of a stamp's picture (a sky)
        pic = np.asarray(Image.open(pack / stamps[spec["gradient"]]["hd"]).convert("RGB"), dtype=np.float32)
        rows = ndi.gaussian_filter1d(pic.mean(axis=1), 6, axis=0)
        idx = np.minimum((np.arange(H) * (64 / HD_PX[0])).astype(int), len(rows) - 1)
        sky = np.repeat(rows[idx][:, None, :], W, axis=1)
        # thin wisps of cloud (and, as a flat gradient would encode to long runs of zero bytes, a texture that varies everywhere)
        k = HD_PX[0] / 64
        n1 = ndi.gaussian_filter(rng.standard_normal((H, W)).astype(np.float32), (14 * k, 40 * k))
        n2 = ndi.gaussian_filter(rng.standard_normal((H, W)).astype(np.float32), 5 * k)
        wisp = np.clip(n1 / (n1.std() + 1e-6) - 0.5, 0, 1) * (0.6 + 0.4 * np.clip(n2 / (n2.std() + 1e-6), -1, 1))
        return sky + (wisp[..., None] * (255 - sky) * 0.5).astype(np.float32)
    if spec.get("file") and spec.get("wrap"):  # a texture with a regular structure (plates, joints): the whole picture is one period
        tex = np.asarray(Image.open(Path(textures) / spec["file"]).convert("RGB").resize((size, size), Image.LANCZOS), dtype=np.float32)
    elif spec.get("file"):
        tex = TK.load_texture(Path(textures) / spec["file"], size, spec.get("scale", 0.5), feather=24, calm=spec.get("calm", 0))
    elif spec.get("crop"):
        x, y, w, h = spec["crop"]
        pic = Image.open(pack / stamps[spec["tex"][0]]["hd"]).convert("RGB").crop((x, y, x + w, y + h))
        tex = TK.load_texture(pic, size, (size + 30) / w, feather=20, calm=spec.get("calm", 0))
    else:
        b = 3  # a picture's outermost pixels can be a pale frame: they are left out of the mosaic
        pics = [Image.open(pack / stamps[s]["hd"]).convert("RGB") for s in spec["tex"]]
        pics = [q.crop((b, b, q.width - b, q.height - b)) for q in pics]
        step = pics[0].width
        m = 3
        mosaic = Image.new("RGB", (step * m, step * m))
        for j in range(m):
            for i in range(m):
                mosaic.paste(pics[rng.integers(len(pics))].resize((step, step)), (i * step, j * step))
        tex = TK.load_texture(mosaic, size, 1.0, feather=24, calm=spec.get("calm", 0))
    if spec.get("contrast"):
        mean = tex.reshape(-1, 3).mean(axis=0)
        tex = mean + (tex - mean) * spec["contrast"]
    return np.tile(tex, (H // size + 1, W // size + 1, 1))[:H, :W].astype(np.float32)


def sc_class(weights: np.ndarray) -> np.ndarray:
    """The class each pixel of the blended ground shows most."""
    return weights.argmax(axis=0).astype(np.int8)


def shore_foam(img: np.ndarray, water: np.ndarray, rng, k: float) -> np.ndarray:
    """The shore of a map whose table has `foam` ({"water": a class}): where `water` (the class's weight, 0 to 1) meets the rest,
    shallow turquoise water with a line of foam at the edge and a broken one further out, and wet ground on the land side.
    `k` is the picture's scale (1 at 64 pixels a cell)."""
    wet = water > 0.5
    sea = ndi.distance_transform_edt(wet) / k
    land = ndi.distance_transform_edt(~wet) / k
    noise = ndi.gaussian_filter(rng.standard_normal(water.shape).astype(np.float32), 5 * k)
    noise = noise / (noise.std() + 1e-6)

    def tint(img, colour, amount):
        a = np.clip(amount, 0, 1)[..., None]
        return img * (1 - a) + np.asarray(colour, np.float32) * a

    img = tint(img, (92, 208, 214), np.where(wet, 0.7 * np.clip(1 - sea / 44, 0, 1), 0))
    img = tint(img, (196, 150, 84), np.where(~wet, 0.5 * np.clip(1 - land / 20, 0, 1), 0))
    edge = np.where(wet, np.clip(1.4 - sea / (6 + 2.5 * np.clip(noise, -1.5, 1.5)), 0, 1), 0)
    outer = np.where(wet, np.clip(1 - np.abs(sea - 20 - 3 * noise) / 2.5, 0, 1) * np.clip(noise + 0.4, 0, 1) * 0.6, 0)
    return tint(img, (246, 252, 255), np.maximum(edge, outer)).astype(np.float32)


def compose(layout, stamps, pack: Path, field_set: str, hd_px: int = 64, textures: Path | None = None):
    """The map's HD picture (RGB image)."""
    table = load_table(pack, field_set)
    HD_PX[0] = hd_px
    w, h = layout["width"], layout["height"]
    W, H = w * hd_px, h * hd_px
    k = hd_px / 64
    rng = np.random.default_rng(layout.get("seed", 7))
    grid, names, covered = class_grid(layout, stamps, table)
    blend = table.get("blend", {})
    sigma = blend.get("sigma", 10) * k
    noise_amp = blend.get("noise", 0.16)
    big = np.kron(grid, np.ones((hd_px, hd_px), np.int16))
    scores = []
    for i in range(len(names)):
        m = ndi.gaussian_filter((big == i).astype(np.float32), sigma)
        n = ndi.gaussian_filter(rng.standard_normal((H, W)).astype(np.float32), 9 * k)
        n = n / (np.abs(n).max() + 1e-6)
        scores.append(m + noise_amp * n)
    sc = np.stack(scores)
    wts = np.exp(blend.get("sharp", 14.0) * (sc - sc.max(axis=0)))
    wts /= wts.sum(axis=0)
    del sc
    img = np.zeros((H, W, 3), np.float32)
    for i, name in enumerate(names):
        if not (big == i).any():
            continue
        layer = class_layer(table, name, stamps, pack, field_set, W, H, rng, textures)
        img += wts[i][..., None] * layer
    if table.get("foam"):
        img = shore_foam(img, wts[names.index(table["foam"]["water"])], rng, k)
    roads = table.get("roads")
    if roads:  # the streets, painted as one network (their stamps' pictures are not used)
        earth = None
        if textures and (Path(textures) / "X-dirtroad.png").is_file():
            earth = TK.load_texture(Path(textures) / "X-dirtroad.png", 4 * hd_px, 0.5, feather=24)
        hard = [i for i, name in enumerate(names) if name in roads.get("hard", [])]
        img = RK.paint_roads(img, layout, stamps, sc_class(wts), hard, pack, field_set, hd_px, earth, roads.get("soot"))
    base = Image.fromarray(np.clip(img, 0, 255).astype(np.uint8)).convert("RGBA")
    owner = class_of(table)
    props = table["props"]
    cache = {}
    for p in layout["pieces"]:  # the pieces that are neither ground nor props (roads, walls): as they are
        r = root(p["stamp"])
        if r in owner or r in props or (roads and RK.is_road(r)):
            continue
        info = stamps[p["stamp"]] if p["stamp"] in stamps else stamps[r]
        if info["hd"] not in cache:
            cache[info["hd"]] = (Image.open(pack / info["hd"]).convert("RGB") if r in table.get("exact", [])
                                 else unframe(Image.open(pack / info["hd"]), trim=4))
        pic = cache[info["hd"]]
        if hd_px != 64:
            pic = pic.resize((info["cols"] * hd_px, info["rows"] * hd_px), Image.LANCZOS)
        base.paste(pic, (p["x"] * hd_px, p["y"] * hd_px))
    if table.get("tops"):
        rim_tops(base, layout, stamps, table, hd_px)

    def lay(name, x, y, kk=1.0, flip=False):
        path = overlay_path(pack, field_set, name)
        ov = Image.open(path).convert("RGBA")
        if flip:
            ov = ov.transpose(Image.FLIP_LEFT_RIGHT)
        if roads and RK.is_road(name) and not name.startswith("stalled_"):  # a crater: the old street round the pit (its tone, its lane marks) is left out
            ov = RK.pit_only(ov)
        size = (max(1, round(ov.width * k * kk)), max(1, round(ov.height * k * kk)))
        if size != ov.size:
            ov = ov.resize(size, Image.LANCZOS)
        base.paste(ov, (round(x * hd_px), round(y * hd_px)), ov)

    for p in layout["pieces"]:
        r = root(p["stamp"])
        if r in props:
            for under, dx, dy in [] if roads else props[r].get("under", []):  # what lies under a round thing that replaced part of a road
                info = stamps[under]
                if info["hd"] not in cache:
                    cache[info["hd"]] = unframe(Image.open(pack / info["hd"]), trim=4)
                pic = cache[info["hd"]]
                if hd_px != 64:
                    pic = pic.resize((info["cols"] * hd_px, info["rows"] * hd_px), Image.LANCZOS)
                base.paste(pic, ((p["x"] + dx) * hd_px, (p["y"] + dy) * hd_px))
            lay(r, p["x"], p["y"])
    for d in layout.get("decor", []):
        lay(d["prop"], d["x"], d["y"], d.get("scale", 1.0), d.get("flip", False))
    return base.convert("RGB")


def rim_tops(image: Image.Image, layout, stamps, table, hd_px: int) -> None:
    """The rim round a run of wall tops (`tops`, stamps whose pictures have none): a lit line and a dark one along each
    side of a cell that meets neither another top nor a piece drawn as it is (`exact`: the faces, lips and doorways)."""
    w, h = layout["width"], layout["height"]
    kind = np.zeros((h, w), np.int8)  # 1 a top, 2 a piece a top runs into
    for p in layout["pieces"]:
        r = root(p["stamp"])
        value = 1 if r in table["tops"] else 2 if r in table.get("exact", []) else 0
        if value:
            info = stamps[p["stamp"]] if p["stamp"] in stamps else stamps[r]
            kind[p["y"]:p["y"] + info["rows"], p["x"]:p["x"] + info["cols"]] = value
    draw = ImageDraw.Draw(image)
    lit, dark = max(1, round(3 * hd_px / 64)), max(1, round(2 * hd_px / 64))
    for y, x in zip(*np.nonzero(kind == 1)):
        x0, y0, x1, y1 = int(x) * hd_px, int(y) * hd_px, (int(x) + 1) * hd_px - 1, (int(y) + 1) * hd_px - 1
        for dx, dy in ((-1, 0), (1, 0), (0, -1), (0, 1)):
            if 0 <= x + dx < w and 0 <= y + dy < h and kind[y + dy, x + dx]:
                continue
            for inset, width, colour in ((0, lit, (92, 104, 120)), (lit, dark, (30, 38, 52))):
                for k in range(inset, inset + width):
                    if dx:
                        draw.line([(x0 + k if dx < 0 else x1 - k, y0), (x0 + k if dx < 0 else x1 - k, y1)], fill=colour)
                    else:
                        draw.line([(x0, y0 + k if dy < 0 else y1 - k), (x1, y0 + k if dy < 0 else y1 - k)], fill=colour)


class RimTest(__import__("unittest").TestCase):
    """The rim goes round a run of tops, not round each cell."""

    def test_two_tops_side_by_side_have_no_line_between_them_and_a_face_ends_none(self):
        stamps = {n: {"cols": 1, "rows": 1} for n in ("top", "face", "floor")}
        pieces = [{"stamp": "top", "x": 0, "y": 1}, {"stamp": "top", "x": 1, "y": 1}, {"stamp": "face", "x": 2, "y": 1}]
        image = Image.new("RGB", (192, 192))
        rim_tops(image, {"width": 3, "height": 3, "pieces": pieces}, stamps, {"tops": ["top"], "exact": ["face"]}, 64)
        self.assertEqual(image.getpixel((0, 96)), (92, 104, 120))    # the run's west end
        self.assertEqual(image.getpixel((32, 64)), (92, 104, 120))   # its north side
        self.assertEqual(image.getpixel((64, 96)), (0, 0, 0))        # no line between the two tops
        self.assertEqual(image.getpixel((127, 96)), (0, 0, 0))       # nor against the face


class SelfTest(__import__("unittest").TestCase):
    """The class of each cell, on an in-memory set (the pictures are not needed)."""

    table = {"classes": {"pave": {"stamps": ["pave0"]}, "grass": {"stamps": ["grass0"]}},
             "props": {"house": {"mode": "key"}, "bushes": {"mode": "key", "ground": "grass"}}}
    stamps = {n: {"cols": c, "rows": r} for n, c, r in (("pave0", 2, 2), ("grass0", 2, 2), ("house", 2, 2), ("bushes", 2, 2), ("road", 1, 4))}

    def layout(self, pieces):
        return {"width": 16, "height": 16, "pieces": pieces}

    def test_a_prop_takes_the_nearest_ground_and_a_forest_belt_stands_on_grass(self):
        pieces = [{"stamp": "pave0", "x": x, "y": y} for x in range(0, 8, 2) for y in range(0, 16, 2)]
        pieces += [{"stamp": "grass0", "x": x, "y": y} for x in range(8, 16, 2) for y in range(0, 14, 2)]
        pieces += [{"stamp": "house", "x": 2, "y": 2}, {"stamp": "bushes", "x": 2, "y": 14}, {"stamp": "road", "x": 5, "y": 4}]
        grid, names, covered = class_grid(self.layout(pieces), self.stamps, self.table)
        self.assertEqual(names, ["pave", "grass"])
        self.assertEqual(grid[2][2], 0)      # the house stands on the pavement round it
        self.assertEqual(grid[14][2], 1)     # the bushes stand on grass, though the pavement is nearer
        self.assertEqual(grid[5][5], 0)      # a road's cells take the nearest ground
        self.assertTrue(covered[2][2])

    def test_the_sky_alpha_cuts_the_blue_that_touches_the_border(self):
        img = Image.new("RGB", (32, 32), (60, 120, 230))
        img.paste((230, 230, 235), (8, 8, 32, 32))
        alpha = sky_alpha(img)
        self.assertLess(alpha[1][1], 0.1)
        self.assertGreater(alpha[24][24], 0.9)


class FoamTest(__import__("unittest").TestCase):
    """The shore of a table with `foam`."""

    def test_foam_lies_on_the_water_side_of_the_shore_and_open_water_and_land_stay(self):
        water = np.zeros((64, 192), np.float32)
        water[:, 96:] = 1.0
        img = np.zeros((64, 192, 3), np.float32)
        img[:, :96], img[:, 96:] = (240, 200, 100), (20, 120, 190)
        out = shore_foam(img, water, np.random.default_rng(1), 1.0)
        self.assertGreater(out[:, 97:100].mean(), 190)  # white at the edge, in the water
        self.assertTrue(np.allclose(out[:, :40], img[:, :40], atol=1))
        self.assertTrue(np.allclose(out[:, 160:], img[:, 160:], atol=1))
        self.assertLess(out[:, 90:96, 0].mean(), 235)  # wet sand is darker


def main(argv):
    if argv and argv[0] == "--self-test":
        load = __import__("unittest").defaultTestLoader.loadTestsFromTestCase
        suite = __import__("unittest").TestSuite([load(SelfTest), load(FoamTest), load(RimTest)])
        return 0 if __import__("unittest").TextTestRunner(verbosity=1).run(suite).wasSuccessful() else 1
    if len(argv) >= 3 and argv[0] == "overlays":
        n = make_overlays(Path(argv[1]), argv[2])
        print(f"{n} overlays")
        return 0
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
