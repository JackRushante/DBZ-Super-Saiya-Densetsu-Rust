//! The scene stills of the Enhanced picture (`docs/mods/art.md`, "Scene stills"): while a pack's scene shows one
//! ([`ssd_mod::still`], whose state is in the work RAM the frame's [`Conditions`](crate::Conditions) are read from), the
//! picture is the still over the whole view, with the game's windows over it.
//!
//! The still covers the view (it is scaled until it fills it, zoomed in by an eighth more along a pan's way, so that
//! the view has somewhere to go) and what BG1 and BG3 show stays over it: the message windows, their text and the
//! corner faces. A dialogue's portrait is made of objects, so its sprites stay over it too (see [`portrait_sprites`]).
//! The screen's brightness dims it as it dims the game. A still whose picture cannot be drawn is black.

use crate::binding::Binder;
use crate::pack::Index;
use crate::{HdFrame, Renderer, Source, WIDTH};
use rayon::prelude::*;
use ssd_mod::still::{FADE_FRAMES, PAN_FRAMES, Pan, State};
use ssd_oracle::FrameLog;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

/// The decoded pictures kept: the one on screen and the one before it.
const KEPT: usize = 2;

/// A decoded picture, RGBA.
struct Pixels {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

/// The pictures of the stills of a run, by their ids: each file is read when a frame first shows it.
#[derive(Default)]
pub struct Stills {
    files: BTreeMap<u8, PathBuf>,
    /// The last pictures read; `None` for a file that cannot be read.
    read: Mutex<Vec<(u8, Option<Arc<Pixels>>)>>,
}

impl std::fmt::Debug for Stills {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Stills").field("files", &self.files).finish_non_exhaustive()
    }
}

impl Stills {
    /// The stills of the pictures `files` (id and file; of two with one id, the later).
    #[must_use]
    pub fn new(files: impl IntoIterator<Item = (u8, PathBuf)>) -> Self {
        Self { files: files.into_iter().collect(), read: Mutex::default() }
    }

    fn picture(&self, id: u8) -> Option<Arc<Pixels>> {
        let mut read = self.read.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, picture)) = read.iter().find(|(held, _)| *held == id) {
            return picture.clone();
        }
        let picture = self.files.get(&id).and_then(|file| {
            let decoded = std::fs::read(file)
                .map_err(|e| e.to_string())
                .and_then(|bytes| crate::png::read_rgba(&bytes));
            match decoded {
                Ok((width, height, rgba)) if width > 0 && height > 0 => {
                    Some(Arc::new(Pixels { width: width as usize, height: height as usize, rgba }))
                }
                Ok(_) => None,
                Err(error) => {
                    log::warn!("the still {}: {error}", file.display());
                    None
                }
            }
        });
        if read.len() == KEPT {
            read.remove(0);
        }
        read.push((id, picture.clone()));
        picture
    }
}

/// Where the view is on a picture: the picture's scale to the frame's pixels, and the frame's left top corner on the
/// scaled picture.
#[derive(Debug, Clone, Copy, PartialEq)]
struct View {
    scale: f64,
    left: f64,
    top: f64,
}

/// The view of a frame of `screen` pixels on a picture of `picture` pixels, `age` frames into `pan`.
fn view(pan: Pan, age: u16, picture: (usize, usize), screen: (usize, usize)) -> View {
    // Along its way, a pan has at least an eighth of the screen to go.
    let room = |along: bool, side: usize| side as f64 * if along { 1.125 } else { 1.0 };
    let wide = room(matches!(pan, Pan::Left | Pan::Right), screen.0);
    let high = room(matches!(pan, Pan::Up | Pan::Down), screen.1);
    let scale = (wide / picture.0 as f64).max(high / picture.1 as f64);
    let spare_x = (picture.0 as f64 * scale - screen.0 as f64).max(0.0);
    let spare_y = (picture.1 as f64 * scale - screen.1 as f64).max(0.0);
    let way = f64::from(age.min(PAN_FRAMES)) / f64::from(PAN_FRAMES);
    let (x, y) = match pan {
        Pan::None => (0.5, 0.5),
        Pan::Right => (way, 0.5),
        Pan::Left => (1.0 - way, 0.5),
        Pan::Down => (0.5, way),
        Pan::Up => (0.5, 1.0 - way),
        Pan::Top => (0.5, 0.0),
    };
    View { scale, left: spare_x * x, top: spare_y * y }
}

