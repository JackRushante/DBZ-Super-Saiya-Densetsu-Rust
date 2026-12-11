#!/usr/bin/env python3
"""The field set `town` of "Perfect Cell" and the litter of Gingertown, cut from the chapter's own pictures.

    python tools/mods/cell-town-art.py [--pack examples/story-trunks] [--textures DIR]

`town` is the set `city` plus a few stamps of its own: cars left in a street (`stalled_v_a`, `stalled_h_b`: a piece of road with
a car on it, which `road-kit.py` paints as road), a parked car, a light plane, the airfield's terminal, fences, and two grounds
(the runway and the dry grass of an airfield, from the textures). The cars and the plane are cut from the stills 40 and 44
(`art/hd/stills/`), the clothes the people of Gingertown left from the still 40, into `art/hd/props/cell-*.png`.

Writes `tiles/town/town.toml` (tracked), `tiles/town/ground.json` (tracked) and the stamps' pictures (not tracked). The `city`
set is left as it is, so its maps are built as before. `--textures` takes folders separated by commas (`textures.py`).
"""

import json
import shutil
import sys
import tomllib
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter
from scipy import ndimage as ndi

import textures as texture_folders

HD = 64
TEXTURES = "D:/dbz-build/story-art-androids/textures,D:/dbz-build/story-art-cell/textures"


def poly_cut(img: Image.Image, origin, zoom, points) -> Image.Image:
    """The part of `img` inside a polygon traced on the crop at `origin`, `zoom` times enlarged, cut to its outline."""
    k = 4
    mask = Image.new("L", (img.width * k, img.height * k))
    ImageDraw.Draw(mask).polygon([((origin[0] + x / zoom) * k, (origin[1] + y / zoom) * k) for x, y in points], fill=255)
    out = img.convert("RGBA")
    out.putalpha(mask.resize(img.size, Image.LANCZOS))
    return out.crop(out.getchannel("A").getbbox())


def key_cut(img: Image.Image, box, limit=34) -> Image.Image:
    """What lies on the plain ground inside `box`: the pixels away from the colour of the box's rim."""
    a = np.array(img.convert("RGB").crop(box)).astype(float)
    rim = np.concatenate([a[:3].reshape(-1, 3), a[-3:].reshape(-1, 3), a[:, :3].reshape(-1, 3), a[:, -3:].reshape(-1, 3)])
    base = np.median(rim, axis=0)
    fg = np.sqrt(((a - base) ** 2).sum(2)) > limit
    fg = ndi.binary_fill_holes(ndi.binary_closing(ndi.binary_opening(fg), iterations=2))
    labels, n = ndi.label(fg)
    sizes = ndi.sum(fg, labels, range(1, n + 1))
    fg = np.isin(labels, [i + 1 for i, s in enumerate(sizes) if s > max(sizes) * 0.06])
    out = Image.fromarray(a.astype(np.uint8)).convert("RGBA")
    out.putalpha(Image.fromarray((fg * 255).astype(np.uint8)).filter(ImageFilter.GaussianBlur(0.7)))
    return out.crop(out.getchannel("A").getbbox())


def width(img: Image.Image, w: int) -> Image.Image:
    return img.resize((w, max(1, round(img.height * w / img.width))), Image.LANCZOS)


