#!/usr/bin/env python3
"""Makes the stamps of a field tile set from source art at 4x.

Usage: `python tools/mods/field-stamps.py <layout.toml|json> [--out DIR] [--share PAL] [--max-tiles N] [--preview]`
       `python tools/mods/field-stamps.py --self-test`

The layout names the set and the rectangle of each stamp on a source picture (any size; every rectangle is a multiple
of 64 pixels, one 16 x 16 cell at 4x):

    set = "city"
    source = "sheet.png"        # a stamp may have its own `source`
    max_tiles = 40              # optional default cap for the tiles of one stamp
    lo_source = "lo.png"        # optional: the 1x pictures (and the palette rows) are made from the same rectangles of this
                                # picture instead (the HD pictures keep `source`), so that stamps whose HD art differs
                                # a little (the phases of a terrain kit) can share their tiles; a stamp may have its own

    [[stamp]]
    name = "wall"
    rect = [0, 0, 64, 64]       # x, y, w, h in source pixels; or at = [col, row] and size = [cols, rows] in cells
    row = 2                     # optional: a palette row (2 to 5), or one per 8x8 quarter (row-major)
    walk = ["wall wall", "free free"]   # optional (default all free): one string per row of quarters
    ground = "plain"            # optional: plain, raised or water; or one per cell (row-major)
    max_tiles = 8               # optional cap for this stamp

For each stamp it writes into `--out` (default: next to the layout) the format of `docs/re/data/field-tiles.md`:
`<name>.png` (the 1x picture: 16 px a cell, true colour, each pixel one of the colours 1 to 15 of its quarter's row),
`<name>@4x.png` (the HD picture), `<set>.pal.toml` (palette rows 2 to 5, 16 BGR15 words each), `<set>.toml` (the set)
and `<set>.report.txt` (also printed): tiles per stamp after the dedupe of equal and mirrored 8x8 tiles, the total
against the 512 budget, and the colours of each row.

A quarter (8x8 game pixels) takes one palette row. Rows are chosen and built from the art, except rows given by the
layout. `--share FILE` loads a palette file made by an earlier run: its filled rows are kept as they are, and quarters
that fit them use them, so sheets share rows. Colour 0 is never used (it is transparent); the other 15 colours of each row are free (the game's row 4
animation is off for a map with a field set). A stamp over its `max_tiles` has its most alike tiles merged until it fits.
"""

import argparse
import json
import sys
import tomllib
import unittest
from pathlib import Path

import numpy as np
from PIL import Image

BUDGET = 512
ROWS = (2, 3, 4, 5)
CYCLE = {}  # colours a row may not use: none, the game's row 4 animation is off for a map with a field set
LOCK_FIT = 300.0  # mean squared distance (0-255 scale, three channels) a quarter may have to a kept row
WALK_WORDS = ["free", "wall", "high_wall", "counter"] + [f"shape{n}" for n in range(6)]
GROUND = ("plain", "raised", "water")
FLIPS = 4


class Refusal(Exception):
    pass


def usable(row: int) -> list[int]:
    return [i for i in range(1, 16) if i not in CYCLE.get(row, ())]


def expand(c5):
    c5 = np.asarray(c5)
    return (c5 << 3) | (c5 >> 2)


def to_word(colour) -> int:
    r, g, b = (int(v) for v in colour)
    return (b << 10) | (g << 5) | r


def from_word(word: int) -> tuple[int, int, int]:
    return (word & 31, (word >> 5) & 31, (word >> 10) & 31)


def median_cut(pixels: np.ndarray, count: int) -> list[tuple[int, int, int]]:
    """At most `count` colours (5-bit triples) for the (n, 3) pixels."""
    colours, weights = np.unique(pixels.reshape(-1, 3), axis=0, return_counts=True)
    boxes = [(colours, weights)]
    while len(boxes) < count:
        best, spread = None, 0
        for i, (c, _) in enumerate(boxes):
            if len(c) > 1:
                s = int((c.max(axis=0) - c.min(axis=0)).max())
                if s > spread:
                    best, spread = i, s
        if best is None:
            break
        c, w = boxes.pop(best)
        axis = int(np.argmax(c.max(axis=0) - c.min(axis=0)))
        order = np.argsort(c[:, axis], kind="stable")
        c, w = c[order], w[order]
        cut = int(np.searchsorted(np.cumsum(w), w.sum() / 2.0)) + 1
        cut = min(max(cut, 1), len(c) - 1)
        boxes.append((c[:cut], w[:cut]))
        boxes.append((c[cut:], w[cut:]))
    out = []
    for c, w in boxes:
        mean = (c * w[:, None]).sum(axis=0) / w.sum()
        out.append(tuple(int(v) for v in np.rint(mean)))
    return sorted(set(out))


