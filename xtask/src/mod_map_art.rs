//! `mod-map-art <pack> --map <id> --from-map <n>... --store <art store>`: the HD art of a pack map made of the blocks of
//! original maps (`docs/mods/art.md`, `[[map_art]]`). The art store holds each original map's picture cut into tiles of
//! one block (`maps/index.json`), so a pack map's tile starts as the tile where an original map `n` has the same block.
//! Where the maps named have the block more than once, the tile is from the place whose neighbours are most like the new
//! cell's, which hides most seams (a cliff or a coast reaches over the edge of its block). The seams that are left,
//! between tiles that were not neighbours where they come from, are blended across a narrow band (`--feather`), and
//! `--ground` repaints the green of the grass in another colour. `--variety` keeps a large open ground from looking
//! tiled: a cell of open ground takes any of its block's places, flipped; small rocks and patches cut from the
//! source maps are scattered on it; and the light and the warmth of the whole map vary a little. All of it follows from
//! the cell's position, so the same input gives the same files.
//!
//! No blend can hide a rock that the layout cuts: a block that holds part of a larger formation, beside a block that does
//! not hold the rest, ends it in a straight line, in this art and in the console's picture alike. So the layout is checked
//! first ([`cut_edges`]), and a cut one is refused (`--allow-cuts` draws it all the same).
//!
//! The files are the pictures the pack's `[[map_art]]` entry names. They are derived from the game's art: inside the
//! repository they are written only where git ignores them.

use crate::mod_map_scope;
use anyhow::{Context, bail};
use serde::Deserialize;
use ssd_mod::{MapArtEntry, MapEntry};
use std::cmp::Reverse;
use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The file offset of the field's attribute table (`06:E035`).
const ATTRIBUTES: usize = 0x06 * 0x8000 + 0x6035;

/// A map's blocks, row by row.
#[derive(Debug, Clone, Copy)]
pub struct Grid<'a> {
    pub width: usize,
    pub height: usize,
    pub blocks: &'a [u8],
}

/// The width of the blended band on each side of a seam, in pixels of the art (4x), without `--feather`.
pub const FEATHER: usize = 48;
/// The widest band: half of the store's tile, so that the bands of two edges do not meet.
const MAX_FEATHER: usize = 512;
/// How far apart (the most of the three channels) two pixels may be and still blend fully, and how much farther apart
/// they blend less and less, until not at all.
const ALIKE: u32 = 48;
/// The light of the game's grass, which `--ground` gives its own colour to.
const GRASS_LIGHT: i32 = 135;

/// What `mod-map-art` was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub pack: PathBuf,
    pub map: u8,
    /// The original maps the blocks come from; a tie between two places takes the map named first.
    pub from_maps: Vec<u8>,
    pub store: PathBuf,
    /// The blended band on each side of a seam, in pixels; 0 blends nothing.
    pub feather: usize,
    /// The colour the grass is repainted in.
    pub ground: Option<[u8; 3]>,
    /// Whether open ground is varied from cell to cell.
    pub variety: bool,
    /// Whether a layout that cuts a rock is drawn all the same.
    pub allow_cuts: bool,
    /// The chapter whose map and art entry are meant (`--chapter`); `None`: every `[[map_art]]` entry of the map.
    pub chapter: Option<String>,
}

/// The options of `mod-map-art`.
///
/// # Errors
///
/// An unknown or missing option, or a map number that is not one.
pub fn parse_args(args: &[&str]) -> Result<Args, String> {
    let (mut pack, mut map, mut from_maps, mut store) = (None, None, Vec::new(), None);
    let (mut feather, mut ground, mut variety, mut allow_cuts) = (FEATHER, None, false, false);
    let mut chapter = None;
    let mut iter = args.iter();
    while let Some(&arg) = iter.next() {
        let mut value = || iter.next().copied().ok_or(format!("{arg}: a value is needed"));
        let number = |text: &str| text.parse::<u8>().map_err(|_| format!("{arg}: bad map {text}"));
        match arg {
            "--map" => map = Some(number(value()?)?),
            "--chapter" => chapter = Some(value()?.to_owned()),
            "--from-map" => from_maps.push(number(value()?)?),
            "--feather" => {
                let text = value()?;
                feather = text
                    .parse()
                    .ok()
                    .filter(|&width| width <= MAX_FEATHER)
                    .ok_or(format!("{arg}: 0 to {MAX_FEATHER} pixels, not {text}"))?;
            }
            "--ground" => {
                let text = value()?;
                let colour = u32::from_str_radix(text, 16)
                    .ok()
                    .filter(|_| text.len() == 6)
                    .ok_or(format!("{arg}: a colour RRGGBB, not {text}"))?;
                let [_, red, green, blue] = colour.to_be_bytes();
                ground = Some([red, green, blue]);
            }
            "--variety" => variety = true,
            "--allow-cuts" => allow_cuts = true,
            "--store" => store = Some(PathBuf::from(value()?)),
            path if pack.is_none() && !path.starts_with("--") => pack = Some(PathBuf::from(path)),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(Args {
        pack: pack.ok_or("the pack's folder is needed")?,
        map: map.ok_or("--map is needed")?,
        from_maps: Some(from_maps).filter(|maps| !maps.is_empty()).ok_or("--from-map is needed")?,
        store: store.ok_or("--store is needed")?,
        feather,
        ground,
        variety,
        allow_cuts,
        chapter,
    })
}

/// A block's side in cells of 8 pixels, the grain of the field's collision.
pub const SIDE_CELLS: usize = 32;
/// Which cells of a block are solid, row by row.
pub type Solid = [[bool; SIDE_CELLS]; SIDE_CELLS];

/// How far along an edge, in cells, a rock may be from its other half and still meet it.
const MEETS: usize = 2;
/// How many cells of a rock without their other half make a cut.
const CUT_CELLS: usize = 2;

/// A side of a cell of the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Side {
    const ALL: [Self; 4] = [Self::Top, Self::Bottom, Self::Left, Self::Right];

    fn step(self) -> (isize, isize) {
        match self {
            Self::Top => (0, -1),
            Self::Bottom => (0, 1),
            Self::Left => (-1, 0),
            Self::Right => (1, 0),
        }
    }

    fn opposite(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    /// The solid cells of `block` along this side.
    fn of(self, block: &Solid) -> [bool; SIDE_CELLS] {
        std::array::from_fn(|k| match self {
            Self::Top => block[0][k],
            Self::Bottom => block[SIDE_CELLS - 1][k],
            Self::Left => block[k][0],
            Self::Right => block[k][SIDE_CELLS - 1],
        })
    }
}

/// A rock the layout cuts: cell `(x, y)`, of `block`, whose rock goes past its `side` on the source maps, beside
/// `against`, which does not hold the rest; `lost` cells of the edge are cut.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cut {
    pub x: usize,
    pub y: usize,
    pub side: Side,
    pub block: u8,
    pub against: u8,
    pub lost: usize,
}

/// The place `(x, y)` one step to `side`, if the grid has it.
fn beside(grid: Grid<'_>, (x, y): (usize, usize), side: Side) -> Option<(usize, usize)> {
    let (dx, dy) = side.step();
    let x = x.checked_add_signed(dx).filter(|&x| x < grid.width)?;
    let y = y.checked_add_signed(dy).filter(|&y| y < grid.height)?;
    Some((x, y))
}

/// The edges of `target` that cut a rock. A rock of a block goes past a side where, at every place of the block on the
/// `sources`, the cells along that side are solid and so are those across the edge. The map cuts it where the cell
/// across its own edge is not solid within [`MEETS`] cells. The map's outer edge cuts nothing: nothing is drawn past it.
pub fn cut_edges(sources: &[Grid<'_>], target: Grid<'_>, solid: impl Fn(u8) -> Solid) -> Vec<Cut> {
    let crossing = |block: u8, side: Side| {
        let mut crossing: Option<[bool; SIDE_CELLS]> = None;
        let own = side.of(&solid(block));
        for grid in sources {
            for (k, _) in grid.blocks.iter().enumerate().filter(|&(_, &b)| b == block) {
                let Some((x, y)) = beside(*grid, (k % grid.width, k / grid.width), side) else {
                    continue;
                };
                let over = side.opposite().of(&solid(grid.blocks[y * grid.width + x]));
                let before = crossing.unwrap_or(own);
                crossing = Some(std::array::from_fn(|i| before[i] && over[i]));
            }
        }
        crossing.unwrap_or([false; SIDE_CELLS])
    };
    let mut known = BTreeMap::new();
    let mut cuts = Vec::new();
    for (index, &block) in target.blocks.iter().enumerate() {
        let (x, y) = (index % target.width, index / target.width);
        for side in Side::ALL {
            let Some((nx, ny)) = beside(target, (x, y), side) else { continue };
            let against = target.blocks[ny * target.width + nx];
            let rock = *known.entry((block, side as u8)).or_insert_with(|| crossing(block, side));
            let there = side.opposite().of(&solid(against));
            let lost = (0..SIDE_CELLS)
                .filter(|&i| {
                    let near = i.saturating_sub(MEETS)..(i + MEETS + 1).min(SIDE_CELLS);
                    rock[i] && !there[near].contains(&true)
                })
                .count();
            if lost >= CUT_CELLS {
                cuts.push(Cut { x, y, side, block, against, lost });
            }
        }
    }
    cuts
}

/// How alike the surroundings of two cells are: each of the 8 neighbours that is the same block counts, the four that
/// share an edge twice. Past the map's edge is a neighbour of its own.
fn likeness(a: Grid<'_>, at: (usize, usize), b: Grid<'_>, bt: (usize, usize)) -> u32 {
    let block = |grid: Grid<'_>, (x, y): (usize, usize), (dx, dy): (isize, isize)| {
        let x = x.checked_add_signed(dx).filter(|&x| x < grid.width)?;
        let y = y.checked_add_signed(dy).filter(|&y| y < grid.height)?;
        Some(grid.blocks[y * grid.width + x])
    };
    let mut score = 0;
    for dy in -1..=1_isize {
        for dx in -1..=1_isize {
            if (dx, dy) != (0, 0) && block(a, at, (dx, dy)) == block(b, bt, (dx, dy)) {
                score += if dx == 0 || dy == 0 { 2 } else { 1 };
            }
        }
    }
    score
}

/// A cell of one of the source maps: `source` counts the maps in the order they were named.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Place {
    pub source: usize,
    pub x: usize,
    pub y: usize,
}

