//! The exact checks of the play tests' captured frames (`tests/look/checks.rs`) on small fixtures: each finds the defect
//! it is for and passes the sound picture. No ROM is needed.

// "not empty" is the whole claim here: which fault is found is asserted where it matters.
#![allow(clippy::assert_is_empty)]

mod look;

use look::checks::{
    Area, Picture, Window, blocked_under, match_map, portrait_missing, signature, text_outside,
    windows, wrong_background,
};
use ssd_mod::map::{BlockDef, PackMap};

/// A map of one new block: free ground, with a wall metatile at cell (3, 2).
fn map() -> (PackMap, Vec<u8>) {
    let mut numbers = [0_u16; 256];
    numbers[2 * 16 + 3] = 1;
    numbers[2 * 16 + 4] = 2;
    let map = PackMap {
        id: 64,
        width: 1,
        height: 1,
        grid: vec![0x78],
        blocks: vec![BlockDef::from_metatiles(&numbers).unwrap()],
        music_like: 0,
        palette_like: 0,
        sprites_like: 0,
        start: (0, 0),
        objects: Vec::new(),
        zones: Vec::new(),
        field_set: None,
    };
    // The walk table: metatile 0 free, 1 a wall (all four quarters), 2 a counter.
    let mut walk = vec![0_u8; 0x40];
    for (metatile, value) in [(1, 1), (2, 0x44)] {
        for at in [0, 1, 0x20, 0x21] {
            walk[metatile * 2 + at] = value;
        }
    }
    (map, walk)
}

#[test]
fn e1_a_leader_on_a_wall_is_found_and_one_on_free_ground_or_a_counter_is_not() {
    let (map, walk) = map();
    assert!(blocked_under(&map, &walk, 24, 24).is_empty(), "free ground");
    assert!(blocked_under(&map, &walk, 72, 40).is_empty(), "a counter is allowed");
    let on = blocked_under(&map, &walk, 56, 40);
    assert_eq!(on, [(48, 32, 1), (56, 32, 1), (48, 40, 1), (56, 40, 1)], "on the wall");
    // Four pixels over it count; a pixel or two are the game's own play.
    assert!(!blocked_under(&map, &walk, 56, 50).is_empty());
    assert!(blocked_under(&map, &walk, 56, 54).is_empty(), "just under it");
}

/// A picture of a pattern, so that a shift or another picture differs from it.
fn pattern(seed: usize) -> Picture {
    let (width, height) = (320, 192);
    let rgba = (0..width * height)
        .flat_map(|at| {
            let (x, y) = (at % width, at / width);
            let v = ((x / 16 * 37 + y / 16 * 91 + seed * 53) % 200) as u8;
            [v, v.wrapping_add(40), v.wrapping_add(80), 255]
        })
        .collect();
    Picture::new(width, height, rgba)
}

fn paint(picture: &mut Picture, area: Area, colour: [u8; 3]) {
    for y in area.y..area.y + area.h {
        for x in area.x..area.x + area.w {
            let at = (y as usize * picture.width + x as usize) * 4;
            picture.rgba[at..at + 3].copy_from_slice(&colour);
        }
    }
}

#[test]
fn e2_the_maps_art_passes_with_figures_masked_and_another_picture_fails() {
    let art = pattern(0);
    let mut frame = art.clone();
    let figure = Area { x: 100, y: 60, w: 64, h: 64 };
    paint(&mut frame, figure, [250, 0, 0]);
    let result = match_map(&frame, &art, &[figure]);
    assert_eq!(result.fault(), None, "{result:?}");
    // The art of an older design of the map.
    assert!(match_map(&pattern(1), &art, &[]).fault().is_some());
    // A garbled screen: a third of it is noise.
    let mut garbled = art.clone();
    paint(&mut garbled, Area { x: 0, y: 0, w: 320, h: 64 }, [255, 0, 255]);
    assert!(match_map(&garbled, &art, &[]).fault().is_some());
}

#[test]
fn e2_a_broken_column_of_pixels_fails() {
    let art = pattern(0);
    let mut frame = art.clone();
    paint(&mut frame, Area { x: 131, y: 0, w: 2, h: 192 }, [255, 255, 255]);
    let result = match_map(&frame, &art, &[]);
    assert_eq!(result.broken_columns, [131, 132], "{result:?}");
    assert!(result.fault().unwrap().contains("column"));
}

/// A BG3 map with a window from column 2, row 18 to column 29, row 27.
fn dialogue() -> Vec<u16> {
    let mut map = vec![0_u16; 32 * 32];
    let (left, right, top, bottom) = (2, 29, 18, 27);
    for r in top..=bottom {
        for c in left..=right {
            let tile = match (c, r) {
                (c, r) if c == left && r == top => 0x32,
                (c, r) if c == right && r == top => 0x34,
                (_, r) if r == top => 0x33,
                (c, r) if c == left && r == bottom => 0x3B,
                (c, r) if c == right && r == bottom => 0x3D,
                (_, r) if r == bottom => 0x3C,
                (c, _) if c == left => 0x35,
                (c, _) if c == right => 0x36,
                _ => 1,
            };
            map[r * 32 + c] = 0x2400 | tile;
        }
    }
    for c in 9..20 {
        map[20 * 32 + c] = 0x2480;
    }
    map
}

#[test]
fn e3_text_stays_inside_its_window() {
    let map = dialogue();
    assert_eq!(windows(&map), [Window { left: 2, top: 18, right: 29, bottom: 27 }]);
    assert_eq!(text_outside(&map), Vec::<String>::new());
    // The mark of a page that waits for a press stands on the right side.
    let mut more = map.clone();
    more[24 * 32 + 29] = 0x292A;
    assert_eq!(text_outside(&more), Vec::<String>::new());
    // A line too long writes over the right side and goes on past it.
    let mut long = map.clone();
    for c in 20..32 {
        long[20 * 32 + c] = 0x2481;
    }
    let faults = text_outside(&long);
    assert!(faults.iter().any(|f| f.contains("written over")), "{faults:?}");
    assert!(faults.iter().any(|f| f.contains("column 30")), "{faults:?}");
    // A line too many goes under the window's bottom.
    let mut under = map.clone();
    under[27 * 32 + 10] = 0x2481;
    assert!(!text_outside(&under).is_empty());
}

#[test]
fn e4_a_portrait_box_of_the_windows_paper_is_missing() {
    let paper = [255, 238, 206];
    let mut frame = pattern(0);
    let area = Area { x: 40, y: 40, w: 64, h: 64 };
    assert_eq!(portrait_missing(&frame, area, paper), None, "a picture");
    paint(&mut frame, area, paper);
    assert!(portrait_missing(&frame, area, paper).unwrap().contains("paper"));
    paint(&mut frame, area, [0, 0, 0]);
    assert!(portrait_missing(&frame, area, paper).unwrap().contains("colours"));
}

#[test]
fn e5_a_background_that_looks_like_the_originals_is_wrong() {
    let whole = Area { x: 0, y: 0, w: 320, h: 192 };
    let mut declared = pattern(0);
    paint(&mut declared, whole, [20, 200, 40]);
    let mut original = declared.clone();
    paint(&mut original, whole, [20, 90, 230]);
    let mut shown = declared.clone();
    paint(&mut shown, Area { x: 0, y: 100, w: 320, h: 40 }, [90, 90, 90]);
    let sig = |p: &Picture| signature(p, whole);
    assert_eq!(wrong_background(&sig(&shown), &sig(&declared), &sig(&original)), None);
    assert!(wrong_background(&sig(&original), &sig(&declared), &sig(&original)).is_some());
}
