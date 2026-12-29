//! The empty face slot of a message window, in the Enhanced picture. A window of the game that has a portrait leaves a
//! hole of 4 x 4 cells of BG3 (tile 0, clear) where the portrait's objects are drawn. While no objects are there (the
//! window is opening, a battle or a still is taking over) the original shows the scene behind through the hole: a square
//! of map inside the window. The Enhanced picture draws the window's paper there instead; the Classic picture and the
//! machine are left as they are.

use ssd_oracle::FrameLog;

/// The side of a face slot, in cells of 8 pixels.
const SIDE: usize = 4;
/// The side of the screen's tile map the game uses, in cells.
const MAP: usize = 32;
/// The rows of the screen.
const ROWS: usize = 28;

/// The cells of the empty face slots of `log`, as indexes in its VRAM, each with the paper's word.
fn empty_slots(log: &FrameLog) -> Vec<(usize, u16)> {
    let Some(regs) = log.entries.iter().rev().map(|e| &e.regs).find(|r| !r.forced_blanking) else {
        return Vec::new();
    };
    if regs.bg_mode != 1 || !regs.main_bg[2] || regs.bg_screen_size[2] != 0 {
        return Vec::new();
    }
    let base = usize::from(regs.bg_map_base[2]);
    let len = log.vram.len();
    let at = |column: usize, row: usize| (base + row * MAP + column) % len;
    let word = |column: usize, row: usize| log.vram[at(column, row)];
    let (across, down) = (usize::from(regs.bg_h_scroll[2]), usize::from(regs.bg_v_scroll[2]));
    let mut found = Vec::new();
    for top in 1..ROWS - SIDE {
        for left in 1..MAP - SIDE {
            let clear = |column: usize, row: usize| word(column, row) & 0x3FF == 0;
            // The top left cell first: most places are not clear there.
            if !clear(left, top) {
                continue;
            }
            let paper = word(left - 1, top);
            if paper & 0x3FF == 0 {
                continue;
            }
            let ring_is_paper = (left - 1..=left + SIDE)
                .all(|column| word(column, top - 1) == paper && word(column, top + SIDE) == paper)
                && (top..top + SIDE)
                    .all(|row| word(left - 1, row) == paper && word(left + SIDE, row) == paper);
            let hole =
                (top..top + SIDE).all(|row| (left..left + SIDE).all(|column| clear(column, row)));
            if !(ring_is_paper && hole) {
                continue;
            }
            // Where the hole is on the screen.
            let x = (left * 8 + 256 - across % 256) % 256;
            let y = (top * 8 + 256 - down % 256) % 256;
            if !portrait_over(log, x as i32, y as i32) {
                for row in top..top + SIDE {
                    found.extend((left..left + SIDE).map(|column| (at(column, row), paper)));
                }
            }
        }
    }
    found
}

/// Whether an object of the front priority (the portraits') starts inside the slot whose left top corner on the screen
/// is (`x`, `y`).
fn portrait_over(log: &FrameLog, x: i32, y: i32) -> bool {
    let side = (SIDE * 8) as i32;
    log.oam_low.as_chunks::<4>().0.iter().take(128).enumerate().any(|(index, object)| {
        let high = log.oam_high.get(index / 4).copied().unwrap_or(0) >> (index % 4 * 2);
        let left = i32::from(object[0]) - if high & 1 != 0 { 256 } else { 0 };
        let top = i32::from(object[1]);
        object[3] & 0x30 == 0x30
            && (x - 2..x + side - 4).contains(&left)
            && (y - 3..y + side - 4).contains(&top)
    })
}

/// `log` with the paper in its empty face slots; `None` when it has none.
#[must_use]
pub fn filled(log: &FrameLog) -> Option<FrameLog> {
    let slots = empty_slots(log);
    if slots.is_empty() {
        return None;
    }
    let mut filled = log.clone();
    for (at, paper) in slots {
        filled.vram[at] = paper;
    }
    Some(filled)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssd_oracle::{LineEntry, LineRegs, SpriteLine};

    const BASE: usize = 0x2C00;
    const PAPER: u16 = 0x2801;
    const CLEAR: u16 = 0x2400;

    /// A window of paper from row 18 to 26 with a hole at columns 4 to 7 of rows 20 to 23.
    fn log() -> FrameLog {
        let regs = LineRegs {
            brightness: 15,
            bg_mode: 1,
            bg_map_base: [0, 0, BASE as u16, 0],
            main_bg: [false, true, true, false],
            ..LineRegs::default()
        };
        let mut vram = vec![0_u16; 32768];
        for row in 18..27 {
            for column in 2..30 {
                let hole = (4..8).contains(&column) && (20..24).contains(&row);
                vram[BASE + row * 32 + column] = if hole { CLEAR } else { PAPER };
            }
        }
        // Every object below the screen.
        let oam_low = [0, 0xF0, 0, 0].repeat(128);
        FrameLog {
            complete: true,
            height: 224,
            h_hi_res: false,
            v_hi_res: false,
            entries: vec![LineEntry {
                scanline: 1,
                from_pixel: 0,
                regs,
                sprites: SpriteLine::default(),
            }],
            cgram_start: vec![0; 256],
            cgram_writes: Vec::new(),
            vram,
            vram_writes: Vec::new(),
            oam_low,
            oam_high: vec![0; 32],
            oam_writes: Vec::new(),
        }
    }

    #[test]
    fn a_hole_with_no_portrait_takes_the_paper() {
        let filled = filled(&log()).expect("the hole is empty");
        for row in 20..24 {
            for column in 4..8 {
                assert_eq!(filled.vram[BASE + row * 32 + column], PAPER, "{column},{row}");
            }
        }
    }

    #[test]
    fn a_hole_with_its_portrait_stays_clear() {
        let mut log = log();
        // A portrait's first object: palette 1, priority 3, at the hole's corner.
        log.oam_low[..4].copy_from_slice(&[32, 159, 0xE0, 0x32]);
        assert!(super::filled(&log).is_none());
    }

    #[test]
    fn an_object_behind_the_window_does_not_count() {
        let mut log = log();
        // A figure of the map (priority 2) behind the window.
        log.oam_low[..4].copy_from_slice(&[32, 160, 0x00, 0x20]);
        assert!(super::filled(&log).is_some());
    }

    #[test]
    fn a_clear_area_that_is_not_inside_a_window_stays() {
        let mut log = log();
        log.vram[BASE + 19 * 32 + 5] = CLEAR;
        assert!(super::filled(&log).is_none());
    }
}