def nearest(pixels8: np.ndarray, palette5: list) -> tuple[np.ndarray, np.ndarray]:
    """(position in the palette, squared distance) for each of the (n, 3) pixels (0-255)."""
    pal = expand(np.array(palette5, dtype=np.int64)).astype(np.float64)
    d = ((pixels8[:, None, :] - pal[None, :, :]) ** 2).sum(axis=2)
    return d.argmin(axis=1), d.min(axis=1)


class Quarter:
    def __init__(self, rgb5: np.ndarray, forced):
        self.rgb5 = rgb5.reshape(64, 3)
        self.rgb8 = expand(self.rgb5).astype(np.float64)
        self.forced = forced
        self.row = forced
        self.idx = None  # (64,) colour numbers


def fit_error(q: Quarter, palette5) -> float:
    if not palette5:
        return float("inf")
    return float(nearest(q.rgb8, palette5)[1].sum())


def choose_rows(quarters: list[Quarter], kept: dict) -> dict:
    """Sets `row` of every quarter; returns the palette (row -> colours) of the four rows."""
    palettes = {r: list(kept.get(r, [])) for r in ROWS}
    free = [r for r in ROWS if r not in kept]
    auto = [q for q in quarters if q.forced is None]

    def rebuild():
        for r in free:
            members = [q for q in quarters if q.row == r]
            if members:
                palettes[r] = median_cut(np.concatenate([q.rgb5 for q in members]), len(usable(r)))

    # a quarter that fits a kept row is done; the others are clustered into the free rows
    pool = []
    for q in auto:
        q.row = None
        if kept:
            errs = {r: fit_error(q, kept[r]) for r in kept}
            r = min(errs, key=errs.get)
            if errs[r] / 64.0 <= LOCK_FIT:
                q.row = r
                continue
        pool.append(q)
    for q in quarters:
        if q.forced is not None:
            q.row = q.forced
    if not free:
        for q in pool:
            errs = {r: fit_error(q, palettes[r]) for r in ROWS}
            q.row = min(errs, key=errs.get)
        return palettes
    rebuild()
    # seeds: farthest first on (mean, spread) of each quarter, for the free rows that still have no colours
    feat = {id(q): np.concatenate([q.rgb8.mean(axis=0), q.rgb8.std(axis=0)]) for q in pool}
    for r in free:
        if palettes[r] or not pool:
            continue
        taken = [feat[id(q)] for q in quarters if q.row is not None and id(q) in feat]
        if not taken:
            taken = [np.mean([feat[id(q)] for q in pool], axis=0)]
        far = max(pool, key=lambda q: min(float(np.linalg.norm(feat[id(q)] - t)) for t in taken))
        far.row = r
        palettes[r] = median_cut(far.rgb5, len(usable(r)))
    for _ in range(12):
        changed = False
        for q in pool:
            errs = {r: fit_error(q, palettes[r]) for r in ROWS if palettes[r]}
            r = min(errs, key=errs.get)
            if q.row != r:
                q.row, changed = r, True
        rebuild()
        if not changed:
            break
    for q in pool:
        if q.row is None:
            q.row = free[0]
    return palettes


def row_words(row: int, palette5: list) -> list[int]:
    words = [0] * 16
    slots = usable(row)
    for i, slot in enumerate(slots):
        colour = palette5[i] if i < len(palette5) else (palette5[0] if palette5 else (0, 0, 0))
        words[slot] = to_word(colour)
    return words


def row_colours(row: int, words: list[int]) -> list[tuple[int, int, int]]:
    return sorted({from_word(words[s]) for s in usable(row)})


