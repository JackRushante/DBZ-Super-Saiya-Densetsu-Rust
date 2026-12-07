#!/usr/bin/env python3
"""Terrain kits (autotiles) for natural field maps: plateaus and canyons, paths, streams and ponds, fields, cave walls.

    python tools/mods/terrain-kit.py make <set> <sheets folder> <textures folder> <work folder> [--pack TILES/SET] [--designer DIR] [--pictures DIR]
    python tools/mods/terrain-kit.py --self-test

`make` draws the set's stamps (wild, country or cave), runs `field-stamps.py` on them, installs the set into the pack's
`tiles/<set>` folder (with `terrains.json`, the kit's table that `layout-to-map.py` reads) and writes the designer's folder.

A kit is made of seamless textures (one base and one for each terrain), not of painted rectangles, so a designer draws free-form
shapes and `layout-to-map.py` picks the pieces. The pieces are stamps of the set (`field-stamps.py` makes the set from them).

How a terrain is drawn (the scheme, "blob" with 47 cases):

* A map is a grid of cells of 16 x 16 pixels (64 at HD). A terrain is a mask of cells ("#"). Each cell of the mask is one
  of 47 pieces, chosen by its 8 neighbours: the four sides (N, E, S, W) and each corner (NE, SE, SW, NW), where a corner counts
  only when both of its sides are in the mask (the other corners cannot change the picture). The piece shows the terrain
  inside a contour that lies `inset` pixels inside the cell's border, with rounded corners and a wiggle, and the cell's
  base ground (or the terrain below) in the margin between the contour and the border, so a contour never touches a
  neighbour that is not in the mask, and two cells of the mask join along any shared side.
* The contour is the same function of the pixel's place in every piece, so pieces join without seams: the signed distance to it
  is computed from the 3 x 3 cells around a piece, and the wiggle is a noise that does not depend on the piece.
* A texture repeats every `P` cells (the set's period: 2 or 3). A piece is a stamp of `P x P` cells, one cell for each phase
  `(x mod P, y mod P)` of the map's position, so the texture runs on across the pieces and the base. The resolver picks the
  cell of the stamp by the position. The 1x picture of a stamp is the same for every phase (flat colours), so the phases cost
  one set of tiles.
* A *raised* terrain (a plateau, a rock wall) has a top (the mask) and a face of `face_h` cells (1 or 2) added below the
  mask's southern edge, so the footprint is the mask and the face cells under it. Pieces: the top, the first and the second
  face row, with the face's ends and its foot drawn and, where a face meets a higher cell at its side, a shaded crease.
  A face needs `face_h` free cells under the mask; where there are fewer the face is cut short (the check says so).
* Terrains do not touch each other's pieces: the cell belongs to the highest `z` terrain whose footprint holds it, and a
  lower terrain sees that cell as outside its own mask (its contour and the neighbour's contour then leave a strip of base
  ground between them).
* Props (a building, a tree) are ordinary stamps cut from the sheets with their background removed and laid on the base
  texture; they come in `P x P` phases too (`name~ab`), and the resolver picks the one whose texture continues the base.
"""

import json
import re
import sys
import unittest
from pathlib import Path

import numpy as np
from PIL import Image
from scipy import ndimage as ndi

CELL = 64
N, E, S, W, NE, SE, SW, NW = 1, 2, 4, 8, 16, 32, 64, 128
LIGHT = np.array([-0.62, -0.78])  # towards the light, (x, y): from the north-west


def canon(m: int) -> int:
    """A corner counts only when both its sides are set; the others are set, so equal pictures get one key."""
    out = m & 15
    for sides, diag in ((N | E, NE), (E | S, SE), (S | W, SW), (W | N, NW)):
        out |= (m & diag) if (m & sides) == sides else diag
    return out


BLOB = sorted({canon(m) for m in range(256)})  # 47 keys


class Refusal(Exception):
    pass


# ---------------------------------------------------------------------------------------------------------------------
# Textures

