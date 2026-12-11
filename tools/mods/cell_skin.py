"""The look of the maps of "Perfect Cell" that a field set alone does not give: Gero's basement (94: older floors, less
light) and the canyon in the storm (95: wet dark rock and mud, rain pools in the craters). The map builder
(`cell-lab-maps.py`) and the check (`map-verify.py`) both draw with this module, so the art stays the map's picture.

The textures are the chapter's own (`X-basement-*.png`, `X-canyon-*.png`), taken from the folder given, else from the
cell art folder."""

from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter
from scipy import ndimage as ndi

CELL_TEXTURES = Path("D:/dbz-build/story-art-cell/textures")
BASEMENT, CANYON = 94, 95
VOID, COAST, LOOKOUT = 100, 103, 104
# The balustrade of the Lookout's four diagonal corner pieces, as a band of their pictures (192 pixels, three cells): the
# slope of its line, and its upper and lower edge at x = 0; `rim_ne` and `rim_se` are the mirrors of the western ones.
RIM = 192
RIM_BANDS = {"rim_nw": (-0.9, 154, 190), "rim_sw": (0.94, -23, 24)}


def texture(textures, name: str) -> Path:
    for folder in ([Path(textures)] if textures else []) + [CELL_TEXTURES]:
        if (folder / name).is_file():
            return folder / name
    raise SystemExit(f"no texture {name} (--textures)")


def ground(mid, blend, layout, stamps, pack: Path, field_set: str, hd_px: int, textures):
    """`ground-blend.py`'s picture of a set with a continuous ground, with the basement's own floors on map 94."""
    if mid == COAST:
        return cliffs(blend.compose(layout, stamps, pack, field_set, hd_px, textures), layout, stamps, hd_px)
    if mid == LOOKOUT:
        return corners(blend, layout, stamps, pack, field_set, hd_px, textures)
    if mid != BASEMENT:
        return blend.compose(layout, stamps, pack, field_set, hd_px, textures)
    if not textures or not (Path(textures) / "X-rockmass.png").is_file():
        raise SystemExit("map 94 needs the textures folder of The Androids (--textures)")
    load = blend.load_table

    def basement_table(*args):
        table = load(*args)
        for name, file in (("steel", "X-basement-plates.png"), ("cave", "X-basement-concrete.png")):
            table["classes"][name] = {"stamps": table["classes"][name]["stamps"], "wrap": True, "period": 8,
                                      "file": str(texture(textures, file).resolve())}
        return table

    blend.load_table = basement_table
    try:
        return blend.compose(layout, stamps, pack, field_set, hd_px, textures)
    finally:
        blend.load_table = load

def rim_side(name: str):
    """Over a corner piece's picture: the pixels of the balustrade's band, and those beyond it, on the side of the sky."""
    slope, upper, lower = RIM_BANDS["rim_nw" if name in ("rim_nw", "rim_ne") else "rim_sw"]
    y, x = np.mgrid[0:RIM, 0:RIM].astype(np.float32)
    if name in ("rim_ne", "rim_se"):
        x = RIM - 1 - x
    d = y - slope * x
    middle = (upper + lower) / 2
    return (d >= upper) & (d <= lower), (d < middle) if name in ("rim_nw", "rim_ne") else (d > middle)


def rim_overlays(pack: Path, source: str, field_set: str) -> None:
    """Writes the corner pieces' overlays of `field_set`: the balustrade alone, cut from the pictures of the set `source` by
    its place (a cut by the sky's colour takes the shaded marble of the balustrade with it, and leaves the picture's own
    floor, whose grid is not the map's)."""
    for name in ("rim_nw", "rim_ne", "rim_sw", "rim_se"):
        picture = Image.open(pack / "tiles" / source / f"{name}.hd.png").convert("RGBA")
        band, _ = rim_side(name)
        alpha = ndi.gaussian_filter(band.astype(np.float32), 0.8)
        picture.putalpha(Image.fromarray(np.clip(alpha * 255, 0, 255).astype(np.uint8)))
        picture.save(pack / "tiles" / field_set / f"{name}.ov.png")