def quantise(q: Quarter, palette5: list, row: int) -> np.ndarray:
    pos, _ = nearest(q.rgb8, palette5)
    slots = np.array(usable(row))
    return slots[pos].astype(np.uint8)


def variants(tile: np.ndarray) -> list[np.ndarray]:
    t = tile.reshape(8, 8)
    return [t, t[:, ::-1], t[::-1, :], t[::-1, ::-1]]


def canon(tile: np.ndarray) -> bytes:
    return min(v.tobytes() for v in variants(tile))


def merge_tiles(quarters: list[Quarter], words_by_row: dict, cap: int) -> None:
    """Merges the most alike tiles of one stamp (same or mirrored copies count as one) until at most `cap` are left."""
    keys = {}
    for q in quarters:
        keys.setdefault(canon(q.idx), len(keys))
    if len(keys) <= cap:
        return
    n = len(keys)
    cls = np.zeros((n, FLIPS, 64), dtype=np.int64)
    for key, i in keys.items():
        tile = np.frombuffer(key, dtype=np.uint8).reshape(8, 8)
        for v, arr in enumerate(variants(tile)):
            cls[i, v] = arr.reshape(64)
    col8 = {}
    for r in ROWS:
        table = np.zeros((16, 3))
        for s in usable(r):
            table[s] = expand(np.array(from_word(words_by_row[r][s])))
        col8[r] = table
    qn = len(quarters)
    err = np.zeros((qn, n))
    var = np.zeros((qn, n), dtype=np.int64)
    for i, q in enumerate(quarters):
        look = col8[q.row][cls]  # (n, 4, 64, 3)
        d = ((look - q.rgb8) ** 2).sum(axis=(2, 3))
        err[i] = d.min(axis=1)
        var[i] = d.argmin(axis=1)
    home = np.array([keys[canon(q.idx)] for q in quarters])
    assign = home.copy()
    while len(set(assign.tolist())) > cap:
        onehot = np.zeros((n, qn))
        onehot[assign, np.arange(qn)] = 1.0
        s = onehot @ err
        delta = s - np.diag(s)[:, None]
        alive = np.zeros(n, dtype=bool)
        alive[assign] = True
        delta[~alive, :] = np.inf
        delta[:, ~alive] = np.inf
        np.fill_diagonal(delta, np.inf)
        x, y = np.unravel_index(np.argmin(delta), delta.shape)
        assign[assign == x] = y
    for i, q in enumerate(quarters):
        if assign[i] != home[i]:
            q.idx = cls[assign[i], var[i, assign[i]]].astype(np.uint8)


def load_layout(path: Path) -> dict:
    text = path.read_bytes()
    if path.suffix.lower() == ".json":
        return json.loads(text)
    return tomllib.loads(text.decode("utf-8"))


def parse_walk(stamp: dict, cols: int, rows: int) -> list[str]:
    walk = stamp.get("walk")
    if walk is None:
        return [" ".join(["free"] * (2 * cols))] * (2 * rows)
    if len(walk) != 2 * rows:
        raise Refusal(f"stamp {stamp['name']}: walk needs {2 * rows} strings (one per row of quarters)")
    for line in walk:
        words = line.split()
        if len(words) != 2 * cols:
            raise Refusal(f"stamp {stamp['name']}: each walk string needs {2 * cols} words")
        for word in words:
            if word not in WALK_WORDS:
                raise Refusal(f"stamp {stamp['name']}: walk value {word!r} is not one of {', '.join(WALK_WORDS)}")
    return [" ".join(line.split()) for line in walk]


def parse_ground(stamp: dict, cells: int):
    ground = stamp.get("ground", "plain")
    values = ground if isinstance(ground, list) else [ground]
    if len(values) not in (1, cells) or any(v not in GROUND for v in values):
        raise Refusal(f"stamp {stamp['name']}: ground is one of {', '.join(GROUND)}, one or one per cell")
    return ground


def parse_rows(stamp: dict, quarters: int):
    row = stamp.get("row")
    if row is None:
        return [None] * quarters
    values = row if isinstance(row, list) else [row] * quarters
    if len(values) != quarters or any(v not in ROWS for v in values):
        raise Refusal(f"stamp {stamp['name']}: row is 2 to 5, one or one per quarter ({quarters})")
    return values


