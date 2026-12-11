#!/usr/bin/env python3
"""The streets of a set of stamps, painted as one network over the map's HD picture.

    python tools/mods/road-kit.py --self-test

Road pictures cut from different sheets never join: their asphalt and pavement differ in tone and their kerbs and lane marks
sit at other rows and columns. So a set whose `ground.json` has a `roads` entry does not paste its road stamps: this module
takes only the *shape* of each road piece of the layout (in cells, from its stamp's name), joins the shapes into one mask of
asphalt over the whole map and paints every material once: asphalt, pavement slabs, the kerb (the band round the asphalt),
lane marks and crossings. Pieces therefore join by construction. Where the pavement ends on grass, sand or scorched ground it
gets an edging stone with the ground growing a little over it; where it ends on a paved square, the edging stone alone.

Every street is `HALF * 2` cells of asphalt centred in the 5 cells of its piece; the avenue is centred 3.5 cells from the
left of its 6, which is where the layouts put it against a 5-cell street.
"""

import re
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw
from scipy import ndimage as ndi
from scipy.spatial import cKDTree

HALF = 0.9           # half the width of a street's asphalt, cells
MID = 2.5            # the centre line of a 5-cell piece
KERB = 0.17          # the kerb's width, cells
AV_MID, AV_HALF, MEDIAN = 3.5, 1.9, 0.46  # the avenue: its centre, half its asphalt, half its median strip

ROAD = re.compile(r"^(cross|tee_[nsew]|curve_(ne|nw|se|sw)|cul_[se]|roundabout|road_[vh]\d|road_sbend|road_cracked|"
                  r"avenue(_cap_[ns])?|parking|dirt(_h|_w)?|crater_[vh]\d|stalled_[vh]_\w)$")
# the cells of these pieces are not pavement: the ground under them is the class the set names (`roads.verge`)
DIRT = re.compile(r"^dirt(_h|_w)?$")

OTHER, ASPHALT, KERBSTONE, PAVEMENT, PAINT = 0, 1, 2, 3, 4


def root(name: str) -> str:
    return name[:-6] if name.endswith("_solid") else name


def is_road(name: str) -> bool:
    return bool(ROAD.match(root(name)))


def _dash(t):
    """A dashed line along `t` (cells): one dash a cell, every whole cell (a piece's border) in a gap."""
    return np.abs(np.mod(t, 1.0) - 0.5) < 0.29


def _line(offset, t, width=0.045):
    return (np.abs(offset) <= width) & _dash(t)


def _stripes(across, along, near, far):
    """A pedestrian crossing: stripes along the street, between `near` and `far` cells from the junction's centre."""
    return (along >= near) & (along <= far) & (np.abs(across) <= HALF - 0.1) & (np.mod(across + 0.12, 0.32) < 0.18)


def _smooth(t):
    t = np.clip(t, 0.0, 1.0)
    return t * t * (3 - 2 * t)


def _path(points, u, v):
    """The distance of each (u, v) from the polyline `points` (dense), and the length along it of the nearest point."""
    p = np.asarray(points, np.float64)
    s = np.concatenate([[0.0], np.cumsum(np.hypot(*np.diff(p, axis=0).T))])
    d, i = cKDTree(p).query(np.stack([u.ravel(), v.ravel()], axis=1))
    return d.reshape(u.shape), s[i].reshape(u.shape), s[-1]