/// For each cell of `target`, row by row, the cell of `sources` that has its block and the most alike neighbours (the
/// first among equals: by map, then in row order).
///
/// # Errors
///
/// The blocks of `target` that no source has, sorted.
pub fn choose(sources: &[Grid<'_>], target: Grid<'_>) -> Result<Vec<Place>, Vec<u8>> {
    let mut chosen = Vec::with_capacity(target.blocks.len());
    let mut missing = BTreeSet::new();
    for (index, &block) in target.blocks.iter().enumerate() {
        let at = (index % target.width, index / target.width);
        let places = sources.iter().enumerate().flat_map(|(source, grid)| {
            grid.blocks
                .iter()
                .enumerate()
                .filter(move |&(_, &b)| b == block)
                .map(move |(k, _)| Place { source, x: k % grid.width, y: k / grid.width })
        });
        // (`min_by_key` keeps the first of equals)
        let best = places.min_by_key(|place| {
            Reverse(likeness(target, at, sources[place.source], (place.x, place.y)))
        });
        match best {
            Some(place) => chosen.push(place),
            None => {
                missing.insert(block);
            }
        }
    }
    if missing.is_empty() { Ok(chosen) } else { Err(missing.into_iter().collect()) }
}

/// A square picture of `size` pixels a side, as RGBA rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tile {
    pub(crate) size: usize,
    pub(crate) rgba: Vec<u8>,
}

impl Tile {
    pub(crate) fn pixel(&self, x: usize, y: usize) -> [u8; 4] {
        let at = (y * self.size + x) * 4;
        [self.rgba[at], self.rgba[at + 1], self.rgba[at + 2], self.rgba[at + 3]]
    }
}

/// The art of a source map: its size in tiles and the tiles that are needed.
struct SourceArt {
    width: usize,
    height: usize,
    tiles: BTreeMap<(usize, usize), Tile>,
}

/// The place `(dx, dy)` away from `place` on its map, if the map has it.
fn offset(art: &SourceArt, place: Place, (dx, dy): (isize, isize)) -> Option<(usize, usize)> {
    let x = place.x.checked_add_signed(dx).filter(|&x| x < art.width)?;
    let y = place.y.checked_add_signed(dy).filter(|&y| y < art.height)?;
    Some((x, y))
}

/// For the pixel `p` of a row of `size`, which side's band it is in (`-1` or `1`, else `0`) and the weight of that
/// side's neighbour, out of `4 * feather`: nearly half at the edge, falling to nearly nothing at the band's inner end.
fn band(p: usize, size: usize, feather: usize) -> (isize, u32) {
    let weight = |from_edge: usize| (2 * (feather - from_edge) - 1) as u32;
    if p < feather {
        (-1, weight(p))
    } else if size - 1 - p < feather {
        (1, weight(size - 1 - p))
    } else {
        (0, 0)
    }
}

/// How much of `theirs` may be mixed into `mine`, out of [`ALIKE`].
fn alike(mine: [u8; 4], theirs: [u8; 4]) -> u32 {
    let apart = (0..3).map(|k| u32::from(mine[k].abs_diff(theirs[k]))).max().unwrap_or(0);
    (2 * ALIKE).saturating_sub(apart).min(ALIKE)
}

/// What a cell of the pack map shows: the tile of a source place, as it is (`turn` 0) or flipped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cell {
    place: Place,
    turn: u8,
}

impl From<Place> for Cell {
    fn from(place: Place) -> Self {
        Self { place, turn: 0 }
    }
}

/// A tile seen flipped: bit 1 of `turn` mirrors its columns and bit 2 its rows. (A tile is never rotated: the game's
/// ground is seen from above at a slant, so a patch that lies across would stand upright.)
#[derive(Clone, Copy)]
struct View<'a> {
    tile: &'a Tile,
    turn: u8,
}

impl View<'_> {
    fn pixel(self, x: usize, y: usize) -> [u8; 4] {
        let last = self.tile.size - 1;
        let x = if self.turn & 1 == 0 { x } else { last - x };
        let y = if self.turn & 2 == 0 { y } else { last - y };
        self.tile.pixel(x, y)
    }

    fn picture(self) -> Tile {
        let size = self.tile.size;
        let rgba = if self.turn == 0 {
            self.tile.rgba.clone()
        } else {
            (0..size * size).flat_map(|k| self.pixel(k % size, k / size)).collect()
        };
        Tile { size, rgba }
    }
}

/// The tile of cell `cell` of a map `width` cells wide whose cells show `chosen`, with its seams blended. In the band
/// along an edge, a pixel is mixed with the picture of the cell beyond that edge, continued back over this cell: what
/// the neighbour's source map has next to the neighbour there, or, past that map's end, the neighbour mirrored (a
/// flipped neighbour is continued by its source map flipped the same way). At a
/// corner the diagonal cell takes part too. Cells that were neighbours in their source continue each other with the
/// very same pixels, so nothing changes between them, and nothing changes at the edge of the map.
/// Only pixels of a like colour are mixed: the textures of a ground fade into each other, and a rock never shows through
/// it (a rock cut at the edge of its block stays cut, as in the game's own maps).
fn blend<C: Into<Cell> + Copy>(
    sources: &[SourceArt],
    chosen: &[C],
    width: usize,
    cell: usize,
    feather: usize,
) -> Tile {
    let (cx, cy) = (cell % width, cell / width);
    let view = |Cell { place, turn }: Cell| View {
        tile: &sources[place.source].tiles[&(place.x, place.y)],
        turn,
    };
    let own = view(chosen[cell].into());
    let size = own.tile.size;
    let feather = feather.min(size / 2);
    if feather == 0 {
        return own.picture();
    }
    // The 3 x 3 cells around: for each, its own tile and, where its source has it, the source's tile over this cell.
    let neighbour = |dx: isize, dy: isize| {
        let x = cx.checked_add_signed(dx).filter(|&x| x < width)?;
        let y = cy.checked_add_signed(dy).filter(|&y| y < chosen.len() / width)?;
        let there: Cell = chosen[y * width + x].into();
        let art = &sources[there.place.source];
        // Over this cell: what the neighbour's source has on that side of it, seen flipped as the neighbour is.
        let side = |d: isize, bit: u8| if there.turn & bit == 0 { -d } else { d };
        let over = offset(art, there.place, (side(dx, 1), side(dy, 2)))
            .and_then(|at| art.tiles.get(&at))
            .map(|tile| View { tile, turn: there.turn });
        Some((view(there), over))
    };
    let around: [_; 9] = std::array::from_fn(|k| neighbour(k as isize % 3 - 1, k as isize / 3 - 1));
    let there = |dx: isize, dy: isize| around[((dy + 1) * 3 + dx + 1) as usize];
    let full = 4 * feather as u32;
    let mut out = own.picture();
    for y in 0..size {
        let (side_y, weight_y) = band(y, size, feather);
        for x in 0..size {
            let (side_x, weight_x) = band(x, size, feather);
            // A side with no cell beyond it takes no part.
            let (dx, wx) = if there(side_x, 0).is_some() { (side_x, weight_x) } else { (0, 0) };
            let (dy, wy) = if there(0, side_y).is_some() { (side_y, weight_y) } else { (0, 0) };
            if (dx, dy) == (0, 0) {
                continue;
            }
            let parts = [
                ((0, 0), (full - wx) * (full - wy)),
                ((dx, 0), wx * (full - wy)),
                ((0, dy), (full - wx) * wy),
                ((dx, dy), wx * wy),
            ];
            let mine = own.pixel(x, y);
            let mut sum = [0_u32; 3];
            for ((px, py), weight) in parts {
                if weight == 0 {
                    continue;
                }
                let pixel = if (px, py) == (0, 0) {
                    own.pixel(x, y)
                } else {
                    let (tile, over) = there(px, py).expect("a side with weight has a cell");
                    if let Some(over) = over {
                        over.pixel(x, y)
                    } else {
                        let mirrored = |p: usize, d: isize| if d == 0 { p } else { size - 1 - p };
                        tile.pixel(mirrored(x, px), mirrored(y, py))
                    }
                };
                // What the weight does not give to a pixel unlike this one's, it leaves to this one.
                let alike = alike(mine, pixel);
                for (k, sum) in sum.iter_mut().enumerate() {
                    let theirs = alike * u32::from(pixel[k]);
                    *sum += weight * (theirs + (ALIKE - alike) * u32::from(mine[k]));
                }
            }
            let total = full * full * ALIKE;
            let at = (y * size + x) * 4;
            for (k, sum) in sum.into_iter().enumerate() {
                out.rgba[at + k] = ((sum + total / 2) / total) as u8;
            }
        }
    }
    out
}