def stamp_rect(stamp: dict) -> tuple[int, int, int, int]:
    if "rect" in stamp:
        x, y, w, h = stamp["rect"]
    elif "at" in stamp and "size" in stamp:
        x, y = (v * 64 for v in stamp["at"])
        w, h = (v * 64 for v in stamp["size"])
    else:
        raise Refusal(f"stamp {stamp.get('name')}: give rect or at and size")
    if w <= 0 or h <= 0 or w % 64 or h % 64:
        raise Refusal(f"stamp {stamp['name']}: the rectangle must be a multiple of 64 pixels (one cell at 4x), not {w} x {h}")
    return x, y, w, h


def toml_str(s: str) -> str:
    return json.dumps(s)


def toml_list(values) -> str:
    return "[" + ", ".join(toml_str(v) if isinstance(v, str) else str(v) for v in values) + "]"


def load_palette(path: Path) -> dict:
    data = tomllib.loads(path.read_text(encoding="utf-8"))
    kept = {}
    for row, words in zip(ROWS, data.get("rows", [])):
        if len(words) == 16 and any(words):
            kept[row] = row_colours(row, words)
    return kept


def build(layout: dict, base: Path, out: Path, share: Path | None = None, max_tiles: int | None = None,
          preview: bool = False) -> dict:
    """Makes the files; returns {report, total, stamps}. Raises Refusal."""
    set_id = layout.get("set")
    stamps = layout.get("stamp", [])
    if not set_id or not stamps:
        raise Refusal("the layout needs `set` and at least one [[stamp]]")
    names = [s.get("name") for s in stamps]
    if len(set(names)) != len(names) or not all(names):
        raise Refusal("every stamp needs its own name")
    default_cap = max_tiles if max_tiles is not None else layout.get("max_tiles")
    sources = {}
    prepared = []
    for stamp in stamps:
        src = stamp.get("source", layout.get("source"))
        if src is None:
            raise Refusal(f"stamp {stamp['name']}: no source picture")
        if src not in sources:
            image = Image.open(base / src)
            sources[src] = image.convert("RGBA")
        sheet = sources[src]
        x, y, w, h = stamp_rect(stamp)
        if x < 0 or y < 0 or x + w > sheet.width or y + h > sheet.height:
            raise Refusal(f"stamp {stamp['name']}: the rectangle is outside {src} ({sheet.width} x {sheet.height})")
        crop = sheet.crop((x, y, x + w, y + h))
        alpha = np.asarray(crop)[:, :, 3]
        clear = int((alpha < 255).sum())
        flat = Image.new("RGB", crop.size, (0, 0, 0))
        flat.paste(crop, mask=crop.getchannel("A"))
        lo_src = stamp.get("lo_source", layout.get("lo_source"))
        lo = flat
        if lo_src:  # the 1x picture is made from the same rectangle of another picture (the HD one keeps its own)
            if lo_src not in sources:
                sources[lo_src] = Image.open(base / lo_src).convert("RGBA")
            lo_crop = sources[lo_src].crop((x, y, x + w, y + h))
            lo = Image.new("RGB", lo_crop.size, (0, 0, 0))
            lo.paste(lo_crop, mask=lo_crop.getchannel("A"))
        cols, rows = w // 64, h // 64
        forced = parse_rows(stamp, 4 * cols * rows)
        walk = parse_walk(stamp, cols, rows)
        ground = parse_ground(stamp, cols * rows)
        small = np.asarray(lo, dtype=np.float64).reshape(h // 4, 4, w // 4, 4, 3).mean(axis=(1, 3))
        rgb5 = np.clip(np.rint(small / 255.0 * 31.0), 0, 31).astype(np.int64)
        qs = []
        for qy in range(2 * rows):
            for qx in range(2 * cols):
                qs.append(Quarter(rgb5[qy * 8:qy * 8 + 8, qx * 8:qx * 8 + 8], forced[qy * 2 * cols + qx]))
        prepared.append(dict(stamp=stamp, hd=flat, cols=cols, rows=rows, walk=walk, ground=ground, quarters=qs,
                             clear=clear, cap=stamp.get("max_tiles", default_cap)))
    allq = [q for p in prepared for q in p["quarters"]]
    kept = load_palette(share) if share is not None and share.exists() else {}
    palettes = choose_rows(allq, kept)
    words_by_row = {r: row_words(r, palettes[r]) for r in ROWS}
    for r in ROWS:
        palettes[r] = row_colours(r, words_by_row[r]) if palettes[r] else []
    # quantise with the colours as written (duplicates of colour 1 fill unused numbers)
    for q in allq:
        pal = palettes[q.row]
        if not pal:
            raise Refusal(f"a quarter was given row {q.row}, which has no colours")
        q.idx = quantise(q, pal, q.row)
    lines = []
    total_keys = set()
    out.mkdir(parents=True, exist_ok=True)
    set_lines = [f'palette = {toml_str(set_id + ".pal.toml")}', ""]
    summary = []
    for p in prepared:
        stamp, qs = p["stamp"], p["quarters"]
        if p["cap"]:
            merge_tiles(qs, words_by_row, int(p["cap"]))
        keys = {canon(q.idx) for q in qs}
        total_keys |= keys
        summary.append((stamp["name"], len(qs), len(keys), p["clear"]))
        w, h = p["cols"] * 16, p["rows"] * 16
        used = [q.row for q in qs]
        # The 1x picture is true colour: each pixel is exactly a colour of its quarter's row, which is how the pack's
        # builder (`ssd_mod::field_set`) reads it back.
        rgb = np.zeros((h, w, 3), dtype=np.uint8)
        for i, q in enumerate(qs):
            qx, qy = i % (2 * p["cols"]), i // (2 * p["cols"])
            look = np.array([expand(np.array(from_word(wd))) for wd in words_by_row[q.row]], dtype=np.uint8)
            rgb[qy * 8:qy * 8 + 8, qx * 8:qx * 8 + 8] = look[q.idx.reshape(8, 8)]
        Image.fromarray(rgb).save(out / f"{stamp['name']}.png")
        p["hd"].save(out / f"{stamp['name']}@4x.png")
        if preview:
            Image.fromarray(rgb).save(out / f"{stamp['name']}.preview.png")
        row_field = used[0] if len(set(used)) == 1 else used
        set_lines += [
            "[[stamp]]",
            f"name = {toml_str(stamp['name'])}",
            f"picture = {toml_str(stamp['name'] + '.png')}",
            f"hd = {toml_str(stamp['name'] + '@4x.png')}",
            f"row = {toml_list(row_field) if isinstance(row_field, list) else row_field}",
            f"walk = {toml_list(p['walk'])}",
            f"ground = {toml_list(p['ground']) if isinstance(p['ground'], list) else toml_str(p['ground'])}",
            "",
        ]
    (out / f"{set_id}.toml").write_text("\n".join(set_lines), encoding="utf-8", newline="\n")
    pal_lines = ["# Palette rows 2 to 5, 16 BGR15 words each (colour 0 of a row is transparent and unused).", "rows = ["]
    pal_lines += [f"    {toml_list(words_by_row[r])}," for r in ROWS] + ["]", ""]
    (out / f"{set_id}.pal.toml").write_text("\n".join(pal_lines), encoding="utf-8", newline="\n")
    lines.append(f"set {set_id}: {len(prepared)} stamps")
    lines.append(f"{'stamp':<20}{'quarters':>9}{'tiles':>7}")
    for name, quarters, tiles, clear in summary:
        lines.append(f"{name:<20}{quarters:>9}{tiles:>7}" + (f"   ({clear} transparent pixels were flattened on black)" if clear else ""))
    total = len(total_keys)
    lines.append(f"total after dedupe over the set: {total} of {BUDGET}"
                 + ("" if total <= BUDGET else f"  OVER BY {total - BUDGET}")
                 + "  (the original blocks a map also uses are not counted)")
    for r in ROWS:
        n = len(palettes[r])
        lines.append(f"row {r}: {n} of {len(usable(r))} colours" + (" (colours 1, 11, 12 are the game's cycle)" if r in CYCLE else ""))
    report = "\n".join(lines)
    (out / f"{set_id}.report.txt").write_text(report + "\n", encoding="utf-8", newline="\n")
    return dict(report=report, total=total, stamps={n: t for n, _, t, _ in summary})


class SelfTest(unittest.TestCase):
    def setUp(self):
        import tempfile
        self._dir = tempfile.TemporaryDirectory()
        self.dir = Path(self._dir.name)

    def tearDown(self):
        self._dir.cleanup()

    def sheet(self, width, height, paint):
        a = np.zeros((height, width, 4), dtype=np.uint8)
        a[:, :, 3] = 255
        paint(a)
        Image.fromarray(a).save(self.dir / "s.png")

    def run_layout(self, stamps, **extra):
        layout = dict(set="t", source="s.png", stamp=stamps, **extra)
        return build(layout, self.dir, self.dir / "out", **{k: v for k, v in extra.items() if k in ("share",)})

    def picture(self, name):
        return np.asarray(Image.open(self.dir / "out" / f"{name}.png"))

    def test_flat_stamp_is_one_tile(self):
        self.sheet(64, 64, lambda a: a.__setitem__((slice(None), slice(None), slice(0, 3)), (200, 100, 50)))
        r = self.run_layout([dict(name="flat", rect=[0, 0, 64, 64])])
        self.assertEqual(r["stamps"]["flat"], 1)
        pic = self.picture("flat")
        self.assertEqual(pic.shape, (16, 16, 3))
        rows = tomllib.loads((self.dir / "out" / "t.pal.toml").read_text())["rows"]
        colours = {from_word(w) for row in rows for w in row if w}
        self.assertTrue(all(tuple(int(v) >> 3 for v in px) in colours for px in pic.reshape(-1, 3)))
        for f in ("flat.png", "flat@4x.png", "t.toml", "t.pal.toml", "t.report.txt"):
            self.assertTrue((self.dir / "out" / f).exists(), f)
        data = tomllib.loads((self.dir / "out" / "t.toml").read_text())
        self.assertEqual(data["stamp"][0]["hd"], "flat@4x.png")
        self.assertEqual(data["stamp"][0]["walk"], ["free free", "free free"])
        self.assertEqual(data["stamp"][0]["ground"], "plain")
        self.assertEqual(Image.open(self.dir / "out" / "flat@4x.png").size, (64, 64))

    def test_mirrored_tiles_count_once(self):
        def paint(a):
            for y in range(64):
                for x in range(32):
                    a[y, x, :3] = (255, 255, 255) if x * 2 > y else (0, 0, 0)
                    a[y, 63 - x, :3] = a[y, x, :3]
        self.sheet(64, 64, paint)
        r = self.run_layout([dict(name="m", rect=[0, 0, 64, 64], row=2)])
        self.assertEqual(r["stamps"]["m"], 2)  # the top half and the bottom half differ, mirrors are one

    def test_colour_limits_and_row_four(self):
        rng = np.random.default_rng(1)
        self.sheet(128, 64, lambda a: a.__setitem__((slice(None), slice(None), slice(0, 3)), rng.integers(0, 256, (64, 128, 3))))
        self.run_layout([dict(name="n", rect=[0, 0, 128, 64], row=4)])
        pic = self.picture("n")
        rows = tomllib.loads((self.dir / "out" / "t.pal.toml").read_text())["rows"]
        self.assertEqual(len(rows), 4)
        self.assertTrue(all(len(r) == 16 for r in rows))
        four = rows[2]
        self.assertEqual(four[0], 0, four)  # transparent; the row's other 15 colours are free (its animation is off)
        allowed = {from_word(four[s]) for s in range(1, 16) if four[s]}
        self.assertTrue(all(tuple(int(v) >> 3 for v in px) in allowed for px in pic.reshape(-1, 3)))

    def test_rows_are_chosen_per_quarter(self):
        def paint(a):
            a[:, :32, :3] = (250, 0, 0)
            a[:, 32:, :3] = (0, 0, 250)
        self.sheet(64, 64, paint)
        self.run_layout([dict(name="rb", rect=[0, 0, 64, 64])])
        row = tomllib.loads((self.dir / "out" / "t.toml").read_text())["stamp"][0]["row"]
        self.assertIsInstance(row, list)
        self.assertEqual(len(row), 4)
        self.assertEqual(row[0], row[2])
        self.assertNotEqual(row[0], row[1])

    def test_cap_merges_tiles(self):
        def paint(a):
            for y in range(128):
                for x in range(128):
                    a[y, x, :3] = (x * 2 % 256, y * 2 % 256, (x + y) % 256)
        self.sheet(128, 128, paint)
        free = self.run_layout([dict(name="g", rect=[0, 0, 128, 128], row=2)])["stamps"]["g"]
        capped = self.run_layout([dict(name="g", rect=[0, 0, 128, 128], row=2, max_tiles=5)])["stamps"]["g"]
        self.assertGreater(free, 5)
        self.assertLessEqual(capped, 5)

    def test_a_lo_source_gives_the_1x_picture_and_the_hd_picture_keeps_its_own(self):
        def noisy(a):
            rng = np.random.default_rng(4)
            a[:, :, :3] = rng.integers(0, 256, (64, 64, 3))
        self.sheet(64, 64, noisy)
        lo = np.zeros((64, 64, 4), dtype=np.uint8)
        lo[:, :, 3] = 255
        lo[:, :, :3] = (90, 120, 60)
        Image.fromarray(lo).save(self.dir / "lo.png")
        r = self.run_layout([dict(name="p", rect=[0, 0, 64, 64])], lo_source="lo.png")
        self.assertEqual(r["stamps"]["p"], 1)  # the flat 1x source is one tile, the noisy HD picture would be many
        hd = np.asarray(Image.open(self.dir / "out" / "p@4x.png"))
        self.assertGreater(hd.reshape(-1, 3).std(axis=0).min(), 30)

    def test_share_keeps_rows(self):
        self.sheet(64, 64, lambda a: a.__setitem__((slice(None), slice(None), slice(0, 3)), (200, 100, 50)))
        self.run_layout([dict(name="a", rect=[0, 0, 64, 64])])
        first = (self.dir / "out" / "t.pal.toml").read_text()
        shared = self.dir / "first.pal.toml"
        shared.write_text(first)
        self.sheet(64, 64, lambda a: a.__setitem__((slice(None), slice(None), slice(0, 3)), (205, 98, 52)))
        self.run_layout([dict(name="b", rect=[0, 0, 64, 64])], share=shared)
        self.assertEqual((self.dir / "out" / "t.pal.toml").read_text(), first)

    def test_refusals(self):
        self.sheet(128, 128, lambda a: None)
        for stamp in (dict(name="x", rect=[0, 0, 60, 64]),
                      dict(name="x", rect=[0, 0, 64, 64], walk=["exit free", "free free"]),
                      dict(name="x", rect=[0, 0, 64, 64], walk=["free free"]),
                      dict(name="x", rect=[0, 0, 64, 64], row=7),
                      dict(name="x", rect=[64, 64, 128, 64]),
                      dict(name="x", rect=[0, 0, 64, 64], ground="lava")):
            with self.assertRaises(Refusal, msg=str(stamp)):
                self.run_layout([stamp])


def main() -> int:
    parser = argparse.ArgumentParser(description="Makes the stamps of a field tile set from art at 4x.")
    parser.add_argument("layout", nargs="?")
    parser.add_argument("--out")
    parser.add_argument("--share", help="a palette file of an earlier run: its filled rows are kept")
    parser.add_argument("--max-tiles", type=int, help="default cap for the tiles of one stamp")
    parser.add_argument("--preview", action="store_true", help="also write <name>.preview.png (a copy of the 1x picture)")
    parser.add_argument("--self-test", action="store_true")
    args = parser.parse_args()
    if args.self_test:
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(SelfTest)
        return 0 if unittest.TextTestRunner(verbosity=1).run(suite).wasSuccessful() else 1
    if not args.layout:
        parser.error("give a layout or --self-test")
    path = Path(args.layout)
    try:
        result = build(load_layout(path), path.parent, Path(args.out) if args.out else path.parent,
                       Path(args.share) if args.share else None, args.max_tiles, args.preview)
    except Refusal as e:
        print(f"refused: {e}", file=sys.stderr)
        return 2
    print(result["report"])
    return 0 if result["total"] <= BUDGET else 1


if __name__ == "__main__":
    sys.exit(main())