/// The colour of the picture at (`x`, `y`) of its pixels, between the four around it.
fn sample(picture: &Pixels, x: f64, y: f64) -> [f64; 3] {
    let x = x.clamp(0.0, (picture.width - 1) as f64);
    let y = y.clamp(0.0, (picture.height - 1) as f64);
    let (left, top) = (x as usize, y as usize);
    let (right, bottom) = ((left + 1).min(picture.width - 1), (top + 1).min(picture.height - 1));
    let (along, down) = (x - left as f64, y - top as f64);
    std::array::from_fn(|channel| {
        let value =
            |x: usize, y: usize| f64::from(picture.rgba[(y * picture.width + x) * 4 + channel]);
        let upper = value(left, top) * (1.0 - along) + value(right, top) * along;
        let lower = value(left, bottom) * (1.0 - along) + value(right, bottom) * along;
        upper * (1.0 - down) + lower * down
    })
}

/// The OAM entries (a bit each) of a dialogue's portrait: 16 x 16 objects of the characters `$E0`, `$E2`, `$E4` and
/// `$E6` of the first name table, in object palette 1 and priority 3 (`docs/re/data/text-messages.md`).
fn portrait_sprites(log: &FrameLog) -> u128 {
    let entries = log.oam_low.as_chunks::<4>().0.iter().take(128).enumerate();
    entries.fold(0, |found, (index, &[_, _, tile, attributes])| {
        let large =
            log.oam_high.get(index / 4).is_some_and(|high| high >> (index % 4 * 2) & 2 != 0);
        // The flips aside: priority 3, palette 1, name table 0.
        let portrait =
            large && matches!(tile, 0xE0 | 0xE2 | 0xE4 | 0xE6) && attributes & 0x3F == 0x32;
        found | u128::from(portrait) << index
    })
}

/// Where the game's windows show on the 256 pixels of each line: the frame drawn again with BG1, BG3 and the
/// portrait's objects alone (a Mode 7 plane is no window), and on the battle's screen of the actions its lower lines. `None` when the frame cannot be drawn so.
fn windows(log: &FrameLog) -> Option<Vec<bool>> {
    let mut alone = log.clone();
    for entry in &mut alone.entries {
        let regs = &mut entry.regs;
        regs.main_bg[0] &= regs.bg_mode != 7;
        regs.main_bg[1] = false;
        regs.main_bg[3] = false;
    }
    let none = Index::new(Vec::new());
    let mut renderer = Renderer::new();
    renderer.hidden_objects = !portrait_sprites(log);
    let frame = renderer.render_bound(&alone, &mut Binder::new(&none)).ok()?;
    let mut kept: Vec<bool> =
        frame.sources.iter().map(|source| *source != Source::Backdrop).collect();
    // The battle's screen of the actions (Mode 0) draws the fight with BG3 and BG4 on its upper lines and the window
    // of its messages, the faces at its corners, with BG1 and the objects on the lower ones: the still covers the
    // fight's lines whole and leaves the window's lines as they are.
    let mut seen = vec![false; usize::from(log.height)];
    for entry in &log.entries {
        let line = usize::from(entry.scanline).checked_sub(1);
        let Some(line) = line.filter(|&line| line < seen.len() && !seen[line]) else { continue };
        seen[line] = true;
        let regs = &entry.regs;
        if regs.bg_mode == 0 {
            let window = regs.main_bg[0] && !regs.main_bg[2] && !regs.main_bg[3];
            if let Some(row) = kept.get_mut(line * WIDTH..(line + 1) * WIDTH) {
                row.fill(window);
            }
        }
    }
    Some(kept)
}

