//! The props of a data pack's maps (`[[map_prop]]`, `docs/mods/chapters.md`, "Props on the map"): pictures drawn over
//! the HD art of the map's layer while their flags hold. A prop is composed into the tiles it covers, so it is part of
//! the layer: the sprites are drawn over it, and the fades and the darkening of a menu apply to it as to the map.

use super::{Conditions, Image, resample};
use crate::pack::Prop;
use rustc_hash::FxHashMap;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Arc;

/// The composed tiles kept: a frame shows at most a few tiles with props.
const COMPOSED_KEPT: usize = 24;
/// Art pixels to a game pixel in a prop's file.
const ART_SCALE: usize = 4;

/// A composed tile: the layer of the maps' index, the column, the row and the shown props that cover it (bit `i` for prop
/// `i` of the pack).
type Key = (u32, u16, u16, u128);

/// The pictures of the props, at their files' size and at the picture's scale, and the composed tiles.
#[derive(Default)]
pub(crate) struct Props {
    /// By the prop's number in the pack: its picture at the picture's scale and its left and top in game pixels; `None`
    /// for a file that cannot be read.
    pictures: FxHashMap<usize, Option<Arc<Placed>>>,
    composed: VecDeque<(Key, Arc<Image>)>,
}

/// A prop's picture at the picture's scale, placed.
struct Placed {
    image: Image,
    /// In game pixels of the map; may be negative for a prop at the map's edge.
    left: i64,
    top: i64,
    width: i64,
    height: i64,
}

impl Props {
    /// Drops every picture (the picture's scale changed).
    pub(crate) fn clear(&mut self) {
        self.pictures.clear();
        self.composed.clear();
    }

    /// The picture of prop `at` of the pack at `scale`.
    fn picture(&mut self, at: usize, prop: &Prop, scale: usize) -> Option<Arc<Placed>> {
        self.pictures
            .entry(at)
            .or_insert_with(|| {
                let bytes = std::fs::read(Path::new(&prop.file)).ok()?;
                let (width, height, rgba) = crate::png::read_rgba(&bytes).ok()?;
                let (width, height) = (width as usize, height as usize);
                let (w, h) = (width / ART_SCALE, height / ART_SCALE);
                if w == 0 || h == 0 {
                    return None;
                }
                let art = Image::new(width, height, rgba);
                let image = resample::resize(&art, w * scale, h * scale);
                Some(Arc::new(Placed {
                    image,
                    left: i64::from(prop.at[0]) - (w / 2) as i64,
                    top: i64::from(prop.at[1]) - h as i64,
                    width: w as i64,
                    height: h as i64,
                }))
            })
            .clone()
    }

    /// Draws the props of map `map` that `conditions` show over `tiles` (the tiles of layer `layer`, each `side` game
    /// pixels square at `scale`): a tile a shown prop covers is replaced by a copy with the props on it, in the pack's
    /// order.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn draw(
        &mut self,
        all: &[Prop],
        map: u8,
        conditions: &Conditions,
        layer: u32,
        side: usize,
        scale: usize,
        tiles: &mut FxHashMap<(u16, u16), Arc<Image>>,
    ) {
        let shown: Vec<(usize, Arc<Placed>)> = all
            .iter()
            .enumerate()
            .take(u128::BITS as usize)
            .filter(|(_, prop)| prop.map == map && conditions.flags_hold(&prop.when))
            .filter_map(|(at, prop)| Some((at, self.picture(at, prop, scale)?)))
            .collect();
        if shown.is_empty() {
            return;
        }
        for (&(tx, ty), tile) in tiles.iter_mut() {
            let (x, y) = ((usize::from(tx) * side) as i64, (usize::from(ty) * side) as i64);
            let covers: Vec<&(usize, Arc<Placed>)> = shown
                .iter()
                .filter(|(_, p)| {
                    p.left < x + side as i64
                        && p.left + p.width > x
                        && p.top < y + side as i64
                        && p.top + p.height > y
                })
                .collect();
            if covers.is_empty() {
                continue;
            }
            let mask = covers.iter().fold(0_u128, |mask, (at, _)| mask | 1 << at);
            let key = (layer, tx, ty, mask);
            if let Some((_, made)) = self.composed.iter().find(|(held, _)| *held == key) {
                *tile = Arc::clone(made);
                continue;
            }
            let mut made = (**tile).clone();
            for (_, placed) in &covers {
                let scale = scale as i64;
                blend(
                    &mut made,
                    &placed.image,
                    (placed.left - x) * scale,
                    (placed.top - y) * scale,
                );
            }
            let made = Arc::new(made);
            if self.composed.len() == COMPOSED_KEPT {
                self.composed.pop_front();
            }
            self.composed.push_back((key, Arc::clone(&made)));
            *tile = made;
        }
    }
}

