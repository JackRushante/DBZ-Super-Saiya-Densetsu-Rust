//! The last pass over the picture the window shows: the 4:3 crop, the scanlines and the CRT filter of the Video
//! page. It works on the RGBA pixels of the game view before they are uploaded, never on the machine's or the
//! HD renderer's own picture, so with everything off the picture is the very one the renderer made (no copy).

use crate::canvas::GameView;
use rayon::prelude::*;

/// The scanlines and the CRT filter: 0 is off, 1 is Light (Soft), 2 is Strong (Full).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Filters {
    pub scanlines: u8,
    pub crt: u8,
}

impl Filters {
    /// Whether the pass changes nothing.
    #[must_use]
    pub const fn is_off(self) -> bool {
        self.scanlines == 0 && self.crt == 0
    }
}

/// What the pass does: crop to the original window (the 4:3 picture) and filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Shape {
    pub crop: bool,
    pub filters: Filters,
}

impl Shape {
    /// Whether the pass leaves the view as it is.
    #[must_use]
    pub const fn is_identity(self) -> bool {
        !self.crop && self.filters.is_off()
    }
}

/// The depth of the scanlines, in 256ths of the brightness the darkest row of a line loses.
const SCANLINE_DEPTH: [u32; 3] = [0, 64, 128];
/// The depth of the vignette (the corners' loss, in 256ths), the mask (the dim channels' loss) and the bleed
/// (the share of the neighbours mixed in, in 256ths) of the CRT filter.
const VIGNETTE: [u32; 3] = [0, 40, 84];
const MASK: [u32; 3] = [0, 20, 44];
const BLEED: [u32; 3] = [0, 48, 96];

/// What determines the pixels of a cropped or filtered HD picture.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Source {
    serial: u64,
    window: Option<[usize; 4]>,
    filters: Filters,
}

/// Keep the last result in the window's scratch buffer. Its serial differs from the
/// renderer's so the canvas never mistakes the shaped texture for the original one.
#[derive(Default)]
pub struct Buffer {
    pixels: Vec<u8>,
    source: Option<Source>,
    serial: Option<u64>,
}

/// Applies `shape` to `view`: the view itself when it is the identity, else a view of `buffer` holding the
/// cropped and filtered pixels.
pub fn shape<'a>(view: GameView<'a>, shape: Shape, buffer: &'a mut Buffer) -> GameView<'a> {
    if shape.is_identity() {
        return view;
    }
    let (width, height) = (view.width as usize, view.height as usize);
    let window = view
        .logical
        .filter(|_| shape.crop)
        .map(|[x, y, w, h]| [x as usize, y as usize, w as usize, h as usize])
        .filter(|&[x, y, w, h]| w > 0 && h > 0 && x + w <= width && y + h <= height);
    let (w, h) = window.map_or((width, height), |[_, _, w, h]| (w, h));
    let source = view.serial.map(|serial| Source { serial, window, filters: shape.filters });
    if source.is_none() || source != buffer.source {
        let pixels = &mut buffer.pixels;
        pixels.clear();
        if let Some([x, y, _, _]) = window {
            pixels.reserve(w * h * 4);
            for row in y..y + h {
                let from = (row * width + x) * 4;
                pixels.extend_from_slice(&view.rgba[from..from + w * 4]);
            }
        } else {
            pixels.extend_from_slice(view.rgba);
        }
        // How many pixels one line of the game is tall: the HD scale (1 for a Classic frame).
        apply(shape.filters, pixels, w, h, (h / 224).max(1));
        buffer.source = source;
        buffer.serial = source.map(|_| ssd_hd::world::next_serial());
    }
    GameView {
        rgba: &buffer.pixels,
        width: w as u32,
        height: h as u32,
        logical: None,
        serial: buffer.serial,
        ..view
    }
}