def multiple_of_4(img: Image.Image) -> Image.Image:
    out = Image.new("RGBA", ((img.width + 3) // 4 * 4, (img.height + 3) // 4 * 4))
    out.alpha_composite(img)
    return out


def plane_source(still: Image.Image) -> Image.Image:
    """The airfield's plane with the tail the running boy hides drawn in again."""
    img = still.convert("RGB").copy()
    d = ImageDraw.Draw(img)

    def p(points):
        return [(380 + x / 2, 260 + y / 2) for x, y in points]

    ink, white, red = (40, 36, 50), (226, 224, 232), (196, 36, 40)
    d.polygon(p([(250, 170), (305, 170), (350, 262), (270, 262)]), fill=white, outline=ink)
    d.polygon(p([(268, 172), (304, 172), (346, 258), (316, 258)]), fill=red)
    d.polygon(p([(262, 258), (510, 226), (510, 362), (262, 292)]), fill=white, outline=ink)
    d.polygon(p([(263, 276), (510, 268), (510, 290), (263, 283)]), fill=red)
    d.polygon(p([(180, 262), (330, 262), (326, 278), (180, 272)]), fill=white, outline=ink)
    return img


PLANE = [(18, 128), (95, 106), (660, 126), (885, 127), (920, 24), (964, 28), (966, 127), (1210, 124), (1266, 138),
         (1220, 150), (1062, 166), (1020, 190), (1020, 262), (1042, 284), (1012, 306), (1086, 412), (1068, 420), (996, 322),
         (934, 362), (938, 468), (892, 470), (884, 404), (856, 372), (762, 366), (732, 470), (680, 470), (676, 402), (660, 372),
         (560, 384), (505, 366), (262, 294), (180, 276), (180, 262), (258, 258), (248, 170), (306, 168), (352, 250), (490, 228),
         (490, 188), (380, 186), (95, 150)]
TERMINAL = [(36, 508), (140, 466), (300, 408), (456, 385), (610, 402), (700, 446), (741, 478), (741, 262), (690, 256),
            (678, 134), (733, 120), (738, 96), (760, 96), (800, 90), (880, 96), (892, 120), (938, 126), (927, 250), (898, 262),
            (898, 558), (940, 575), (968, 600), (968, 620), (40, 620), (60, 570)]
CAR_A = [(40, 300), (90, 88), (252, 92), (300, 150), (378, 262), (400, 250), (470, 80), (560, 52), (760, 46), (960, 62),
         (1012, 84), (1076, 200), (1150, 88), (1335, 80), (1362, 260), (1378, 400), (1355, 515), (1062, 546), (1060, 600),
         (1040, 676), (950, 678), (932, 612), (400, 616), (392, 680), (285, 682), (262, 600), (230, 540), (50, 524)]
CAR_B = [(95, 80), (182, 90), (198, 168), (272, 80), (352, 64), (560, 60), (632, 80), (692, 164), (724, 82), (832, 80),
         (866, 200), (866, 282), (848, 346), (736, 346), (712, 366), (708, 420), (640, 422), (624, 380), (350, 382),
         (346, 420), (280, 426), (260, 372), (194, 362), (190, 392), (130, 392), (122, 356), (54, 356), (40, 200)]


def on_canvas(el: Image.Image, cols: int, rows: int, box=None) -> Image.Image:
    """`el` standing at the bottom of `box` (in cells, x, y, w, h) of an empty stamp of cols x rows cells, with a shadow."""
    x, y, w, h = box or (0, 0, cols, rows)
    k = min(w * HD / el.width, h * HD / el.height)
    el = el.resize((max(1, round(el.width * k)), max(1, round(el.height * k))), Image.LANCZOS)
    out = Image.new("RGBA", (cols * HD, rows * HD))
    left = x * HD + (w * HD - el.width) // 2
    top = (y + h) * HD - el.height
    shadow = Image.new("RGBA", out.size)
    ImageDraw.Draw(shadow).ellipse((left + el.width * 0.04, top + el.height * 0.82, left + el.width * 0.96, top + el.height + 4),
                                   fill=(20, 16, 40, 90))
    out.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(5)))
    out.alpha_composite(el, (left, top))
    return out


def fence(vertical: bool) -> Image.Image:
    """A low fence of posts and two rails, along a row (2 cells) or a column (2 cells)."""
    img = Image.new("RGBA", (HD, 2 * HD) if vertical else (2 * HD, HD))
    d = ImageDraw.Draw(img)
    ink, light, dark = (74, 48, 34, 255), (212, 176, 122, 255), (160, 122, 82, 255)
    if vertical:
        for x in (22, 38):
            d.rectangle((x, 0, x + 5, 2 * HD), fill=dark, outline=ink)
        for y in range(6, 2 * HD, 32):
            d.rectangle((22, y, 43, y + 20), fill=light, outline=ink, width=2)
    else:
        for y in (22, 40):
            d.rectangle((0, y, 2 * HD, y + 7), fill=dark, outline=ink)
        for x in range(8, 2 * HD, 32):
            d.rectangle((x, 10, x + 14, 58), fill=light, outline=ink, width=2)
    return img


def palette_rows(path: Path) -> list:
    rows = tomllib.loads(path.read_text(encoding="utf-8"))["rows"]
    return [np.array([((c & 31) << 3 | (c & 31) >> 2, (c >> 5 & 31) << 3 | (c >> 5 & 31) >> 2,
                       (c >> 10 & 31) << 3 | (c >> 10 & 31) >> 2) for c in r], float) for r in rows]


