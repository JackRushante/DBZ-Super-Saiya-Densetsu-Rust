//! The late lines of a flight, in the Enhanced picture. In a flight's scene the game moves the Mode 7 figure once a
//! frame, after its other work of the vertical blank. When that work is long (every few frames, depending on when the
//! scene started) the new scroll and matrix arrive with the picture already begun: its first line is drawn with the
//! scroll the text window under the figure had, the second with the matrix of the frame before, and a row of the figure
//! flickers at the top of the screen. A television of the time hid those lines. The Enhanced picture draws them with the
//! registers the rest of the plane has; the Classic picture and the machine are left as they are.

use ssd_oracle::{FrameLog, LineEntry, LineRegs};

/// The last line the game's writes are late to.
const LATE: u16 = 4;
/// The lines under it that must have one place for the plane: a plane in perspective has another on each line, and its
/// first lines are its own.
const STEADY: u16 = 32;

/// Where the plane is: the matrix, the centre and the scroll.
fn place(regs: &LineRegs) -> [u16; 8] {
    [
        regs.m7_a,
        regs.m7_b,
        regs.m7_c,
        regs.m7_d,
        regs.m7_center_x,
        regs.m7_center_y,
        regs.m7_h_scroll,
        regs.m7_v_scroll,
    ]
}

/// Whether the entry is of the first lines, shows the plane and has it elsewhere than `settled`.
fn is_late(entry: &LineEntry, settled: &LineRegs) -> bool {
    entry.scanline <= LATE && entry.regs.bg_mode == 7 && place(&entry.regs) != place(settled)
}

/// `log` with the plane of its first lines where the lines under them have it; `None` when no line is late.
pub(crate) fn settled(log: &FrameLog) -> Option<FrameLog> {
    let steady = LATE + 1..=LATE + STEADY;
    let mut under = log.entries.iter().filter(|entry| steady.contains(&entry.scanline));
    let settled = under.next()?.regs;
    let one_place = settled.bg_mode == 7
        && under.all(|entry| entry.regs.bg_mode == 7 && place(&entry.regs) == place(&settled));
    if !one_place || !log.entries.iter().any(|entry| is_late(entry, &settled)) {
        return None;
    }
    let mut log = log.clone();
    for entry in log.entries.iter_mut().filter(|entry| is_late(entry, &settled)) {
        let regs = &mut entry.regs;
        regs.m7_a = settled.m7_a;
        regs.m7_b = settled.m7_b;
        regs.m7_c = settled.m7_c;
        regs.m7_d = settled.m7_d;
        regs.m7_center_x = settled.m7_center_x;
        regs.m7_center_y = settled.m7_center_y;
        regs.m7_h_scroll = settled.m7_h_scroll;
        regs.m7_v_scroll = settled.m7_v_scroll;
    }
    Some(log)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssd_oracle::SpriteLine;

    /// A frame of 224 lines of a plane, each line's registers changed by `change`.
    fn log(change: impl Fn(u16, &mut LineRegs)) -> FrameLog {
        let entries = (1..=224)
            .map(|scanline| {
                let mut regs = LineRegs {
                    brightness: 15,
                    bg_mode: 7,
                    main_bg: [true, false, false, false],
                    m7_a: 240,
                    m7_d: 240,
                    m7_h_scroll: 4,
                    ..LineRegs::default()
                };
                change(scanline, &mut regs);
                LineEntry { scanline, from_pixel: 0, regs, sprites: SpriteLine::default() }
            })
            .collect();
        FrameLog {
            complete: true,
            height: 224,
            h_hi_res: false,
            v_hi_res: false,
            entries,
            cgram_start: vec![0; 256],
            cgram_writes: Vec::new(),
            vram: vec![0; 32768],
            vram_writes: Vec::new(),
            oam_low: vec![0; 512],
            oam_high: vec![0; 32],
            oam_writes: Vec::new(),
        }
    }

    #[test]
    fn the_late_lines_of_a_flight_take_the_place_the_plane_settles_in() {
        let on_time = log(|_, _| ());
        assert!(settled(&on_time).is_none(), "a frame on time is left as it is");
        // Line 1 has the scroll of the text window and the old matrix, line 2 the old matrix
        let late = log(|line, regs| {
            if line == 1 {
                (regs.m7_h_scroll, regs.m7_v_scroll) = (65_489, 112);
            }
            if line <= 2 {
                (regs.m7_a, regs.m7_d) = (241, 241);
            }
        });
        assert_eq!(settled(&late).expect("late").entries, on_time.entries);
    }

    #[test]
    fn a_plane_in_perspective_and_another_mode_keep_their_first_lines() {
        // Each line its own matrix, as a flight over the world map
        assert!(settled(&log(|line, regs| regs.m7_a = 1000 - line)).is_none());
        // A picture over the plane, and a plane under a picture of another mode
        assert!(settled(&log(|line, regs| regs.bg_mode = if line < 20 { 7 } else { 1 })).is_none());
        let mixed = log(|line, regs| {
            if line <= 2 {
                (regs.bg_mode, regs.m7_h_scroll) = (1, 99);
            }
        });
        assert!(settled(&mixed).is_none());
    }
}