/// A pixel with the green of grass repainted in `ground`, keeping its light and dark (a little softer). How much greener
/// than red a pixel is says how much it changes, so that rock, sand and water stay and the edges between them and the
/// grass stay soft.
fn repaint([red, green, blue]: [u8; 3], ground: [u8; 3]) -> [u8; 3] {
    let (r, g, b) = (i32::from(red), i32::from(green), i32::from(blue));
    let part = if g > b { (g - r + 8).clamp(0, 32) } else { 0 };
    if part == 0 {
        return [red, green, blue];
    }
    let light = (299 * r + 587 * g + 114 * b) / 1000;
    let scale = 1000 + (light * 1000 / GRASS_LIGHT - 1000) * 7 / 10;
    let mix = |old: i32, new: u8| {
        let new = (i32::from(new) * scale / 1000).clamp(0, 255);
        ((old * (32 - part) + new * part) / 32) as u8
    };
    [mix(r, ground[0]), mix(g, ground[1]), mix(b, ground[2])]
}

/// How far apart a pixel may be from the colour of a ground and still be that ground.
const GROUND: u8 = 64;
/// How far apart the colours of two grounds may be for one to stand in for the other.
const SAME_GROUND: u8 = 24;
/// The most the jitter changes the light of a pixel, and the most it moves its red against its blue.
const LIGHT: f32 = 0.05;
const WARMTH: f32 = 0.025;
/// How many details a cell of open ground gets, one of these.
const SCATTER: [usize; 8] = [0, 1, 1, 2, 2, 3, 3, 4];