def shape(name: str, u, v, gx, gy, joined):
    """A road piece at its pixels: (u, v) cells from its top left, (gx, gy) cells from the map's; `joined` says whether a
    parking lot goes on to the left and right. Returns (asphalt, pavement, dirt path, lane paint) masks."""
    a = np.zeros(u.shape, bool)
    paint = np.zeros(u.shape, bool)
    dirt = np.zeros(u.shape, bool)
    pave = np.ones(u.shape, bool)
    x, y = u - MID, v - MID
    if re.match(r"^(road_v\d|crater_v\d|stalled_v_\w)$", name):
        a = np.abs(x) <= HALF
        paint = _line(x, gy)
    elif re.match(r"^(road_h\d|crater_h\d|stalled_h_\w)$", name):
        a = np.abs(y) <= HALF
        paint = _line(y, gx)
    elif name == "cross" or name.startswith("tee_"):
        arms = [d for d in "nsew" if name != f"tee_{d}"]
        a = (np.abs(x) <= HALF) & (np.abs(y) <= HALF)
        for d in arms:
            along, across = {"n": (-y, x), "s": (y, x), "w": (-x, y), "e": (x, y)}[d]
            a |= (np.abs(across) <= HALF) & (along >= 0)
            paint |= _stripes(across, along, 1.15, 1.75)
            paint |= (along > 1.9) & _line(across, gy if d in "ns" else gx)
    elif name.startswith("curve_"):
        arms = name[6:]
        cx = 5.0 if "e" in arms else 0.0
        cy = 0.0 if "n" in arms else 5.0
        r = np.hypot(u - cx, v - cy)
        a = np.abs(r - MID) <= HALF
        turn = np.arctan2(np.abs(v - cy), np.abs(u - cx)) / (np.pi / 2)
        paint = _line(r - MID, turn * 4)
    elif name in ("cul_s", "cul_e"):
        along, across = (y, x) if name == "cul_s" else (x, y)  # `along` grows toward the street
        a = (np.hypot(across, along + 0.45) <= 1.65) | ((np.abs(across) <= HALF) & (along >= -0.45))
        paint = (along > 1.5) & _line(across, gy if name == "cul_s" else gx)
    elif name == "roundabout":
        r = np.hypot(x, y)
        arms = ((np.abs(x) <= HALF) | (np.abs(y) <= HALF)) & (r >= 1.5)
        a = ((r <= 2.05) | arms) & (r > 1.12)
        for along, across in ((-y, x), (y, x), (-x, y), (x, y)):
            paint |= _stripes(across, along, 2.1, 2.42)
        paint |= (np.abs(r - 1.62) <= 0.035) & (np.mod(np.arctan2(y, x) / (2 * np.pi) * 14, 1.0) < 0.5)
    elif name.startswith("avenue"):
        q = u - AV_MID
        if name == "avenue":
            half = AV_HALF
            island = np.abs(q) <= MEDIAN
            paint = _line(np.abs(q) - (AV_HALF + MEDIAN) / 2, gy)
        else:
            depth = v if name == "avenue_cap_n" else 2.0 - v  # cells from the street that goes into the avenue
            half = HALF + (AV_HALF - HALF) * _smooth((depth - 0.15) / 1.25)
            nose = 1.35
            island = np.hypot(q, np.minimum(depth - nose, 0.0)) <= MEDIAN
            paint = (depth < 0.65) & _line(q, gy)
        a = (np.abs(q) <= half) & ~island
    elif name == "road_sbend":
        t = np.linspace(0.0, 1.0, 400)
        points = [(-1.0 + k / 40, MID) for k in range(40)]
        points += [(6.0 * k, MID + 2.0 * float(_smooth((k - 0.08) / 0.84))) for k in t]
        points += [(6.0 + k / 40, MID + 2.0) for k in range(1, 41)]
        d, s, total = _path(points, u, v)
        a = d <= HALF
        paint = (d <= 0.045) & _dash((s - 1.0) * 6.0 / (total - 2.0))
    elif name == "road_cracked":  # the street breaks off a little before the piece's end
        a = (np.abs(x) <= HALF) & (v <= 3.1)
        pave = v <= 3.1
        paint = (v < 1.6) & _line(x, gy)
    elif name == "parking":
        left, right = joined
        rows = v.max() + v.min()
        a = (v >= 0.28) & (v <= rows - 0.28)
        if not left:
            a &= u >= 0.28
        if not right:
            a &= u <= u.max() + u.min() - 0.28
        bay = np.abs(np.mod(gx, 1.5) - 0.75) <= 0.04
        paint = a & ((bay & (v >= 0.5) & (v <= 1.9)) | ((np.abs(v - 0.5) <= 0.04) & (u >= 0.5) & (u <= u.max() - 0.5)))
    elif name == "dirt_h":
        pave = np.zeros(u.shape, bool)
        dirt = np.abs(y) <= HALF
    elif name in ("dirt", "dirt_w"):  # the street on one side gives way to a track on the other
        ragged = 0.12 * np.sin(gy * 9.0) + 0.07 * np.sin(gy * 23.0 + 1.0)
        depth = u if name == "dirt" else 5.0 - u  # cells from the side the street comes from
        a = (np.abs(y) <= HALF) & (depth <= 1.9 + ragged)
        pave = depth <= 2.0 + ragged
        dirt = (np.abs(y) <= HALF) & ~a
        paint = (depth < 1.7) & _line(y, gx)
    else:
        raise ValueError(f"no road shape for {name!r}")
    return a, pave | a, dirt, paint & a