/// Filters `rgba` (`width` x `height` pixels, `scale` pixels per line of the game) in place. Off changes nothing.
pub fn apply(filters: Filters, rgba: &mut [u8], width: usize, height: usize, scale: usize) {
    if filters.is_off() || width == 0 || height == 0 || rgba.len() < width * height * 4 {
        return;
    }
    let plan = Plan::new(filters, width, height, scale);
    let rows = &mut rgba[..width * height * 4];
    // Scanlines alone use one brightness per row. Leave fully lit rows alone.
    if filters.crt == 0 {
        for (row, &lit) in rows.chunks_exact_mut(width * 4).zip(plan.line.iter().cycle()) {
            if lit < 256 {
                dim_row(row, lit);
            }
        }
        return;
    }
    // Share the HD renderer's workers instead of starting new threads for every picture.
    rows.par_chunks_exact_mut(width * 4).enumerate().for_each_init(
        || vec![[0_u8; 4]; width + 2 * plan.reach],
        |scratch, (y, row)| plan.crt_row(y, row, scratch),
    );
}

/// Multiply the three colour channels by `lit` in 256ths, leaving alpha alone.
/// The products fit in 16 bits, so red and blue can share one multiply without carrying.
fn dim_row(row: &mut [u8], lit: u32) {
    const RED_BLUE: u32 = 0x00ff_00ff;
    const GREEN: u32 = 0x0000_ff00;
    const ALPHA: u32 = 0xff00_0000;
    for pixel in row.as_chunks_mut::<4>().0 {
        let rgba = u32::from_le_bytes(*pixel);
        let dim = |mask| ((rgba & mask) * lit / 256) & mask;
        *pixel = (dim(RED_BLUE) | dim(GREEN) | (rgba & ALPHA)).to_le_bytes();
    }
}

/// The tables of one pass, worked out once for the picture's size.
struct Plan {
    height: usize,
    /// The brightness of each pixel row of a line of the game, in 256ths.
    line: Vec<u32>,
    /// The vignette's brightness at each column, in 256ths.
    across: Vec<u32>,
    mask: u32,
    bleed: u32,
    vignette: u32,
    /// The pixels a neighbour of the bleed is away.
    reach: usize,
}

impl Plan {
    fn new(filters: Filters, width: usize, height: usize, scale: usize) -> Self {
        let depth = SCANLINE_DEPTH[usize::from(filters.scanlines).min(2)];
        let line = (0..scale)
            .map(|i| {
                // The top row of a line is lit fully; the darkest row loses `depth`, growing as the square.
                let t = if scale > 1 { (i * i * 256) / ((scale - 1) * (scale - 1)) } else { 0 };
                256 - (depth * t as u32) / 256
            })
            .collect();
        let crt = usize::from(filters.crt).min(2);
        let vignette = VIGNETTE[crt];
        let across = if crt == 0 {
            Vec::new()
        } else {
            (0..width).map(|x| 256 - (vignette * edge(x, width)) / 256).collect()
        };
        Self {
            height,
            line,
            across,
            mask: MASK[crt],
            bleed: BLEED[crt],
            vignette,
            reach: (scale / 2).max(1),
        }
    }