/// The most of the three channels two pixels are apart.
fn apart(a: [u8; 4], b: [u8; 3]) -> u8 {
    (0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap_or(0)
}

/// The colour of a tile of open ground (the median of each channel), or `None` for any other tile: open ground is a tile
/// nearly all of whose pixels are near that colour, and nearly all of those along its edges, so that no cliff, coast or
/// rock reaches into it from the next block.
fn ground_colour(tile: &Tile) -> Option<[u8; 3]> {
    let pixels = tile.rgba.as_chunks::<4>().0;
    let colour: [u8; 3] = std::array::from_fn(|k| {
        let mut counts = [0_usize; 256];
        for pixel in pixels {
            counts[usize::from(pixel[k])] += 1;
        }
        let mut seen = 0;
        let median = counts.iter().position(|&count| {
            seen += count;
            2 * seen >= pixels.len()
        });
        median.unwrap_or(0) as u8
    });
    let size = tile.size;
    let edge = (size * 48 / 1024).max(1);
    let (mut all, mut along, mut border) = (0, 0, 0);
    for (index, &pixel) in pixels.iter().enumerate() {
        let (x, y) = (index % size, index / size);
        let ground = usize::from(apart(pixel, colour) <= GROUND);
        all += ground;
        if x < edge || y < edge || x >= size - edge || y >= size - edge {
            border += 1;
            along += ground;
        }
    }
    (all * 100 >= pixels.len() * 90 && along * 100 >= border * 95).then_some(colour)
}

/// Rewrites the outermost pixels of a tile of open ground as the mirror of those just inside. A source tile may end in a
/// sliver of what stands on the next block of its map, which shows as a thin line once the tile is somewhere else.
fn clean_edges(tile: &mut Tile) {
    let size = tile.size;
    let rim = (size / 128).max(1);
    let inside = |p: usize| {
        if p < rim {
            2 * rim - 1 - p
        } else if p >= size - rim {
            2 * (size - rim) - 1 - p
        } else {
            p
        }
    };
    let before = tile.clone();
    for y in 0..size {
        for x in 0..size {
            let pixel = before.pixel(inside(x), inside(y));
            tile.rgba[(y * size + x) * 4..][..4].copy_from_slice(&pixel);
        }
    }
}

/// A number that looks random and follows from its arguments alone (`SplitMix64`).
fn seed(salt: u64, x: usize, y: usize) -> u64 {
    let step = |value: u64| {
        let value = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        let value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        value ^ (value >> 31)
    };
    step(step(salt) ^ ((x as u64) << 32 | y as u64))
}

/// `chosen` with the open ground varied: a cell whose tile is open ground takes one of all the places of its block with
/// open ground of that colour, flipped, but never into the mirror image of the cell west or north of it. Every other
/// cell keeps its place as it is: a cliff, a coast or a formation is not flipped. `art` holds the tiles of every place
/// of the target's blocks.
fn vary(art: &[SourceArt], grids: &[Grid<'_>], target: Grid<'_>, chosen: &[Place]) -> Vec<Cell> {
    let mut known = BTreeMap::new();
    let mut colour = |place: Place| {
        *known.entry((place.source, place.x, place.y)).or_insert_with(|| {
            art[place.source].tiles.get(&(place.x, place.y)).and_then(ground_colour)
        })
    };
    let mut cells: Vec<Cell> = Vec::with_capacity(chosen.len());
    let mut turned: Vec<Option<u8>> = Vec::with_capacity(chosen.len());
    for (index, &place) in chosen.iter().enumerate() {
        let (x, y) = (index % target.width, index / target.width);
        let Some(own) = colour(place) else {
            cells.push(place.into());
            turned.push(None);
            continue;
        };
        let mut places = Vec::new();
        for (source, grid) in grids.iter().enumerate() {
            for (k, &block) in grid.blocks.iter().enumerate() {
                let there = Place { source, x: k % grid.width, y: k / grid.width };
                let alike =
                    |other: [u8; 3]| apart([own[0], own[1], own[2], 255], other) <= SAME_GROUND;
                if block == target.blocks[index] && colour(there).is_some_and(alike) {
                    places.push(there);
                }
            }
        }
        let west = (x > 0).then(|| turned[index - 1]).flatten();
        let north = (y > 0).then(|| turned[index - target.width]).flatten();
        // Not the mirror image of the cell west or north of it across the edge they share: the two would make one
        // symmetric picture.
        let turns: Vec<u8> = (0..4)
            .filter(|&turn| west.is_none_or(|west| turn != west ^ 1))
            .filter(|&turn| north.is_none_or(|north| turn != north ^ 2))
            .collect();
        let number = seed(1, x, y);
        let turn = turns[(number >> 32) as usize % turns.len()];
        // (the chosen place is one of them)
        let place = places[(number & 0xFFFF_FFFF) as usize % places.len()];
        cells.push(Cell { place, turn });
        turned.push(Some(turn));
    }
    cells
}

/// A small thing that lies on the ground, cut from a tile: RGBA rows, clear where the ground was.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Detail {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

/// The small things of a tile on a ground of `colour`: each patch of other pixels that is small (a rock, a pebble, a
/// crack, not a formation), lies clear of the tile's edges and has open ground around it. Its rim is cut with a soft
/// edge: the nearer a pixel is to the ground's colour, the clearer.
fn cut_details(tile: &Tile, colour: [u8; 3]) -> Vec<Detail> {
    let size = tile.size;
    let (least, most, rim) = ((size / 85).max(2), size / 9, (size / 256).max(1));
    let other: Vec<bool> =
        tile.rgba.as_chunks::<4>().0.iter().map(|&p| apart(p, colour) > GROUND).collect();
    let mut seen = vec![false; other.len()];
    let mut details = Vec::new();
    for start in 0..other.len() {
        if !other[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut found = vec![start];
        let mut next = 0;
        while next < found.len() {
            let (x, y) = (found[next] % size, found[next] / size);
            next += 1;
            for ny in y.saturating_sub(1)..(y + 2).min(size) {
                for nx in x.saturating_sub(1)..(x + 2).min(size) {
                    let at = ny * size + nx;
                    if other[at] && !seen[at] {
                        seen[at] = true;
                        found.push(at);
                    }
                }
            }
        }
        let columns = || found.iter().map(|&at| at % size);
        let rows = || found.iter().map(|&at| at / size);
        let (Some(left), Some(right)) = (columns().min(), columns().max()) else { continue };
        let (Some(top), Some(bottom)) = (rows().min(), rows().max()) else { continue };
        let (wide, high) = (right - left + 1, bottom - top + 1);
        let fits = |side: usize| (least..=most).contains(&side);
        let ring = 3 * rim;
        if !fits(wide) || !fits(high) || left < ring || top < ring {
            continue;
        }
        if right + ring >= size || bottom + ring >= size {
            continue;
        }
        // The ground around it: little of the frame around its box is anything else.
        let (mut frame, mut crowded) = (0, 0);
        for y in top - ring..=bottom + ring {
            for x in left - ring..=right + ring {
                if !(left..=right).contains(&x) || !(top..=bottom).contains(&y) {
                    frame += 1;
                    crowded += usize::from(other[y * size + x]);
                }
            }
        }
        if crowded * 100 > frame * 10 {
            continue;
        }
        let (width, height) = (wide + 2 * rim, high + 2 * rim);
        let (left, top) = (left - rim, top - rim);
        let mut near = vec![false; width * height];
        for &at in &found {
            let (x, y) = (at % size - left, at / size - top);
            for ny in y - rim..=y + rim {
                near[ny * width + x - rim..=ny * width + x + rim].fill(true);
            }
        }
        let mut rgba = Vec::with_capacity(width * height * 4);
        for (k, near) in near.into_iter().enumerate() {
            let pixel = tile.pixel(left + k % width, top + k / width);
            let clear = u32::from(GROUND / 4);
            let solid = u32::from(apart(pixel, colour)).saturating_sub(clear) * 255
                / (u32::from(GROUND) - clear);
            let alpha = if near { solid.min(255) as u8 } else { 0 };
            rgba.extend([pixel[0], pixel[1], pixel[2], alpha]);
        }
        details.push(Detail { width, height, rgba });
    }
    details
}

/// Lays a few of `details` (none, for some seeds) on the open ground of `tile`, whose ground is `colour`: each wholly
/// inside the tile, away from its edges, so none is cut at a seam, and only where all it covers is ground, so none lies
/// on a rock or across the edge of a wall.
fn scatter(tile: &mut Tile, details: &[Detail], colour: [u8; 3], number: u64) {
    if details.is_empty() {
        return;
    }
    let size = tile.size;
    let margin = (size / 32).max(1);
    for k in 0..SCATTER[(number % SCATTER.len() as u64) as usize] {
        let number = seed(number, k, 0);
        let detail = &details[(number % details.len() as u64) as usize];
        let (width, height) = (detail.width, detail.height);
        let free = |side: usize| size.checked_sub(2 * margin + side).filter(|&free| free > 0);
        let (Some(free_x), Some(free_y)) = (free(width), free(height)) else { continue };
        let left = margin + (number >> 16) as usize % free_x;
        let top = margin + (number >> 40) as usize % free_y;
        let open = (0..width * height)
            .filter(|k| apart(tile.pixel(left + k % width, top + k / width), colour) <= GROUND)
            .count();
        if open * 100 < width * height * 98 {
            continue;
        }
        // Half of them mirrored.
        let mirrored = number >> 63 == 1;
        for y in 0..height {
            for x in 0..width {
                let from = if mirrored { width - 1 - x } else { x };
                let pixel = &detail.rgba[(y * width + from) * 4..][..4];
                let alpha = u32::from(pixel[3]);
                let at = ((top + y) * size + left + x) * 4;
                for (new, old) in pixel[..3].iter().zip(&mut tile.rgba[at..at + 3]) {
                    let mixed = u32::from(*new) * alpha + u32::from(*old) * (255 - alpha);
                    *old = ((mixed + 127) / 255) as u8;
                }
            }
        }
    }
}

/// Varies the light and the warmth of the tile of cell `(cx, cy)` a little. The change is one smooth field over the
/// whole map (a value at every half tile, eased between them), so it has no step at a seam.
fn jitter(tile: &mut Tile, (cx, cy): (usize, usize)) {
    let size = tile.size;
    let step = (size / 2).max(1);
    // A pixel's place between two points of the field: the first one, and how far it is to the next, eased.
    let between = |cell: usize, p: usize| {
        let at = cell * size + p;
        let part = ((at % step) as f32 + 0.5) / step as f32;
        (at / step, part * part * (3.0 - 2.0 * part))
    };
    let value = |salt: u64, x: usize, y: usize| (seed(salt, x, y) % 2001) as f32 / 1000.0 - 1.0;
    for y in 0..size {
        let (row, down) = between(cy, y);
        for x in 0..size {
            let (column, right) = between(cx, x);
            let field = |salt: u64| {
                let line = |row| {
                    let (a, b) = (value(salt, column, row), value(salt, column + 1, row));
                    a + (b - a) * right
                };
                let (a, b) = (line(row), line(row + 1));
                a + (b - a) * down
            };
            let (light, warmth) = (1.0 + LIGHT * field(2), WARMTH * field(3));
            let at = (y * size + x) * 4;
            for (channel, gain) in
                tile.rgba[at..at + 3].iter_mut().zip([light + warmth, light, light - warmth])
            {
                *channel = (f32::from(*channel) * gain).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// A tile's file, decoded.
pub(crate) fn read_tile(file: &Path) -> anyhow::Result<Tile> {
    let bytes = std::fs::read(file).with_context(|| format!("cannot read {}", file.display()))?;
    let (width, height, rgba) =
        ssd_hd::png::read_rgba(&bytes).map_err(|e| anyhow::anyhow!("{}: {e}", file.display()))?;
    anyhow::ensure!(width == height, "{}: a tile is square", file.display());
    Ok(Tile { size: width as usize, rgba })
}

/// The quality of a tile written as a lossy WebP: a sixth to a tenth of the PNG, with no loss the eye sees on a phone.
const WEBP_QUALITY: f32 = 85.0;

/// The quality in use (the bits of an `f32`): `--quality` of the composed form lowers it for a big map.
static QUALITY: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(WEBP_QUALITY.to_bits());

/// Sets the quality of the WebP tiles written from now on.
pub(crate) fn set_quality(quality: f32) {
    QUALITY.store(quality.to_bits(), std::sync::atomic::Ordering::Relaxed);
}

/// Whether the tile file `file` is written as a WebP.
fn webp_named(file: &Path) -> bool {
    file.extension().is_some_and(|kind| kind == "webp")
}

/// A tile as the file `to` names it: a lossy WebP for `.webp`, else a PNG (RGB: a map's art is opaque).
pub(crate) fn encode(tile: &Tile, to: &Path) -> anyhow::Result<Vec<u8>> {
    if webp_named(to) {
        let side = u32::try_from(tile.size)?;
        let codec = crate::hd_pack_public::Codec::Lossy(f32::from_bits(
            QUALITY.load(std::sync::atomic::Ordering::Relaxed),
        ));
        let config = crate::hd_pack_public::webp_config(codec, false)?;
        let memory = webp::Encoder::from_rgba(&tile.rgba, side, side)
            .encode_advanced(&config)
            .map_err(|e| anyhow::anyhow!("WebP encoding failed: {e:?}"))?;
        return Ok(memory.to_vec());
    }
    let rgb: Vec<u8> =
        tile.rgba.as_chunks::<4>().0.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut bytes = Vec::new();
    let side = u32::try_from(tile.size)?;
    let mut encoder = png::Encoder::new(&mut bytes, side, side);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&rgb)?;
    Ok(bytes)
}

/// The part of the store's `maps/index.json` the command reads.
#[derive(Debug, Deserialize)]
struct Index {
    layers: Vec<Layer>,
}

#[derive(Debug, Deserialize)]
struct Layer {
    maps: Vec<u8>,
    blocks: [usize; 2],
    grid: String,
    tiles: String,
}

/// Writes the tiles of the pack's `[[map_art]]` entry of map `args.map` and returns how many.
///
/// # Errors
///
/// A pack without that map or entry, a store without art of a map named, a block none of those maps has, a
/// destination inside a repository that git does not ignore, or a file that cannot be read or written.
pub fn run(rom: &[u8], args: &Args) -> anyhow::Result<usize> {
    let pack = ssd_mod::Pack::from_dir(&args.pack)?;
    let mut tiles = 0;
    for (entry, map) in mod_map_scope::targets(&pack, args.map, args.chapter.as_deref())? {
        tiles += run_one(rom, args, &pack, entry, map)?;
    }
    Ok(tiles)
}

/// The tiles of one `[[map_art]]` entry, from the map it draws.
fn run_one(
    rom: &[u8],
    args: &Args,
    pack: &ssd_mod::Pack,
    entry: &MapArtEntry,
    map: &MapEntry,
) -> anyhow::Result<usize> {
    let map = pack.map(map)?.with_context(|| format!("the file of map {} is missing", args.map))?;

    let index_path = args.store.join("maps").join("index.json");
    let text = std::fs::read_to_string(&index_path)
        .with_context(|| format!("cannot read {}", index_path.display()))?;
    let index: Index =
        serde_json::from_str(&text).with_context(|| index_path.display().to_string())?;
    let mut layers = Vec::new();
    let mut grids = Vec::new();
    for &from_map in &args.from_maps {
        let layer = index
            .layers
            .iter()
            .find(|layer| layer.maps.contains(&from_map))
            .with_context(|| format!("the art store has no art of map {from_map}"))?;
        let [width, height] = layer.blocks;
        let (bank, address) = ssd_hd::mapart::parse_pointer(&layer.grid)
            .filter(|&(_, address)| address >= 0x8000)
            .with_context(|| format!("bad grid pointer {}", layer.grid))?;
        let start = usize::from(bank) * 0x8000 + usize::from(address - 0x8000);
        let blocks = rom.get(start..start + width * height).context("the grid is past the ROM")?;
        layers.push(layer);
        grids.push(Grid { width, height, blocks });
    }

    let width = usize::from(map.width);
    let target = Grid { width, height: usize::from(map.height), blocks: &map.grid };
    let chosen = match choose(&grids, target) {
        Ok(chosen) => chosen,
        Err(missing) => {
            let names: Vec<String> = missing.iter().map(|b| format!("${b:02X}")).collect();
            let (names, maps) = (names.join(" "), &args.from_maps);
            bail!("the maps named {maps:?} do not have the blocks {names}");
        }
    };

    if !args.allow_cuts {
        refuse_cuts(rom, &grids, target, args.map)?;
    }

    let first = std::path::absolute(args.pack.join(entry.tile_file(0, 0)))?;
    if tracked_by_git(&first)? {
        bail!("{} is in a repository that does not ignore it", first.display());
    }
    let stored = |source: usize, (x, y): (usize, usize)| {
        let name = layers[source].tiles.replace("{x}", &x.to_string());
        args.store.join("maps").join(name.replace("{y}", &y.to_string()))
    };
    let paint = args.feather > 0 || args.ground.is_some() || args.variety;
    let mut art: Vec<SourceArt> = grids
        .iter()
        .map(|grid| SourceArt { width: grid.width, height: grid.height, tiles: BTreeMap::new() })
        .collect();
    if paint {
        // The chosen tiles (with variety, those of every place of the map's blocks) and, for the blend, the ones around
        // them on their source maps.
        let reach = isize::from(args.feather > 0);
        let mut wanted = chosen.clone();
        if args.variety {
            let blocks: BTreeSet<u8> = target.blocks.iter().copied().collect();
            for (source, grid) in grids.iter().enumerate() {
                let places = grid.blocks.iter().enumerate().filter(|&(_, b)| blocks.contains(b));
                wanted.extend(places.map(|(k, _)| Place {
                    source,
                    x: k % grid.width,
                    y: k / grid.width,
                }));
            }
        }
        for &place in &wanted {
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    let source = &mut art[place.source];
                    let Some(at) = offset(source, place, (dx, dy)) else { continue };
                    if let Entry::Vacant(slot) = source.tiles.entry(at) {
                        slot.insert(read_tile(&stored(place.source, at))?);
                    }
                }
            }
        }
        let sides: BTreeSet<usize> =
            art.iter().flat_map(|a| a.tiles.values().map(|tile| tile.size)).collect();
        anyhow::ensure!(sides.len() == 1, "the maps' tiles are of different sizes: {sides:?}");
    }
    if args.variety {
        for tile in art.iter_mut().flat_map(|source| source.tiles.values_mut()) {
            if ground_colour(tile).is_some() {
                clean_edges(tile);
            }
        }
    }
    let cells: Vec<Cell> = if args.variety {
        vary(&art, &grids, target, &chosen)
    } else {
        chosen.iter().map(|&place| place.into()).collect()
    };
    // The details to scatter, from every tile read, go on the ground of the first cell that is open ground and on the
    // grounds of that colour.
    let (mut grounds, mut details) = (vec![None; cells.len()], Vec::new());
    if args.variety {
        for (ground, &Cell { place, .. }) in grounds.iter_mut().zip(&cells) {
            *ground = ground_colour(&art[place.source].tiles[&(place.x, place.y)]);
        }
        if let Some(&colour) = grounds.iter().flatten().next() {
            let tiles = art.iter().flat_map(|source| source.tiles.values());
            details = tiles.flat_map(|tile| cut_details(tile, colour)).collect();
            let other = |[r, g, b]: [u8; 3]| apart([r, g, b, 255], colour) > SAME_GROUND;
            for ground in &mut grounds {
                *ground = ground.filter(|&own| !other(own));
            }
        }
    }
    for (index, &place) in chosen.iter().enumerate() {
        let to = args.pack.join(entry.tile_file(index % width, index / width));
        if let Some(folder) = to.parent() {
            std::fs::create_dir_all(folder)
                .with_context(|| format!("cannot create {}", folder.display()))?;
        }
        if paint {
            let mut tile = blend(&art, &cells, width, index, args.feather);
            let at = (index % width, index / width);
            if let Some(colour) = grounds[index] {
                scatter(&mut tile, &details, colour, seed(4, at.0, at.1));
            }
            if let Some(ground) = args.ground {
                for pixel in tile.rgba.as_chunks_mut::<4>().0 {
                    let painted = repaint([pixel[0], pixel[1], pixel[2]], ground);
                    pixel[..3].copy_from_slice(&painted);
                }
            }
            if args.variety {
                jitter(&mut tile, at);
            }
            std::fs::write(&to, encode(&tile, &to)?)
                .with_context(|| format!("cannot write {}", to.display()))?;
        } else if webp_named(&to) {
            let tile = read_tile(&stored(place.source, (place.x, place.y)))?;
            std::fs::write(&to, encode(&tile, &to)?)
                .with_context(|| format!("cannot write {}", to.display()))?;
        } else {
            let from = stored(place.source, (place.x, place.y));
            std::fs::copy(&from, &to)
                .with_context(|| format!("cannot copy {} to {}", from.display(), to.display()))?;
        }
    }
    Ok(chosen.len())
}

/// Refuses the layout `target` of map `map` when it cuts a rock ([`cut_edges`]), naming every cut.
fn refuse_cuts(rom: &[u8], sources: &[Grid<'_>], target: Grid<'_>, map: u8) -> anyhow::Result<()> {
    let mut solids = BTreeMap::new();
    for &block in sources.iter().flat_map(|grid| grid.blocks).chain(target.blocks) {
        if let Entry::Vacant(slot) = solids.entry(block) {
            slot.insert(solid_cells(rom, block)?);
        }
    }
    let cuts = cut_edges(sources, target, |block| solids[&block]);
    let lines: Vec<String> = cuts
        .iter()
        .map(|Cut { x, y, side, block, against, lost }| {
            format!(
                "  cell ({x}, {y}): the rock of block {block} goes past its {side:?} side, into                  block {against} ({lost} cells cut)"
            )
        })
        .collect();
    anyhow::ensure!(
        cuts.is_empty(),
        "the layout of map {map} cuts {} rock edges (change the blocks, or --allow-cuts):
{}",
        cuts.len(),
        lines.join(
            "
"
        )
    );
    Ok(())
}

/// The solid cells of the original block `block`: its definition's metatile words (`06:F1EE`), each read in the
/// attribute table of the field (`06:E035`, four cells a metatile), where a byte that is not 0 and has not its bit 7 set
/// is solid. A new block of a pack map (`$78` on) has no definition in the ROM and counts as open.
fn solid_cells(rom: &[u8], block: u8) -> anyhow::Result<Solid> {
    let mut solid = [[false; SIDE_CELLS]; SIDE_CELLS];
    if u32::from(block) >= u32::from(ssd_mod::map::NEW_BLOCK_BASE) {
        return Ok(solid);
    }
    let definition = crate::mod_tileset::block_definition(rom, usize::from(block))?;
    for cell in 0..256 {
        let bytes = rom
            .get(definition + 2 * cell..definition + 2 * cell + 2)
            .context("a block's definition is past the ROM")?;
        let metatile = usize::from(u16::from_le_bytes([bytes[0], bytes[1]]) & 0x3FDE);
        for quarter in 0..4 {
            let (qx, qy) = (quarter % 2, quarter / 2);
            let at = ATTRIBUTES + metatile + qx + 0x20 * qy;
            let value = *rom.get(at).context("the attribute table is past the ROM")?;
            solid[cell / 16 * 2 + qy][cell % 16 * 2 + qx] = value != 0 && value & 0x80 == 0;
        }
    }
    Ok(solid)
}

/// Whether `file` (which need not exist) is inside a git work tree that does not ignore it.
pub(crate) fn tracked_by_git(file: &Path) -> anyhow::Result<bool> {
    let Some(folder) = file.ancestors().skip(1).find(|folder| folder.is_dir()) else {
        return Ok(false);
    };
    // `check-ignore` exits 0 for an ignored path, 1 for one that is not, 128 outside a work tree.
    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(["check-ignore", "-q"])
        .arg(file)
        .stderr(std::process::Stdio::null())
        .status()
        .context("running git check-ignore")?;
    Ok(status.code() == Some(1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(width: usize, blocks: &[u8]) -> Grid<'_> {
        Grid { width, height: blocks.len() / width, blocks }
    }

    fn at(source: usize, x: usize, y: usize) -> Place {
        Place { source, x, y }
    }

    #[test]
    fn a_cell_takes_the_source_cell_of_its_block_whose_neighbours_are_most_alike() {
        // Block 5 is in the source twice: between 1 and 1, and between 2 and 3.
        let source = grid(7, &[1, 5, 1, 0, 2, 5, 3]);
        let target = grid(3, &[2, 5, 3]);
        assert_eq!(choose(&[source], target), Ok(vec![at(0, 4, 0), at(0, 5, 0), at(0, 6, 0)]));
    }

    #[test]
    fn the_maps_edge_counts_as_a_neighbour_and_a_tie_takes_the_first_cell() {
        let source = grid(3, &[7, 7, 7]);
        // A cell at the west edge takes the source's west end; the middle one the middle.
        let ends = vec![at(0, 0, 0), at(0, 1, 0), at(0, 2, 0)];
        assert_eq!(choose(&[source], grid(3, &[7, 7, 7])), Ok(ends));
        // Both places of block 9 have one neighbour that matches: the first in row order.
        assert_eq!(choose(&[grid(5, &[9, 1, 1, 1, 9])], grid(1, &[9])), Ok(vec![at(0, 0, 0)]));
    }

    #[test]
    fn of_several_maps_the_most_alike_place_wins_and_a_tie_takes_the_first_map() {
        let sources = [grid(2, &[5, 1]), grid(2, &[5, 2])];
        assert_eq!(choose(&sources, grid(2, &[5, 2])), Ok(vec![at(1, 0, 0), at(1, 1, 0)]));
        assert_eq!(choose(&sources, grid(1, &[5])), Ok(vec![at(0, 0, 0)]));
    }

    /// Blocks of the cut tests: 0 is open ground, 1 and 2 are the two halves of one rock (1's right edge and 2's left are
    /// solid in rows 8 to 19), 3 is a rock that stands within its block.
    fn rocks(block: u8) -> Solid {
        let mut solid = [[false; SIDE_CELLS]; SIDE_CELLS];
        for (y, row) in solid.iter_mut().enumerate() {
            for (x, cell) in row.iter_mut().enumerate() {
                let band = (8..20).contains(&y);
                *cell = match block {
                    1 => band && x >= 20,
                    2 => band && x < 12,
                    3 => band && (8..24).contains(&x),
                    _ => false,
                };
            }
        }
        solid
    }

    #[test]
    fn a_rock_that_crosses_an_edge_on_its_source_map_is_cut_by_a_neighbour_that_does_not_continue_it()
     {
        let source = grid(4, &[0, 1, 2, 3]);
        // Both halves together, and the whole rock beside the ground: nothing is cut.
        assert_eq!(cut_edges(&[source], grid(4, &[3, 0, 1, 2]), rocks), vec![]);
        // Each half beside the ground: each loses its 12 cells across that edge.
        let cuts = cut_edges(&[source], grid(3, &[2, 0, 1]), rocks);
        assert_eq!(cuts, vec![], "the cut sides are on the map's edge, which cuts nothing");
        let cuts = cut_edges(&[source], grid(3, &[1, 0, 2]), rocks);
        assert_eq!(
            cuts,
            vec![
                Cut { x: 0, y: 0, side: Side::Right, block: 1, against: 0, lost: 12 },
                Cut { x: 2, y: 0, side: Side::Left, block: 2, against: 0, lost: 12 },
            ]
        );
    }

    #[test]
    fn solid_ground_at_an_edge_on_one_side_only_in_the_source_does_not_cross_it() {
        // On the source map 1's right edge meets the ground, so nothing says that its rock goes on.
        assert_eq!(cut_edges(&[grid(2, &[1, 0])], grid(2, &[1, 0]), rocks), vec![]);
        // One place where it stands alone is enough, whatever the other places show.
        let source = grid(5, &[1, 2, 0, 1, 0]);
        assert_eq!(cut_edges(&[source], grid(2, &[1, 3]), rocks), vec![]);
    }

    #[test]
    fn the_blocks_the_sources_do_not_have_are_all_named() {
        let sources = [grid(1, &[1]), grid(1, &[2])];
        assert_eq!(choose(&sources, grid(4, &[1, 9, 8, 9])), Err(vec![8, 9]));
    }

    #[test]
    fn the_options_are_all_needed() {
        let args = ["p", "--map", "64", "--from-map", "5", "--store", "s"];
        let parsed = Args {
            pack: "p".into(),
            map: 64,
            from_maps: vec![5],
            store: "s".into(),
            feather: FEATHER,
            ground: None,
            variety: false,
            allow_cuts: false,
            chapter: None,
        };
        assert_eq!(parse_args(&args), Ok(parsed));
        assert!(parse_args(&args[..5]).is_err(), "no --store");
        assert!(parse_args(&args[1..]).is_err(), "no pack");
        assert!(parse_args(&["p", "--map", "64", "--store", "s"]).is_err(), "no --from-map");
        assert!(parse_args(&["p", "--map", "x"]).is_err());
    }

    #[test]
    fn from_map_is_repeatable_and_the_blend_and_the_ground_are_options() {
        let mut args = vec!["p", "--map", "64", "--store", "s"];
        args.extend(["--from-map", "5", "--from-map", "0", "--feather", "0"]);
        args.extend(["--ground", "A88060"]);
        let parsed = parse_args(&args).unwrap();
        assert_eq!(parsed.from_maps, [5, 0]);
        assert_eq!((parsed.feather, parsed.ground), (0, Some([0xA8, 0x80, 0x60])));
        let with = |option, value| parse_args(&[args.as_slice(), &[option, value]].concat());
        assert!(!parsed.variety);
        assert!(parse_args(&[args.as_slice(), &["--variety"]].concat()).unwrap().variety);
        assert!(!parsed.allow_cuts);
        assert!(parse_args(&[args.as_slice(), &["--allow-cuts"]].concat()).unwrap().allow_cuts);
        assert!(with("--ground", "A880").is_err());
        assert!(with("--ground", "nothex").is_err());
        assert!(with("--feather", "513").is_err(), "wider than half a tile");
    }

    /// A tile of 16 x 16 pixels of one grey.
    fn flat(grey: u8) -> Tile {
        Tile { size: 16, rgba: [grey, grey, grey, 255].repeat(256) }
    }

    /// Sources as widths and their tiles' greys, row by row.
    fn arts(sources: &[(usize, &[u8])]) -> Vec<SourceArt> {
        sources
            .iter()
            .map(|&(width, greys)| SourceArt {
                width,
                height: greys.len() / width,
                tiles: greys
                    .iter()
                    .enumerate()
                    .map(|(k, &grey)| ((k % width, k / width), flat(grey)))
                    .collect(),
            })
            .collect()
    }

    fn row_of(tile: &Tile, y: usize) -> Vec<u8> {
        (0..tile.size).map(|x| tile.rgba[(y * tile.size + x) * 4]).collect()
    }

    #[test]
    fn a_seam_between_tiles_of_two_places_fades_across_a_narrow_band() {
        let sources = arts(&[(1, &[100]), (1, &[140])]);
        let chosen = [at(0, 0, 0), at(1, 0, 0)];
        let left = row_of(&blend(&sources, &chosen, 2, 0, 4), 8);
        let right = row_of(&blend(&sources, &chosen, 2, 1, 4), 8);
        assert_eq!(
            left[..12],
            [100; 12],
            "outside the band, and at the map's edge, nothing changes"
        );
        assert_eq!(right[4..], [140; 12]);
        let seam = [&left[12..], &right[..4]].concat();
        let rises = |pair: &[u8]| pair[1] > pair[0] && pair[1] - pair[0] <= 5;
        assert!(seam.windows(2).all(rises), "{seam:?}");
        assert!(
            seam[3] < 120 && seam[4] > 120 && seam[4] - seam[3] <= 5,
            "half way at the edge: {seam:?}"
        );
        assert_eq!(blend(&sources, &chosen, 2, 0, 0), flat(100), "no band, no blend");
    }

    #[test]
    fn tiles_that_were_neighbours_in_the_source_are_left_as_they_are() {
        let sources = arts(&[(2, &[40, 200, 90, 10])]);
        let chosen = [at(0, 0, 0), at(0, 1, 0), at(0, 0, 1), at(0, 1, 1)];
        for (cell, grey) in [40, 200, 90, 10].into_iter().enumerate() {
            assert_eq!(blend(&sources, &chosen, 2, cell, 4), flat(grey), "cell {cell}");
        }
    }

    #[test]
    fn each_side_of_a_seam_blends_with_what_the_other_tiles_source_had_there() {
        // The second tile's source has a 130 to its west: the first tile's east edge goes towards 130, not 170.
        let sources = arts(&[(1, &[100]), (2, &[130, 170])]);
        let chosen = [at(0, 0, 0), at(1, 1, 0)];
        let left = row_of(&blend(&sources, &chosen, 2, 0, 4), 8);
        assert!(left[15] > 110 && left[15] < 116, "nearly half way from 100 to 130: {left:?}");
    }

    #[test]
    fn a_flipped_neighbour_is_continued_by_its_source_flipped_the_same_way() {
        // The second tile is mirrored left to right: what lies west of it is what its source has to the east, 130.
        let sources = arts(&[(1, &[100]), (2, &[110, 130])]);
        let chosen = [Cell::from(at(0, 0, 0)), Cell { place: at(1, 0, 0), turn: 1 }];
        let left = row_of(&blend(&sources, &chosen, 2, 0, 4), 8);
        assert!((110..116).contains(&left[15]), "nearly half way from 100 to 130: {left:?}");
    }

    #[test]
    fn a_corner_where_four_tiles_meet_takes_all_four() {
        let sources = arts(&[(1, &[100]), (1, &[112]), (1, &[124]), (1, &[136])]);
        let chosen = [at(0, 0, 0), at(1, 0, 0), at(2, 0, 0), at(3, 0, 0)];
        let first = blend(&sources, &chosen, 2, 0, 4);
        let last = blend(&sources, &chosen, 2, 3, 4);
        // Both pixels at the meeting point are near the mean of the four, 118.
        assert!(first.rgba[255 * 4].abs_diff(118) <= 3, "{}", first.rgba[255 * 4]);
        assert!(last.rgba[0].abs_diff(118) <= 3, "{}", last.rgba[0]);
    }

    #[test]
    fn a_picture_of_another_colour_does_not_show_through() {
        // A rock continued over the ground, or the ground over a rock, would be a ghost: they stay as they are.
        let sources = arts(&[(1, &[60]), (1, &[200])]);
        let chosen = [at(0, 0, 0), at(1, 0, 0)];
        assert_eq!(blend(&sources, &chosen, 2, 0, 4), flat(60));
        assert_eq!(blend(&sources, &chosen, 2, 1, 4), flat(200));
    }

    #[test]
    fn the_ground_repaints_green_pixels_and_keeps_their_light_and_dark() {
        let paint = |pixel: [u8; 3]| repaint(pixel, [170, 128, 90]);
        let (dark, grass, light) =
            (paint([40, 110, 40]), paint([70, 170, 60]), paint([170, 240, 110]));
        for pixel in [dark, grass, light] {
            assert!(pixel[0] > pixel[1] && pixel[1] > pixel[2], "a brown: {pixel:?}");
        }
        assert!(dark[0] < grass[0] && grass[0] < light[0]);
        for same in [[180, 130, 40], [250, 225, 155], [100, 180, 250], [128, 128, 128]] {
            assert_eq!(paint(same), same, "rock, sand, water and grey stay");
        }
    }

    /// A store with map 5 of 2 x 1 blocks (`$01`, `$02`) whose grid is at `06:F000` and map 0 of one block (`$03`) at
    /// `06:F010`, and a pack whose map 64 is the row `grid`. A tile's file holds what `tile` gives for its name.
    fn fixture(dir: &Path, grid: &[u8], tile: impl Fn(&str) -> Vec<u8>) -> (Vec<u8>, Args) {
        let (pack, store) = (dir.join("pack"), dir.join("store"));
        std::fs::create_dir_all(pack.join("maps")).unwrap();
        std::fs::create_dir_all(store.join("maps/map-04")).unwrap();
        std::fs::create_dir_all(store.join("maps/map-00")).unwrap();
        std::fs::write(
            pack.join("pack.toml"),
            "[pack]\nid = \"t.map\"\nname = \"T\"\nversion = \"1.0.0\"\ngame = \"A8CF4F2A\"\n\n\
             [[map]]\nid = 64\nfile = \"maps/m.tmj\"\n\n\
             [[map_art]]\nmap = 64\ntiles = \"art/t{x}_{y}.png\"\n",
        )
        .unwrap();
        // (a tile's number in the map file is its block plus one)
        let data: Vec<u32> = grid.iter().map(|&block| u32::from(block) + 1).collect();
        let tmj = serde_json::json!({
            "orientation": "orthogonal", "width": grid.len(), "height": 1,
            "tilewidth": 256, "tileheight": 256,
            "properties": [{"name": "music_like", "value": 5}, {"name": "palette_like", "value": 5}],
            "tilesets": [{"firstgid": 1, "name": "blocks", "tilecount": 120}],
            "layers": [
                {"name": "blocks", "type": "tilelayer", "data": data},
                {"name": "objects", "type": "objectgroup", "objects": []},
                {"name": "zones", "type": "objectgroup", "objects": []},
                {"name": "start", "type": "objectgroup", "objects": [{"x": 8, "y": 8}]},
            ],
        });
        std::fs::write(pack.join("maps/m.tmj"), tmj.to_string()).unwrap();
        let index = serde_json::json!({"layers": [
            {"id": "map-04", "maps": [5], "blocks": [2, 1], "grid": "06:F000",
             "tiles": "map-04/t{x}_{y}.png"},
            {"id": "map-00", "maps": [0], "blocks": [1, 1], "grid": "06:F010",
             "tiles": "map-00/t{x}_{y}.png"},
        ]});
        std::fs::write(store.join("maps/index.json"), index.to_string()).unwrap();
        for name in ["map-04/t0_0", "map-04/t1_0", "map-00/t0_0"] {
            std::fs::write(store.join(format!("maps/{name}.png")), tile(name)).unwrap();
        }
        let mut rom = vec![0_u8; 0x3_8000];
        rom[0x3_7000..0x3_7002].copy_from_slice(&[1, 2]);
        rom[0x3_7010] = 3;
        let from_maps = vec![5];
        let args = Args {
            pack,
            map: 64,
            from_maps,
            store,
            feather: 0,
            ground: None,
            variety: false,
            allow_cuts: true,
            chapter: None,
        };
        (rom, args)
    }

    fn tile_bytes(args: &Args, x: usize) -> Vec<u8> {
        std::fs::read(args.pack.join(format!("art/t{x}_0.png"))).unwrap()
    }

    #[test]
    fn each_tile_of_the_pack_map_is_a_copy_of_the_stores_tile_of_its_block() {
        let dir = tempfile::tempdir().unwrap();
        let (rom, args) = fixture(dir.path(), &[2, 1, 2], |name| name.into());
        assert_eq!(run(&rom, &args).unwrap(), 3);
        let tiles = [0, 1, 2].map(|x| tile_bytes(&args, x));
        assert_eq!(tiles, [&b"map-04/t1_0"[..], b"map-04/t0_0", b"map-04/t1_0"]);
    }

    #[test]
    fn tiles_named_webp_are_written_as_lossy_webp_and_the_same_every_run() {
        let dir = tempfile::tempdir().unwrap();
        let picture = |name: &str| {
            let grey = if name.ends_with("04/t0_0") { 60 } else { 180 };
            encode(
                &Tile { size: 32, rgba: [grey, grey, grey, 255].repeat(1024) },
                Path::new("a.png"),
            )
            .unwrap()
        };
        let (rom, args) = fixture(dir.path(), &[2, 1], picture);
        let manifest = args.pack.join("pack.toml");
        let text = std::fs::read_to_string(&manifest).unwrap().replace(".png", ".webp");
        std::fs::write(&manifest, text).unwrap();
        let tiles =
            || [0, 1].map(|x| std::fs::read(args.pack.join(format!("art/t{x}_0.webp"))).unwrap());
        run(&rom, &args).unwrap();
        let first = tiles();
        for (tile, grey) in first.iter().zip([180_u8, 60]) {
            assert!(ssd_hd::png::is_webp(tile), "a WebP, also where no pixel is painted");
            assert_eq!(ssd_mod::derive::picture_size(&tile[..32]), Ok((32, 32)));
            let (_, _, rgba) = ssd_hd::png::read_rgba(tile).unwrap();
            assert!(rgba[0].abs_diff(grey) <= 3, "{} for {grey}", rgba[0]);
        }
        run(&rom, &args).unwrap();
        assert_eq!(tiles(), first);
    }

    #[test]
    fn the_blocks_of_a_map_come_from_all_the_maps_named() {
        let dir = tempfile::tempdir().unwrap();
        let (rom, args) = fixture(dir.path(), &[3, 1], |name| name.into());
        let error = run(&rom, &args).unwrap_err();
        assert!(error.to_string().contains("$03"), "{error}");
        let args = Args { from_maps: vec![5, 0], ..args };
        assert_eq!(run(&rom, &args).unwrap(), 2);
        assert_eq!([0, 1].map(|x| tile_bytes(&args, x)), [&b"map-00/t0_0"[..], b"map-04/t0_0"]);
    }

    #[test]
    fn with_a_blend_and_a_ground_the_tiles_are_painted_and_the_same_every_run() {
        let dir = tempfile::tempdir().unwrap();
        let picture = |name: &str| {
            let colour = if name.ends_with("04/t0_0") { [150, 175, 60] } else { [190, 160, 40] };
            let rgba = [colour[0], colour[1], colour[2], 255].repeat(256);
            encode(&Tile { size: 16, rgba }, Path::new("a.png")).unwrap()
        };
        let (rom, args) = fixture(dir.path(), &[2, 1], picture);
        let args = Args { feather: 4, ground: Some([170, 128, 90]), ..args };
        run(&rom, &args).unwrap();
        let first = [0, 1].map(|x| tile_bytes(&args, x));
        run(&rom, &args).unwrap();
        assert_eq!(first, [0, 1].map(|x| tile_bytes(&args, x)));
        let (_, _, rock) = ssd_hd::png::read_rgba(&first[0]).unwrap();
        let (_, _, ground) = ssd_hd::png::read_rgba(&first[1]).unwrap();
        assert_eq!(rock[..4], [190, 160, 40, 255], "away from the seam");
        assert_ne!(rock[15 * 4..16 * 4], rock[..4], "blended at the seam");
        let pixel = &ground[15 * 4..16 * 4];
        assert!(pixel[0] > pixel[1], "no green is left: {pixel:?}");
    }

    const GRASS: [u8; 3] = [74, 177, 60];
    const ROCK: [u8; 3] = [150, 110, 40];

    /// A tile of 128 x 128 pixels of grass with rectangles `(x, y, width, height)` of rock.
    fn ground_with(rocks: &[(usize, usize, usize, usize)]) -> Tile {
        let grass = [GRASS[0], GRASS[1], GRASS[2], 255];
        let mut tile = Tile { size: 128, rgba: grass.repeat(128 * 128) };
        for &(left, top, width, height) in rocks {
            for y in top..top + height {
                for x in left..left + width {
                    tile.rgba[(y * 128 + x) * 4..][..3].copy_from_slice(&ROCK);
                }
            }
        }
        tile
    }

    #[test]
    fn open_ground_is_told_from_a_rock_that_reaches_the_tiles_edge() {
        assert_eq!(ground_colour(&ground_with(&[(30, 40, 20, 12)])), Some(GRASS));
        assert_eq!(ground_colour(&ground_with(&[(0, 0, 128, 40)])), None, "a cliff");
        assert_eq!(ground_colour(&ground_with(&[(0, 0, 8, 100)])), None, "a rock on the edge");
        assert_eq!(ground_colour(&ground_with(&[(10, 10, 60, 60)])), None, "mostly rock");
    }

    #[test]
    fn a_sliver_on_a_tiles_edge_is_cleaned_away() {
        // What reaches over from the next block on the source map, in the outermost pixels of a side.
        for sliver in [(127, 20, 1, 60), (0, 20, 1, 60), (20, 0, 60, 1), (20, 127, 60, 1)] {
            let mut tile = ground_with(&[sliver, (50, 50, 20, 12)]);
            clean_edges(&mut tile);
            assert_eq!(tile, ground_with(&[(50, 50, 20, 12)]), "{sliver:?}");
        }
    }

    #[test]
    fn a_turn_flips_the_picture_four_ways() {
        let rgba = [1, 2, 3, 4].iter().flat_map(|&v| [v, v, v, 255]).collect();
        let tile = Tile { size: 2, rgba };
        let seen: BTreeSet<Vec<u8>> = (0..4)
            .map(|turn| {
                let view = View { tile: &tile, turn };
                [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(x, y)| view.pixel(x, y)[0]).to_vec()
            })
            .collect();
        assert_eq!(seen.len(), 4);
        assert_eq!(View { tile: &tile, turn: 0 }.pixel(1, 0)[0], 2);
    }

    #[test]
    fn only_ground_cells_change_place_and_turn() {
        // Block 1 is ground at two places; block 2 is a cliff at two places.
        let tiles = [
            ground_with(&[(30, 40, 20, 12)]),
            ground_with(&[(80, 70, 20, 12)]),
            ground_with(&[(0, 0, 128, 60)]),
            ground_with(&[(0, 60, 128, 60)]),
        ];
        let art = [SourceArt {
            width: 4,
            height: 1,
            tiles: tiles.into_iter().enumerate().map(|(x, tile)| ((x, 0), tile)).collect(),
        }];
        let source = grid(4, &[1, 1, 2, 2]);
        let blocks = [1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2];
        let target = grid(4, &blocks);
        let chosen = choose(&[source], target).unwrap();
        let cells = vary(&art, &[source], target, &chosen);
        assert_eq!(cells, vary(&art, &[source], target, &chosen), "the same every time");
        for (cell, &place) in cells[8..].iter().zip(&chosen[8..]) {
            assert_eq!(*cell, Cell { place, turn: 0 }, "a cliff stays");
        }
        for (k, pair) in cells[..8].windows(2).enumerate() {
            assert!(k % 4 == 3 || pair[1].turn != pair[0].turn ^ 1, "mirrored pair: {pair:?}");
        }
        for (north, south) in cells[..4].iter().zip(&cells[4..8]) {
            assert_ne!(south.turn, north.turn ^ 2, "mirrored pair");
        }
        let ground = &cells[..8];
        assert!(ground.iter().any(|cell| cell.place != ground[0].place), "{ground:?}");
        assert!(ground.iter().any(|cell| cell.turn != ground[0].turn), "{ground:?}");
        assert!(ground.iter().all(|cell| cell.place.x < 2), "only places of its block");
    }

    #[test]
    fn small_details_are_cut_out_and_large_or_cut_off_rocks_are_not() {
        let tile = ground_with(&[(20, 20, 8, 6), (60, 60, 40, 40), (0, 100, 6, 6)]);
        let details = cut_details(&tile, GRASS);
        assert_eq!(details.len(), 1);
        let detail = &details[0];
        assert!((8..=12).contains(&detail.width), "{}", detail.width);
        assert!((6..=10).contains(&detail.height), "{}", detail.height);
        let solid = detail.rgba.as_chunks::<4>().0.iter().filter(|p| p[3] == 255).count();
        assert_eq!(solid, 8 * 6, "the rock alone, the grass is clear");
    }

    #[test]
    fn a_detail_is_scattered_on_open_ground_only_and_stays_inside_the_tile() {
        let details = cut_details(&ground_with(&[(20, 20, 8, 6)]), GRASS);
        let before = ground_with(&[(0, 0, 128, 64)]);
        let mut changed = 0;
        for seed in 0..64 {
            let mut tile = before.clone();
            scatter(&mut tile, &details, GRASS, seed);
            let mut again = before.clone();
            scatter(&mut again, &details, GRASS, seed);
            assert_eq!(tile, again, "the same seed, the same tile");
            for y in 0..128 {
                for x in 0..128 {
                    if tile.pixel(x, y) != before.pixel(x, y) {
                        changed += 1;
                        assert!(y > 64 && y < 127 && (1..127).contains(&x), "at {x}, {y}");
                    }
                }
            }
        }
        assert!(changed > 0);
    }

    #[test]
    fn the_jitter_is_small_and_has_no_step_at_a_seam() {
        let tiles: Vec<Tile> = (0..4)
            .map(|x| {
                let mut tile = Tile { size: 128, rgba: [120, 120, 120, 255].repeat(128 * 128) };
                jitter(&mut tile, (x, 0));
                tile
            })
            .collect();
        let values = || tiles.iter().flat_map(|t| t.rgba.as_chunks::<4>().0).flat_map(|p| &p[..3]);
        assert!(values().all(|&v| v.abs_diff(120) <= 10), "small");
        assert!(values().any(|&v| v.abs_diff(120) >= 2), "but there");
        for pair in tiles.windows(2) {
            for y in 0..128 {
                for k in 0..3 {
                    let (a, b) = (pair[0].pixel(127, y)[k], pair[1].pixel(0, y)[k]);
                    assert!(a.abs_diff(b) <= 1, "a step at row {y}: {a} and {b}");
                }
            }
        }
    }

    #[test]
    fn with_variety_two_cells_of_the_same_block_differ_and_every_run_gives_the_same() {
        let dir = tempfile::tempdir().unwrap();
        let picture = |name: &str| {
            let at = if name.ends_with("04/t0_0") { 30 } else { 70 };
            encode(&ground_with(&[(at, 40, 20, 12)]), Path::new("a.png")).unwrap()
        };
        let (rom, args) = fixture(dir.path(), &[1, 1, 1, 1, 1, 1], picture);
        let args = Args { feather: 4, variety: true, ..args };
        let read = |args: &Args| (0..6).map(|x| tile_bytes(args, x)).collect::<Vec<_>>();
        run(&rom, &args).unwrap();
        let first = read(&args);
        run(&rom, &args).unwrap();
        assert_eq!(first, read(&args));
        let different: BTreeSet<&Vec<u8>> = first.iter().collect();
        assert_eq!(different.len(), 6, "no two cells of the block look alike");
    }

    #[test]
    fn a_map_the_store_has_no_art_of_and_a_pack_without_the_entry_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (rom, args) = fixture(dir.path(), &[2, 1, 2], |name| name.into());
        let error = run(&rom, &Args { from_maps: vec![5, 6], ..args.clone() }).unwrap_err();
        assert!(error.to_string().contains("map 6"), "{error}");
        let error = run(&rom, &Args { map: 65, ..args }).unwrap_err();
        assert!(error.to_string().contains("65"), "{error}");
    }
}