def _closing(mask, radius):
    """A morphological closing with a disc: the inner corners of the asphalt become round."""
    pad = int(radius) + 2
    m = np.pad(mask, pad, mode="edge")
    grown = ndi.distance_transform_edt(~m) <= radius
    shrunk = ndi.distance_transform_edt(grown) > radius
    return shrunk[pad:-pad, pad:-pad] | mask


def network(layout: dict, stamps: dict, px: int) -> dict:
    """The map's streets as masks at `px` pixels a cell: `asphalt`, `pave` (everything paved, asphalt included), `dirt`,
    `paint`, `labels` (OTHER, ASPHALT, KERBSTONE, PAVEMENT) and `out` (the distance of each pixel from the asphalt)."""
    W, H = layout["width"] * px, layout["height"] * px
    masks = {k: np.zeros((H, W), bool) for k in ("asphalt", "pave", "dirt", "paint")}
    pieces = [p for p in layout["pieces"] if is_road(p["stamp"])]
    lots = {(p["x"], p["y"]) for p in pieces if root(p["stamp"]) == "parking"}
    for p in pieces:
        name = root(p["stamp"])
        info = stamps[p["stamp"]] if p["stamp"] in stamps else stamps[name]
        cols, rows = info["cols"], info["rows"]
        v, u = np.mgrid[0:rows * px, 0:cols * px]
        u, v = (u + 0.5) / px, (v + 0.5) / px
        joined = ((p["x"] - cols, p["y"]) in lots, (p["x"] + cols, p["y"]) in lots)
        a, pave, dirt, paint = shape(name, u, v, u + p["x"], v + p["y"], joined)
        at = (slice(p["y"] * px, (p["y"] + rows) * px), slice(p["x"] * px, (p["x"] + cols) * px))
        for key, m in (("asphalt", a), ("pave", pave), ("dirt", dirt), ("paint", paint)):
            masks[key][at] |= m
    if masks["asphalt"].any():
        masks["asphalt"] = _closing(masks["asphalt"], 0.35 * px) & masks["pave"]
        out = ndi.distance_transform_edt(~masks["asphalt"]).astype(np.float32)
    else:
        out = np.full((H, W), 1e6, np.float32)
    labels = np.where(masks["pave"], PAVEMENT, OTHER).astype(np.uint8)
    labels[masks["pave"] & (out <= KERB * px)] = KERBSTONE
    labels[masks["asphalt"]] = ASPHALT
    return dict(masks, labels=labels, out=out)


def _noise(rng, shape_, sigma):
    n = ndi.gaussian_filter(rng.standard_normal(shape_).astype(np.float32), sigma)
    return n / (n.std() + 1e-6)


def materials(pack: Path, field_set: str) -> dict:
    """The one colour of each material of the set, read from its crossing's picture (asphalt in the middle, slabs in a corner)."""
    path = pack / "tiles" / field_set / "cross.hd.png"
    if not path.is_file():
        return {"asphalt": np.array((70.0, 70.0, 74.0)), "pave": np.array((226.0, 208.0, 168.0))}
    a = np.asarray(Image.open(path).convert("RGB"), np.float32)
    k = a.shape[0] / 320
    middle = a[int(155 * k):int(235 * k), int(120 * k):int(200 * k)]
    corner = a[int(10 * k):int(80 * k), int(10 * k):int(75 * k)]
    return {"asphalt": np.median(middle.reshape(-1, 3), axis=0), "pave": np.median(corner.reshape(-1, 3), axis=0)}