/// The screen's brightness on each line of `log`, 0 (dark or forced blanking) to 15.
fn brightness(log: &FrameLog) -> Vec<u8> {
    let mut lines = vec![None; usize::from(log.height)];
    for entry in &log.entries {
        let line = usize::from(entry.scanline).checked_sub(1);
        if let Some(slot @ None) = line.and_then(|line| lines.get_mut(line)) {
            let regs = &entry.regs;
            *slot = Some(if regs.forced_blanking { 0 } else { regs.brightness.min(15) });
        }
    }
    lines.into_iter().map(|line| line.unwrap_or(0)).collect()
}

/// Draws the still of `state` over the picture `hd` of the frame of `log`, whose 256-pixel windows layers start at
/// the game pixel `window_x` of the view.
pub(crate) fn draw(
    hd: &mut HdFrame,
    log: &FrameLog,
    state: State,
    stills: Option<&Stills>,
    window_x: i32,
) {
    let level = u32::from(state.level.min(FADE_FRAMES));
    if level == 0 {
        return;
    }
    let Some(windows) = windows(log) else { return };
    let picture = stills.and_then(|stills| stills.picture(state.id));
    let (width, height, scale) = (hd.width as usize, hd.height as usize, hd.scale as usize);
    let view = picture.as_ref().map(|picture| {
        view(state.pan, state.age, (picture.width, picture.height), (width, height))
    });
    let lights = brightness(log);
    let full = u32::from(FADE_FRAMES);
    hd.rgba.par_chunks_mut(width * 4).enumerate().for_each(|(y, row)| {
        let line = y / scale;
        let light = f64::from(lights.get(line).copied().unwrap_or(0)) / 15.0;
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let column = (x / scale) as i32 - window_x;
            let window = usize::try_from(column).ok().filter(|&column| column < WIDTH);
            if window.is_some_and(|column| windows.get(line * WIDTH + column) == Some(&true)) {
                continue;
            }
            let still = picture.as_deref().zip(view).map_or([0.0; 3], |(picture, view)| {
                // The centre of the frame's pixel, on the picture.
                let from_x = (view.left + x as f64 + 0.5) / view.scale - 0.5;
                let from_y = (view.top + y as f64 + 0.5) / view.scale - 0.5;
                sample(picture, from_x, from_y)
            });
            for (channel, value) in pixel.iter_mut().take(3).enumerate() {
                let over = (still[channel] * light).round() as u32;
                *value =
                    ((over * level + u32::from(*value) * (full - level) + full / 2) / full) as u8;
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{HudPlacement, Rom, WideOptions, WideRenderer};
    use crate::{Conditions, HdOptions, Look, Renderer, WIDTH};
    use ssd_mod::still::{FADE_FRAMES, PAN_FRAMES, Pan, STATE, State};
    use ssd_oracle::{LineEntry, LineRegs, SpriteLine};
    use std::sync::Arc;

    const MAP: [u8; 3] = [0, 255, 0];
    const WINDOW: [u8; 3] = [0, 0, 255];
    const PICTURE: [u8; 3] = [200, 100, 40];

    /// A field-like frame of 224 lines: BG2 (the map) covers the screen in green, and BG3 (the windows) has a blue box
    /// on its tile row 20.
    fn log(brightness: u8) -> FrameLog {
        let regs = LineRegs {
            brightness,
            bg_mode: 1,
            mode_1_bg3_priority: true,
            bg_map_base: [0, 0x0400, 0x0800, 0],
            bg_char_base: [0, 0x1000, 0x2000, 0],
            main_bg: [false, true, true, false],
            ..LineRegs::default()
        };
        let entries = (1..=224)
            .map(|scanline| LineEntry {
                scanline,
                from_pixel: 0,
                regs,
                sprites: SpriteLine::default(),
            })
            .collect();
        let mut vram = vec![0_u16; 32768];
        vram[0x0400..0x0800].fill(1);
        for row in 0..8 {
            vram[0x1010 + row] = 0xFF00; // 4 bits: colour 2
            vram[0x2008 + row] = 0x00FF; // 2 bits: colour 1
        }
        // Priority 1: with the field's BG3 priority, the windows are in front of everything.
        vram[0x0800 + 20 * 32..0x0800 + 21 * 32].fill(0x2001);
        let mut cgram = vec![0; 256];
        cgram[1] = 0x7C00;
        cgram[2] = 0x03E0;
        FrameLog {
            complete: true,
            height: 224,
            h_hi_res: false,
            v_hi_res: false,
            entries,
            cgram_start: cgram,
            cgram_writes: Vec::new(),
            vram,
            vram_writes: Vec::new(),
            oam_low: vec![0; 512],
            oam_high: vec![0; 32],
            oam_writes: Vec::new(),
        }
    }

    /// The conditions of a work RAM with `state` on it.
    fn conditions(state: Option<State>) -> Conditions {
        let mut wram = vec![0; 0x2_0000];
        if let Some(state) = state {
            let at = (STATE - 0x7E_0000) as usize;
            wram[at..at + 10].copy_from_slice(&state.to_bytes());
        }
        Conditions::of_work_ram(&wram)
    }

    fn full(id: u8) -> State {
        State { id, pan: Pan::None, leaving: false, level: FADE_FRAMES, age: 0 }
    }

    /// The stills of a folder with one picture of a flat colour, still 1.
    fn stills(dir: &std::path::Path) -> Arc<Stills> {
        let file = dir.join("still.png");
        let pixels = [PICTURE[0], PICTURE[1], PICTURE[2], 255].repeat(64 * 48);
        crate::png::write_rgba(&file, 64, 48, &pixels).unwrap();
        Arc::new(Stills::new([(1, file)]))
    }

    const OPTIONS: HdOptions = HdOptions { scale: 2, look: Look::Pixel };

    fn drawn(stills: Option<&Arc<Stills>>, state: Option<State>, brightness: u8) -> HdFrame {
        let mut renderer = Renderer::new();
        renderer.set_stills(stills.map(Arc::clone));
        renderer.set_conditions(conditions(state));
        renderer.render_hd(&log(brightness), OPTIONS).unwrap()
    }

    /// The colour of the picture at the game pixel (`x`, `y`).
    fn at(picture: &HdFrame, x: usize, y: usize) -> [u8; 3] {
        let from = (y * 2 * picture.width as usize + x * 2) * 4;
        [picture.rgba[from], picture.rgba[from + 1], picture.rgba[from + 2]]
    }

    /// A game row the window covers, and one of the map.
    const WINDOW_ROW: usize = 162;
    const MAP_ROW: usize = 40;

    const PORTRAIT: [u8; 3] = [255, 0, 0];

    /// [`log`] with objects: the four 16 x 16 sprites of a dialogue's portrait at (32, 159), and a
    /// figure of the map at (120, 40) with the same characters in another palette and priority.
    fn log_with_a_portrait() -> FrameLog {
        let mut log = log(15);
        for entry in &mut log.entries {
            entry.regs.main_obj = true;
            entry.sprites = SpriteLine {
                rebuilt: true,
                eval_line: entry.scanline - 1,
                ..SpriteLine::default()
            };
        }
        // Every row of the characters $E0 to $FF: colour 1.
        for tile in 0xE0..0x100 {
            log.vram[tile * 16..tile * 16 + 8].fill(0x00FF);
        }
        log.cgram_start[0x91] = 0x001F;
        log.cgram_start[0xC1] = 0x001F;
        log.oam_low = [0, 240, 0, 0].repeat(128);
        let sprites = [
            [48, 175, 0xE6, 0x32],
            [32, 175, 0xE4, 0x32],
            [48, 159, 0xE2, 0x32],
            [32, 159, 0xE0, 0x32],
            [120, 40, 0xE0, 0x28],
        ];
        for (index, sprite) in sprites.iter().enumerate() {
            log.oam_low[index * 4..index * 4 + 4].copy_from_slice(sprite);
        }
        // Large: 16 x 16.
        log.oam_high[0] = 0b1010_1010;
        log.oam_high[1] = 0b0000_0010;
        log
    }

    #[test]
    fn a_dialogue_s_portrait_is_drawn_over_the_still_and_the_map_s_figures_under_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut renderer = Renderer::new();
        renderer.set_stills(Some(stills(dir.path())));
        let log = log_with_a_portrait();
        let plain = renderer.render_hd(&log, OPTIONS).unwrap();
        for (x, y) in [(33, 170), (62, 188), (124, 44)] {
            assert_eq!(at(&plain, x, y), PORTRAIT, "the sprite at {x}, {y}");
        }
        renderer.set_conditions(conditions(Some(full(1))));
        let shown = renderer.render_hd(&log, OPTIONS).unwrap();
        for (x, y) in [(33, 170), (62, 188), (33, 188), (62, 170)] {
            assert_eq!(at(&shown, x, y), PORTRAIT, "the portrait at {x}, {y}");
        }
        assert_eq!(at(&shown, 124, 44), PICTURE, "the figure is under the still");
        assert_eq!(at(&shown, 70, 175), PICTURE, "beside the portrait");
    }

    #[test]
    fn the_conditions_read_the_still_of_the_work_ram() {
        assert_eq!(conditions(None).still(), None);
        let state = State { id: 9, pan: Pan::Up, leaving: true, level: 3, age: 700 };
        assert_eq!(conditions(Some(state)).still(), Some(state));
    }

    #[test]
    fn a_still_covers_the_map_and_the_text_window_is_drawn_over_it() {
        let dir = tempfile::tempdir().unwrap();
        let stills = stills(dir.path());
        let plain = drawn(Some(&stills), None, 15);
        assert_eq!((at(&plain, 10, MAP_ROW), at(&plain, 10, WINDOW_ROW)), (MAP, WINDOW));
        let shown = drawn(Some(&stills), Some(full(1)), 15);
        for x in [0, 10, 255] {
            assert_eq!(at(&shown, x, MAP_ROW), PICTURE, "x {x}");
            assert_eq!(at(&shown, x, WINDOW_ROW), WINDOW, "x {x}");
        }
        assert_eq!(drawn(Some(&stills), None, 15), plain, "and goes");
    }

    #[test]
    fn in_a_battle_the_still_covers_the_fight_and_leaves_the_window_of_the_messages() {
        let dir = tempfile::tempdir().unwrap();
        let stills = stills(dir.path());
        let mut battle = log(15);
        for entry in &mut battle.entries {
            entry.regs.bg_mode = 0;
            entry.regs.main_bg = if entry.scanline > 168 {
                [true, false, false, false]
            } else {
                [false, false, true, true]
            };
        }
        let drawn = |state| {
            let mut renderer = Renderer::new();
            renderer.set_stills(Some(Arc::clone(&stills)));
            renderer.set_conditions(conditions(state));
            renderer.render_hd(&battle, OPTIONS).unwrap()
        };
        let (plain, shown) = (drawn(None), drawn(Some(full(1))));
        for x in [0, 10, 255] {
            assert_eq!(at(&shown, x, 40), PICTURE, "the fight, x {x}");
            assert_eq!(at(&shown, x, 167), PICTURE, "its last line, x {x}");
            assert_eq!(at(&shown, x, 168), at(&plain, x, 168), "the window's first line, x {x}");
            assert_eq!(at(&shown, x, 200), at(&plain, x, 200), "the window, x {x}");
        }
    }

    #[test]
    fn without_a_still_on_screen_the_picture_is_the_same_with_and_without_stills() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(drawn(Some(&stills(dir.path())), None, 15), drawn(None, None, 15));
    }

    #[test]
    fn a_still_fades_over_the_field_and_the_screen_s_fade_dims_it() {
        let dir = tempfile::tempdir().unwrap();
        let stills = stills(dir.path());
        let half = State { level: FADE_FRAMES / 2, ..full(1) };
        let picture = drawn(Some(&stills), Some(half), 15);
        let mixed =
            std::array::from_fn(|c| (u32::from(PICTURE[c]) + u32::from(MAP[c])).div_ceil(2) as u8);
        assert_eq!(at(&picture, 10, MAP_ROW), mixed);
        assert_eq!(at(&picture, 10, WINDOW_ROW), WINDOW);
        let none = State { level: 0, ..full(1) };
        assert_eq!(at(&drawn(Some(&stills), Some(none), 15), 10, MAP_ROW), MAP);
        // Brightness 5 of 15: a third of the still's colours.
        let dim = at(&drawn(Some(&stills), Some(full(1)), 5), 10, MAP_ROW);
        assert_eq!(dim, [67, 33, 13]);
    }

    #[test]
    fn without_a_picture_the_screen_is_black_under_the_text() {
        let dir = tempfile::tempdir().unwrap();
        let unknown = drawn(Some(&stills(dir.path())), Some(full(2)), 15);
        let missing = Arc::new(Stills::new([(1, dir.path().join("gone.png"))]));
        for picture in
            [unknown, drawn(Some(&missing), Some(full(1)), 15), drawn(None, Some(full(1)), 15)]
        {
            assert_eq!(at(&picture, 10, MAP_ROW), [0, 0, 0]);
            assert_eq!(at(&picture, 10, WINDOW_ROW), WINDOW);
        }
    }

    #[test]
    fn the_wide_view_is_covered_from_side_to_side() {
        let dir = tempfile::tempdir().unwrap();
        let rom = vec![0; 0x10_0000];
        let options = WideOptions { width: 372, hud: HudPlacement::Window };
        let mut renderer = WideRenderer::new();
        renderer.set_stills(Some(stills(dir.path())));
        renderer.set_conditions(conditions(Some(full(1))));
        let wide = renderer.render_hd(Rom(&rom), 0x07, None, &log(15), options, OPTIONS).unwrap();
        assert!(!wide.bordered, "Fill must keep the sides of a pack's full-width still");
        let left = wide.logical.x as usize;
        assert!(left > 0);
        for x in [0, left, left + WIDTH - 1, 371] {
            assert_eq!(at(&wide.picture, x, MAP_ROW), PICTURE, "x {x}");
        }
        assert_eq!(at(&wide.picture, left + 10, WINDOW_ROW), WINDOW);
        assert_eq!(at(&wide.picture, left - 1, WINDOW_ROW), PICTURE, "no window beside the screen");
    }

    #[test]
    fn the_view_covers_the_screen_and_pans_from_side_to_side_over_its_frames() {
        // A picture of the screen's shape: a pan zooms in by an eighth along its way.
        let (picture, screen) = ((1024, 896), (1024, 896));
        let still = view(Pan::None, 0, picture, screen);
        assert_eq!((still.scale, still.left, still.top), (1.0, 0.0, 0.0));
        let spare = 128.0;
        for (pan, from, to) in [
            (Pan::Right, (0.0, 56.0), (spare, 56.0)),
            (Pan::Left, (spare, 56.0), (0.0, 56.0)),
            (Pan::Down, (64.0, 0.0), (64.0, 112.0)),
            (Pan::Up, (64.0, 112.0), (64.0, 0.0)),
        ] {
            for (age, expected) in [(0, from), (PAN_FRAMES, to)] {
                let view = view(pan, age, picture, screen);
                assert_eq!(view.scale, 1.125, "{pan:?}");
                assert_eq!((view.left, view.top), expected, "{pan:?} at {age}");
            }
        }
        // `top` rests on the picture's top from the first frame to the last, zoomed no more than to cover the screen.
        for age in [0, PAN_FRAMES] {
            let top = view(Pan::Top, age, (1024, 896), (1488, 896));
            assert_eq!((top.scale, top.left, top.top), (1488.0 / 1024.0, 0.0, 0.0), "{age}");
        }
        // A picture wider than the pan needs is not zoomed: the pan crosses all of it.
        let wide = view(Pan::Right, PAN_FRAMES, (1792, 896), screen);
        assert_eq!((wide.scale, wide.left, wide.top), (1.0, 768.0, 0.0));
        let half = view(Pan::Right, PAN_FRAMES / 2, (1792, 896), screen);
        assert_eq!(half.left, 384.0);
    }
}