def corners(blend, layout, stamps, pack: Path, field_set: str, hd_px: int, textures):
    """Map 104: under each corner piece the map's own marble lies inside the balustrade and its clouds outside it."""
    load = blend.load_table

    def composed(ground: str) -> Image.Image:
        def table(*args):
            out = load(*args)
            for name in ("rim_nw", "rim_ne", "rim_sw", "rim_se"):
                out["props"][name] = {**out["props"][name], "ground": ground}
            return out

        blend.load_table = table
        try:
            return blend.compose(layout, stamps, pack, field_set, hd_px, textures).convert("RGB")
        finally:
            blend.load_table = load

    inside, outside = composed("marble"), composed("cloud")
    for piece in layout["pieces"]:
        name = piece["stamp"]
        if not name.startswith("rim_") or name == "rim_curb":
            continue
        size = RIM * hd_px // 64
        at = (piece["x"] * hd_px, piece["y"] * hd_px)
        box = (*at, at[0] + size, at[1] + size)
        band, sky = rim_side(name)
        mask = Image.fromarray((sky & ~band).astype(np.uint8) * 255).resize((size, size), Image.LANCZOS)
        inside.paste(outside.crop(box), at, mask)
    return inside


def finish(mid, image: Image.Image, craters, textures, walls=()) -> Image.Image:
    """The composed picture of map `mid` with its light and weather. `craters` are the cells (x, y) of the top left
    corner of each crater piece (3 x 3 cells): rain has filled them. `walls` are the cells of the canyon's plateaus, which
    stand dark and high and shade the floor under them."""
    if mid == BASEMENT:
        a = np.asarray(image.convert("RGB"), np.float32) * np.array([0.70, 0.73, 0.74], np.float32)
        return Image.fromarray(np.clip(a, 0, 255).astype(np.uint8))
    if mid == VOID:
        return haze(image)
    if mid != CANYON:
        return image
    a = np.asarray(image.convert("RGB"), np.float32)
    h, w = a.shape[:2]
    lum = a @ np.array([0.30, 0.55, 0.15], np.float32)
    # brown is the floor (mud), yellow and olive the rock and the track on it
    brown = ndi.gaussian_filter((a[..., 1] < 0.80 * a[..., 0]).astype(np.float32), 1.5)
    out = np.zeros_like(a)
    for name, weight, mean, gain in (("X-canyon-mud.png", brown, 112.0, 1.0), ("X-canyon-rock.png", 1 - brown, 170.0, 1.05)):
        tex = np.asarray(Image.open(texture(textures, name)).convert("RGB").resize((512, 512), Image.LANCZOS), np.float32)
        tex = np.tile(tex, (h // 512 + 1, w // 512 + 1, 1))[:h, :w]
        shade = np.clip(lum / mean, 0.25, 1.7)[..., None]
        out += weight[..., None] * tex * shade * gain
    high = np.zeros((h // 64, w // 64), np.float32)
    for x, y in walls:
        high[y, x] = 1.0
    high = ndi.gaussian_filter(np.kron(high, np.ones((64, 64), np.float32)), 5)
    shadow = np.clip(ndi.shift(ndi.gaussian_filter(high, 18), (30, 22), order=0, mode="nearest") - high, 0, 1)
    out *= (1 - 0.34 * high * (1 - brown) - 0.45 * shadow)[..., None]
    picture = Image.fromarray(np.clip(out, 0, 255).astype(np.uint8)).convert("RGBA")
    water = Image.new("RGBA", picture.size, (0, 0, 0, 0))
    draw = ImageDraw.Draw(water)
    for x, y in craters:
        rng = np.random.default_rng(x * 100 + y)
        cx, cy = (x + 1.5) * 64, (y + 1.55) * 64
        angles = np.linspace(0, 2 * np.pi, 28, endpoint=False)
        reach = 1 + ndi.gaussian_filter1d(rng.uniform(-0.35, 0.35, len(angles)), 1.0, mode="wrap")
        draw.polygon([(cx + np.cos(t) * r * 70, cy + np.sin(t) * r * 52) for t, r in zip(angles, reach)],
                     fill=(40, 56, 78, 225))
        for _ in range(9):  # drops on the water
            dx, dy, r = rng.uniform(-40, 40), rng.uniform(-28, 28), rng.uniform(5, 12)
            draw.arc([cx + dx - r, cy + dy - r * 0.45, cx + dx + r, cy + dy + r * 0.45], 200, 340,
                     fill=(158, 182, 208, 170), width=2)
    picture.alpha_composite(water.filter(ImageFilter.GaussianBlur(1.2)))
    return picture.convert("RGB")


def haze(image: Image.Image) -> Image.Image:
    """The white void of the Room (map 100): away from the middle the floor is lost in a blue-white glare."""
    a = np.asarray(image.convert("RGB"), np.float32)
    h, w = a.shape[:2]
    y, x = np.ogrid[0:h, 0:w]
    # the walked ground is the ellipse of 19 x 17 cells round the cell (24, 25)
    r = np.hypot((x / 64 - 24) / 19, (y / 64 - 25) / 17).astype(np.float32)
    far = np.clip((r - 0.62) / 0.5, 0, 1)[..., None]
    out = a * (1 - far) + np.array([208, 222, 252], np.float32) * far
    glare = np.clip((r - 1.15) / 0.4, 0, 1)[..., None]
    out = out * (1 - glare) + np.array([236, 243, 255], np.float32) * glare
    return Image.fromarray(np.clip(out, 0, 255).astype(np.uint8))


def cliffs(image: Image.Image, layout, stamps, hd_px: int) -> Image.Image:
    """The cliffs of the rocky coast (map 103): the pieces `cliff_a` and `cliff_b` are a high top, `rock_low` its face."""
    a = np.asarray(image.convert("RGB"), np.float32)
    h, w = a.shape[:2]
    cells = {name: np.zeros((layout["height"], layout["width"]), np.float32) for name in ("top", "face")}
    for p in layout["pieces"]:
        # a rock or a tree on a cliff's top (`_up`) stands on the top too
        high = p["stamp"].startswith("cliff_") or p["stamp"].endswith("_up")
        kind = "face" if p["stamp"] == "rock_low" else "top" if high else None
        if kind:
            info = stamps[p["stamp"]]
            cells[kind][p["y"]:p["y"] + info["rows"], p["x"]:p["x"] + info["cols"]] = 1
    rng = np.random.default_rng(103)
    # a ragged outline: the picture is looked up a few pixels aside
    dy, dx = (ndi.gaussian_filter(rng.standard_normal((h, w)).astype(np.float32), 7) for _ in range(2))
    yy, xx = np.mgrid[0:h, 0:w]
    yy = np.clip(yy + (dy / dy.std() * 5).astype(int), 0, h - 1)
    xx = np.clip(xx + (dx / dx.std() * 5).astype(int), 0, w - 1)
    top, face = (np.kron(cells[n], np.ones((hd_px, hd_px), np.float32))[yy, xx] for n in ("top", "face"))
    mass = np.maximum(top, face)
    streak = ndi.gaussian_filter(rng.standard_normal((h, w)).astype(np.float32), (22, 2.5))
    streak /= streak.std()
    out = a * (1 - top[..., None]) + (a * 0.75 + np.array([86, 72, 52], np.float32)) * top[..., None]
    wall = a * (0.55 + 0.11 * np.clip(streak, -2, 2))[..., None]
    out = out * (1 - face[..., None]) + wall * face[..., None]
    # the lit rim along the top's edge, a dark foot and the shadow on the ground
    rim = np.clip(top - ndi.shift(top, (-7, 0), order=0, mode="nearest"), 0, 1)
    edge = np.clip(mass - ndi.minimum_filter(mass, 7), 0, 1)
    shadow = np.clip(ndi.shift(ndi.gaussian_filter(mass, 12), (26, 14), order=0, mode="nearest") - mass, 0, 1)
    out += rim[..., None] * 62
    out *= (1 - 0.45 * edge - 0.5 * shadow)[..., None]
    return Image.fromarray(np.clip(out, 0, 255).astype(np.uint8))
