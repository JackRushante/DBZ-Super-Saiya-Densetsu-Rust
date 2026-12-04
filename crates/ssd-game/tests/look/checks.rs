//! The exact checks of a captured frame (`docs/mods/writing-a-chapter.md`, "Looking at the play test"). Each is a pure
//! function over the picture and the data it needs, so `look_checks.rs` tries it on small fixtures without a ROM.

use ssd_mod::map::{CELL_BITS, NEW_BLOCK_BASE, PackMap};
use std::collections::BTreeMap;

/// The walk values of a quarter the party may stand on: free, the partial shapes and a shop's counter.
fn walkable(value: u8) -> bool {
    value == 0 || (0x80..=0x8F).contains(&value) || value == 0x44
}

/// The walk value of the quarter that holds map pixel `(x, y)`; `None` outside the map, and on a block of the game's
/// own (its cells are not in the pack).
#[must_use]
pub fn walk_at(map: &PackMap, walk: &[u8], x: u32, y: u32) -> Option<u8> {
    let (bx, by) = (x / 256, y / 256);
    if bx >= u32::from(map.width) || by >= u32::from(map.height) {
        return None;
    }
    let id = *map.grid.get((by * u32::from(map.width) + bx) as usize)?;
    let block = map.blocks.get(usize::from(id.checked_sub(NEW_BLOCK_BASE)?))?;
    let cell = block.cells[((y & 0xF0) | ((x & 0xFF) >> 4)) as usize];
    let at = usize::from(cell & CELL_BITS) + ((x & 8) >> 3) as usize + ((y & 8) << 2) as usize;
    walk.get(at).copied()
}

/// Half the side of the square under the leader that must be free. The game's walk lets the 16 x 16 pixels round the
/// leader overlap a wall by a pixel or two, so the square judged is 12 x 12.
const REACH: u32 = 6;

/// E1: the quarters under the leader at `(x, y)` (the square of [`REACH`] round the point) that are not walkable, as
/// `(x, y, value)` of their top left pixels.
#[must_use]
pub fn blocked_under(map: &PackMap, walk: &[u8], x: u16, y: u16) -> Vec<(u32, u32, u8)> {
    let (x, y) = (u32::from(x), u32::from(y));
    let (left, top) = (x.saturating_sub(REACH) / 8, y.saturating_sub(REACH) / 8);
    let (right, bottom) = ((x + REACH - 1) / 8, (y + REACH - 1) / 8);
    (top..=bottom)
        .flat_map(|j| (left..=right).map(move |i| (i * 8, j * 8)))
        .filter_map(|(px, py)| {
            walk_at(map, walk, px, py).filter(|&v| !walkable(v)).map(|v| (px, py, v))
        })
        .collect()
}

/// An RGBA picture.
#[derive(Debug, Clone)]
pub struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl Picture {
    #[must_use]
    pub fn new(width: usize, height: usize, rgba: Vec<u8>) -> Self {
        Self { width, height, rgba }
    }

    #[must_use]
    pub fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let at = (y * self.width + x) * 4;
        [self.rgba[at], self.rgba[at + 1], self.rgba[at + 2]]
    }
}

/// A rectangle in the pixels of a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    #[must_use]
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

/// How far two colours are: the largest difference of a channel.
fn far(a: [u8; 3], b: [u8; 3]) -> u8 {
    (0..3).map(|c| a[c].abs_diff(b[c])).max().unwrap_or(0)
}

/// The side of a block the map is judged by, in picture pixels (a cell of the map at scale 2).
const BLOCK: usize = 32;
/// The mean difference of a block that still counts as the art.
const SAME: u32 = 14;
/// The share of the judged blocks that must be the art.
pub const MAP_SHARE: f64 = 0.80;
/// A column of pixels is broken when this share of its judged pixels differs, and its neighbours' hardly do.
const COLUMN_BROKEN: f64 = 0.6;
const COLUMN_SOUND: f64 = 0.25;
const COLUMN_DIFFERENT: u8 = 48;

/// What E2 measured.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MapMatch {
    /// The blocks judged (not masked), and those that are the art.
    pub judged: usize,
    pub same: usize,
    /// The columns of pixels that differ while their neighbours do not.
    pub broken_columns: Vec<usize>,
}

impl MapMatch {
    #[must_use]
    pub fn share(&self) -> f64 {
        if self.judged == 0 { 1.0 } else { self.same as f64 / self.judged as f64 }
    }

    /// E2's verdict: `None` when the picture shows the art.
    #[must_use]
    pub fn fault(&self) -> Option<String> {
        // A view mostly under figures and windows says nothing.
        if self.judged < 40 {
            return None;
        }
        if self.share() < MAP_SHARE {
            return Some(format!(
                "only {} of {} blocks of the view are the map's art",
                self.same, self.judged
            ));
        }
        (!self.broken_columns.is_empty()).then(|| {
            format!("columns of pixels {:?} differ from the art", &self.broken_columns[..1])
        })
    }
}