def _autocorr_period(profile: np.ndarray, lo=20, hi=320):
    p = profile - profile.mean()
    n = len(p)
    f = np.fft.rfft(p, 2 * n)
    ac = np.fft.irfft(f * np.conj(f))[:n]
    hi = min(hi, n // 2)
    if hi <= lo or ac[0] <= 0:
        return None
    lag = int(np.argmax(ac[lo:hi])) + lo
    return lag if ac[lag] > 0.35 * ac[0] else None


def load_texture(path: Path, size: int, scale: float, periodic=False, anchor=(0.5, 0.5), feather=24, wrap_y=True,
                 size_y=None, calm=0.0) -> np.ndarray:
    """A seamless `size` x `size_y` float texture (0-255) from a painted picture: scaled, cut where the left and right edges (and the
    top and bottom) differ least, and feathered across the cut. With `periodic` (rows, furrows) the picture is first scaled so that
    its period along each axis fits the size a whole number of times. `calm` softens the strongest details (a stone, a crack)."""
    size_y = size_y or size
    im = path.convert("RGB") if isinstance(path, Image.Image) else Image.open(path).convert("RGB")
    a = np.asarray(im, dtype=np.float64)
    sx = sy = scale
    if periodic:
        lum = a.mean(axis=2)
        for axis in (0, 1):
            prof = np.abs(np.diff(lum, axis=axis)).mean(axis=1 - axis)  # texture edges along the axis
            p = _autocorr_period(prof)
            if p:
                want = (size_y if axis == 0 else size)
                k = max(1, round(want / (p * scale)))
                s = want / (p * k)
                if axis == 0:
                    sy = s
                else:
                    sx = s
    w, h = max(size + feather + 2, round(im.width * sx)), max(size_y + feather + 2, round(im.height * sy))
    big = np.asarray(im.resize((w, h), Image.LANCZOS), dtype=np.float64)
    best = None
    step = 8
    ys = range(0, h - size_y - feather, step)
    xs = range(0, w - size - feather, step)
    ay, ax = anchor
    for y0 in ys:
        for x0 in xs:
            win = big[y0:y0 + size_y, x0:x0 + size]
            cost = np.abs(win[:, 0] - win[:, -1]).mean() + (np.abs(win[0] - win[-1]).mean() if wrap_y else 0)
            cost += 0.002 * (abs(y0 / max(1, h - size_y) - ay) + abs(x0 / max(1, w - size) - ax)) * 255
            if best is None or cost < best[0]:
                best = (cost, y0, x0)
    _, y0, x0 = best
    ext = big[y0:y0 + size_y + feather, x0:x0 + size + feather]
    t = ((np.arange(feather) + 0.5) / feather)[None, :, None]
    res = ext[:, :size].copy()
    res[:, :feather] = (1 - t) * ext[:, size:size + feather] + t * ext[:, :feather]
    if wrap_y:
        t = ((np.arange(feather) + 0.5) / feather)[:, None, None]
        out = res[:size_y].copy()
        out[:feather] = (1 - t) * res[size_y:size_y + feather] + t * res[:feather]
        res = out
    else:
        res = res[:size_y]
    if calm:  # soft-clip what stands out from its surroundings, so that a repeat shows less
        mean = ndi.gaussian_filter(res, (5, 5, 0), mode="wrap" if wrap_y else "nearest")
        res = mean + calm * np.tanh((res - mean) / calm)
    return res


def periodic_noise(size: int, seed: int, sigma: float) -> np.ndarray:
    """A noise with zero mean and unit deviation that repeats every `size` pixels each way."""
    rng = np.random.default_rng(seed)
    n = ndi.gaussian_filter(rng.standard_normal((size, size)), sigma, mode="wrap")
    return (n - n.mean()) / (n.std() + 1e-9)


def tint(a: np.ndarray, mul=1.0, sat=1.0, shift=(0, 0, 0)) -> np.ndarray:
    g = a.mean(axis=2, keepdims=True)
    return np.clip((g + (a - g) * sat) * mul + np.array(shift), 0, 255)


# ---------------------------------------------------------------------------------------------------------------------
# The contour of a piece

_FIELDS = {}


def piece_field(key: int, inset: float, rho: float, rho_c: float):
    """(t, normal x, normal y) over the 3 x 3 cells around a piece of case `key`: `t` is the signed distance in pixels to the
    contour (positive inside the terrain), the normal points out of the terrain. Rounding: the terrain is eroded by `inset`,
    opened by `rho` (convex corners) and closed by `rho_c` (inner corners)."""
    ck = (key, inset, rho, rho_c)
    if ck in _FIELDS:
        return _FIELDS[ck]
    inside = np.zeros((3, 3), bool)
    inside[1, 1] = True
    for bit, (dy, dx) in ((N, (0, 1)), (E, (1, 2)), (S, (2, 1)), (W, (1, 0)), (NE, (0, 2)), (SE, (2, 2)), (SW, (2, 0)),
                          (NW, (0, 0))):
        inside[dy, dx] = bool(key & bit)
    m = np.kron(inside, np.ones((CELL, CELL), bool))
    pad = 64
    mp = np.pad(m, pad, mode="edge")  # the world goes on past the canvas as its edge cells say
    dist_in = ndi.distance_transform_edt(mp)
    e = dist_in > inset

    def edt_in(x):
        return ndi.distance_transform_edt(x)

    if rho > 0:  # opening: erode by rho, dilate back
        core = edt_in(e) > rho
        e = edt_in(~core) <= rho
    if rho_c > 0:  # closing
        grown = edt_in(~e) <= rho_c
        e = edt_in(grown) > rho_c
        e = e | (edt_in(grown) > rho_c)
    t = edt_in(e) - edt_in(~e)
    t = ndi.gaussian_filter(t, 1.0)
    gy, gx = np.gradient(ndi.gaussian_filter(t, 2.0))
    nrm = np.hypot(gx, gy)
    nx = np.where(nrm > 0.05, -gx / np.maximum(nrm, 1e-6), 0.0)
    ny = np.where(nrm > 0.05, -gy / np.maximum(nrm, 1e-6), 0.0)
    sl = (slice(pad + CELL, pad + 2 * CELL),) * 2
    out = (t[sl].copy(), nx[sl].copy(), ny[sl].copy())
    _FIELDS[ck] = out
    return out


def smooth(x, lo, hi):
    u = np.clip((x - lo) / max(hi - lo, 1e-6), 0, 1)
    return u * u * (3 - 2 * u)


def draw_cell(spec: dict, key: int, phase, ctx: dict, flat=False, layer="top") -> tuple:
    """One cell (64 x 64 x 3, float) of a terrain piece for a map position of phase `phase`, and the overlay's share of each pixel.
    `ctx` holds the textures of the set; `flat` draws the 1x picture (mean colours and no wiggle)."""
    st = spec["style"]
    a, b = phase
    P = ctx["P"]
    sl = (slice(b * CELL, (b + 1) * CELL), slice(a * CELL, (a + 1) * CELL))
    t, nx, ny = piece_field(key, st["inset"], st["round"], st["round_in"])
    if not flat:
        wig = ctx["noise"]["big"][sl] * st["wiggle"] + ctx["noise"]["fine"][sl] * st["fringe"]
        t = t + wig
    base = ctx["base_flat"] if flat else ctx["base"][sl]
    ov = ctx["flat"][spec["name"] + "." + layer] if flat else ctx["tex"][spec["name"] + "." + layer][sl]
    cov = smooth(t, -0.6, 0.6)
    lit = nx * LIGHT[0] + ny * LIGHT[1]  # > 0 where the edge faces the light
    base = base.copy()
    ov = ov.copy()
    sh = st.get("shadow")
    if sh:
        w, amt = sh
        g = np.clip(1 + t / w, 0, 1) * (t < 0)
        dirf = (0.55 + 0.45 * np.clip(-lit, -1, 1)) if st.get("shadow_dir", True) else 1.0
        base *= (1 - amt * g ** 1.5 * dirf)[..., None]
    rim = st.get("rim")
    if rim:
        w, amt = rim
        g = np.clip(1 - t / w, 0, 1) * (t >= 0)
        if st.get("rim_dir", True):
            f = 1 + amt * g ** 1.3 * np.clip(lit, -1, 1) * 1.3 - amt * 0.25 * g ** 1.3
        else:
            f = 1 - amt * g ** 1.3
        ov *= f[..., None]
    soil = st.get("border")
    if soil:
        col, w = soil
        mix = smooth(t, w * 0.55, w)[..., None]
        ov = np.array(col, dtype=np.float64) * (1 - mix) + ov * mix
    out = base * (1 - cov[..., None]) + ov * cov[..., None]
    line = st.get("line")
    if line:
        w, col, amt = line
        la = np.clip(1 - np.abs(t + w * 0.3) / w, 0, 1) * amt
        out = out * (1 - la[..., None]) + np.array(col, dtype=np.float64) * la[..., None]
    shine = st.get("shore")  # lighter water along the contour, inside
    if shine:
        w, col, amt = shine
        sa = np.clip(1 - t / w, 0, 1) * (t >= 0) * amt
        out = out * (1 - sa[..., None]) + np.array(col, dtype=np.float64) * sa[..., None]
    return out, cov


# ---------------------------------------------------------------------------------------------------------------------
# A raised terrain: the face below the top

FACE_CREASE = 14  # pixels of the shaded side where a face meets a higher cell


def draw_raised(spec: dict, layer: str, key: int, extra, phase, ctx: dict, flat=False):
    """A cell of a raised terrain. `layer`: top, f1 or f2. `extra`: for the top (south is a face?), for a face (left crease, right crease)."""
    img, cov = draw_cell(spec, key, phase, ctx, flat=flat, layer=layer)
    st = spec["style"]
    if layer == "top":
        if extra:  # the south edge is the lip over the face
            ys = np.arange(CELL)[:, None]
            lip = np.clip((ys - (CELL - 7)) / 7, 0, 1) * cov
            img = img * (1 - 0.30 * lip[..., None])
            line = np.clip(1 - np.abs(ys - (CELL - 2)) / 2, 0, 1) * cov
            img = img * (1 - 0.35 * line[..., None])
        return img, cov
    ys = np.arange(CELL)[:, None].astype(np.float64)
    if layer == "f1":
        sh = np.clip(1 - ys / 22, 0, 1) ** 1.4
        img = img * (1 - 0.42 * sh * cov)[..., None]  # the shadow under the lip
    if layer == "f2" or spec["face_h"] == 1:
        foot = np.clip((ys - (CELL - 20)) / 20, 0, 1)
        img = img * (1 - 0.18 * foot * cov)[..., None]
    xs = np.arange(CELL)[None, :].astype(np.float64)
    left, right = extra
    if left:
        g = np.clip(1 - xs / FACE_CREASE, 0, 1) ** 1.2
        img = img * (1 - 0.5 * g * cov)[..., None]
    if right:
        g = np.clip(1 - (CELL - 1 - xs) / FACE_CREASE, 0, 1) ** 1.2
        img = img * (1 - 0.5 * g * cov)[..., None]
    return img, cov


# ---------------------------------------------------------------------------------------------------------------------
# The resolver: a layer mask -> the cells of the map

def neighbours(mask: np.ndarray, x: int, y: int) -> int:
    h, w = mask.shape
    m = 0
    for bit, (dx, dy) in ((N, (0, -1)), (E, (1, 0)), (S, (0, 1)), (W, (-1, 0)), (NE, (1, -1)), (SE, (1, 1)), (SW, (-1, 1)),
                          (NW, (-1, -1))):
        xx, yy = x + dx, y + dy
        # outside the map the terrain goes on as the edge cell says, so an edge of the map is not a shore
        xx, yy = min(max(xx, 0), w - 1), min(max(yy, 0), h - 1)
        if mask[yy, xx]:
            m |= bit
    return m


def faces_of(mask: np.ndarray, height: int, blocked=None):
    """Layers of a raised terrain: 0 outside, 1 top, 2 the first face row, 3 the second; and the rows a face lacks.
    `blocked` marks cells that belong to another terrain: a face stops there."""
    h, w = mask.shape
    layer = np.zeros((h, w), np.int8)
    layer[mask] = 1
    short = []
    for x in range(w):
        for y in range(h):
            if not mask[y, x]:
                continue
            if y + 1 < h and mask[y + 1, x]:
                continue
            for k in range(1, height + 1):
                yy = y + k
                if yy >= h:
                    short.append((x, y))
                    break
                if mask[yy, x]:
                    short.append((x, yy))  # another top where the face should go: the face is cut short
                    break
                if blocked is not None and blocked[yy, x]:
                    short.append((x, yy))
                    break
                if layer[yy, x] == 0:
                    layer[yy, x] = 1 + k
    return layer, short


_NAME = re.compile(r"^(?P<pre>.+?_(?:t|f\d_)?)(?P<key>\d+)(?P<post>f?|_\d\d)$")


def nearest_name(name: str, have: set):
    """A kit has the pieces random layouts reach; for a case it lacks, the piece whose neighbours differ least."""
    m = _NAME.match(name)
    if not m:
        return None
    key = int(m["key"])
    best = None
    for other in have:
        o = _NAME.match(other)
        if o and o["pre"] == m["pre"] and o["post"] == m["post"]:
            dist = bin(key ^ int(o["key"])).count("1")
            if best is None or (dist, other) < best:
                best = (dist, other)
    return best[1] if best else None


def resolve(meta: dict, width: int, height: int, terrain: dict, have=None):
    """Cells of a map from `terrain` = {"base": name, "layers": {name: [row strings]}}.
    Returns (cell, problems): cell[y][x] = (stamp name, index in the stamp). `have`: the names of the set's stamps; a case the
    set lacks gets the nearest piece (and a problem is reported)."""
    P = meta["period"]
    layers = terrain.get("layers", {})
    specs = {t["name"]: t for t in meta["terrains"]}
    problems = []
    for name, rows in layers.items():
        if name not in specs:
            raise Refusal(f"unknown terrain {name!r} (the set has {', '.join(specs)})")
        if len(rows) != height or any(len(r) != width for r in rows):
            raise Refusal(f"terrain {name!r}: the rows must be {width} x {height} characters")
    base = terrain.get("base", meta["base"]["name"])
    if base != meta["base"]["name"]:
        raise Refusal(f"the set's base is {meta['base']['name']!r}, not {base!r}")
    masks = {n: np.array([[c == "#" for c in r] for r in rows], bool) for n, rows in layers.items()}
    order = sorted(masks, key=lambda n: specs[n]["z"], reverse=True)
    cls = {}  # name -> layer grid (0 outside)
    taken = np.zeros((height, width), bool)
    owner = np.full((height, width), None, dtype=object)
    for n in order:
        spec = specs[n]
        if spec["kind"] == "raised":
            lay, short = faces_of(masks[n] & ~taken, spec["face_h"], taken)
            if short:
                problems.append(f"{n}: {len(short)} faces are cut short (a face needs {spec['face_h']} free cells below the top), "
                                f"the first at {sorted(short, key=lambda c: (c[1], c[0]))[:4]}")
        else:
            lay = (masks[n] & ~taken).astype(np.int8)
        cls[n] = lay
        for y, x in zip(*np.nonzero((lay > 0) & ~taken)):
            owner[y, x] = n
        taken |= lay > 0
    cell = [[None] * width for _ in range(height)]
    missing = set()
    for y in range(height):
        for x in range(width):
            idx = (y % P) * P + (x % P)
            n = owner[y, x]
            if n is None:
                cell[y][x] = (meta["base"]["name"], idx)
                continue
            spec = specs[n]
            lay = cls[n]
            fp = lay > 0
            k = canon(neighbours(fp, x, y))
            if spec["kind"] == "flat":
                cell[y][x] = (f"{n}_{k}", idx)
                continue
            L = int(lay[y, x])
            if L == 1:
                south_face = y + 1 < height and lay[y + 1, x] in (2, 3)
                cell[y][x] = (f"{n}_t{k}{'f' if south_face else ''}", idx)
            else:
                def crease(xx):
                    if not (0 <= xx < width):
                        return 0
                    o = int(lay[y, xx])
                    return int(0 < o < L)
                cell[y][x] = (f"{n}_f{L - 1}_{k}_{crease(x - 1)}{crease(x + 1)}", idx)
    if have is not None:
        for y in range(height):
            for x in range(width):
                name, idx = cell[y][x]
                if name not in have:
                    alt = nearest_name(name, have)
                    if alt is None:
                        raise Refusal(f"the set has no piece {name!r} and nothing like it")
                    missing.add(name)
                    cell[y][x] = (alt, idx)
        if missing:
            problems.append(f"the kit lacks the cases {sorted(missing)}; the nearest pieces are used")
    return cell, problems


def terrain_stamp_names(meta: dict):
    """All the stamp names a kit has: the cases a resolver can give (the tests check that it gives nothing else)."""
    out = [meta["base"]["name"]]
    for t in meta["terrains"]:
        n = t["name"]
        if t["kind"] == "flat":
            out += [f"{n}_{k}" for k in BLOB]
            continue
        for k in BLOB:
            out.append(f"{n}_t{k}")
            if k & S:
                out.append(f"{n}_t{k}f")
            if not k & N:
                continue
            for layer in range(1, t["face_h"] + 1):
                for a in (0, 1) if k & W else (0,):
                    for b in (0, 1) if k & E else (0,):
                        out.append(f"{n}_f{layer}_{k}_{a}{b}")
    return out


def random_mask(rng, w, h):
    kind = rng.integers(0, 3)
    if kind == 0:
        m = ndi.gaussian_filter(rng.standard_normal((h, w)), rng.uniform(0.8, 2.2)) > rng.uniform(-0.5, 0.5)
    elif kind == 1:
        m = np.zeros((h, w), bool)
        for _ in range(rng.integers(1, 5)):
            x0, y0 = rng.integers(0, w - 1), rng.integers(0, h - 1)
            m[y0:y0 + rng.integers(1, 8), x0:x0 + rng.integers(1, 9)] = True
    else:
        m = rng.random((h, w)) < rng.uniform(0.2, 0.7)
    return m


def reachable_names(meta: dict, trials=6000, seed=7):
    """The pieces random free-form layouts use: the kit's stamps (the cases no layout reaches are not made)."""
    rng = np.random.default_rng(seed)
    names = {meta["base"]["name"]}
    for t in meta["terrains"]:
        one = dict(meta, terrains=[t])
        for i in range(trials):
            w, h = int(rng.integers(5, 14)), int(rng.integers(6, 15))
            m = random_mask(rng, w, h)
            rows = ["".join("#" if v else "." for v in r) for r in m]
            cell, _ = resolve(one, w, h, {"layers": {t["name"]: rows}})
            names |= {c[0] for r in cell for c in r}
    return sorted(names)


# ---------------------------------------------------------------------------------------------------------------------
# The kits of the three natural sets

def style(**kw):
    base = dict(inset=11, round=16, round_in=9, wiggle=3.0, fringe=1.2, shadow=None, rim=None, line=None, border=None,
                shore=None, rim_dir=True, shadow_dir=True)
    base.update(kw)
    return base


TREAT_FACE = dict(mul=0.5, sat=0.45, shift=(-6, -4, 6))  # the cave's rock face: the cliff texture, dark and grey

SETS = {
    "wild": dict(
        period=3, base=dict(name="ground", tex="X-ground", scale=0.45, calm=26),
        terrains=[
            dict(name="ground2", kind="flat", z=1, tex="X-ground2", scale=0.45, calm=26, walk="free",
                 style=style(inset=8, round=24, round_in=14, wiggle=4.5, fringe=1.8),
                 about="a second ground (cracked earth) in free-form patches, to break the base up"),
            dict(name="path", kind="flat", z=2, tex="X-path", scale=0.45, calm=24, walk="free",
                 style=style(inset=12, round=20, round_in=12, wiggle=3.4, fringe=2.2, shadow=(7, 0.22)),
                 about="a sandy path on the ground, any shape, 2 or more cells wide"),
            dict(name="plateau", kind="raised", z=3, tex="X-plateau", scale=0.45, calm=30, face_tex="X-cliff", face_scale=0.45,
                 face_y=0.42, face_h=2, walk="wall",
                 style=style(inset=12, round=18, round_in=10, wiggle=3.4, fringe=1.0, shadow=(15, 0.55), rim=(10, 0.5),
                             line=(2.2, (46, 34, 12), 0.75)),
                 about="a raised plateau: the mask is the top; a cliff face 2 cells tall is added under its southern edge"),
        ]),
    "country": dict(
        period=2, base=dict(name="grass", tex="X-grass", scale=0.45, calm=30),
        terrains=[
            dict(name="dirt", kind="flat", z=1, tex="X-dirtroad", scale=0.5, calm=24, walk="free",
                 style=style(inset=10, round=28, round_in=18, wiggle=3.6, fringe=2.6, shadow=(5, 0.14)),
                 about="a dirt road on the grass, any shape, 2 or more cells wide"),
            dict(name="soil", kind="flat", z=2, tex="X-soil", scale=0.5, periodic=True, walk="free",
                 style=style(inset=7, round=7, round_in=4, wiggle=1.0, fringe=0.5, shadow=(5, 0.25),
                             border=((72, 46, 28), 8)),
                 about="a ploughed field (furrows left to right), any rectangle, with a thin dark soil border"),
            dict(name="crops", kind="flat", z=3, tex="X-crops", scale=0.5, periodic=True, walk="free",
                 style=style(inset=7, round=7, round_in=4, wiggle=1.0, fringe=0.5, shadow=(5, 0.25),
                             border=((72, 46, 28), 8)),
                 about="a field of green crops in rows, any rectangle, with a thin dark soil border"),
            dict(name="wheat", kind="flat", z=4, tex="X-wheat", scale=0.5, periodic=True, walk="free",
                 style=style(inset=7, round=7, round_in=4, wiggle=1.0, fringe=0.5, shadow=(5, 0.25),
                             border=((72, 46, 28), 8)),
                 about="a field of wheat, any rectangle, with a thin dark soil border"),
            dict(name="forest", kind="flat", z=6, tex="-", from_sheet=("T-farm", (1296, 590, 1490, 786)), scale=1.0, walk="wall",
                 style=style(inset=6, round=26, round_in=14, wiggle=5.0, fringe=3.0, shadow=(10, 0.4),
                             line=(2.2, (20, 44, 16), 0.7)),
                 about="dense forest: a belt of trees of any shape, to close the map's edge (a wall)"),
            dict(name="water", kind="flat", z=5, tex="X-water", scale=0.5, walk="wall",
                 style=style(inset=12, round=30, round_in=20, wiggle=3.8, fringe=1.4, shadow=(13, 0.5),
                             line=(2.2, (16, 56, 70), 0.7), shore=(7, (214, 240, 244), 0.32)),
                 about="water with grassy banks: streams and ponds of any shape, 2 or more cells wide (a wall: it can be flown over)"),
        ]),
    "cave": dict(
        period=3, base=dict(name="floor", tex="X-cavefloor", scale=0.45, calm=28),
        terrains=[
            dict(name="rock_low", kind="raised", z=2, tex="X-rockmass", scale=0.33, calm=26, contrast=0.62, face_tex="X-cliff", face_scale=0.4,
                 face_y=0.5, face_h=1, face_treat=TREAT_FACE, walk="wall",
                 style=style(inset=11, round=16, round_in=9, wiggle=3.0, fringe=1.0, shadow=(14, 0.6), rim=(8, 0.4),
                             line=(2.0, (14, 12, 12), 0.8)),
                 about="a rock wall seen from above with a rock face 1 cell tall on its south side"),
            dict(name="rock", kind="raised", z=3, tex="X-rockmass", scale=0.33, calm=26, contrast=0.62, face_tex="X-cliff", face_scale=0.4,
                 face_y=0.5, face_h=2, face_treat=TREAT_FACE, walk="wall",
                 style=style(inset=11, round=16, round_in=9, wiggle=3.0, fringe=1.0, shadow=(14, 0.6), rim=(8, 0.4),
                             line=(2.0, (14, 12, 12), 0.8)),
                 about="a rock wall seen from above with a rock face 2 cells tall on its south side"),
        ]),
}


def make_context(setdef: dict, tex_dir: Path, sheets: Path | None = None) -> dict:
    P = setdef["period"]
    S = P * CELL
    ctx = dict(P=P, S=S, tex={}, flat={},
               noise=dict(big=periodic_noise(S, 11, 9.0), fine=periodic_noise(S, 12, 2.4)))
    b = setdef["base"]
    ctx["base"] = load_texture(tex_dir / f"{b['tex']}.png", S, b["scale"], b.get("periodic", False), calm=b.get("calm", 0))
    ctx["base_flat"] = np.broadcast_to(ctx["base"].reshape(-1, 3).mean(axis=0), (CELL, CELL, 3)).copy()
    for t in setdef["terrains"]:
        n = t["name"]
        src = tex_dir / f"{t['tex']}.png"
        if t.get("from_sheet"):  # a texture cut from one of the project's sheets (the dense forest)
            sheet, box = t["from_sheet"]
            src = Image.open(sheets / f"{sheet}.png").convert("RGB").crop(box)
        top = load_texture(src, S, t["scale"], t.get("periodic", False), calm=t.get("calm", 0))
        if t.get("contrast"):  # a texture whose pattern shows too plainly when it repeats gets less contrast
            mean = top.reshape(-1, 3).mean(axis=0)
            top = mean + (top - mean) * t["contrast"]
        ctx["tex"][n + ".top"] = top
        ctx["flat"][n + ".top"] = np.broadcast_to(top.reshape(-1, 3).mean(axis=0), (CELL, CELL, 3)).copy()
        if t["kind"] == "raised":
            h = t["face_h"]
            band = load_texture(tex_dir / f"{t['face_tex']}.png", S, t["face_scale"], False, anchor=(t["face_y"], 0.5),
                                wrap_y=False, size_y=h * CELL)
            if t.get("face_treat"):
                band = tint(band, **t["face_treat"])
            for k in range(1, h + 1):
                rows = band[(k - 1) * CELL:k * CELL]
                ctx["tex"][f"{n}.f{k}"] = np.tile(rows, (P, 1, 1))
                ctx["flat"][f"{n}.f{k}"] = np.broadcast_to(rows.reshape(-1, 3).mean(axis=0), (CELL, CELL, 3)).copy()
    return ctx


def meta_of(setname: str, names=None) -> dict:
    d = SETS[setname]
    meta = dict(set=setname, period=d["period"], base=dict(name=d["base"]["name"], about="the ground everywhere else"),
                terrains=[{k: t[k] for k in ("name", "kind", "z", "walk", "about") if k in t}
                          | ({"face_h": t["face_h"]} if t["kind"] == "raised" else {}) for t in d["terrains"]])
    return meta


class KStamp:
    """A stamp for the packer: HD picture, 1x source picture (`lo`), the walk words of its quarters and a tile cap."""

    def __init__(self, name, img, lo, walk, cap=None, doors=(), about=""):
        self.name, self.cap, self.doors, self.about = name, cap, list(doors), about
        self.img = Image.fromarray(np.clip(img, 0, 255).astype(np.uint8))
        self.lo = Image.fromarray(np.clip(lo, 0, 255).astype(np.uint8))
        self.cols, self.rows = self.img.width // CELL, self.img.height // CELL
        self.walk = walk  # 2 * rows lists of 2 * cols words


def walk_words(cov_cells, word):
    """From the flat picture's coverage (rows x cols of 64 x 64 cells): a quarter is a wall when half of it is covered."""
    cov = np.block(cov_cells)
    q = cov.reshape(cov.shape[0] // 32, 32, cov.shape[1] // 32, 32).mean(axis=(1, 3))
    return [[word if v >= 0.5 else "free" for v in row] for row in q]


def kit_stamps(setname: str, ctx: dict, names: list) -> list:
    """The stamps of the kit's terrains (and the base) for the cases in `names`."""
    d = SETS[setname]
    P = ctx["P"]
    out = []
    want = set(names)
    b = d["base"]["name"]
    img = ctx["base"][:P * CELL, :P * CELL]
    lo = np.tile(ctx["base_flat"], (P, P, 1))
    out.append(KStamp(b, img, lo, [["free"] * (2 * P)] * (2 * P), about="the base ground"))

    def stamp(name, fn, word):
        if name not in want:
            return
        cells = []
        flat, cflat = fn(None, True)
        for rb in range(P):
            cells.append([fn((ra, rb), False)[0] for ra in range(P)])
        img = np.concatenate([np.concatenate(r, axis=1) for r in cells], axis=0)
        lo = np.tile(flat, (P, P, 1))
        walk = walk_words([[cflat] * P] * P, word)
        out.append(KStamp(name, img, lo, walk))

    for t in d["terrains"]:
        spec = dict(t, style=t["style"])
        word = t["walk"] if t["walk"] != "free" else "free"
        if t["kind"] == "flat":
            for k in BLOB:
                stamp(f"{t['name']}_{k}", lambda ph, flat, k=k, spec=spec: draw_cell(spec, k, ph or (0, 0), ctx, flat=flat), word)
        else:
            n = t["name"]
            for k in BLOB:
                for f in (0, 1):
                    stamp(f"{n}_t{k}{'f' if f else ''}",
                          lambda ph, flat, k=k, f=f, spec=spec: draw_raised(spec, "top", k, f, ph or (0, 0), ctx, flat=flat), word)
                for layer in range(1, t["face_h"] + 1):
                    for a in (0, 1):
                        for c in (0, 1):
                            stamp(f"{n}_f{layer}_{k}_{a}{c}",
                                  lambda ph, flat, k=k, a=a, c=c, layer=layer, spec=spec: draw_raised(
                                      spec, f"f{layer}", k, (a, c), ph or (0, 0), ctx, flat=flat), word)
    return out


# ---------------------------------------------------------------------------------------------------------------------
# Props: stamps cut from the painted sheets, their background removed, laid on the base texture

def prop_rgba(sheet: Image.Image, box, cols: int, rows: int, feather=(3, 3), key=False, thr=34, sigma=1.2, close=3, vignette=0.0) -> np.ndarray:
    """The element in the rough `box` of a sheet as float RGBA at `cols` x `rows` cells: the sheet's flat grey is the background,
    the element is what differs from it, and its rim fades out over a few pixels, so that it can lie on any ground. With `key`
    the element stands on a patch of ground of its own (the wasteland's and the cave's props): that ground, the colour of the
    box's frame, is keyed out as well."""
    crop = sheet.crop(box).convert("RGB")
    a = np.asarray(crop).astype(int)
    bg = np.array(sheet.convert("RGB").getpixel((box[0] + 2, box[1] + 2)))
    fg = np.abs(a - bg).max(axis=2) > 20
    fg = ndi.binary_opening(fg, iterations=2)
    fg = ndi.binary_fill_holes(fg)
    lab, n = ndi.label(fg)
    if n:
        sizes = ndi.sum(fg, lab, range(1, n + 1))
        fg = np.isin(lab, [i + 1 for i, s in enumerate(sizes) if s > 300])
    ys, xs = np.where(fg)
    x0, x1, y0, y1 = xs.min(), xs.max() + 1, ys.min(), ys.max() + 1
    a = a[y0:y1, x0:x1]
    fg = fg[y0:y1, x0:x1]
    fg0 = fg
    if key:
        edge = np.zeros(fg.shape, bool)
        k = 10
        edge[:k], edge[-k:], edge[:, :k], edge[:, -k:] = True, True, True, True
        ground = np.median(a[edge & fg], axis=0)
        dist = np.abs(a - ground).max(axis=2).astype(np.float64)
        dist = ndi.gaussian_filter(dist, sigma)
        obj = dist > thr
        obj = ndi.binary_closing(obj, iterations=close)
        obj = ndi.binary_opening(obj, iterations=1)
        obj = ndi.binary_fill_holes(obj)
        lab, n = ndi.label(obj)
        if n:
            sizes = ndi.sum(obj, lab, range(1, n + 1))
            obj = np.isin(lab, [i + 1 for i, s in enumerate(sizes) if s > 60])
        obj = ndi.binary_dilation(obj, iterations=2)
        fg = fg & obj
    rgb = Image.fromarray(a.astype(np.uint8)).resize((cols * CELL, rows * CELL), Image.LANCZOS)
    m = Image.fromarray((fg * 255).astype(np.uint8)).resize((cols * CELL, rows * CELL), Image.LANCZOS)
    alpha = np.asarray(m, dtype=np.float64) / 255.0
    er, bl = feather
    if er:
        alpha = ndi.minimum_filter(alpha, size=2 * er + 1)
    if bl:
        alpha = ndi.gaussian_filter(alpha, bl)
    alpha = np.clip((alpha - 0.15) / 0.7, 0, 1)
    if vignette and key:
        # the element's own patch of ground, where it is as green as the ground around it, is kept inside an ellipse that fades
        # out (so that no square of slightly different ground shows): the patch is the ground, only fainter at the rim
        H, W = alpha.shape
        yy, xx = np.mgrid[0:H, 0:W]
        r = np.sqrt(((xx - W / 2) / (W / 2)) ** 2 + ((yy - H / 2) / (H / 2)) ** 2)
        vig = np.clip((1.0 - r) / vignette, 0, 1)
        m0 = Image.fromarray((fg0 * 255).astype(np.uint8)).resize((cols * CELL, rows * CELL), Image.LANCZOS)
        patch = ndi.gaussian_filter(np.asarray(m0, dtype=np.float64) / 255.0, 3) * vig * 0.55
        alpha = np.maximum(alpha, patch)
    return np.dstack([np.asarray(rgb, dtype=np.float64), alpha * 255.0])


def lay_on(rgba: np.ndarray, base: np.ndarray) -> np.ndarray:
    al = rgba[..., 3:4] / 255.0
    return rgba[..., :3] * al + base * (1 - al)


OVERLAYS = {}  # prop name -> its picture at 4x as RGBA (uint8), the alpha-cut outline with a contact shadow: what the maps' HD art
#               lays over the ground under the prop (`layout-to-map.py`, `compose_hd`), whatever that ground is
PICTURES = [Path(".")]  # where the pictures a prop names with "@folder/name" are (`--pictures`): `<root>/<folder>/<name>.hd.png`


def with_shadow(rgba: np.ndarray, spread=5.0, drop=4, strength=0.30, drawn=False, fade=8.0) -> np.ndarray:
    """The element's RGBA with a soft contact shadow under and around its foot, as straight (not premultiplied) RGBA."""
    if drawn:  # a drawn element (daylight, a patch of dust) has its own soft edge and casts no shadow
        return rgba
    h, w = rgba.shape[:2]
    yy, xx = np.mgrid[0:h, 0:w]
    edge = np.minimum(np.minimum(xx, w - 1 - xx), np.minimum(yy, h - 1 - yy)) / fade  # a picture cut by its box fades out over `fade` px
    al = rgba[..., 3] / 255.0 * np.clip(edge, 0, 1) ** 1.5
    sh = ndi.gaussian_filter(np.roll(al, drop, axis=0), spread) * strength
    sh[:drop] = 0
    sh *= np.clip(edge, 0, 1)  # the shadow too ends before the picture's border (else a faint square outlines the prop)
    sh = np.clip(sh * (1 - al * 0.0), 0, 1)
    out_a = al + sh * (1 - al)
    col = (rgba[..., :3] * al[..., None]) / np.maximum(out_a[..., None], 1e-6)  # shadow colour is black: only the element's own light
    return np.dstack([np.clip(col, 0, 255), out_a * 255.0])


def picture_rgba(img: Image.Image, cols: int, rows: int, mode: str) -> np.ndarray:
    """A designer's picture of a prop (it carries its own patch of ground) as RGBA of `cols` x `rows` cells. `mode`: "key"
    (the ground, the colour of the picture's rim, is cut out) or "rect" (the whole picture is the element: a plate, a hatch;
    its corners are rounded and its rim feathered over 3 pixels)."""
    img = img.convert("RGB").resize((cols * CELL, rows * CELL), Image.LANCZOS)
    a = np.asarray(img, dtype=np.float64)
    h, w = a.shape[:2]
    if mode == "ellipse":  # a round thing (a crater, a fire) whose edge fades into whatever is under it
        yy, xx = np.mgrid[0:h, 0:w]
        r = np.sqrt(((xx - w / 2) / (w / 2)) ** 2 + ((yy - h / 2) / (h / 2)) ** 2)
        alpha = np.clip((0.97 - r) / 0.30, 0, 1)
    elif mode == "rect":
        yy, xx = np.mgrid[0:h, 0:w]
        r = 9.0
        dx = np.maximum(np.maximum(r + 2 - xx, xx - (w - 1 - r - 2)), 0)
        dy = np.maximum(np.maximum(r + 2 - yy, yy - (h - 1 - r - 2)), 0)
        d = np.sqrt(dx ** 2 + dy ** 2) - r
        alpha = np.clip(0.5 - d / 2.5, 0, 1)
    else:
        edge = np.zeros((h, w), bool)
        k = 6
        edge[:k], edge[-k:], edge[:, :k], edge[:, -k:] = True, True, True, True
        ground = np.median(a[edge], axis=0)
        dist = ndi.gaussian_filter(np.abs(a - ground).max(axis=2), 1.2)
        obj = dist > 34
        obj = ndi.binary_closing(obj, iterations=3)
        obj = ndi.binary_opening(obj, iterations=1)
        obj = ndi.binary_fill_holes(obj)
        lab, n = ndi.label(obj)
        if n:
            sizes = ndi.sum(obj, lab, range(1, n + 1))
            obj = np.isin(lab, [i + 1 for i, s in enumerate(sizes) if s > 80])
        alpha = ndi.gaussian_filter(ndi.minimum_filter(obj.astype(np.float64), size=3), 1.4)
        alpha = np.clip((alpha - 0.2) / 0.6, 0, 1)
    return np.dstack([a, alpha * 255.0])


def magenta_rgba(sheet: Image.Image, box, cols: int, rows: int) -> np.ndarray:
    """An element painted on a magenta background: the magenta (and its fringe) is cut out, the rim fades over 2 pixels."""
    a = np.asarray(sheet.crop(box).convert("RGB"), dtype=np.float64)
    mag = np.array([255.0, 0.0, 255.0])
    d = np.abs(a - mag).max(axis=2)
    keep = d > 70
    lab, n = ndi.label(keep)
    sizes = ndi.sum(keep, lab, range(1, n + 1))
    keep = np.isin(lab, [i + 1 for i, v in enumerate(sizes) if v > 2000])
    keep = ndi.binary_fill_holes(keep)
    ys, xs = np.where(keep)
    a, keep = a[ys.min():ys.max() + 1, xs.min():xs.max() + 1], keep[ys.min():ys.max() + 1, xs.min():xs.max() + 1]
    alpha = ndi.gaussian_filter(ndi.minimum_filter(keep.astype(np.float64), size=3), 1.0)
    alpha = np.clip((alpha - 0.2) / 0.6, 0, 1)
    rgb = Image.fromarray(a.astype(np.uint8)).resize((cols * CELL, rows * CELL), Image.LANCZOS)
    m = Image.fromarray((alpha * 255).astype(np.uint8)).resize((cols * CELL, rows * CELL), Image.LANCZOS)
    return np.dstack([np.asarray(rgb, dtype=np.float64), np.asarray(m, dtype=np.float64)])


def base_window(ctx: dict, phase, h: int, w: int) -> np.ndarray:
    a, b = phase
    ys = (b * CELL + np.arange(h)) % ctx["S"]
    xs = (a * CELL + np.arange(w)) % ctx["S"]
    return ctx["base"][np.ix_(ys, xs)]


def cell_walls(cols, rows, wall_fn):
    """Walk words for the quarters of a stamp from a function (column, row) -> is a wall, for its cells."""
    return [["wall" if wall_fn(c // 2, r // 2) else "free" for c in range(2 * cols)] for r in range(2 * rows)]


def prop_stamps(ctx: dict, props: list, sheets: Path) -> list:
    """`props`: (name, sheet, box, cols, rows, wall function, extras). Each is made for every phase `name~ab`; a building with
    `door` cells makes the scenery twin `name_solid~ab` too."""
    P = ctx["P"]
    out = []
    cache = {}
    for name, sheet, box, cols, rows, wall, ex in props:
        if ex.get("make"):  # drawn here
            rgba = ex["make"](cols, rows)
        elif ex.get("mode") == "magenta":  # a sheet's element on magenta
            if sheet not in cache:
                cache[sheet] = Image.open(sheets / f"{sheet}.png").convert("RGB")
            rgba = magenta_rgba(cache[sheet], box, cols, rows)
        elif sheet.startswith("@"):  # a designer's picture
            rgba = picture_rgba(Image.open(PICTURES[0] / f"{sheet[1:]}.hd.png"), cols, rows, ex.get("mode", "key"))
        else:
            if sheet not in cache:
                cache[sheet] = Image.open(sheets / f"{sheet}.png").convert("RGB")
            rgba = prop_rgba(cache[sheet], box, cols, rows, ex.get("feather", (3, 3)), ex.get("key", False), ex.get("thr", 34), ex.get("sigma", 1.2), ex.get("close", 3), ex.get("vignette", 0.0))
        OVERLAYS[name] = np.clip(with_shadow(rgba, drawn=bool(ex.get("make")), fade=ex.get("fade", 8.0)), 0, 255).astype(np.uint8)
        if ex.get("decor"):  # laid over the ground in the HD art only: no stamp, no walk of its own
            continue
        lo_base = np.broadcast_to(ctx["base_flat"][0, 0], (rows * CELL, cols * CELL, 3))
        lo = lay_on(rgba, lo_base)
        door = ex.get("door")
        walk = cell_walls(cols, rows, wall)
        if door:
            free = set(door) | {(c, r - 1) for c, r in door}
            walk = cell_walls(cols, rows, lambda c, r: (c, r) not in free)
        cap = ex.get("cap")
        for a in range(P):
            for b in range(P):
                img = lay_on(rgba, base_window(ctx, (a, b), rows * CELL, cols * CELL))
                if door:
                    out.append(KStamp(f"{name}_solid~{a}{b}", img, lo, cell_walls(cols, rows, lambda c, r: True), cap=cap))
                    out.append(KStamp(f"{name}~{a}{b}", img, lo, walk, cap=cap, doors=[(c, r - 1) for c, r in door]))
                else:
                    out.append(KStamp(f"{name}~{a}{b}", img, lo, walk, cap=cap))
    return out


def make_daylight(cols: int, rows: int) -> np.ndarray:
    """Daylight pouring in at a cave's west mouth: warm and bright at the left edge, fading into the floor on the right."""
    w, h = cols * CELL, rows * CELL
    rng = np.random.default_rng(5)
    noise = ndi.gaussian_filter(rng.standard_normal((h, w)), 9)
    noise = noise / (np.abs(noise).max() + 1e-6)
    yy, xx = np.mgrid[0:h, 0:w]
    fall = 1.0 - xx / (w * 0.92) + noise * 0.22
    vert = np.clip(np.minimum(yy, h - 1 - yy) / (CELL * 0.45), 0, 1)  # soft top and bottom
    alpha = np.clip(fall * 1.25, 0, 1) ** 1.3 * vert
    col = np.stack([np.full((h, w), 255.0), 244.0 - 30 * (xx / w), 205.0 - 70 * (xx / w)], axis=2)
    return np.dstack([col, alpha * 235.0])


def make_dust(cols: int, rows: int) -> np.ndarray:
    """A soft patch of darker, dusty earth for the tops of the plateaus (a little variation in the colour of a flat top)."""
    w, h = cols * CELL, rows * CELL
    rng = np.random.default_rng(cols * 7 + rows)
    yy, xx = np.mgrid[0:h, 0:w]
    r = np.sqrt(((xx - w / 2) / (w / 2)) ** 2 + ((yy - h / 2) / (h / 2)) ** 2)
    noise = ndi.gaussian_filter(rng.standard_normal((h, w)), 7)
    noise = noise / (np.abs(noise).max() + 1e-6)
    alpha = np.clip(1.15 - r + noise * 0.3, 0, 1) ** 1.5
    col = np.stack([np.full((h, w), 132.0), np.full((h, w), 100.0), np.full((h, w), 54.0)], axis=2)
    return np.dstack([col, alpha * 120.0])


PROPS = {
    "wild": [
        ("dust", None, None, 3, 2, None, dict(make=make_dust, decor=True)),
        ("mesa", "T-rocks", (684, 296, 952, 570), 5, 5, lambda c, r: True, dict(key=True, feather=(1, 2), cap=20)),
        ("spire", "T-rocks", (958, 296, 1124, 570), 3, 5, lambda c, r: c == 1 and r >= 1, dict(key=True, feather=(1, 2), cap=10)),
        ("boulders", "T-rocks", (1130, 296, 1376, 570), 4, 5, lambda c, r: r >= 1, dict(key=True, feather=(1, 2), cap=14)),
        ("cave_mouth", "T-rocks", (14, 584, 354, 866), 6, 5, lambda c, r: not (r == 4 and c in (2, 3)), dict(key=True, feather=(1, 2), cap=24)),
        ("bush", "T-rocks", (376, 676, 506, 802), 2, 2, lambda c, r: r == 0, dict(key=True, feather=(1, 2), cap=4)),
        ("dead_tree", "T-rocks", (520, 590, 712, 866), 3, 4, lambda c, r: c == 1 and r >= 2, dict(key=True, feather=(1, 2), cap=10)),
        ("crater", "T-rocks", (722, 646, 912, 840), 3, 3, lambda c, r: False, dict(key=True, feather=(1, 2), cap=8)),
        ("rope_bridge", "T-rocks", (1146, 584, 1506, 970), 6, 7, lambda c, r: c in (0, 5), dict(key=True, feather=(1, 2), cap=26, fade=26.0)),
    ],
    "country": [
        ("fence_h", "T-farm", (14, 358, 232, 436), 4, 1, lambda c, r: True, dict(key=True, vignette=0.0, thr=62, sigma=2.2, close=4, feather=(1, 2), cap=6)),
        ("fence_corner", "T-farm", (272, 340, 392, 494), 2, 3, lambda c, r: c == 0 and r >= 1 or r == 1, dict(key=True, vignette=0.0, thr=62, sigma=2.2, close=4, feather=(1, 2), cap=8)),
        ("barn", "T-farm", (446, 276, 680, 498), 4, 4, lambda c, r: True, dict(key=True, vignette=0.0, feather=(1, 2), door=[(2, 3)], cap=18)),
        ("farmhouse", "T-farm", (690, 298, 900, 498), 4, 3, lambda c, r: True, dict(key=True, vignette=0.0, feather=(1, 2), door=[(2, 2)], cap=18)),
        ("dome_house", "T-farm", (912, 306, 1124, 506), 3, 3, lambda c, r: True, dict(key=True, vignette=0.0, feather=(1, 2), door=[(1, 2)], cap=18)),
        ("windmill", "T-farm", (1138, 270, 1306, 508), 3, 4, lambda c, r: True, dict(key=True, vignette=0.0, feather=(1, 2), door=[(1, 3)], cap=18)),
        ("water_tower", "T-farm", (1350, 284, 1498, 498), 2, 3, lambda c, r: not (r == 2 and c == 0), dict(key=True, vignette=0.0, feather=(1, 2), cap=10)),
        ("haystack", "T-farm", (18, 572, 182, 746), 3, 3, lambda c, r: True, dict(key=True, vignette=0.0, thr=46, sigma=1.8, close=4, feather=(1, 2), cap=8)),
        ("wagon", "T-farm", (204, 612, 392, 746), 3, 2, lambda c, r: True, dict(key=True, vignette=0.0, thr=62, sigma=2.2, close=4, feather=(1, 2), cap=8)),
        ("tree", "T-farm", (1062, 588, 1232, 792), 3, 3, lambda c, r: c == 1 and r >= 1, dict(key=True, vignette=0.0, thr=62, sigma=2.2, close=4, feather=(1, 2), cap=12)),
        ("forest", "T-farm", (1256, 552, 1522, 826), 5, 5, lambda c, r: True, dict(cap=24)),
        ("flowers", "T-farm", (22, 814, 186, 996), 3, 3, lambda c, r: False, dict(key=True, vignette=0.0, thr=62, sigma=2.2, close=4, feather=(1, 2), cap=8)),
        ("bridge", "P-bridge", (250, 150, 1520, 740), 4, 2, lambda c, r: False, dict(mode="magenta", cap=8)),
        ("plank_bridge", "T-farm", (864, 580, 1042, 800), 3, 4, lambda c, r: c == 1 and r not in (1, 2), dict(key=True, vignette=0.0, feather=(1, 2), cap=12)),
    ],
    "cave": [
        ("stalagmite", "T-cave-lab", (988, 28, 1108, 264), 2, 4, lambda c, r: r >= 2, dict(key=True, feather=(1, 2), cap=8)),
        ("hanging_lamp", "T-cave-lab", (1236, 28, 1404, 264), 3, 4, lambda c, r: r == 0, dict(key=True, feather=(1, 2), cap=10)),
        ("puddle", "T-cave-lab", (14, 326, 270, 506), 4, 3, lambda c, r: r == 1 and 1 <= c <= 2, dict(key=True, feather=(1, 2), cap=10)),
        ("crates", "T-cave-lab", (360, 806, 574, 992), 3, 3, lambda c, r: True, dict(key=True, feather=(1, 2), cap=14)),
        ("vault_door", "T-cave-lab", (924, 278, 1246, 552), 5, 4, lambda c, r: not (c == 2 and r >= 2), dict(key=True, feather=(1, 2), cap=22)),
        ("cave_mouth_w", None, None, 2, 3, lambda c, r: False, dict(make=make_daylight, cap=6)),
        ("plates", "@cavelab/plates", None, 4, 4, lambda c, r: False, dict(mode="rect", cap=8)),
        ("alarm", "@cavelab/alarm", None, 2, 2, lambda c, r: r == 0, dict(mode="key", cap=6)),
    ],
}


# ---------------------------------------------------------------------------------------------------------------------
# The pipeline: stamps -> source sheets + layout for field-stamps.py -> the pack's set

def build_stamps(setname: str, sheets: Path, textures: Path):
    d = SETS[setname]
    ctx = make_context(d, textures, sheets)
    meta = meta_of(setname)
    names = reachable_names(meta)
    stamps = kit_stamps(setname, ctx, names) + prop_stamps(ctx, PROPS[setname], sheets)
    meta["stamps"] = [s.name for s in stamps]
    meta["overlays"] = {n: dict(cols=a.shape[1] // CELL, rows=a.shape[0] // CELL) for n, a in sorted(OVERLAYS.items())}
    meta["props"] = {}
    for s in stamps:
        base = s.name.split("~")[0]
        if "~" in s.name and base not in meta["props"] and not base.endswith("_solid"):
            meta["props"][base] = dict(cols=s.cols, rows=s.rows, doors=sorted({c for c, r in s.doors}),
                                       wall=["".join("#" if w != "free" else "." for w in row) for row in s.walk])
    return ctx, meta, stamps


def pack_sheet(setname: str, stamps: list, work: Path) -> None:
    """The source sheets and the layout `field-stamps.py` reads: HD pictures in `source.png`, the 1x pictures' source in
    `source_lo.png` (the same rectangles), one stamp each."""
    work.mkdir(parents=True, exist_ok=True)
    W = 2048
    x = y = rowh = 0
    placed = []
    for s in sorted(stamps, key=lambda s: (-s.rows, s.name)):
        w, h = s.cols * CELL, s.rows * CELL
        if x + w > W:
            x, y, rowh = 0, y + rowh, 0
        placed.append((s, x, y))
        x += w
        rowh = max(rowh, h)
    H = y + rowh
    sheet = Image.new("RGB", (W, H), (255, 0, 255))
    lo = Image.new("RGB", (W, H), (255, 0, 255))
    lines = [f'set = "{setname}"', 'source = "source.png"', 'lo_source = "source_lo.png"', ""]
    for s, px, py in placed:
        sheet.paste(s.img, (px, py))
        lo.paste(s.lo, (px, py))
        lines += ["[[stamp]]", f'name = "{s.name}"', f"rect = [{px}, {py}, {s.cols * CELL}, {s.rows * CELL}]",
                  "walk = [" + ", ".join('"' + " ".join(r) + '"' for r in s.walk) + "]"]
        if s.cap:
            lines.append(f"max_tiles = {s.cap}")
        lines.append("")
    sheet.save(work / "source.png")
    lo.save(work / "source_lo.png")
    (work / f"{setname}.layout.toml").write_text("\n".join(lines), encoding="utf-8", newline="\n")


def install(out: Path, dest: Path, setname: str, meta: dict) -> None:
    """Copies the set `field-stamps.py` wrote into `out` to `dest` (the pack's `tiles/<set>`): the tables are tracked, the
    pictures (ignored by git) are written again, smaller, the HD ones as `<stamp>.hd.png`, and `terrains.json` is the kit."""
    import re
    at4x = chr(64) + "4x"
    dest.mkdir(parents=True, exist_ok=True)
    for old in dest.glob("*"):
        old.unlink()
    text = (out / f"{setname}.toml").read_text(encoding="utf-8").replace(at4x + '.png"', '.hd.png"')
    prefix = "/".join(dest.parts[-2:])
    text = re.sub(r'^(palette|picture|hd) = "', lambda m: f'{m.group(1)} = "{prefix}/', text, flags=re.M)
    (dest / f"{setname}.toml").write_text(text, encoding="utf-8", newline="\n")
    pal = (out / f"{setname}.pal.toml").read_bytes().replace(bytes([13, 10]), bytes([10]))
    (dest / f"{setname}.pal.toml").write_bytes(pal)
    for png in sorted(out.glob("*.png")):
        stem = png.name[: -len(".png")]
        hd = stem.endswith(at4x)
        name = stem[: -len(at4x)] if hd else stem
        Image.open(png).save(dest / (name + (".hd.png" if hd else ".png")), optimize=True)
    (dest / "terrains.json").write_text(json.dumps(meta, indent=1) + "\n", encoding="utf-8", newline="\n")


def export_designer(setname: str, ctx: dict, meta: dict, stamps: list, dest: Path) -> None:
    """The designer's folder: a picture of every prop (`<name>.hd.png`, on the base) and `stamps.json` as for the other sets,
    plus `terrain.json` (what the terrains are and look like) and a picture of each terrain's pieces (`kit-<terrain>.png`)."""
    dest.mkdir(parents=True, exist_ok=True)
    for old in dest.glob("*.png"):
        if old.name != "sample.png":  # a rendered test map of the set that the designer's folder keeps
            old.unlink()
    out = []
    by = {s.name: s for s in stamps}
    for name, info in meta["props"].items():
        s = by[f"{name}~00"]
        solid = by.get(f"{name}_solid~00")
        s.img.save(dest / f"{name}.hd.png", optimize=True)
        words = [" ".join("wall" if info["wall"][2 * r][2 * c] == "#" and info["wall"][2 * r + 1][2 * c + 1] == "#" else "free"
                          for c in range(info["cols"])) for r in range(info["rows"])]
        entry = dict(name=name, file=f"{name}.hd.png", cols=info["cols"], rows=info["rows"], walk=words)
        if solid is not None:
            entry["doors"] = info["doors"]
            entry["walk"] = [" ".join(["wall"] * info["cols"])] * info["rows"]
        out.append(entry)
    (dest / "stamps.json").write_text(json.dumps(out, indent=1), encoding="utf-8")
    sheets = {}
    for t in meta["terrains"]:
        n = t["name"]
        keys = sorted(k for k in meta["stamps"] if k.startswith(n + "_") and "~" not in k)
        if not keys:
            continue
        cols = 12
        rows_n = -(-len(keys) // cols)
        sheet = Image.new("RGB", (cols * (CELL + 4) + 4, rows_n * (CELL + 4) + 4), (60, 60, 70))
        for i, k in enumerate(keys):
            im = by[k].img.crop((0, 0, CELL, CELL))
            sheet.paste(im, (4 + (i % cols) * (CELL + 4), 4 + (i // cols) * (CELL + 4)))
        sheet.save(dest / f"kit-{n}.png", optimize=True)
        sheets[n] = f"kit-{n}.png"
    tj = dict(set=setname, period=meta["period"], base=meta["base"],
              terrains=[dict(t, pieces=sheets.get(t["name"])) for t in meta["terrains"]],
              props=sorted(meta["props"]))
    (dest / "terrain.json").write_text(json.dumps(tj, indent=1) + "\n", encoding="utf-8", newline="\n")
    print(f"designer folder {dest}: {len(out)} props, {len(meta['terrains'])} terrains")


def make(setname: str, sheets: Path, textures: Path, work: Path, pack_tiles: Path | None, designer: Path | None):
    import importlib.util
    spec = importlib.util.spec_from_file_location("field_stamps", Path(__file__).with_name("field-stamps.py"))
    fs = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(fs)
    ctx, meta, stamps = build_stamps(setname, sheets, textures)
    pack_sheet(setname, stamps, work)
    layout = fs.load_layout(work / f"{setname}.layout.toml")
    out = work / "out"
    result = fs.build(layout, work, out)
    print(result["report"])
    ov = work / "ov"
    ov.mkdir(parents=True, exist_ok=True)
    for old in ov.glob("*.png"):
        old.unlink()
    for n, a in OVERLAYS.items():
        Image.fromarray(a, "RGBA").save(ov / f"{n}.ov.png", optimize=True)
    if pack_tiles:
        install(out, pack_tiles, setname, meta)
        for png in sorted(ov.glob("*.ov.png")):
            (pack_tiles / png.name).write_bytes(png.read_bytes())
    if designer:
        export_designer(setname, ctx, meta, stamps, designer)
    print(f"{setname}: {len(stamps)} stamps, {sum(s.cols * s.rows for s in stamps)} cells (of {4096 - 336})")
    return result


def main(argv):
    if argv and argv[0] == "--self-test":
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(SelfTest)
        return 0 if unittest.TextTestRunner(verbosity=1).run(suite).wasSuccessful() else 1
    if len(argv) >= 5 and argv[0] == "make":
        pack = Path(argv[argv.index("--pack") + 1]) if "--pack" in argv else None
        des = Path(argv[argv.index("--designer") + 1]) if "--designer" in argv else None
        if "--pictures" in argv:
            PICTURES[0] = Path(argv[argv.index("--pictures") + 1])
        make(argv[1], Path(argv[2]), Path(argv[3]), Path(argv[4]), pack, des)
        return 0
    print(__doc__)
    return 2


def synthetic_meta(period=2, face_h=2):
    return dict(period=period, base=dict(name="g"),
                terrains=[dict(name="sand", kind="flat", z=1, walk="free"),
                          dict(name="hill", kind="raised", z=3, walk="wall", face_h=face_h),
                          dict(name="pond", kind="flat", z=2, walk="wall")])


def rows_of(w, h, rects):
    g = [["."] * w for _ in range(h)]
    for x0, y0, x1, y1 in rects:
        for y in range(y0, y1):
            for x in range(x0, x1):
                g[y][x] = "#"
    return ["".join(r) for r in g]


class SelfTest(unittest.TestCase):
    def test_the_blob_has_47_cases_and_a_corner_counts_only_with_both_sides(self):
        self.assertEqual(len(BLOB), 47)
        self.assertEqual(canon(N | E | S | W | NE | SE | SW | NW), 255)
        self.assertNotEqual(canon(N | W | NW), canon(N | W))  # the corner between two set sides counts
        self.assertEqual(canon(E | S), canon(E | S | NE | NW))  # a corner whose sides are not both set does not
        self.assertNotEqual(canon(N | E | S | W), canon(N | E | S | W | NE))

    def test_a_rectangle_gets_corners_edges_and_an_inside(self):
        meta = synthetic_meta()
        cell, problems = resolve(meta, 8, 8, {"layers": {"sand": rows_of(8, 8, [(2, 2, 6, 6)])}})
        self.assertEqual(problems, [])
        name = lambda x, y: cell[y][x][0]
        self.assertEqual(name(0, 0), "g")
        self.assertEqual(name(2, 2), f"sand_{canon(E | S | SE)}")  # north-west corner
        self.assertEqual(name(5, 5), f"sand_{canon(N | W | NW)}")
        self.assertEqual(name(3, 2), f"sand_{canon(E | S | W | SE | SW)}")  # a north edge
        self.assertEqual(name(3, 3), "sand_255")

    def test_a_cell_takes_the_phase_of_its_place(self):
        cell, _ = resolve(synthetic_meta(period=3), 9, 9, {"layers": {"sand": rows_of(9, 9, [(0, 0, 9, 9)])}})
        self.assertEqual(cell[4][7][1], (4 % 3) * 3 + 7 % 3)
        self.assertEqual(resolve(synthetic_meta(period=3), 4, 4, {"layers": {}})[0][2][3], ("g", 2 * 3 + 0))

    def test_an_inner_corner_is_a_case_of_its_own(self):
        hole = ["........", ".######.", ".######.", ".######.", ".##.###.", ".######.", ".######.", "........"]
        cell, _ = resolve(synthetic_meta(), 8, 8, {"layers": {"sand": hole}})
        # next to the hole: its east side is open, and the corners behind it are not asked about
        self.assertEqual(cell[4][2][0], f"sand_{canon(N | S | W | SW | NW)}")
        # diagonal to the hole: both sides are set and the corner is not
        self.assertEqual(cell[3][2][0], f"sand_{canon(N | E | S | W | NE | SW | NW)}")

    def test_a_raised_terrain_gets_a_face_of_its_height_under_its_south_edge(self):
        meta = synthetic_meta()
        cell, problems = resolve(meta, 8, 10, {"layers": {"hill": rows_of(8, 10, [(2, 2, 6, 5)])}})
        self.assertEqual(problems, [])
        self.assertTrue(cell[4][3][0].startswith("hill_t") and cell[4][3][0].endswith("f"))  # a top over the face
        self.assertTrue(cell[3][3][0].startswith("hill_t") and not cell[3][3][0].endswith("f"))
        self.assertTrue(cell[5][3][0].startswith("hill_f1_"))
        self.assertTrue(cell[6][3][0].startswith("hill_f2_"))
        self.assertEqual(cell[7][3][0], "g")
        one, _ = resolve(synthetic_meta(face_h=1), 8, 10, {"layers": {"hill": rows_of(8, 10, [(2, 2, 6, 5)])}})
        self.assertTrue(one[5][3][0].startswith("hill_f1_"))
        self.assertEqual(one[6][3][0], "g")

    def test_a_face_that_meets_a_higher_cell_at_its_side_has_a_crease(self):
        # an L: the tall left part makes the face of the right part meet a top at its west side
        cell, _ = resolve(synthetic_meta(), 10, 10, {"layers": {"hill": rows_of(10, 10, [(2, 1, 4, 8), (4, 1, 7, 4)])}})
        self.assertTrue(cell[4][4][0].startswith("hill_f1_") and cell[4][4][0].endswith("_10"))  # west crease only

    def test_a_short_face_is_reported(self):
        _, problems = resolve(synthetic_meta(), 8, 5, {"layers": {"hill": rows_of(8, 5, [(2, 1, 6, 4)])}})
        self.assertEqual(len(problems), 1)
        self.assertIn("cut short", problems[0])
        _, problems = resolve(synthetic_meta(), 8, 9, {"layers": {"hill": rows_of(8, 9, [(2, 1, 6, 3), (2, 4, 6, 6)])}})
        self.assertEqual(len(problems), 1)  # a gap of one cell between two tops

    def test_the_highest_terrain_takes_a_cell_and_the_lower_one_sees_a_hole(self):
        meta = synthetic_meta()
        layers = {"sand": rows_of(8, 8, [(0, 0, 8, 8)]), "pond": rows_of(8, 8, [(3, 3, 5, 5)])}
        cell, _ = resolve(meta, 8, 8, {"layers": layers})
        self.assertTrue(cell[3][3][0].startswith("pond_"))
        # the sand around the pond has the pond as a side it does not hold: a north edge above the pond
        self.assertEqual(cell[2][3][0], f"sand_{canon(N | E | W | NE | NW)}")

    def test_unknown_terrains_and_bad_rows_are_refused(self):
        with self.assertRaises(Refusal):
            resolve(synthetic_meta(), 4, 4, {"layers": {"lava": ["...."] * 4}})
        with self.assertRaises(Refusal):
            resolve(synthetic_meta(), 4, 4, {"layers": {"sand": ["..."] * 4}})

    def test_every_case_a_layout_reaches_is_in_the_kit_and_a_missing_one_gets_its_nearest(self):
        meta = synthetic_meta()
        known = set(reachable_names(meta, trials=4000, seed=7))
        self.assertGreater(len(known), 100)
        rng = np.random.default_rng(99)
        for _ in range(300):
            w, h = int(rng.integers(5, 13)), int(rng.integers(6, 14))
            layers = {n: ["".join("#" if v else "." for v in r) for r in random_mask(rng, w, h)] for n in ("sand", "hill")}
            cell, problems = resolve(meta, w, h, {"layers": layers}, have=known)
            self.assertFalse([p for p in problems if "lacks" in p], problems)
        short = known - {"sand_250"}
        cell, problems = resolve(meta, 6, 6, {"layers": {"sand": rows_of(6, 6, [(1, 1, 5, 5)])}}, have=short)
        self.assertEqual(problems, [])
        self.assertEqual(nearest_name("sand_250", short), min(
            (n for n in short if n.startswith("sand_") and "_f" not in n and "_t" not in n),
            key=lambda n: (bin(250 ^ int(n[5:])).count("1"), n)))

    def test_pieces_join_without_seams(self):
        """Neighbouring pieces of random free-form masks agree along their shared border to within two pixels."""
        st = style(inset=12, round=18, round_in=10)
        rng = np.random.default_rng(5)
        seen = set()

        def cov(k):
            return smooth(piece_field(k, st["inset"], st["round"], st["round_in"])[0], -0.6, 0.6)

        for _ in range(120):
            m = random_mask(rng, 10, 10)
            for y in range(10):
                for x in range(10):
                    if not m[y, x]:
                        continue
                    a = canon(neighbours(m, x, y))
                    if x + 1 < 10 and m[y, x + 1]:
                        b = canon(neighbours(m, x + 1, y))
                        if (a, b, 0) not in seen:
                            seen.add((a, b, 0))
                            self.assertLessEqual(int((np.abs(cov(a)[:, -1] - cov(b)[:, 0]) > 0.3).sum()), 3, (a, b))
                    if y + 1 < 10 and m[y + 1, x]:
                        b = canon(neighbours(m, x, y + 1))
                        if (a, b, 1) not in seen:
                            seen.add((a, b, 1))
                            self.assertLessEqual(int((np.abs(cov(a)[-1, :] - cov(b)[0, :]) > 0.3).sum()), 3, (a, b))
        self.assertGreater(len(seen), 200)

    def test_the_texture_repeats_exactly(self):
        import tempfile
        rng = np.random.default_rng(2)
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "t.png"
            Image.fromarray(ndi.gaussian_filter(rng.integers(0, 256, (300, 300, 3)).astype(np.float64), (2, 2, 0)).astype(np.uint8)).save(path)
            t = load_texture(path, 96, 1.0)
        self.assertEqual(t.shape, (96, 96, 3))
        # the seam is no bigger than the picture's own steps from pixel to pixel
        step = np.abs(np.diff(t, axis=1)).mean()
        self.assertLess(np.abs(t[:, 0] - t[:, -1]).mean(), 3 * step + 2)
        self.assertLess(np.abs(t[0] - t[-1]).mean(), 3 * step + 2)

    def test_a_prop_loses_its_background_and_lies_on_the_ground(self):
        sheet = Image.new("RGB", (200, 200), (210, 212, 214))
        for y in range(60, 140):
            for x in range(60, 140):
                sheet.putpixel((x, y), (200, 30, 30))
        rgba = prop_rgba(sheet, (20, 20, 180, 180), 2, 2)
        self.assertEqual(rgba.shape, (128, 128, 4))
        self.assertEqual(rgba[0, 0, 3], 0)
        self.assertEqual(rgba[64, 64, 3], 255)
        on = lay_on(rgba, np.full((128, 128, 3), 50.0))
        self.assertTrue(np.allclose(on[0, 0], 50) and np.allclose(on[64, 64], (200, 30, 30)))


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