    /// Filters pixel row `y` in place; `scratch` holds a copy of the unfiltered row.
    fn crt_row(&self, y: usize, row: &mut [u8], scratch: &mut [[u8; 4]]) {
        let lit = self.line[y % self.line.len()];
        let down = 256 - (self.vignette * edge(y, self.height)) / 256;
        let pixels = row.as_chunks_mut::<4>().0;
        // Repeat the end pixels so every pair of neighbours is at the same offsets.
        let (left, rest) = scratch.split_at_mut(self.reach);
        let (centre, right) = rest.split_at_mut(pixels.len());
        left.fill(pixels[0]);
        centre.copy_from_slice(pixels);
        right.fill(pixels[pixels.len() - 1]);

        // Columns share the same few brightness levels. For each, the mask dims two channels
        // and a boost makes up for the light it takes. Keep each rounding step in order.
        let boost = 256 + self.mask * 2 / 3;
        let mut brightness = [[0_u32; 2]; 256 + 1];
        let darkest = 256 - self.vignette as usize;
        for (across, [bright, dim]) in brightness.iter_mut().enumerate().skip(darkest) {
            let gain = lit * across as u32 / 256 * down / 256;
            *bright = gain * boost / 256;
            *dim = gain * (256 - self.mask) / 256 * boost / 256;
        }

        let neighbours = scratch.iter().zip(&scratch[2 * self.reach..]);
        let columns = pixels.iter_mut().zip(&self.across).zip(neighbours);
        for (x, ((pixel, &across), (left, right))) in columns.enumerate() {
            let [bright, dim] = brightness[across as usize];
            // Mix in a share of the neighbours before the mask.
            for c in 0..3 {
                let around = u32::from(left[c].midpoint(right[c]));
                let value = (u32::from(pixel[c]) * (256 - self.bleed) + around * self.bleed) / 256;
                let g = if x % 3 == c { bright } else { dim };
                pixel[c] = ((value * g) / 256).min(255) as u8;
            }
        }
    }
}