/// E2: how much of `frame` is `expected` (the map's art at the camera, the same size), outside the `masked` areas.
#[must_use]
pub fn match_map(frame: &Picture, expected: &Picture, masked: &[Area]) -> MapMatch {
    assert_eq!((frame.width, frame.height), (expected.width, expected.height));
    let hidden = |x: usize, y: usize| masked.iter().any(|a| a.contains(x as i32, y as i32));
    let mut result = MapMatch::default();
    for top in (0..frame.height).step_by(BLOCK) {
        for left in (0..frame.width).step_by(BLOCK) {
            let (mut sum, mut count) = (0_u32, 0_u32);
            for y in top..(top + BLOCK).min(frame.height) {
                for x in left..(left + BLOCK).min(frame.width) {
                    if !hidden(x, y) {
                        let (a, b) = (frame.pixel(x, y), expected.pixel(x, y));
                        sum += (0..3).map(|c| u32::from(a[c].abs_diff(b[c]))).sum::<u32>() / 3;
                        count += 1;
                    }
                }
            }
            if count as usize >= BLOCK * BLOCK / 2 {
                result.judged += 1;
                result.same += usize::from(sum / count <= SAME);
            }
        }
    }
    let column: Vec<Option<f64>> = (0..frame.width)
        .map(|x| {
            let (mut differ, mut count) = (0_u32, 0_u32);
            for y in 0..frame.height {
                if !hidden(x, y) {
                    differ +=
                        u32::from(far(frame.pixel(x, y), expected.pixel(x, y)) > COLUMN_DIFFERENT);
                    count += 1;
                }
            }
            (count as usize >= frame.height / 2).then(|| f64::from(differ) / f64::from(count))
        })
        .collect();
    for x in 4..frame.width.saturating_sub(4) {
        let broken = column[x].is_some_and(|share| share > COLUMN_BROKEN);
        let sound = |at: usize| column[at].is_some_and(|share| share < COLUMN_SOUND);
        if broken && sound(x - 4) && sound(x + 4) {
            result.broken_columns.push(x);
        }
    }
    result
}

/// The tiles of the original's window frame in the BG3 map.
const TOP_LEFT: u16 = 0x32;
const TOP: u16 = 0x33;
const TOP_RIGHT: u16 = 0x34;
const LEFT: u16 = 0x35;
const RIGHT: u16 = 0x36;
const BOTTOM_LEFT: u16 = 0x3B;
const BOTTOM: u16 = 0x3C;
const BOTTOM_RIGHT: u16 = 0x3D;
/// The two pictures of the "more" mark of a page that waits for a press: the game draws it on the right side.
const MORE: [u16; 2] = [0x29, 0x2A];
/// The cells of a BG3 screen that the picture shows: 32 across, 28 down.
const COLUMNS: usize = 32;
const ROWS: usize = 28;

/// The character of a tile map word; 0 and 1 are the blank ones.
fn tile(word: u16) -> u16 {
    word & 0x3FF & 0xFF
}

fn blank(word: u16) -> bool {
    matches!(tile(word), 0 | 1)
}

/// A window of the BG3 map, its first and last columns and rows (the frame's own).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub left: usize,
    pub top: usize,
    pub right: usize,
    pub bottom: usize,
}

/// The windows of a BG3 map of 32 x 32 words: each from its top left corner, along its top and down its left side.
#[must_use]
pub fn windows(map: &[u16]) -> Vec<Window> {
    let at = |c: usize, r: usize| tile(map[r * COLUMNS + c]);
    let mut found = Vec::new();
    for top in 0..ROWS {
        for left in 0..COLUMNS {
            if at(left, top) != TOP_LEFT {
                continue;
            }
            let right = (left + 1..COLUMNS).find(|&c| at(c, top) != TOP);
            let Some(right) = right.filter(|&c| at(c, top) == TOP_RIGHT) else { continue };
            // The bottom may be past the 28 rows shown.
            let bottom = (top + 1..32).find(|&r| at(left, r) != LEFT);
            let Some(bottom) = bottom.filter(|&r| at(left, r) == BOTTOM_LEFT) else { continue };
            found.push(Window { left, top, right, bottom });
        }
    }
    found
}