def _planting(base, mask, picture: Path, box):
    """The plants of a roundabout or a median: the crop `box` of a stamp's picture, repeated over the masked pixels."""
    if not picture.is_file() or not mask.any():
        return
    crop = np.asarray(Image.open(picture).convert("RGB").crop(box), np.float32)
    tile = np.concatenate([crop, crop[::-1]], axis=0)
    tile = np.concatenate([tile, tile[:, ::-1]], axis=1)
    lab, _ = ndi.label(mask)
    for i, at in enumerate(ndi.find_objects(lab)):
        here = lab[at] == i + 1
        h, w = here.shape
        th, tw = crop.shape[:2]
        ox = max(0, (tw - w) // 2)  # a strip is centred on the plants; a taller one repeats them
        reps = np.tile(tile, (h // tile.shape[0] + 1, (w + ox) // tile.shape[1] + 1, 1))
        base[at][here] = reps[:h, ox:ox + w][here]


def paint_roads(base: np.ndarray, layout: dict, stamps: dict, classes: np.ndarray, hard: list, pack: Path, field_set: str,
                px: int, dirt_texture=None, soot: float | None = None) -> np.ndarray:
    """Paints the streets over `base` (the ground, float RGB, changed in place). `classes` is the class index of each pixel and
    `hard` the indices of the classes that are paving (no plants grow over the pavement's edge there)."""
    net = network(layout, stamps, px)
    if not (net["pave"].any() or net["dirt"].any()):
        return base
    H, W = net["pave"].shape
    k = px / 64
    rng = np.random.default_rng(1207)
    mat = materials(pack, field_set)
    yy, xx = np.mgrid[0:H, 0:W]
    gx, gy = xx / px, yy / px
    fine = _noise(rng, (H, W), 0.8 * k)
    soft = _noise(rng, (H, W), 9 * k)

    # the track: bare earth with an uneven edge
    if net["dirt"].any():
        d = ndi.gaussian_filter(net["dirt"].astype(np.float32), 5 * k) + 0.09 * _noise(rng, (H, W), 4 * k)
        alpha = np.clip((d - 0.42) * 6.0, 0, 1)[..., None]
        if dirt_texture is None:
            earth = np.array((196.0, 160.0, 108.0), np.float32) + (6 * fine + 5 * soft)[..., None]
        else:
            t = dirt_texture
            earth = np.tile(t, (H // t.shape[0] + 1, W // t.shape[1] + 1, 1))[:H, :W]
        base += alpha * (earth - base)

    pave, asphalt, labels, out = net["pave"], net["asphalt"], net["labels"], net["out"]
    # slabs of three quarters of a cell, every other row moved by half of one
    side = 0.75
    row = np.floor(gy / side).astype(int)
    sx = gx / side + 0.5 * (row & 1)
    col = np.floor(sx).astype(int)
    tone = rng.normal(0, 2.2, (row.max() + 1, col.max() + 1)).astype(np.float32)[row, col]
    joint = (np.minimum(np.mod(sx, 1.0), np.mod(gy / side, 1.0)) * side * px) < 1.8 * k
    lit = (np.minimum(np.mod(sx, 1.0), np.mod(gy / side, 1.0)) * side * px) < 3.6 * k
    slab = mat["pave"] + (tone + 3.0 * fine + 1.8 * soft)[..., None]
    slab[lit] += 9
    slab[joint] = mat["pave"] * 0.78
    road = slab.astype(np.float32)

    kerb = labels == KERBSTONE
    gdy, gdx = np.gradient(ndi.gaussian_filter(out, 3 * k))
    along = np.where(np.abs(gdx) > np.abs(gdy), gy, gx)  # the kerb's joints cross it
    stone = np.minimum(mat["pave"] * 1.05 + 6, 250) + (3.0 * fine)[..., None]
    stone[np.mod(along * 2, 1.0) < 0.06] = mat["pave"] * 0.74
    road[kerb] = stone[kerb]
    road[kerb & (out <= 2.5 * k)] = mat["pave"] * 0.52
    road[(labels == PAVEMENT) & (out <= KERB * px + 1.6 * k)] = mat["pave"] * 0.72

    tar = mat["asphalt"] + (4.5 * fine + 2.0 * soft)[..., None]
    grit = _noise(rng, (H, W), 1.3 * k)
    tar[grit > 2.3] += 14
    tar[grit < -2.3] -= 10
    inside = ndi.distance_transform_edt(asphalt)
    tar *= np.where(inside <= 5 * k, 0.78, 1.0)[..., None]
    road[asphalt] = tar[asphalt]
    marks = net["paint"] & (inside > 3 * k)
    road[marks] = np.array((231.0, 227.0, 210.0)) + (5.0 * fine[marks] - 3.0 * np.clip(soft[marks], 0, 2))[:, None]

    # the outer edge of the pavement
    deep = ndi.distance_transform_edt(pave).astype(np.float32)
    _, (iy, ix) = ndi.distance_transform_edt(pave, return_indices=True)
    natural = ~np.isin(classes[iy, ix], hard) & ~net["dirt"][iy, ix]
    ragged = _noise(rng, (H, W), 3.5 * k) + 0.5 * _noise(rng, (H, W), 1.2 * k)
    over = np.where(natural, np.clip(3.5 + 3.5 * ragged, 0.0, 11.0) * k, 0.0)  # how far the ground grows over the edge
    # a street that stops on open ground (rubble, grass) is broken off, not cut straight
    broken = natural & ndi.binary_dilation(asphalt, iterations=max(1, int(2 * k)))[iy, ix] & asphalt
    over = np.where(broken, np.clip(22.0 + 14.0 * ragged + 12.0 * _noise(rng, (H, W), 10 * k), 2.0, 56.0) * k, over)
    open_ground = deep < 1e5
    edging = pave & ~asphalt & (labels == PAVEMENT) & open_ground & (deep <= over + 11 * k)
    road[edging] = (mat["pave"] * 0.97 + (3.0 * fine)[..., None])[edging]
    road[edging & (np.mod((gx + gy) * 2, 1.0) < 0.05)] = mat["pave"] * 0.76
    road[pave & ~asphalt & open_ground & (np.abs(deep - over - 11 * k) <= 1.0 * k)] = mat["pave"] * 0.70
    road[pave & ~asphalt & open_ground & natural & (deep > over) & (deep <= over + 3 * k)] *= 0.72

    if soot:
        road = road * soot + np.array((10.0, 4.0, 0.0), np.float32)
        smudges = Image.new("L", (W, H), 0)
        cracks = Image.new("L", (W, H), 0)
        ds, dc = ImageDraw.Draw(smudges), ImageDraw.Draw(cracks)
        for _ in range(W * H // int(20000 * k * k)):
            x, y, r = rng.integers(0, W), rng.integers(0, H), int(rng.integers(10, 30) * k)
            ds.ellipse([x - r, y - r // 2, x + r, y + r // 2], fill=int(rng.integers(24, 48)))
        for _ in range(W * H // int(42000 * k * k)):
            x, y = int(rng.integers(0, W)), int(rng.integers(0, H))
            line = [(x, y)]
            for _ in range(int(rng.integers(3, 7))):
                x += int(rng.integers(-18, 19) * k)
                y += int(rng.integers(-18, 19) * k)
                line.append((x, y))
            dc.line(line, fill=190, width=max(1, round(2 * k)))
        for layer, ink, blur in ((smudges, (20.0, 14.0, 10.0), 6.0 * k), (cracks, (24.0, 20.0, 18.0), 0.8)):
            al = ndi.gaussian_filter(np.asarray(layer, np.float32) / 255.0, blur)[..., None]
            road = road * (1 - al) + np.array(ink, np.float32) * al
    road = np.clip(road, 0, 255).astype(np.float32)

    # lay the paving over the ground: its edge is cut where the ground grows over it, and casts a thin shadow outside
    alpha = np.where(pave, np.clip((deep - over) / (1.5 * k) + 0.5, 0, 1), 0.0).astype(np.float32)
    alpha[asphalt & ~natural] = 1.0
    near = ndi.distance_transform_edt(alpha < 0.5)
    shadow = (alpha < 0.5) & (near <= 7 * k)
    base[shadow] *= (0.82 + 0.18 * np.clip(near[shadow] / (7 * k), 0, 1))[:, None]
    base += alpha[..., None] * (road - base)

    # plants inside the kerb of the roundabout's island and of the avenue's median
    wide = np.zeros(pave.shape, bool)
    avenue = np.zeros(pave.shape, bool)
    inner = (labels == PAVEMENT) | (labels == KERBSTONE)
    for p in layout["pieces"]:
        name = root(p["stamp"])
        if name == "roundabout" or name.startswith("avenue"):
            cols = 6 if name.startswith("avenue") else 5
            rows = {"avenue": 4, "roundabout": 5}.get(name, 2)
            at = (slice(p["y"] * px, (p["y"] + rows) * px), slice(p["x"] * px, (p["x"] + cols) * px))
            if name == "roundabout":
                wide[at] = inner[at] & (np.hypot(gx[at] - p["x"] - MID, gy[at] - p["y"] - MID) < 1.12)
            else:
                avenue[at] = inner[at] & (np.abs(gx[at] - p["x"] - AV_MID) < MEDIAN)
    folder = pack / "tiles" / field_set
    planted = out > KERB * px + 1.6 * k
    _planting(base, wide & planted, folder / "roundabout.hd.png", (104, 104, 216, 216))
    _planting(base, avenue & planted, folder / "avenue.hd.png", (170, 0, 212, 256))
    return base


def judged(layout: dict, stamps: dict, px: int) -> np.ndarray:
    """The labels `map-verify.py` judges the streets' seams by (C6): the network's materials and its lane paint, and nothing
    (OTHER) where a picture lies over them: a crater's pit, the plants of the roundabout and of the avenue's median."""
    net = network(layout, stamps, px)
    labels = np.where(net["paint"], PAINT, net["labels"]).astype(np.uint8)
    deep = ndi.distance_transform_edt(net["pave"])  # the ground grows over the outer edge, a broken end more
    labels[(deep < 0.3 * px) | (net["asphalt"] & (deep < 0.9 * px))] = OTHER
    for p in layout["pieces"]:
        name = root(p["stamp"])
        if not (name.startswith(("crater_", "avenue")) or name == "roundabout"):
            continue
        cols = 6 if name.startswith("avenue") else 5
        rows = {"avenue": 4, "avenue_cap_n": 2, "avenue_cap_s": 2}.get(name, 5)
        at = labels[p["y"] * px:(p["y"] + rows) * px, p["x"] * px:(p["x"] + cols) * px]
        v, u = np.mgrid[0:rows * px, 0:cols * px]
        u, v = (u + 0.5) / px, (v + 0.5) / px
        if name.startswith("avenue"):
            at[np.abs(u - AV_MID) < MEDIAN] = OTHER
        else:
            at[np.hypot(u - MID, v - MID) < (2.25 if name.startswith("crater_") else 1.12)] = OTHER
    for p in layout["pieces"]:  # a car left in the street (`cell-town-art.py`) lies over it
        name = root(p["stamp"])
        if name.startswith("stalled_"):
            cols, rows = (5, 3) if name.startswith("stalled_v") else (3, 5)
            labels[p["y"] * px:(p["y"] + rows) * px, p["x"] * px:(p["x"] + cols) * px] = OTHER
    return labels


def pit_only(overlay: Image.Image) -> Image.Image:
    """A crater's alpha picture cut to the round pit itself (64 pixels a cell, 5 cells a side)."""
    a = np.array(overlay.convert("RGBA"), np.float32)
    h, w = a.shape[:2]
    y, x = np.mgrid[0:h, 0:w]
    r = np.hypot((x + 0.5 - w / 2) / 64, (y + 0.5 - h / 2) / 64)
    a[..., 3] *= np.clip((1.95 - r) / 0.25, 0, 1)
    return Image.fromarray(a.astype(np.uint8), "RGBA")


class SelfTest(__import__("unittest").TestCase):
    """Neighbouring pieces join: on both sides of every border the same material lies at the same place."""

    stamps = {n: {"cols": c, "rows": r} for n, c, r in (
        ("cross", 5, 5), ("curve_sw", 5, 5), ("curve_ne", 5, 5), ("road_h3", 3, 5), ("road_v3", 5, 3), ("avenue", 6, 4),
        ("avenue_cap_n", 6, 2), ("avenue_cap_s", 6, 2), ("roundabout", 5, 5), ("road_sbend", 6, 7), ("dirt", 5, 5),
        ("dirt_h", 2, 5), ("cul_s", 5, 5), ("parking", 6, 3), ("tee_n", 5, 5))}

    def net(self, pieces, w, h):
        layout = {"width": w, "height": h, "pieces": [{"stamp": s, "x": x, "y": y} for s, x, y in pieces]}
        return network(layout, self.stamps, 64)

    def assert_joined(self, labels, vertical_at=(), horizontal_at=()):
        """The label columns (rows) just before and after a border differ in few pixels (a curve bends a pixel or two)."""
        for x in vertical_at:
            a, b = labels[:, x * 64 - 1], labels[:, x * 64]
            self.assertLessEqual(int(((a != b) & (a != OTHER) & (b != OTHER)).sum()), 6, f"border x={x}")
        for y in horizontal_at:
            a, b = labels[y * 64 - 1], labels[y * 64]
            self.assertLessEqual(int(((a != b) & (a != OTHER) & (b != OTHER)).sum()), 6, f"border y={y}")

    def test_straights_curves_and_a_crossing_join(self):
        net = self.net([("road_h3", 0, 0), ("cross", 3, 0), ("curve_sw", 8, 0), ("road_v3", 8, 5), ("curve_ne", 8, 8),
                        ("road_h3", 13, 8)], 16, 16)
        self.assert_joined(net["labels"][:5 * 64], vertical_at=(3, 8))
        self.assert_joined(net["labels"][:, 8 * 64:13 * 64], horizontal_at=(5, 8))
        self.assert_joined(net["labels"][8 * 64:13 * 64], vertical_at=(13,))
        self.assertEqual(net["labels"][int(2.5 * 64), 64], ASPHALT)
        self.assertEqual(net["labels"][32, 64], PAVEMENT)
        self.assertEqual(net["labels"][int((2.5 - HALF - 0.08) * 64), 64], KERBSTONE)

    def test_the_avenue_sits_on_the_street_that_goes_into_it(self):
        net = self.net([("cross", 1, 0), ("avenue_cap_n", 0, 5), ("avenue", 0, 7), ("avenue_cap_s", 0, 11), ("roundabout", 1, 13)],
                       16, 32)
        self.assert_joined(net["labels"][:, :6 * 64], horizontal_at=(5, 7, 11, 13))
        self.assertEqual(net["labels"][9 * 64, int(AV_MID * 64)], PAVEMENT)  # the median
        self.assertEqual(net["labels"][9 * 64, int((AV_MID + 1.2) * 64)], ASPHALT)

    def test_the_s_bend_goes_two_cells_down_and_the_track_has_no_paving(self):
        net = self.net([("road_h3", 0, 0), ("road_sbend", 3, 0), ("road_h3", 9, 2), ("dirt", 12, 2), ("dirt_h", 17, 2)], 32, 16)
        self.assert_joined(net["labels"][:, :17 * 64], vertical_at=(3, 9, 12))
        self.assertFalse(net["pave"][:, 15 * 64:].any())
        self.assertTrue(net["dirt"][int(4.5 * 64), 18 * 64])


def main(argv):
    if argv == ["--self-test"]:
        unittest = __import__("unittest")
        suite = unittest.defaultTestLoader.loadTestsFromTestCase(SelfTest)
        return 0 if unittest.TextTestRunner(verbosity=1).run(suite).wasSuccessful() else 1
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