def quantise(hd: Image.Image, rows: list):
    """The 1x picture of a stamp in the set's colours, and the palette row of each 8 x 8 quarter."""
    small = np.array(hd.convert("RGB").resize((hd.width // 4, hd.height // 4), Image.LANCZOS)).astype(float)
    out = np.zeros_like(small)
    picked = []
    for y in range(0, small.shape[0], 8):
        for x in range(0, small.shape[1], 8):
            q = small[y:y + 8, x:x + 8].reshape(-1, 3)
            best = None
            for n, row in enumerate(rows):
                d = ((q[:, None, :] - row[None, 1:, :]) ** 2).sum(2)
                err = d.min(1).sum()
                if best is None or err < best[0]:
                    best = (err, n, row[1:][d.argmin(1)])
            picked.append(best[1] + 2)
            out[y:y + 8, x:x + 8] = best[2].reshape(8, 8, 3)
    # the pieces' rows are listed row of quarters by row of quarters
    return Image.fromarray(out.astype(np.uint8)), picked


def walk_rows(cols, rows, walls) -> list:
    return [" ".join("wall" if (qx // 2, qy // 2) in walls else "free" for qx in range(cols * 2)) for qy in range(rows * 2)]


def terminal_room(pack: Path):
    """The set `room_terminal`: the clinic's room with benches where its beds are."""
    out = pack / "tiles" / "room_terminal"
    out.mkdir(parents=True, exist_ok=True)
    source = pack / "tiles" / "room_clinic"
    room = Image.open(source / "room.hd.png").convert("RGB")
    bench = room.crop((74, 808, 322, 912))
    room.paste(room.crop((362, 168, 594, 446)), (56, 168))
    room.paste(room.crop((438, 156, 662, 446)), (744, 156))
    for x in (68, 708):
        room.paste(bench, (x, 262))
    text = (source / "room_clinic.toml").read_text(encoding="utf-8")
    table = tomllib.loads(text)["stamp"][0]
    walk = [line.split() for line in table["walk"]]
    for qy in range(6, 14):
        for qx in list(range(2, 10)) + list(range(22, 30)):
            walk[qy][qx] = "wall" if 8 <= qy < 12 else "free"
    # the 1x picture and its palette rows stay the clinic's (the HD art covers them): a new one would not fit in 512 tiles
    picked = table["row"]
    room.save(out / "room.hd.png")
    for name in ("room.png", "void.png", "void.hd.png"):
        shutil.copyfile(source / name, out / name)
    void = tomllib.loads(text)["stamp"][1]
    lines = ["# The clinic's room as the waiting hall of an airfield (tools/mods/cell-town-art.py writes this file).",
             'palette = "tiles/room_clinic/room_clinic.pal.toml"']
    for name, rows, walls in (("room", picked, [" ".join(r) for r in walk]), ("void", void["row"], void["walk"])):
        lines += ["", "[[stamp]]", f'name = "{name}"', f'picture = "tiles/room_terminal/{name}.png"',
                  f'hd = "tiles/room_terminal/{name}.hd.png"', f"row = {json.dumps(rows)}", f"walk = {json.dumps(walls)}",
                  'ground = "plain"']
    (out / "room_terminal.toml").write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")


def main(argv):
    pack = Path(argv[argv.index("--pack") + 1]) if "--pack" in argv else Path("examples/story-trunks")
    textures = texture_folders.folder(argv[argv.index("--textures") + 1] if "--textures" in argv else TEXTURES)
    tiles = pack / "tiles" / "town"
    props = pack / "art" / "hd" / "props"
    tiles.mkdir(parents=True, exist_ok=True)
    props.mkdir(parents=True, exist_ok=True)
    street = Image.open(pack / "art/hd/stills/gingertown-clothes.png").convert("RGB")
    airfield = Image.open(pack / "art/hd/stills/airfield.png").convert("RGB")
    rows = palette_rows(pack / "tiles/city/city.pal.toml")
    pave = Image.open(pack / "tiles/city/pave0.hd.png").convert("RGBA")
    asphalt = Image.open(pack / "tiles/city/asphalt0.hd.png").convert("RGBA")

    def under(cols, rows_, ground):
        out = Image.new("RGBA", (cols * HD, rows_ * HD))
        for y in range(0, out.height, ground.height):
            for x in range(0, out.width, ground.width):
                out.paste(ground, (x, y))
        return out

    car_a = poly_cut(street, (140, 250), 4, CAR_A)
    car_b = poly_cut(street, (650, 250), 4, CAR_B)
    plane = poly_cut(plane_source(airfield), (380, 260), 2, PLANE)
    terminal = poly_cut(airfield, (460, 60), 3, TERMINAL)

    stamps = []  # (name, picture file stem, overlay canvas or None, ground under it, cols, rows, wall cells)
    block = lambda x0, y0, w, h: {(x, y) for y in range(y0, y0 + h) for x in range(x0, x0 + w)}
    stamps.append(("stalled_v_a", on_canvas(car_a, 5, 3, (1, 0, 3, 2)), asphalt, 5, 3, block(1, 0, 3, 2)))
    stamps.append(("stalled_h_b", on_canvas(car_b, 3, 5, (0, 1, 3, 2)), asphalt, 3, 5, block(0, 1, 3, 2)))
    stamps.append(("car_a", on_canvas(car_a, 3, 2), pave, 3, 2, block(0, 0, 3, 2)))
    stamps.append(("car_b", on_canvas(car_b, 3, 2), pave, 3, 2, block(0, 0, 3, 2)))
    stamps.append(("plane", on_canvas(plane, 7, 3), pave, 7, 3, block(0, 1, 7, 2)))
    stamps.append(("fence_h", fence(False), pave, 2, 1, block(0, 0, 2, 1)))
    stamps.append(("fence_v", fence(True), pave, 1, 2, block(0, 0, 1, 2)))
    term = on_canvas(terminal, 8, 6)
    stamps.append(("terminal_solid", term, pave, 8, 6, block(0, 0, 8, 6)))
    stamps.append(("terminal", term, pave, 8, 6, block(0, 0, 8, 6) - block(3, 4, 2, 2)))

    line = Image.new("RGBA", (2 * HD, 2 * HD))  # a dash of the runway's centre line
    ImageDraw.Draw(line).rectangle((HD - 7, 14, HD + 7, 114), fill=(244, 240, 226, 235), outline=(150, 142, 130, 255))
    stamps.append(("dash", line, pave, 2, 2, set()))

    entries = []

    def add(name, stem, cols, nrows, walls, quarter_rows):
        entries.append(
            f'\n[[stamp]]\nname = "{name}"\npicture = "tiles/town/{stem}.png"\nhd = "tiles/town/{stem}.hd.png"\n'
            f'row = {json.dumps(quarter_rows)}\nwalk = {json.dumps(walk_rows(cols, nrows, walls))}\nground = "plain"\n')

    done = {}
    for name, canvas, ground, cols, nrows, walls in stamps:
        stem = name.replace("_solid", "")
        if stem not in done:
            hd = under(cols, nrows, ground)
            hd.alpha_composite(canvas)
            one, picked = quantise(hd, rows)
            hd.convert("RGB").save(tiles / f"{stem}.hd.png")
            one.save(tiles / f"{stem}.png")
            canvas.save(tiles / f"{stem}.ov.png")
            done[stem] = picked
        add(name, stem, cols, nrows, walls, done[stem])
    for name, texture, size in (("runway0", "X-runway.png", 512), ("field0", "X-airfield-grass.png", 512),
                                ("asphalt0", "X-gingertown-street.png", 512)):
        hd = Image.open(textures / texture).convert("RGB").resize((size, size), Image.LANCZOS).crop((0, 0, 2 * HD, 2 * HD))
        if name == "runway0":  # the 1x picture is plain concrete
            hd = Image.open(textures / texture).convert("RGB").crop((60, 60, 60 + 4 * HD, 60 + 4 * HD)).resize((2 * HD, 2 * HD))
        one, picked = quantise(hd, rows)
        hd.save(tiles / f"{name}.hd.png")
        one.save(tiles / f"{name}.png")
        add(name, name, 2, 2, set(), picked)

    # narrower and lower pieces of the city's trees, to close an edge whose length is no whole number of them
    for name, cols, nrows in (("hedge_1x5", 1, 5), ("hedge_2x5", 2, 5), ("hedge_3x5", 3, 5), ("hedge_4x1", 4, 1),
                              ("hedge_4x2", 4, 2), ("hedge_4x3", 4, 3), ("hedge_4x4", 4, 4)):
        box = (0, 0, cols * HD, nrows * HD)
        hd = Image.open(pack / "tiles/city/bushes.hd.png").convert("RGB").crop(box)
        one, picked = quantise(hd, rows)
        hd.save(tiles / f"{name}.hd.png")
        one.save(tiles / f"{name}.png")
        Image.open(pack / "tiles/city/bushes.ov.png").convert("RGBA").crop(box).save(tiles / f"{name}.ov.png")
        add(name, name, cols, nrows, block(0, 0, cols, nrows), picked)

    for overlay in (pack / "tiles/city").glob("*.ov.png"):  # ground-blend.py looks for a set's overlays in its folder
        shutil.copyfile(overlay, tiles / overlay.name)

    city = (pack / "tiles/city/city.toml").read_text(encoding="utf-8")
    head = "# The set `city` and the stamps of the towns of \"Perfect Cell\" (tools/mods/cell-town-art.py writes this file).\n"
    (tiles / "town.toml").write_text(head + city.rstrip() + "\n" + "".join(entries), encoding="utf-8", newline="\n")

    table = json.loads((pack / "tiles/city/ground.json").read_text(encoding="utf-8"))
    table["classes"]["pave"].update(file="X-town-sidewalk.png", scale=0.5, calm=4, period=8)
    table["classes"]["asphalt"] = {"stamps": ["asphalt0"], "file": "X-gingertown-street.png", "scale": 0.5,
                                   "period": 8}
    table["classes"]["runway"] = {"stamps": ["runway0"], "file": "X-runway.png", "scale": 0.5, "period": 8}
    table["classes"]["field"] = {"stamps": ["field0"], "file": "X-airfield-grass.png", "scale": 0.4, "period": 8}
    for name in ("hedge_1x5", "hedge_2x5", "hedge_3x5", "hedge_4x1", "hedge_4x2", "hedge_4x3", "hedge_4x4"):
        table["props"][name] = {"mode": "key", "ground": "grass"}
    for name in ("stalled_v_a", "stalled_h_b", "car_a", "car_b", "plane", "terminal", "fence_h", "fence_v", "dash"):
        table["props"][name] = {"mode": "key"}
    (tiles / "ground.json").write_text(json.dumps(table, indent=1) + "\n", encoding="utf-8", newline="\n")

    # the litter of Gingertown and the luggage: pictures laid on the map's ground, which the party walks over
    litter = {"suit": ((0, 484, 392, 676), 132), "dress": ((430, 496, 756, 636), 112), "jacket": ((834, 484, 1024, 554), 76),
              "shoes": ((336, 432, 486, 484), 56), "hat": ((824, 396, 958, 452), 52), "handbag": ((660, 498, 760, 558), 40),
              "shopping": ((570, 370, 770, 464), 100)}
    for name, (box, w) in litter.items():
        multiple_of_4(width(key_cut(street, box), w)).save(props / f"cell-{name}.png")
    terminal_room(pack)
    # The airfield town has the same stamps as a set of its own: a set's maps share the game's 512 tiles, and the two towns
    # together need more.
    second = pack / "tiles" / "airtown"
    second.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(tiles / "town.toml", second / "airtown.toml")
    for name in ["ground.json"] + [p.name for p in tiles.glob("*.ov.png")]:
        shutil.copyfile(tiles / name, second / name)

    # two suitcases and a bag left behind, and the note on the counter of the shop with nobody in it
    luggage = Image.new("RGBA", (128, 80))
    d = ImageDraw.Draw(luggage)
    for x, y, w, h, colour in ((4, 24, 56, 48, (178, 66, 52)), (66, 40, 56, 34, (70, 104, 150)), (40, 56, 34, 22, (190, 150, 80))):
        d.rounded_rectangle((x, y, x + w, y + h), 7, fill=colour + (255,), outline=(40, 28, 34, 255), width=3)
        d.rectangle((x + w // 3, y - 8, x + 2 * w // 3, y), outline=(40, 28, 34, 255), width=3)
        d.line((x + 4, y + h // 2, x + w - 4, y + h // 2), fill=(240, 220, 170, 255), width=3)
    luggage.save(props / "cell-luggage.png")
    # record 12's two frames (a Namekian, whom no other map of the chapter shows) redrawn as the note, each as large as
    # the variant the first chapter draws there
    for frame in ("field-namekians-003", "field-namekians-004"):
        size = Image.open(next((pack / "art/hd/variants").glob(frame + ".png"))).size
        note = Image.new("RGBA", size)
        d = ImageDraw.Draw(note)
        cx, bottom = size[0] // 2, size[1] - 6
        d.polygon([(cx - 22, bottom - 22), (cx + 18, bottom - 28), (cx + 24, bottom - 4), (cx - 18, bottom)],
                  fill=(250, 246, 226, 255), outline=(50, 40, 40, 255))
        for k in range(3):
            d.line((cx - 13, bottom - 17 + k * 6, cx + 13, bottom - 21 + k * 6), fill=(90, 90, 110, 255), width=2)
        note.save(pack / "art/hd/variants" / f"{frame}-cell-note.png")

    print(f"town set: {len(entries)} stamps of its own; {len(litter)} props")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