/// E3: text inside its window. The frame of each window of the BG3 map is whole (no character written over its right side
/// or its bottom), and no character stands to the right of it or under it where no other window is.
#[must_use]
pub fn text_outside(map: &[u16]) -> Vec<String> {
    let all = windows(map);
    let at = |c: usize, r: usize| tile(map[r * COLUMNS + c]);
    let inside = |c: usize, r: usize| {
        all.iter().any(|w| (w.left..=w.right).contains(&c) && (w.top..=w.bottom).contains(&r))
    };
    let mut faults = Vec::new();
    for w in &all {
        let over: Vec<u16> = (w.top + 1..w.bottom)
            .map(|r| at(w.right, r))
            .filter(|t| *t != RIGHT && !MORE.contains(t))
            .collect();
        let sides = over.len();
        let bottom = (w.left + 1..w.right).filter(|&c| at(c, w.bottom) != BOTTOM).count()
            + usize::from(at(w.right, w.bottom) != BOTTOM_RIGHT);
        // A window drawn over another one covers a part of it: that is not text.
        let covered = all.iter().any(|other| {
            other != w
                && other.left <= w.right
                && w.left <= other.right
                && other.top <= w.bottom
                && w.top <= other.bottom
        });
        if !covered && (sides > 0 || bottom > 0) {
            faults.push(format!(
                "the frame of {w:?} is written over ({sides} side {over:x?}, {bottom} bottom cells)"
            ));
        }
        let beside = (w.top..=w.bottom.min(ROWS - 1))
            .flat_map(|r| (w.right + 1..COLUMNS).map(move |c| (c, r)));
        let under = (w.bottom + 1..ROWS).flat_map(|r| (w.left..=w.right).map(move |c| (c, r)));
        if let Some((c, r)) =
            beside.chain(under).find(|&(c, r)| !inside(c, r) && !blank(map[r * COLUMNS + c]))
        {
            faults.push(format!("a character at column {c}, row {r}, outside {w:?}"));
        }
    }
    faults
}

/// The share of a portrait box that may have the window's paper colour.
const PAPER_SHARE: f64 = 0.6;

/// E4: why the portrait box at `area` of `frame` shows no portrait: it is mostly the paper of its window (`paper`), or of
/// one colour only.
#[must_use]
pub fn portrait_missing(frame: &Picture, area: Area, paper: [u8; 3]) -> Option<String> {
    let mut colours = std::collections::BTreeSet::new();
    let (mut same, mut count) = (0_u32, 0_u32);
    for y in area.y.max(0) as usize..((area.y + area.h) as usize).min(frame.height) {
        for x in area.x.max(0) as usize..((area.x + area.w) as usize).min(frame.width) {
            let pixel = frame.pixel(x, y);
            same += u32::from(far(pixel, paper) <= 12);
            colours.insert(pixel.map(|c| c >> 5));
            count += 1;
        }
    }
    let share = f64::from(same) / f64::from(count.max(1));
    if share > PAPER_SHARE {
        return Some(format!("{:.0}% of the portrait box is the window's paper", share * 100.0));
    }
    (colours.len() < 4).then(|| format!("the portrait box has {} colours only", colours.len()))
}

/// A signature of a picture: the share of its pixels in each of 64 colour bins.
#[must_use]
pub fn signature(frame: &Picture, area: Area) -> [f64; 64] {
    let mut bins = [0_u32; 64];
    let mut count = 0_u32;
    for y in area.y.max(0) as usize..((area.y + area.h) as usize).min(frame.height) {
        for x in area.x.max(0) as usize..((area.x + area.w) as usize).min(frame.width) {
            let [r, g, b] = frame.pixel(x, y);
            bins[usize::from(r >> 6) * 16 + usize::from(g >> 6) * 4 + usize::from(b >> 6)] += 1;
            count += 1;
        }
    }
    bins.map(|n| f64::from(n) / f64::from(count.max(1)))
}

/// How far two signatures are: 0 the same, 1 nothing in common.
#[must_use]
pub fn distance(a: &[f64; 64], b: &[f64; 64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f64>() / 2.0
}

/// How much nearer the original's picture must be than the declared one for E5 to fail.
const NEARER: f64 = 0.15;

/// E5: the background shown (`frame`'s signature) is the map's declared picture, not the original's one.
#[must_use]
pub fn wrong_background(
    shown: &[f64; 64],
    declared: &[f64; 64],
    original: &[f64; 64],
) -> Option<String> {
    let (to_declared, to_original) = (distance(shown, declared), distance(shown, original));
    (to_original + NEARER < to_declared).then(|| {
        format!(
            "the background looks like the original's ({to_original:.2}) more than the declared one ({to_declared:.2})"
        )
    })
}

/// The walk of the pack maps: what E1 needs.
pub struct Maps {
    maps: BTreeMap<u8, (PackMap, Vec<u8>)>,
}

impl Maps {
    /// The pack's maps with the walk tables of their field sets.
    #[must_use]
    pub fn new(rom: &[u8], pack: &ssd_mod::Pack) -> Self {
        let mut walks = ssd_mod::field_set_walks(rom, pack).expect("the field sets build");
        let maps = pack
            .manifest
            .map
            .iter()
            .filter_map(|entry| {
                let map = pack.map(entry).expect("the map reads")?;
                Some((entry.id, (map, walks.remove(&entry.id)?)))
            })
            .collect();
        Self { maps }
    }

    /// E1 for the leader at `(x, y)` of `map`: why that is not free ground.
    #[must_use]
    pub fn leader_blocked(&self, map: u8, (x, y): (u16, u16)) -> Option<String> {
        let (data, walk) = self.maps.get(&map)?;
        let blocked = blocked_under(data, walk, x, y);
        (!blocked.is_empty())
            .then(|| format!("map {map}, leader ({x}, {y}), quarters (x, y, walk) {blocked:?}"))
    }
}