/// How far `i` of `n` is toward the edge, squared, from 0 (the middle) to 256 (the edge).
fn edge(i: usize, n: usize) -> u32 {
    if n < 2 {
        return 0;
    }
    let middle = (n - 1) as f32 / 2.0;
    let d = (i as f32 - middle).abs() / middle;
    (d * d * 256.0) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: usize, height: usize) -> Vec<u8> {
        (0..width * height * 4)
            .map(|i| if i % 4 == 3 { 255 } else { (i * 7 % 251) as u8 })
            .collect()
    }

    fn view(rgba: &[u8], width: u32, height: u32, logical: Option<[u32; 4]>) -> GameView<'_> {
        GameView {
            rgba,
            width,
            height,
            pixel_aspect: 1.0,
            fill: None,
            smooth: true,
            logical,
            serial: None,
        }
    }

    #[test]
    fn everything_off_is_the_identity_and_copies_nothing() {
        let rgba = picture(30, 12);
        let mut buffer = Buffer::default();
        let shown = shape(view(&rgba, 30, 12, Some([0, 0, 10, 12])), Shape::default(), &mut buffer);
        assert!(
            std::ptr::eq(shown.rgba.as_ptr(), rgba.as_ptr()),
            "the very pixels of the renderer"
        );
        assert_eq!(buffer.pixels.len(), 0);
        let mut copy = rgba.clone();
        apply(Filters::default(), &mut copy, 30, 12, 4);
        assert_eq!(copy, rgba);
    }

    #[test]
    fn a_repeated_picture_keeps_its_shaped_texture_until_the_pixels_change() {
        let mut buffer = Buffer::default();
        let rgba = picture(20, 6);
        let original = view(&rgba, 20, 6, Some([5, 1, 8, 4]));
        let named = original.with_serial(ssd_hd::world::next_serial());
        let crop = Shape { crop: true, filters: Filters::default() };
        let serial = shape(named, crop, &mut buffer).serial.unwrap();
        assert_ne!(Some(serial), named.serial);
        assert_eq!(shape(named, crop, &mut buffer).serial, Some(serial));
        let next = original.with_serial(ssd_hd::world::next_serial());
        let new_serial = shape(next, crop, &mut buffer).serial.unwrap();
        assert_ne!(new_serial, serial);
        let moved = GameView { logical: Some([4, 1, 8, 4]), ..next };
        let moved_serial = shape(moved, crop, &mut buffer).serial.unwrap();
        assert_ne!(moved_serial, new_serial);
        let scan = Shape { filters: Filters { scanlines: 1, crt: 0 }, ..crop };
        let filtered = shape(moved, scan, &mut buffer).serial.unwrap();
        assert_ne!(filtered, moved_serial);
        assert_eq!(shape(moved, scan, &mut buffer).serial, Some(filtered));
        assert_eq!(shape(original, crop, &mut buffer).serial, None);
        assert_ne!(shape(moved, scan, &mut buffer).serial, Some(filtered));
    }

    #[test]
    fn the_crop_keeps_the_original_window_and_nothing_else() {
        let (width, height) = (20, 6);
        let rgba = picture(width, height);
        let mut buffer = Buffer::default();
        let shape_4_3 = Shape { crop: true, filters: Filters::default() };
        let shown = shape(view(&rgba, 20, 6, Some([5, 1, 8, 4])), shape_4_3, &mut buffer);
        assert_eq!((shown.width, shown.height), (8, 4));
        for row in 0..4 {
            let from = ((row + 1) * width + 5) * 4;
            assert_eq!(&shown.rgba[row * 32..(row + 1) * 32], &rgba[from..from + 32]);
        }
        // No window to crop to (a Classic frame), or one that is not inside the picture: the whole picture.
        let mut other = Buffer::default();
        let whole = shape(view(&rgba, 20, 6, None), shape_4_3, &mut other);
        assert_eq!((whole.width, whole.height), (20, 6));
        let mut out = Buffer::default();
        let bad = shape(view(&rgba, 20, 6, Some([15, 0, 9, 6])), shape_4_3, &mut out);
        assert_eq!((bad.width, bad.height), (20, 6));
    }

    #[test]
    fn scanlines_leave_the_top_row_of_each_line_and_darken_the_rest_more_when_strong() {
        let (width, height, scale) = (6, 8, 4);
        let rgba = vec![200_u8; width * height * 4];
        let level = |strength: u8| {
            let mut copy = rgba.clone();
            apply(Filters { scanlines: strength, crt: 0 }, &mut copy, width, height, scale);
            (0..height).map(|y| copy[y * width * 4]).collect::<Vec<_>>()
        };
        let (light, strong) = (level(1), level(2));
        assert_eq!((light[0], light[4]), (200, 200), "the top row of each line is untouched");
        assert!(light[1] < 200 && light[2] < light[1] && light[3] < light[2], "{light:?}");
        assert_eq!(light[0..4], light[4..8], "the pattern repeats every line");
        assert!(strong[3] < light[3], "{strong:?} against {light:?}");
        let mut copy = rgba.clone();
        let bottom = (scale - 1) * width * 4;
        copy[bottom..bottom + 4].copy_from_slice(&[255, 1, 170, 200]);
        apply(Filters { scanlines: 2, crt: 0 }, &mut copy, width, height, scale);
        assert_eq!(&copy[bottom..bottom + 4], &[127, 0, 85, 200], "channels darken separately");
        assert!(copy.chunks(4).all(|p| p[3] == 200), "the alpha stays");
    }

    #[test]
    fn the_crt_filter_darkens_the_corners_more_than_the_middle_and_more_when_full() {
        let (width, height) = (60, 40);
        let rgba = vec![180_u8; width * height * 4];
        let at = |pixels: &[u8], x: usize, y: usize| pixels[(y * width + x) * 4 + 1];
        let mut soft = rgba.clone();
        apply(Filters { scanlines: 0, crt: 1 }, &mut soft, width, height, 1);
        let mut full = rgba.clone();
        apply(Filters { scanlines: 0, crt: 2 }, &mut full, width, height, 1);
        assert!(at(&soft, 0, 0) < at(&soft, 30, 20), "the edge is darker");
        assert!(at(&full, 0, 0) < at(&soft, 0, 0), "and darker when full");
        assert!(at(&full, 30, 20) > 100, "the middle stays lit");
        // The filter is deterministic: the same picture twice gives the same pixels.
        let mut again = rgba.clone();
        apply(Filters { scanlines: 0, crt: 2 }, &mut again, width, height, 1);
        assert_eq!(again, full);
    }

    #[test]
    fn a_picture_shorter_than_its_size_says_is_left_alone() {
        let mut rgba = vec![9_u8; 10];
        apply(Filters { scanlines: 2, crt: 2 }, &mut rgba, 8, 8, 2);
        assert_eq!(rgba, vec![9_u8; 10]);
    }
}
