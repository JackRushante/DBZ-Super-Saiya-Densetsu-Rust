//! The Remastered picture's own step down on a device that cannot draw it at full speed (Android): while the player has
//! not chosen a scale (no `video.scale` in the settings, no `--hd-scale`), the window's frames at the game's own speed
//! are watched, and when the picture keeps making them late the scale goes down to [`FLOOR`], once: the step is stored
//! as the Video page's choice and a notice says so, so the next sessions start at it, watch nothing, and the player finds
//! the scale in Options > Video. A device that holds its frames keeps the default 4x; a scale the player chooses is
//! never changed.
//!
//! A window frame is late when its frames took longer than their refreshes and the wait for the HD picture was a good
//! part of it (so a slow emulation, which a smaller picture would not help, does not count). The frames are judged in
//! windows of [`WINDOW`]; a window is bad when more than one frame in [`LATE_PER`] was late, and two bad windows among
//! three in a row step the scale down. A pause, a fast-forward or a menu that draws nothing new is not counted.

use std::time::Duration;

/// The window frames of one verdict: five seconds at 60 Hz.
pub const WINDOW: u32 = 300;
/// A window is bad when more than one frame in this many was late (5 percent: a 60 Hz screen showing 57 frames a second).
pub const LATE_PER: u32 = 20;
/// The scale the picture steps down to.
pub const FLOOR: u32 = 2;

/// The watch of one session.
#[derive(Debug, Clone, Default)]
pub struct AutoScale {
    /// Window frames counted in the current window, and how many of them were late.
    counted: u32,
    late: u32,
    /// The verdicts of the last windows, the newest in bit 0 (1: bad).
    verdicts: u8,
    /// The step down has been made: nothing more is watched.
    done: bool,
}

/// One window frame as the watch sees it.
#[derive(Debug, Clone, Copy)]
pub struct WindowFrame {
    /// The game ran at its own speed (speed 1, not paused, not fast-forwarded).
    pub real_time: bool,
    /// The emulated frames the window frame ran.
    pub frames: u32,
    /// What those frames cost, the wait for the picture included, and the part that was the wait.
    pub cost: Duration,
    pub picture: Duration,
    /// One frame of the game at speed 1.
    pub frame_time: Duration,
}

impl WindowFrame {
    /// Whether the frame was late because of the picture.
    #[must_use]
    pub fn late(&self) -> bool {
        self.cost > self.frame_time * self.frames && self.picture * 2 > self.frame_time
    }
}

impl AutoScale {
    /// Notes a window frame drawn at `scale`; `Some(FLOOR)` once, when the picture has to step down.
    pub fn note(&mut self, scale: u32, frame: WindowFrame) -> Option<u32> {
        if self.done || scale <= FLOOR || !frame.real_time || frame.frames == 0 {
            return None;
        }
        self.counted += 1;
        self.late += u32::from(frame.late());
        if self.counted < WINDOW {
            return None;
        }
        let bad = self.late * LATE_PER > self.counted;
        self.verdicts = (self.verdicts << 1 | u8::from(bad)) & 0b111;
        (self.counted, self.late) = (0, 0);
        if self.verdicts.count_ones() >= 2 {
            self.done = true;
            return Some(FLOOR);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRAME: Duration = Duration::from_micros(16_667);

    fn frame(cost_ms: f64, picture_ms: f64) -> WindowFrame {
        WindowFrame {
            real_time: true,
            frames: 1,
            cost: Duration::from_secs_f64(cost_ms / 1000.0),
            picture: Duration::from_secs_f64(picture_ms / 1000.0),
            frame_time: FRAME,
        }
    }

    /// Feeds `windows` windows in which one frame in `every` is late (`every` 0: none), and returns the first step down.
    fn run(watch: &mut AutoScale, windows: u32, every: u32) -> Option<(u32, u32)> {
        for n in 0..windows * WINDOW {
            let late = every != 0 && n % every == 0;
            let frame = if late { frame(19.0, 15.0) } else { frame(9.0, 2.0) };
            if let Some(scale) = watch.note(4, frame) {
                return Some((n, scale));
            }
        }
        None
    }

    #[test]
    fn a_device_that_holds_its_frames_keeps_its_scale() {
        let mut watch = AutoScale::default();
        assert_eq!(run(&mut watch, 20, 0), None);
        assert_eq!(run(&mut watch, 20, 40), None, "2.5 percent late is fine");
        assert!(!watch.done);
    }

    #[test]
    fn a_device_that_drops_a_tenth_of_its_frames_steps_down_after_two_bad_windows() {
        let mut watch = AutoScale::default();
        assert_eq!(run(&mut watch, 5, 10), Some((2 * WINDOW - 1, FLOOR)));
        assert!(watch.done);
        assert_eq!(run(&mut watch, 5, 10), None, "once only");
    }

    #[test]
    fn two_bad_windows_among_three_are_enough_but_one_is_not() {
        let mut watch = AutoScale::default();
        assert_eq!(run(&mut watch, 1, 10), None);
        assert_eq!(run(&mut watch, 1, 0), None);
        assert!(run(&mut watch, 1, 10).is_some());
        let mut watch = AutoScale::default();
        for _ in 0..5 {
            assert_eq!(run(&mut watch, 1, 10), None);
            assert_eq!(run(&mut watch, 2, 0), None);
        }
    }

    #[test]
    fn a_slow_emulation_a_pause_a_fast_forward_and_a_small_scale_do_not_count() {
        let mut watch = AutoScale::default();
        for n in 0..10 * WINDOW {
            // Late, but the picture was ready: the emulation was slow
            assert_eq!(watch.note(4, frame(19.0, 1.0)), None, "{n}");
            let paused = WindowFrame { frames: 0, ..frame(19.0, 15.0) };
            let fast = WindowFrame { real_time: false, ..frame(19.0, 15.0) };
            assert_eq!(watch.note(4, paused), None);
            assert_eq!(watch.note(4, fast), None);
            assert_eq!(watch.note(FLOOR, frame(19.0, 15.0)), None);
        }
        assert!(!watch.done);
    }

    #[test]
    fn a_catch_up_of_two_frames_has_two_refreshes() {
        let two = WindowFrame { frames: 2, ..frame(30.0, 12.0) };
        assert!(!two.late());
        assert!(frame(17.0, 9.0).late());
        assert!(!frame(16.0, 9.0).late());
    }
}