/// `picture` over `tile` with its left top corner at `(left, top)`, both in straight alpha; what falls outside is left
/// out.
fn blend(tile: &mut Image, picture: &Image, left: i64, top: i64) {
    let (width, height) = (tile.width as i64, tile.height as i64);
    for row in (-top).max(0)..(picture.height as i64).min(height - top) {
        for column in (-left).max(0)..(picture.width as i64).min(width - left) {
            let from = (row as usize * picture.width + column as usize) * 4;
            let to = ((row + top) as usize * tile.width + (column + left) as usize) * 4;
            let alpha = u32::from(picture.rgba[from + 3]);
            if alpha == 0 {
                continue;
            }
            for channel in 0..3 {
                let over = u32::from(picture.rgba[from + channel]) * alpha;
                let under = u32::from(tile.rgba[to + channel]) * (255 - alpha);
                tile.rgba[to + channel] = ((over + under + 127) / 255) as u8;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssd_mod::trigger::{Condition, Test};

    fn work_ram(story: &[u8], extended: &[u16]) -> Vec<u8> {
        let mut wram = vec![0; 0x2_0000];
        for &flag in story {
            wram[0x170 + usize::from(flag / 8)] |= 1 << (flag % 8);
        }
        wram[0x1_FCFC..0x1_FD00].copy_from_slice(b"SSDf");
        for &flag in extended {
            wram[0x1_FD00 + usize::from(flag / 8)] |= 1 << (flag % 8);
        }
        wram
    }

    fn not_flagx(flag: u16) -> Condition {
        Condition { test: Test::FlagX(flag), negated: true }
    }

    #[test]
    fn the_flags_are_read_as_the_triggers_read_them() {
        let conditions = Conditions::of_work_ram(&work_ram(&[9], &[5, 1000]));
        let has = |test, negated| conditions.flags_hold(&[Condition { test, negated }]);
        assert!(has(Test::Flag(9), false) && !has(Test::Flag(8), false));
        assert!(has(Test::FlagX(1000), false) && has(Test::FlagX(5), false));
        assert!(has(Test::FlagX(999), true) && !has(Test::FlagX(5), true));
        assert!(conditions.flags_hold(&[]), "no condition: always");
        // Without the marker of the extended flags, none is set.
        let mut unmarked = work_ram(&[], &[5]);
        unmarked[0x1_FCFC] = 0;
        assert!(Conditions::of_work_ram(&unmarked).flags_hold(&[not_flagx(5)]));
    }

    #[test]
    fn a_prop_is_drawn_on_the_tiles_it_covers_while_its_flags_hold() {
        let dir = tempfile::tempdir().unwrap();
        // 4 x 2 game pixels: the left half opaque red, the right half clear
        let rgba: Vec<u8> = (0..16 * 8)
            .flat_map(|at| if at % 16 < 8 { [200, 0, 0, 255] } else { [0, 200, 0, 0] })
            .collect();
        let file = dir.path().join("prop.png");
        crate::png::write_rgba(&file, 16, 8, &rgba).unwrap();
        // Its bottom centre at (8, 4): game pixels x 6 to 9, y 2 and 3, across the tiles of 8 pixels (0,0) and (1,0)
        let prop = Prop {
            map: 64,
            at: [8, 4],
            file: file.to_string_lossy().into_owned(),
            when: vec![not_flagx(5)],
        };
        let side = 8;
        let ground = Arc::new(Image::new(side, side, [10, 10, 10, 255].repeat(side * side)));
        let tiles = || -> FxHashMap<(u16, u16), Arc<Image>> {
            [(0, 0), (1, 0), (0, 1)].map(|at| (at, Arc::clone(&ground))).into_iter().collect()
        };
        let mut props = Props::default();
        let mut draw = |map, flags: &[u16]| {
            let mut drawn = tiles();
            let conditions = Conditions::of_work_ram(&work_ram(&[], flags));
            props.draw(std::slice::from_ref(&prop), map, &conditions, 0, side, 1, &mut drawn);
            drawn
        };
        let pixel = |tile: &Image, x: usize, y: usize| tile.rgba[(y * side + x) * 4];
        let drawn = draw(64, &[]);
        let left = &drawn[&(0, 0)];
        assert_eq!([pixel(left, 6, 2), pixel(left, 7, 3), pixel(left, 5, 2)], [200, 200, 10]);
        assert_eq!(pixel(left, 6, 1), 10, "above the prop");
        assert_eq!(drawn[&(1, 0)].rgba, ground.rgba, "its right half is clear");
        assert!(Arc::ptr_eq(&drawn[&(0, 1)], &ground), "a tile it does not cover is the map's");
        assert!(Arc::ptr_eq(&draw(64, &[5])[&(0, 0)], &ground), "its flag hides it");
        assert!(Arc::ptr_eq(&draw(65, &[])[&(0, 0)], &ground), "another map");
        assert_eq!(draw(64, &[])[&(0, 0)].rgba, left.rgba, "shown again");
    }
}
