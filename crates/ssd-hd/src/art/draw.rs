//! Drawing the art over the picture the look made: the pictures of portraits and faces, character
//! by character, and the poses of the battle, masked by what the original pixels showed.

use super::poses::{Pose, ROW_OF_CAPTURE};
use super::resample::Image;
use super::{ArtPixel, NO_PICTURE};
use crate::screen::Plan;
use crate::transfer::Colouring;
use crate::{Frame, NO_OBJECT};
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use std::sync::Arc;

/// How many pixels of the original a pose's art may grow past the silhouette it was made from.
pub(crate) const GROWTH: i32 = 3;

/// The 8-bit colour of a 15-bit one, as the art's palettes are made.
fn expand(value: u16) -> [u8; 3] {
    let channel = |shift: u16| ((u32::from(value >> shift) & 31) * 255 + 15) / 31;
    [channel(0) as u8, channel(5) as u8, channel(10) as u8]
}

/// What the forced blanking, the colour math and the brightness do to an 8-bit colour: the
/// PPU's own steps, taken on the art's finer channels.
pub(crate) fn shade(plan: Plan, brightness: u8, color: [u8; 3]) -> [u8; 3] {
    Shader::new(plan, brightness).apply(color)
}

/// [`shade`] for one game pixel: its plan and brightness taken apart once, for the many art pixels of its block.
#[derive(Clone, Copy)]
struct Shader {
    black: bool,
    /// The sub screen's colour, whether it is subtracted, and whether the result is halved.
    math: Option<([u16; 3], bool, bool)>,
    brightness: Option<u32>,
}

impl Shader {
    fn new(plan: Plan, brightness: u8) -> Self {
        Self {
            black: plan.force_black,
            math: plan
                .math
                .map(|math| (expand(math.sub).map(u16::from), math.subtract, math.divide)),
            brightness: (brightness < 15).then_some(u32::from(brightness)),
        }
    }

    #[inline(always)]
    fn apply(&self, color: [u8; 3]) -> [u8; 3] {
        let mut out = if self.black { [0; 3] } else { color };
        if let Some((other, subtract, divide)) = self.math {
            for channel in 0..3 {
                let (a, b) = (u16::from(out[channel]), other[channel]);
                let value = if subtract { a.saturating_sub(b) } else { (a + b).min(255) };
                out[channel] = (if divide { value >> 1 } else { value }) as u8;
            }
        }
        if let Some(brightness) = self.brightness {
            for value in &mut out {
                *value = ((u32::from(*value) * brightness * 2 + 15) / 30) as u8;
            }
        }
        out
    }
}

/// `art` over the picture pixel `base`, by the art's alpha.
fn blend(base: &mut [u8], color: [u8; 3], alpha: u8) {
    match alpha {
        0 => {}
        255 => base[..3].copy_from_slice(&color),
        alpha => {
            let (alpha, rest) = (u32::from(alpha), 255 - u32::from(alpha));
            for channel in 0..3 {
                base[channel] =
                    ((u32::from(color[channel]) * alpha + u32::from(base[channel]) * rest + 127)
                        / 255) as u8;
            }
        }
    }
}

/// Draws the pictures of the characters the frame shows: each 1x pixel with a picture is replaced
/// by the block of the picture's art it covers. `rgba` is the picture, `width` pixels wide at
/// `scale`; `pixels` has the frame's pixels, `frame_width` to a row. Returns the pixels drawn.
pub(crate) fn draw_pictures(
    rgba: &mut [u8],
    scale: usize,
    frame_width: usize,
    pixels: &[ArtPixel],
    images: &FxHashMap<(u32, u8), Arc<Image>>,
) -> u64 {
    draw_pictures_where(rgba, scale, frame_width, pixels, images, |_| true)
}

/// [`draw_pictures`] for the pixels `keep` accepts only.
pub(crate) fn draw_pictures_where(
    rgba: &mut [u8],
    scale: usize,
    frame_width: usize,
    pixels: &[ArtPixel],
    images: &FxHashMap<(u32, u8), Arc<Image>>,
    keep: impl Fn(&ArtPixel) -> bool + Sync,
) -> u64 {
    let row_bytes = frame_width * scale * 4;
    let lines = pixels.len() / frame_width.max(1);
    rgba.par_chunks_mut(row_bytes * scale)
        .enumerate()
        .with_min_len(crate::pool::band(lines))
        .map(|(line, block)| {
            let mut drawn = 0_u64;
            for (x, pixel) in pixels[line * frame_width..][..frame_width].iter().enumerate() {
                if pixel.picture == NO_PICTURE || !keep(pixel) {
                    continue;
                }
                let Some(image) = images.get(&(pixel.picture, pixel.row)) else { continue };
                let (cell_x, cell_y) = (usize::from(pixel.cell % 4), usize::from(pixel.cell / 4));
                let (col, row) = (usize::from(pixel.pos & 7), usize::from((pixel.pos >> 3) & 7));
                let (x_flip, y_flip) = (pixel.pos & 0x40 != 0, pixel.pos & 0x80 != 0);
                let plain = is_plain(pixel.plan, pixel.brightness);
                for sy in 0..scale {
                    let v = if y_flip { scale - 1 - sy } else { sy };
                    let first =
                        ((cell_y * 8 + row) * scale + v) * image.width + (cell_x * 8 + col) * scale;
                    // The row of the art the sub-row reads: one bounds check, not one for a pixel
                    let source = &image.rgba[first * 4..(first + scale) * 4];
                    let target = &mut block[sy * row_bytes + x * scale * 4..][..scale * 4];
                    for (sx, base) in target.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                        let u = if x_flip { scale - 1 - sx } else { sx };
                        let source = &source[u * 4..u * 4 + 4];
                        let color = [source[0], source[1], source[2]];
                        let color =
                            if plain { color } else { shade(pixel.plan, pixel.brightness, color) };
                        blend(base, color, source[3]);
                    }
                }
                drawn += 1;
            }
            drawn
        })
        .sum()
}

/// Whether [`shade`] leaves every colour as it is: no forced blanking, no colour math, full
/// brightness.
#[inline(always)]
fn is_plain(plan: Plan, brightness: u8) -> bool {
    !plan.force_black && plan.math.is_none() && brightness >= 15
}

/// The colour the game's pixel `pix` had where the art was made: the source picture's, or (a pack
/// with none) the colour of the same CGRAM entry in the palette the art was made in.
fn reference_of(image: &crate::bgart::BgImage, pix: crate::bgart::BgPix) -> Option<[u8; 3]> {
    match (&image.source, &image.base) {
        (Some(source), _) => {
            let at = (usize::from(pix.y) * source.width + usize::from(pix.x)) * 4;
            let s = source.rgba.get(at..at + 4)?;
            (s[3] != 0).then_some([s[0], s[1], s[2]])
        }
        (None, Some(base)) if pix.index != crate::bgart::NO_INDEX => {
            let known = base[usize::from(pix.index & 255)];
            (known != crate::bgart::UNKNOWN_COLOUR).then(|| expand(known))
        }
        _ => None,
    }
}

/// Whether the pixel is drawn from the art of the background layers: a layer's pixel, the backdrop, or an object
/// that `hidden` names.
fn drawable(pixel: &ArtPixel, hidden: u128) -> bool {
    use crate::bgart::Kind;
    match pixel.bg.kind {
        Kind::Hidden | Kind::Under | Kind::Covered => false,
        Kind::Layer => true,
        Kind::Object => hidden >> (pixel.oam & 127) & 1 != 0,
    }
}

/// Whether the colours of the layers at the pixel count for the colour transfer: the pixels drawn from their art, and
/// those behind a hidden object that a layer with no art covers.
fn sampled(pixel: &ArtPixel, hidden: u128) -> bool {
    drawable(pixel, hidden)
        || pixel.bg.kind == crate::bgart::Kind::Covered && hidden >> (pixel.oam & 127) & 1 != 0
}

/// The pairs of slot `slot` of the frame, from the art `image` of that slot: the colour the layer's pixel had where
/// the art was made and the colour it has now, of the pixels drawn from the art (see [`crate::transfer`]).
pub(crate) fn pairs_of(
    image: &crate::bgart::BgImage,
    slot: usize,
    pixels: &[ArtPixel],
    hidden: u128,
) -> crate::transfer::Pairs {
    use crate::bgart::NO_COLOUR;
    // (the frame's records are megabytes: every worker takes a stretch of them, the counts are added)
    let stretch = pixels.len().div_ceil(rayon::current_num_threads().max(1)).max(8192);
    pixels
        .par_chunks(stretch)
        .fold(crate::transfer::Pairs::default, |mut pairs, pixels| {
            for pixel in pixels.iter().filter(|pixel| sampled(pixel, hidden)) {
                let pix = pixel.bg.pix[slot];
                if !pix.is_set() || pix.colour == NO_COLOUR {
                    continue;
                }
                if let Some(reference) = reference_of(image, pix) {
                    pairs.add(reference, expand(pix.colour));
                }
            }
            pairs
        })
        .reduce(crate::transfer::Pairs::default, crate::transfer::Pairs::merged)
}

/// Draws the art of the background layers: each 1x pixel the original showed a layer (or the
/// backdrop, or an object that is `hidden`) of is replaced by the block of the art it covers, in
/// the colours the game's layer has now, with the colour math and the brightness of the pixel.
/// `images[j]` is the art of the pixel's slot `j` (far to near); `colourings[j]` says how that art's colours
/// are transferred as it is drawn (see [`crate::transfer::Colouring`]). A layer that is not `fill`ed is drawn by its
/// alpha. Returns the pixels drawn (a pixel counts once, and only when it is one of a battle background's).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_backgrounds(
    rgba: &mut [u8],
    scale: usize,
    frame_width: usize,
    pixels: &[ArtPixel],
    images: &[Option<Arc<crate::bgart::BgImage>>],
    colourings: &[crate::transfer::Colouring],
    fills: &[bool],
    hidden: u128,
) -> u64 {
    let row_bytes = frame_width * scale * 4;
    let lines = pixels.len() / frame_width.max(1);
    rgba.par_chunks_mut(row_bytes * scale)
        .enumerate()
        .with_min_len(crate::pool::band(lines))
        .map_init(
            || images.iter().map(|_| Memo::default()).collect::<Vec<_>>(),
            |memos, (line, block)| {
                let mut drawn = 0_u64;
                for (x, pixel) in pixels[line * frame_width..][..frame_width].iter().enumerate() {
                    if !drawable(pixel, hidden) {
                        continue;
                    }
                    let mut any = false;
                    for (j, image) in images.iter().enumerate() {
                        let (pix, Some(image)) = (&pixel.bg.pix[j], image) else { continue };
                        if !pix.is_set() {
                            continue;
                        }
                        let (gx, gy) = (usize::from(pix.x), usize::from(pix.y));
                        // The art picture that holds the pixel (a field map's is in tiles)
                        let Some((art, ox, oy)) = image.block(gx, gy, scale) else { continue };
                        let at = x * scale * 4;
                        // The art as it is, shaded by nothing: its block is copied a row at a time
                        if matches!(colourings[j], Colouring::Same)
                            && !pix.flat
                            && is_plain(pix.plan, pixel.brightness)
                            && let Some(copied) =
                                copy_block(block, (row_bytes, at), art, (ox, oy), scale, fills[j])
                        {
                            any |= copied;
                            continue;
                        }
                        any |= draw_block(
                            block,
                            (row_bytes, at),
                            art,
                            (ox, oy),
                            scale,
                            (pix, pixel.brightness),
                            (&colourings[j], fills[j], &mut memos[j]),
                        );
                    }
                    // (the pixels that count are the ones of the layers, not those under a sprite)
                    drawn += u64::from(any && pixel.bg.battle);
                }
                drawn
            },
        )
        .sum()
}

/// The block of `art` at `(ox, oy)` copied over the block of the picture at byte `at` of its rows
/// (`row_bytes` apart), `scale` x `scale` pixels, when the colours are drawn as they are and
/// shade nothing: what [`draw_block`] makes of such a block, without the tests for each pixel. A
/// `fill` layer is opaque, another is drawn by the art's alpha. `None`: the block is not wholly
/// inside a row range of the art (the general drawing then does what it does there). Otherwise
/// whether any pixel was drawn.
#[inline(always)]
fn copy_block(
    block: &mut [u8],
    (row_bytes, at): (usize, usize),
    art: &Image,
    (ox, oy): (usize, usize),
    scale: usize,
    fill: bool,
) -> Option<bool> {
    let pixels = art.rgba.len() / 4;
    if scale == 0 || ox + scale > art.width || (oy + scale - 1) * art.width + ox + scale > pixels {
        return None;
    }
    // The colour of a source pixel over a target pixel, the target's alpha kept
    let rgb = u32::from_ne_bytes([255, 255, 255, 0]);
    let covered = |target: &mut [u8; 4], source: &[u8; 4]| {
        let word = u32::from_ne_bytes(*source) & rgb | u32::from_ne_bytes(*target) & !rgb;
        *target = word.to_ne_bytes();
    };
    let mut any = false;
    for sy in 0..scale {
        let first = ((oy + sy) * art.width + ox) * 4;
        let source = art.rgba[first..first + scale * 4].as_chunks::<4>().0;
        let target = block[sy * row_bytes + at..][..scale * 4].as_chunks_mut::<4>().0;
        if fill {
            for (target, source) in target.iter_mut().zip(source) {
                covered(target, source);
            }
            any = true;
        } else {
            for (target, source) in target.iter_mut().zip(source) {
                match source[3] {
                    0 => {}
                    255 => {
                        covered(target, source);
                        any = true;
                    }
                    alpha => {
                        blend(target, [source[0], source[1], source[2]], alpha);
                        any = true;
                    }
                }
            }
        }
    }
    Some(any)
}

/// The block of `art` at `(ox, oy)` drawn over the block of the picture at byte `at` of its rows
/// (`row_bytes` apart), `scale` x `scale` pixels, in the colours the layer has now (see
/// [`Colouring`]) with the colour math and brightness of the game's pixel `pix`. A `fill` layer is
/// opaque, another is drawn by the art's alpha. Whether any pixel was drawn.
#[inline(always)]
fn draw_block(
    block: &mut [u8],
    (row_bytes, at): (usize, usize),
    art: &Image,
    (ox, oy): (usize, usize),
    scale: usize,
    (pix, brightness): (&crate::bgart::BgPix, u8),
    (colouring, fill, memo): (&Colouring, bool, &mut Memo),
) -> bool {
    let mut any = false;
    // Opaque map art often needs a colour transfer but no shading. Read each row
    // of the block together, keeping the picture's alpha as for any opaque pixel.
    if fill
        && !pix.flat
        && is_plain(pix.plan, brightness)
        && let Colouring::Each(transfer) = colouring
    {
        for sy in 0..scale {
            let first = ((oy + sy) * art.width + ox) * 4;
            let Some(row) = art.rgba.get(first..) else { break };
            let target = block[sy * row_bytes + at..][..scale * 4].as_chunks_mut::<4>().0;
            for (target, source) in target.iter_mut().zip(row.as_chunks::<4>().0) {
                let color = memo.apply(transfer, [source[0], source[1], source[2]]);
                target[..3].copy_from_slice(&color);
                any = true;
            }
        }
        return any;
    }
    let shader = Shader::new(pix.plan, brightness);
    for sy in 0..scale {
        for sx in 0..scale {
            // A mosaic block is flat: every point of it takes the middle of the art's block of the
            // game pixel
            let (ty, tx) = if pix.flat { (scale / 2, scale / 2) } else { (sy, sx) };
            let index = (oy + ty) * art.width + ox + tx;
            let Some(source) = art.rgba.get(index * 4..index * 4 + 4) else { continue };
            let alpha = if fill { 255 } else { source[3] };
            if alpha == 0 {
                continue;
            }
            let mut color = [source[0], source[1], source[2]];
            match colouring {
                Colouring::Same => {}
                Colouring::Each(transfer) => color = memo.apply(transfer, color),
                Colouring::Numbered { colours, transferred } => {
                    color = transferred[usize::from(colours.number[index])];
                }
            }
            let color = shader.apply(color);
            let target = sy * row_bytes + at + sx * 4;
            blend(&mut block[target..target + 4], color, alpha);
            any = true;
        }
    }
    any
}

/// The bits of the index of a [`Memo`]'s entries.
const MEMO_BITS: u32 = 12;

/// The colours one transfer gave last, by colour: a small table indexed by a hash of the colour, each entry the colour
/// (with a bit that says it is filled) and what the transfer made of it. A transfer is a function of the colour alone, so
/// a colour found here is the one [`Transfer::apply`] would give, without its interpolation: the HD pixels of a block
/// of painted art repeat their colours many times over.
pub(crate) struct Memo {
    keys: Box<[u32; 1 << MEMO_BITS]>,
    values: Box<[[u8; 3]; 1 << MEMO_BITS]>,
}

impl Default for Memo {
    fn default() -> Self {
        Self { keys: Box::new([0; 1 << MEMO_BITS]), values: Box::new([[0; 3]; 1 << MEMO_BITS]) }
    }
}

impl Memo {
    /// What `transfer` makes of `color`, from the table when it holds the colour. A memo serves one transfer only.
    #[inline(always)]
    fn apply(&mut self, transfer: &crate::transfer::Transfer, color: [u8; 3]) -> [u8; 3] {
        let key =
            u32::from(color[0]) << 16 | u32::from(color[1]) << 8 | u32::from(color[2]) | 1 << 24;
        let at = (key.wrapping_mul(0x9E37_79B1) >> (32 - MEMO_BITS)) as usize;
        if self.keys[at] != key {
            self.keys[at] = key;
            self.values[at] = transfer.apply(color);
        }
        self.values[at]
    }
}

/// What the Mode 7 plane's art is drawn from.
pub(crate) struct PlaneDraw<'a> {
    /// The matrix of each line and the plane's VRAM.
    pub frame: &'a super::PlaneFrame,
    /// The CGRAM the frame started with: the colours the plane has now.
    pub cgram: &'a [u16],
    pub art: &'a crate::mode7art::PlaneArt,
    /// The art is another figure than the plane's: the plane's own pixels are painted over with the backdrop, and the
    /// art is drawn in its own colours (a unit's close-up).
    pub replaces: bool,
    /// Where the window starts in the frame (the plane continues past it in a wide view).
    pub x_offset: i32,
    /// The slot of the plane in the pixels' background records.
    pub slot: usize,
    /// The objects (a bit for each OAM entry) that an HD pose hides.
    pub hidden: u128,
}

/// Draws the Mode 7 plane's art: each picture pixel of a 1x pixel the plane showed is the art at the
/// place the line's matrix maps that picture pixel to (the matrix is applied to the finer
/// position, so a perspective is the original's lines, not a stretch), bilinear, in the colour the
/// game's palette has now for that place (a fade or a cycle changes the art as it changed the
/// game's pixel), with the colour math and the brightness of the pixel. Where the art has nothing
/// the look's pixel stays, but beside a figure of the art it is the backdrop. Returns the pixels drawn.
pub(crate) fn draw_plane(
    rgba: &mut [u8],
    scale: usize,
    frame_width: usize,
    pixels: &[ArtPixel],
    draw: &PlaneDraw<'_>,
) -> u64 {
    use crate::bgart::{Kind, adapt};
    use crate::mode7art::SCALE;
    let row_bytes = frame_width * scale * 4;
    let wide = scale as i64;
    rgba.par_chunks_mut(row_bytes * scale)
        .enumerate()
        .map(|(line, block)| {
            let Some(Some(plane)) = draw.frame.lines.get(line + 1) else { return 0 };
            let position = plane.positions(scale, (line + 1) as u16);
            let step = plane.footprint(wide, SCALE as i64);
            let mut drawn = 0_u64;
            for x in 0..frame_width {
                let pixel = pixels[line * frame_width + x];
                let drawable = match pixel.bg.kind {
                    Kind::Hidden | Kind::Under | Kind::Covered => false,
                    Kind::Layer => true,
                    Kind::Object => draw.hidden >> (pixel.oam & 127) & 1 != 0,
                };
                let pix = pixel.bg.pix[draw.slot];
                if !drawable || !pix.is_set() {
                    continue;
                }
                let window_x = x as i32 - draw.x_offset;
                let mut any = false;
                for sy in 0..scale {
                    for sx in 0..scale {
                        let (map_x, map_y) = position(window_x, sx, sy);
                        let (index, in_plane) =
                            plane.fetch(&draw.frame.vram, map_x >> 8, map_y >> 8);
                        // (a position the plane does not hold, as the PPU's out-of-bounds setting says
                        // it, is the look's)
                        if !in_plane {
                            continue;
                        }
                        let target = (sy * frame_width * scale + x * scale + sx) * 4;
                        let [r, g, b, alpha] = draw.art.sample(map_x, map_y, step);
                        // Where the art draws a figure the game's own is painted over: its outline is not the
                        // art's, and would show beside it
                        let over = draw.replaces
                            || alpha != 255 && draw.art.replaces(map_x >> 8, map_y >> 8);
                        if over && let Some(&backdrop) = draw.cgram.first() {
                            let color = shade(pix.plan, pixel.brightness, expand(backdrop));
                            blend(&mut block[target..target + 4], color, 255);
                            any = true;
                        }
                        if alpha == 0 {
                            continue;
                        }
                        // Where the game's pixel is transparent (colour 0) the art's soft edge still
                        // draws, over the backdrop the look drew
                        let mut color = [r, g, b];
                        if index != 0
                            && !draw.replaces
                            && let Some(&word) = draw.cgram.get(usize::from(index))
                        {
                            color =
                                adapt(color, draw.art.palette[usize::from(index)], expand(word));
                        }
                        let color = shade(pix.plan, pixel.brightness, color);
                        blend(&mut block[target..target + 4], color, alpha);
                        any = true;
                    }
                }
                drawn += u64::from(any);
            }
            drawn
        })
        .sum()
}

/// What to do with one pixel of a pose's silhouette.
#[derive(Clone, Copy)]
enum Cell {
    /// Leave the picture as it is.
    Skip,
    /// Draw the art, with the colour and shading of the pixel's original.
    Draw { color: [u8; 3], plan: Plan, brightness: u8 },
}

/// Whether any pixel of the art reaches this cell of the original picture.
fn has_ink(image: &Image, x: usize, y: usize, scale: usize) -> bool {
    let (left, top) = (x * scale, y * scale);
    if left >= image.width || top >= image.height {
        return false;
    }
    let right = (left + scale).min(image.width);
    (top..(top + scale).min(image.height)).any(|row| {
        let start = (row * image.width + left) * 4;
        image.rgba[start..start + (right - left) * 4]
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] != 0)
    })
}

/// The pose's pixels in the frame: which of its silhouette the original showed, and which pixels
/// next to it the art may grow into.
fn cells(
    pose: &Pose,
    image: &Image,
    scale: usize,
    frame: &Frame,
    pixels: &[ArtPixel],
    x_offset: i32,
    clip: (i32, i32, i32, i32),
) -> (Vec<Cell>, u32) {
    let (w, h) = (pose.w as i32, pose.h as i32);
    let x_offset = if pose.bg { 0 } else { x_offset };
    let (x0, y0) = (pose.org.0 + x_offset, pose.org.1 + ROW_OF_CAPTURE);
    let record = |x: i32, y: i32| -> Option<(&ArtPixel, usize)> {
        let (fx, fy) = (x0 + x, y0 + y);
        let in_frame =
            (0..frame.width as i32).contains(&fx) && (0..frame.height as i32).contains(&fy);
        let in_clip = fx >= clip.0 && fx < clip.2 && fy >= clip.1 && fy < clip.3;
        (in_frame && in_clip).then(|| {
            let at = fy as usize * frame.width + fx as usize;
            (&pixels[at], at)
        })
    };
    // The pieces that are a shadow of their own are not the art's
    let sprites = pose.sprites & !pose.excluded;
    let owned = |x: i32, y: i32| {
        if pose.bg {
            // A fighter drawn as BG tiles owns the BG pixels of its own silhouette
            let inside = x >= 0 && y >= 0 && x < w && y < h && pose.arr[(y * w + x) as usize] != 0;
            return record(x, y).filter(|(pixel, _)| inside && pixel.oam == NO_OBJECT);
        }
        record(x, y).filter(|(pixel, _)| pixel.oam != NO_OBJECT && sprites >> pixel.oam & 1 != 0)
    };
    let mut out = vec![Cell::Skip; (w * h) as usize];
    let mut visible = 0;
    for y in 0..h {
        for x in 0..w {
            let at = (y * w + x) as usize;
            if pose.arr[at] != 0 {
                if let Some((pixel, index)) = owned(x, y) {
                    let c = frame.pixels[index];
                    out[at] = Cell::Draw {
                        color: [c.r, c.g, c.b],
                        plan: pixel.plan,
                        brightness: pixel.brightness,
                    };
                    visible += 1;
                }
                continue;
            }
            // Outside the silhouette: the art grows into pixels next to what the original showed,
            // where the pose would have been in front of what is there (not for BG tiles)
            if pose.bg {
                continue;
            }
            let Some((here, _)) = record(x, y) else { continue };
            // Look for a colour only where the art can actually draw a pixel.
            if !here.beaten_by(pose.priority)
                || (here.oam != NO_OBJECT && here.oam <= pose.first)
                || !has_ink(image, x as usize, y as usize, scale)
            {
                continue;
            }
            let mut nearest: Option<(i32, (&ArtPixel, usize))> = None;
            for dy in -GROWTH..=GROWTH {
                for dx in -GROWTH..=GROWTH {
                    if let Some(found) = owned(x + dx, y + dy) {
                        let distance = dx * dx + dy * dy;
                        if nearest.is_none_or(|(best, _)| distance < best) {
                            nearest = Some((distance, found));
                        }
                    }
                }
            }
            if let Some((_, (near, near_at))) = nearest {
                let c = frame.pixels[near_at];
                out[at] = Cell::Draw {
                    color: [c.r, c.g, c.b],
                    plan: near.plan,
                    brightness: near.brightness,
                };
            }
        }
    }
    (out, visible)
}

/// What one pose drew, for [`draw_objects`]: its visible pixels, and (when measured) the
/// alpha-weighted sums of the colours it drew and of the colours the original showed there.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Drawn {
    pub visible: u32,
    pub weight: u64,
    pub shown: [u64; 3],
    pub original: [u64; 3],
    /// The alpha weight of the art's colours, and of the original's, by [`colour_class`].
    pub classes_shown: [u64; COLOUR_CLASSES],
    pub classes_original: [u64; COLOUR_CLASSES],
}

/// The coarse colour classes the on-model check compares: dark, white, grey, red, orange, skin,
/// brown, yellow, green, blue, purple.
pub const COLOUR_CLASSES: usize = 11;

/// The class of a colour: by lightness, saturation and hue, so shading does not move it far.
#[must_use]
pub fn colour_class(rgb: [u8; 3]) -> usize {
    let [r8, g8, b8] = rgb;
    let (max8, min8) = (r8.max(g8).max(b8), r8.min(g8).min(b8));
    let [r, g, b] = rgb.map(|c| f32::from(c) / 255.0);
    let max = f32::from(max8) / 255.0;
    let delta = f32::from(max8 - min8) / 255.0;
    let saturation = if max8 == 0 { 0.0 } else { delta / max };
    if max < 0.22 {
        return 0;
    }
    if saturation < 0.18 {
        return if max > 0.75 { 1 } else { 2 };
    }
    let hue = if max8 == min8 {
        0.0
    } else if max8 == r8 {
        60.0 * (((g - b) / delta).rem_euclid(6.0))
    } else if max8 == g8 {
        60.0 * ((b - r) / delta + 2.0)
    } else {
        60.0 * ((r - g) / delta + 4.0)
    };
    match hue {
        h if !(15.0..345.0).contains(&h) => 3,
        h if h < 45.0 => {
            if saturation < 0.62 && max > 0.7 {
                5
            } else if max < 0.55 {
                6
            } else {
                4
            }
        }
        h if h < 70.0 => {
            if max < 0.5 {
                6
            } else {
                7
            }
        }
        h if h < 170.0 => 8,
        h if h < 262.0 => 9,
        _ => 10,
    }
}

impl Drawn {
    fn add(mut self, other: Self) -> Self {
        self.weight += other.weight;
        for class in 0..COLOUR_CLASSES {
            self.classes_shown[class] += other.classes_shown[class];
            self.classes_original[class] += other.classes_original[class];
        }
        for channel in 0..3 {
            self.shown[channel] += other.shown[channel];
            self.original[channel] += other.original[channel];
        }
        self
    }
}

/// Draws each pose's art, `images[n]` for `poses[n]`, over `rgba`. `frame` is the 1x frame the
/// pixels were recorded from (with the sprites, so the colours the original gave are known), and
/// `x_offset` the x of the window in it (the wide view's margin). `clip` is the part of the frame
/// that may be drawn on: `(left, top, right, bottom)`. Returns what each pose drew; with
/// `measure` the colour sums too (they cost a little in the loop over the pixels drawn).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_objects(
    rgba: &mut [u8],
    scale: usize,
    frame: &Frame,
    pixels: &[ArtPixel],
    poses: &[Placed<'_>],
    x_offset: i32,
    clip: (i32, i32, i32, i32),
    measure: bool,
) -> Vec<Drawn> {
    let width = frame.width * scale;
    let mut shown = Vec::with_capacity(poses.len());
    for &(pose, ref image, ref luma) in poses {
        let (grid, visible) = cells(pose, image, scale, frame, pixels, x_offset, clip);
        let x_offset = if pose.bg { 0 } else { x_offset };
        let (x0, y0) = (pose.org.0 + x_offset, pose.org.1 + ROW_OF_CAPTURE);
        let (w, h) = (pose.w, pose.h);
        let rows = image.height.min(h * scale);
        let columns = image.width.min(w * scale);
        // Each row of the art is its own pixels of the picture: rows are independent
        let first = (y0 * scale as i32).max(0) as usize;
        let start = first * width * 4;
        if start >= rgba.len() {
            shown.push(Drawn { visible, ..Drawn::default() });
            continue;
        }
        let area = &mut rgba[start..];
        let skipped = (first as i32 - y0 * scale as i32).max(0) as usize;
        let sums = area
            .par_chunks_mut(width * 4)
            .take(rows.saturating_sub(skipped))
            .enumerate()
            .with_min_len(crate::pool::band(rows))
            .map(|(n, row)| {
                let mut sums = Drawn::default();
                let py = n + skipped;
                for px in 0..columns {
                    let target_x = x0 * scale as i32 + px as i32;
                    if target_x < 0 || target_x as usize >= width {
                        continue;
                    }
                    let Cell::Draw { color, plan, brightness } =
                        grid[(py / scale) * w + px / scale]
                    else {
                        continue;
                    };
                    let at = py * image.width + px;
                    let source = &image.rgba[at * 4..at * 4 + 4];
                    if source[3] == 0 {
                        continue;
                    }
                    let shown = if *luma {
                        luma_colour(color, image, at)
                    } else {
                        shade(plan, brightness, [source[0], source[1], source[2]])
                    };
                    if measure {
                        let weight = u64::from(source[3]);
                        sums.weight += weight;
                        for channel in 0..3 {
                            sums.shown[channel] += weight * u64::from(shown[channel]);
                            sums.original[channel] += weight * u64::from(color[channel]);
                        }
                        sums.classes_shown[colour_class(shown)] += weight;
                        sums.classes_original[colour_class(color)] += weight;
                    }
                    let target = target_x as usize * 4;
                    blend(&mut row[target..target + 4], shown, source[3]);
                }
                sums
            })
            .reduce(Drawn::default, Drawn::add);
        shown.push(Drawn { visible, ..sums });
    }
    shown
}

/// Draws the picture of a pose variant over `rgba`: `image` is the variant's picture at the picture's `scale`, its top left at
/// `origin` (frame coordinates, the margin included). Its opaque pixels are drawn in their own colours, dimmed only by the
/// screen's brightness: they are not the palette's (`recolour`) nor the colour math's. A pixel that shows a sprite of another
/// object is left as it is (that object is in front); the others, the pose's own sprites included, are drawn over the
/// picture, so the variant's margin shows past the sprites it grows from.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_variant(
    rgba: &mut [u8],
    scale: usize,
    frame: &Frame,
    pixels: &[ArtPixel],
    sprites: u128,
    image: &Image,
    origin: (i32, i32),
    clip: (i32, i32, i32, i32),
) {
    let width = frame.width * scale;
    let rows = rgba.len() / (width * 4);
    let plain = Plan { force_black: false, math: None };
    for py in 0..image.height {
        let y = origin.1 * scale as i32 + py as i32;
        if y < 0 || y as usize >= rows {
            continue;
        }
        for px in 0..image.width {
            let source = &image.rgba[(py * image.width + px) * 4..][..4];
            let x = origin.0 * scale as i32 + px as i32;
            if source[3] == 0 || x < 0 || x as usize >= width {
                continue;
            }
            let Some((pixel, _)) =
                at_frame(frame, pixels, clip, x / scale as i32, y / scale as i32)
            else {
                continue;
            };
            if pixel.oam != NO_OBJECT && sprites >> pixel.oam & 1 == 0 {
                continue;
            }
            let colour = shade(plain, pixel.brightness, [source[0], source[1], source[2]]);
            let at = (y as usize * width + x as usize) * 4;
            blend(&mut rgba[at..at + 4], colour, source[3]);
        }
    }
}

/// The colour of a pixel of luma art: the original's colour there, lit by the art's luminance.
fn luma_colour(original: [u8; 3], image: &Image, at: usize) -> [u8; 3] {
    let light = (image.luma(at) * 255 / u32::from(image.luma_ref.max(1))).min(255);
    [0, 1, 2].map(|c| ((u32::from(original[c]) * light + 127) / 255) as u8)
}

/// A pose with its art and whether the art is a luma shape, for [`draw_objects`].
pub(crate) type Placed<'a> = (&'a Pose, Arc<Image>, bool);

/// How far a shadow's soft edge reaches past its silhouette, in pixels of the original.
pub(super) const SHADOW_MARGIN: i32 = 1;

/// The width of a shadow ellipse's feathered edge, in pixels of the original: the alpha goes from
/// 1 to 0 across this distance, centred on the ellipse's outline.
const SHADOW_FEATHER: f32 = 0.9;

/// How much of the picture's light a shadow leaves at the least, per channel (0 to 1): a shadow
/// that was black in the original still darkens the HD picture by multiplying it, so the water's
/// ripples and the grass show through.
const SHADOW_FLOOR: f32 = 0.14;

/// How far around a shadow's box the original's picture is read to learn how dark the shadow is, in
/// pixels of the original.
const SHADOW_SURROUND: i32 = 3;

/// The fewest pixels of picture around a shadow that measure its darkness.
const SHADOW_SAMPLES: u32 = 6;

/// The smooth ellipse of a ground shadow: the box of its silhouette, in pixels of the original
/// measured from the corner of the shadow's box with its margin.
#[derive(Clone, Copy)]
pub(crate) struct Ellipse {
    centre: (f32, f32),
    radii: (f32, f32),
}

impl Ellipse {
    /// The ellipse of the box of `pose` (`margin` pixels in from the corner of the grid), when the
    /// pose's silhouette is close to it: the pixels the two agree on are at least 80 percent of the
    /// pixels either covers. A silhouette of another shape is drawn as it is.
    pub(crate) fn fitted(w: usize, h: usize, arr: &[u8], margin: i32) -> Option<Self> {
        if w == 0 || h == 0 {
            return None;
        }
        let ellipse = Self {
            centre: (margin as f32 + w as f32 / 2.0, margin as f32 + h as f32 / 2.0),
            radii: (w as f32 / 2.0, h as f32 / 2.0),
        };
        let (mut both, mut either) = (0_u32, 0_u32);
        for y in 0..h {
            for x in 0..w {
                let inside = ellipse
                    .outline(margin as f32 + x as f32 + 0.5, margin as f32 + y as f32 + 0.5)
                    <= 0.0;
                let drawn = arr[y * w + x] != 0;
                both += u32::from(inside && drawn);
                either += u32::from(inside || drawn);
            }
        }
        (either > 0 && both * 10 >= either * 8).then_some(ellipse)
    }

    /// How far the point `(x, y)` is from the outline, in pixels of the original (negative inside,
    /// to first order: the ellipse's own measure divided by its gradient).
    fn outline(&self, x: f32, y: f32) -> f32 {
        let (dx, dy) = ((x - self.centre.0) / self.radii.0, (y - self.centre.1) / self.radii.1);
        let r = dx.hypot(dy);
        if r < 1e-4 {
            return -self.radii.0.min(self.radii.1);
        }
        let gradient = (dx / self.radii.0).hypot(dy / self.radii.1) / r;
        (r - 1.0) / gradient
    }

    /// The alpha of the ellipse at every pixel of a `cols` x `rows` grid of the original enlarged
    /// `scale` times: 255 inside, 0 outside, a smooth edge of [`SHADOW_FEATHER`] on the outline.
    fn alpha(&self, cols: usize, rows: usize, scale: usize) -> Vec<u8> {
        let mut out = vec![0_u8; cols * scale * rows * scale];
        for j in 0..rows * scale {
            let y = (j as f32 + 0.5) / scale as f32;
            for i in 0..cols * scale {
                let x = (i as f32 + 0.5) / scale as f32;
                let t = (0.5 - self.outline(x, y) / SHADOW_FEATHER).clamp(0.0, 1.0);
                out[j * cols * scale + i] = (t * t * (3.0 - 2.0 * t) * 255.0 + 0.5) as u8;
            }
        }
        out
    }
}

/// The light a shadow of the colour `shadow` leaves of a picture of the colour `around` (what the
/// original showed next to it): the ratio of their luminances, never below [`SHADOW_FLOOR`]. One
/// number for the three channels, so a shadow darkens the picture without tinting it (the
/// original's shadow colour is a dark colour of its own palette, which is not a hue the HD picture
/// should take: a purple shadow on grass).
fn shadow_light(shadow: [u8; 3], around: [f32; 3]) -> f32 {
    let luma = |c: [f32; 3]| c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114;
    (luma(shadow.map(f32::from)) / luma(around).max(24.0)).clamp(SHADOW_FLOOR, 1.0)
}

/// `base` darkened towards the light `light` by `alpha`: a multiplication, so what is under the
/// shadow still shows.
fn darken(base: &mut [u8], light: f32, alpha: u8) {
    let alpha = f32::from(alpha) / 255.0;
    let factor = 1.0 - alpha * (1.0 - light);
    for value in &mut base[..3] {
        *value = (f32::from(*value) * factor + 0.5) as u8;
    }
}

/// A ground shadow to draw: the box of its silhouette with [`SHADOW_MARGIN`] pixels around it, in
/// pixels of the frame, and for each pixel of the box the colour the shadow is drawn in where it
/// may be drawn, and whether the pixel is part of the silhouette.
pub(crate) struct Shape {
    pub(crate) x0: i32,
    pub(crate) y0: i32,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) grid: Vec<Option<[u8; 3]>>,
    pub(crate) solid: Vec<f32>,
    pub(crate) smooth: Option<Ellipse>,
    pub(crate) colour: [u8; 3],
}

/// Draws the ground shadows, `shadows`, over `rgba`: each one's silhouette, drawn as a smooth
/// ellipse (see [`paint`]) when it is one. The silhouette goes under the fighters: the pixels a
/// pose of `others` (the sprites drawn as art) covers are the shadow's where its silhouette is,
/// since those poses are drawn after it. Elsewhere only the pixels the original's shadow showed
/// are drawn, and the margin beside them where nothing is in front.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_shadows(
    rgba: &mut [u8],
    scale: usize,
    frame: &Frame,
    pixels: &[ArtPixel],
    shadows: &[&Pose],
    others: u128,
    x_offset: i32,
    clip: (i32, i32, i32, i32),
) {
    for &pose in shadows {
        let (w, h) = (pose.w as i32 + 2 * SHADOW_MARGIN, pose.h as i32 + 2 * SHADOW_MARGIN);
        let (x0, y0) =
            (pose.org.0 + x_offset - SHADOW_MARGIN, pose.org.1 + ROW_OF_CAPTURE - SHADOW_MARGIN);
        let smooth = Ellipse::fitted(pose.w, pose.h, &pose.arr, SHADOW_MARGIN);
        let mut grid: Vec<Option<[u8; 3]>> = vec![None; (w * h) as usize];
        let mut solid = vec![0.0_f32; (w * h) as usize];
        let mut covered = Vec::new();
        let mut known: Option<[u8; 3]> = None;
        for y in 0..h {
            for x in 0..w {
                let at = (y * w + x) as usize;
                let Some((here, index)) = at_frame(frame, pixels, clip, x0 + x, y0 + y) else {
                    continue;
                };
                let inside = x >= SHADOW_MARGIN
                    && y >= SHADOW_MARGIN
                    && x < w - SHADOW_MARGIN
                    && y < h - SHADOW_MARGIN
                    && pose.arr[((y - SHADOW_MARGIN) * pose.w as i32 + x - SHADOW_MARGIN) as usize]
                        != 0;
                let ours = here.oam != NO_OBJECT && pose.sprites >> here.oam & 1 != 0;
                if inside && ours {
                    let c = frame.pixels[index];
                    grid[at] = Some([c.r, c.g, c.b]);
                    known.get_or_insert([c.r, c.g, c.b]);
                    solid[at] = 1.0;
                } else if (inside || smooth.is_some())
                    && here.oam != NO_OBJECT
                    && others >> here.oam & 1 != 0
                {
                    // Under a fighter drawn from art: the shadow is there, in the shadow's colour
                    covered.push(at);
                    solid[at] = f32::from(u8::from(inside));
                } else if here.oam == NO_OBJECT && here.beaten_by(pose.priority) {
                    // Beside the silhouette, over a picture it is in front of: the soft edge
                    grid[at] = Some([0; 3]);
                    covered.push(at);
                }
            }
        }
        let Some(colour) = known else { continue };
        for at in covered {
            grid[at] = Some(colour);
        }
        let shape = Shape { x0, y0, w, h, grid, solid, smooth, colour };
        paint(rgba, scale, frame, pixels, clip, &shape);
    }
}

/// The pixel of the frame at `(fx, fy)` and its index, when it is in the frame and the clip.
pub(crate) fn at_frame<'a>(
    frame: &Frame,
    pixels: &'a [ArtPixel],
    clip: (i32, i32, i32, i32),
    fx: i32,
    fy: i32,
) -> Option<(&'a ArtPixel, usize)> {
    let in_frame = (0..frame.width as i32).contains(&fx) && (0..frame.height as i32).contains(&fy);
    let in_clip = fx >= clip.0 && fx < clip.2 && fy >= clip.1 && fy < clip.3;
    (in_frame && in_clip).then(|| {
        let at = fy as usize * frame.width + fx as usize;
        (&pixels[at], at)
    })
}

/// Paints one shadow over `rgba`: through the alpha of its smooth ellipse (or, for another
/// silhouette, its own shape smoothly enlarged and blurred over about one pixel of the original,
/// so what is under it shows through the edge). An ellipse darkens the picture by multiplying
/// it with the light the shadow left in the original (measured against the original's picture
/// around it, never under [`SHADOW_FLOOR`]), so the HD picture's texture shows through it; a
/// shadow that was not darker than its surroundings, or one that has none around it to measure
/// against, is drawn in its own colour.
pub(crate) fn paint(
    rgba: &mut [u8],
    scale: usize,
    frame: &Frame,
    pixels: &[ArtPixel],
    clip: (i32, i32, i32, i32),
    shape: &Shape,
) {
    let Shape { x0, y0, w, h, grid, solid, smooth, colour } = shape;
    let (x0, y0, w, h) = (*x0, *y0, *w, *h);
    let width = frame.width * scale;
    let alpha = match smooth {
        Some(ellipse) => ellipse.alpha(w as usize, h as usize, scale),
        None => soft_alpha(solid, w as usize, h as usize, scale),
    };
    // The picture the original showed around the shadow: beside an ellipse's outline, or (a
    // silhouette of another shape) outside the silhouette and the pixel ring next to it
    let ring = |x: i32, y: i32| -> bool {
        match smooth {
            Some(ellipse) => ellipse.outline(x as f32 + 0.5, y as f32 + 0.5) >= 0.6,
            None => {
                let near = |dx: i32, dy: i32| {
                    let (nx, ny) = (x + dx, y + dy);
                    (0..w).contains(&nx)
                        && (0..h).contains(&ny)
                        && solid[(ny * w + nx) as usize] > 0.0
                };
                !(-1..=1).any(|dy| (-1..=1).any(|dx| near(dx, dy)))
            }
        }
    };
    let light = {
        let mut sum = [0_u32; 3];
        let mut count = 0_u32;
        for y in -SHADOW_SURROUND..h + SHADOW_SURROUND {
            for x in -SHADOW_SURROUND..w + SHADOW_SURROUND {
                if !ring(x, y) {
                    continue;
                }
                let Some((around, index)) = at_frame(frame, pixels, clip, x0 + x, y0 + y) else {
                    continue;
                };
                if around.oam == NO_OBJECT && around.bg.shadow == crate::bgart::NO_COLOUR {
                    let c = frame.pixels[index];
                    sum =
                        [sum[0] + u32::from(c.r), sum[1] + u32::from(c.g), sum[2] + u32::from(c.b)];
                    count += 1;
                }
            }
        }
        (count >= SHADOW_SAMPLES).then(|| sum.map(|total| total as f32 / count as f32))
    };
    let light = light.map(|around| shadow_light(*colour, around)).filter(|light| *light < 0.98);
    let (hw, hh) = (w as usize * scale, h as usize * scale);
    for j in 0..hh {
        let target_y = y0 * scale as i32 + j as i32;
        if target_y < 0 || target_y as usize >= rgba.len() / (width * 4) {
            continue;
        }
        for i in 0..hw {
            let target_x = x0 * scale as i32 + i as i32;
            if target_x < 0 || target_x as usize >= width {
                continue;
            }
            let Some(colour) = grid[(j / scale) * w as usize + i / scale] else { continue };
            let value = alpha[j * hw + i];
            if value == 0 {
                continue;
            }
            let at = (target_y as usize * width + target_x as usize) * 4;
            match light {
                Some(light) => darken(&mut rgba[at..at + 4], light, value),
                None => blend(&mut rgba[at..at + 4], colour, value),
            }
        }
    }
}

/// The alpha of a silhouette `solid` (1 inside, 0 outside, `cols` x `rows` pixels of the
/// original), enlarged `scale` times with bilinear weights and blurred over about one pixel of the
/// original, so the edge goes from 0 to 255 over that distance. `cols * scale` x `rows * scale`
/// values.
fn soft_alpha(solid: &[f32], cols: usize, rows: usize, scale: usize) -> Vec<u8> {
    let (wide, high) = (cols * scale, rows * scale);
    let at = |x: i32, y: i32| -> f32 {
        if x < 0 || y < 0 || x >= cols as i32 || y >= rows as i32 {
            0.0
        } else {
            solid[y as usize * cols + x as usize]
        }
    };
    // Bilinear: the picture pixel's centre in pixels of the original, minus the cell's centre
    let mut image = vec![0.0_f32; wide * high];
    for row in 0..high {
        let up = (row as f32 + 0.5) / scale as f32 - 0.5;
        let (y, below) = (up.floor() as i32, up - up.floor());
        for column in 0..wide {
            let left = (column as f32 + 0.5) / scale as f32 - 0.5;
            let (x, right) = (left.floor() as i32, left - left.floor());
            let top = at(x, y) * (1.0 - right) + at(x + 1, y) * right;
            let bottom = at(x, y + 1) * (1.0 - right) + at(x + 1, y + 1) * right;
            image[row * wide + column] = top * (1.0 - below) + bottom * below;
        }
    }
    // A box blur twice each way
    let radius = (scale / 2).max(1);
    let mut scratch = vec![0.0_f32; wide * high];
    for _ in 0..2 {
        box_blur(&image, &mut scratch, wide, high, radius, true);
        box_blur(&scratch, &mut image, wide, high, radius, false);
    }
    image.iter().map(|&value| (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect()
}

/// A box blur of `radius` along rows (`across`) or columns, the edges counting as 0.
fn box_blur(
    from: &[f32],
    to: &mut [f32],
    width: usize,
    height: usize,
    radius: usize,
    across: bool,
) {
    let (lines, length) = if across { (height, width) } else { (width, height) };
    let at = |line: usize, n: usize| if across { line * width + n } else { n * width + line };
    let norm = 1.0 / (2 * radius + 1) as f32;
    for line in 0..lines {
        let mut sum: f32 = (0..=radius.min(length - 1)).map(|n| from[at(line, n)]).sum();
        for n in 0..length {
            to[at(line, n)] = sum * norm;
            if n + radius + 1 < length {
                sum += from[at(line, n + radius + 1)];
            }
            if n >= radius {
                sum -= from[at(line, n - radius)];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The pixels of a stepped ellipse of widths 6, 10, 10, 6 in a 10 x 4 box: what the game draws.
    fn stepped() -> Pose {
        let mut arr = Vec::new();
        for width in [6_usize, 10, 10, 6] {
            arr.extend((0..10).map(|x| u8::from(x >= (10 - width) / 2 && x < 5 + width / 2)));
        }
        Pose {
            key: 0,
            fighter: false,
            field: false,
            cut: false,
            sprites: 1,
            first: 0,
            priority: 0,
            palette: 3,
            w: 10,
            h: 4,
            arr,
            rgba: Vec::new(),
            org: (0, 0),
            shadow: true,
            excluded: 0,
            recolour: None,
            bg: false,
        }
    }

    #[test]
    fn one_faint_pixel_in_the_corner_is_enough_to_draw_the_cell() {
        let mut pixels = vec![0; 3 * 3 * 4];
        pixels[(3 + 1) * 4 + 3] = 1;
        let art = Image::new(3, 3, pixels);
        assert!(has_ink(&art, 0, 0, 2));
        assert!(!has_ink(&art, 1, 0, 2));
        assert!(!has_ink(&art, 0, 1, 2));
        assert!(!has_ink(&art, 2, 0, 2));
    }

    #[test]
    fn a_stepped_ellipse_fits_a_smooth_one_of_its_box_and_other_shapes_do_not() {
        let pose = stepped();
        let ellipse = Ellipse::fitted(pose.w, pose.h, &pose.arr, 1).expect("fits");
        assert_eq!((ellipse.centre, ellipse.radii), ((6.0, 3.0), (5.0, 2.0)));
        let mut square = stepped();
        square.arr = (0..40).map(|n| u8::from(n % 10 < 2 || n / 10 == 3)).collect();
        assert!(
            Ellipse::fitted(square.w, square.h, &square.arr, 1).is_none(),
            "an L is not an ellipse"
        );
    }

    #[test]
    fn the_smooth_ellipse_is_solid_inside_clear_outside_and_goes_across_the_edge_by_steps() {
        let ellipse = {
            let p = stepped();
            Ellipse::fitted(p.w, p.h, &p.arr, 1)
        }
        .unwrap();
        let (cols, rows, scale) = (12, 6, 4);
        let alpha = ellipse.alpha(cols, rows, scale);
        let at = |x: usize, y: usize| alpha[y * cols * scale + x];
        assert_eq!(at(6 * scale, 3 * scale), 255, "the middle");
        assert_eq!(at(0, 0), 0, "the corner of the box");
        assert_eq!(at(cols * scale - 1, rows * scale - 1), 0);
        // Along the vertical through the middle the alpha falls from 255 to 0 without a jump of a
        // whole pixel of the original at once, and never rises
        let column: Vec<u8> = (0..rows * scale).map(|y| at(6 * scale, y)).collect();
        let top = &column[..column.len() / 2];
        assert!(top.windows(2).all(|pair| pair[0] <= pair[1]), "{top:?}");
        assert!(top.iter().filter(|&&v| v > 0 && v < 255).count() >= 3, "a feathered edge {top:?}");
        // Symmetric left to right
        for y in 0..rows * scale {
            assert_eq!(at(3 * scale + 1, y), at(9 * scale - 2, y), "row {y}");
        }
    }

    #[test]
    fn a_shadow_leaves_the_light_it_left_of_the_original_and_never_less_than_the_floor() {
        let around = [100.0, 200.0, 250.0];
        let light = shadow_light([50, 50, 50], around);
        assert!((light - 50.0 / 176.3).abs() < 1e-2, "{light}");
        assert!(
            (shadow_light([0; 3], around) - SHADOW_FLOOR).abs() < 1e-6,
            "a black shadow still shows"
        );
        assert!(
            (shadow_light([255; 3], around) - 1.0).abs() < 1e-6,
            "a lighter one darkens nothing"
        );
    }

    #[test]
    fn a_shadow_of_a_hue_darkens_without_tinting() {
        // The original's shadow is a dark purple; the picture around it is green grass
        let light = shadow_light([60, 20, 90], [60.0, 160.0, 30.0]);
        let mut grass = [60, 160, 30, 255];
        darken(&mut grass, light, 255);
        let before = [60.0_f32, 160.0, 30.0];
        let ratios: Vec<f32> = (0..3).map(|c| f32::from(grass[c]) / before[c]).collect();
        assert!(ratios.iter().all(|r| (r - ratios[0]).abs() < 0.03), "{grass:?}");
        assert!(grass[1] > grass[0] && grass[1] > grass[2], "still green: {grass:?}");
    }

    #[test]
    fn darkening_multiplies_what_is_under_the_shadow() {
        let light = 0.5;
        let mut water = [200, 100, 80, 255];
        darken(&mut water, light, 255);
        assert_eq!(water, [100, 50, 40, 255]);
        let mut grass = [40, 200, 20, 255];
        darken(&mut grass, light, 255);
        assert_eq!(grass, [20, 100, 10, 255], "the texture under it stays");
        let mut half = [200, 100, 80, 255];
        darken(&mut half, light, 128);
        assert!(half[0] > 100 && half[0] < 200 && half[1] > 50 && half[1] < 100, "{half:?}");
        let mut clear = [200, 100, 80, 255];
        darken(&mut clear, light, 0);
        assert_eq!(clear, [200, 100, 80, 255]);
    }

    /// A small deterministic generator for the equality tests.
    struct Random(u64);

    impl Random {
        fn next(&mut self) -> u32 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 16) as u32
        }

        fn below(&mut self, n: u32) -> u32 {
            self.next() % n
        }

        fn chance(&mut self, percent: u32) -> bool {
            self.below(100) < percent
        }
    }

    /// Art pixels of the kinds that matter: transparent, opaque, half-covered.
    fn random_art(random: &mut Random, width: usize, height: usize) -> Image {
        let mut rgba = Vec::with_capacity(width * height * 4);
        for _ in 0..width * height {
            let alpha = match random.below(6) {
                0 => 0,
                1 => random.next() as u8,
                _ => 255,
            };
            rgba.extend([random.next() as u8, random.next() as u8, random.next() as u8, alpha]);
        }
        Image::new(width, height, rgba)
    }

    fn random_plan(random: &mut Random, plain: u32) -> Plan {
        if random.chance(plain) {
            return Plan { force_black: false, math: None };
        }
        Plan {
            force_black: random.chance(10),
            math: random.chance(60).then(|| crate::screen::Math {
                sub: random.next() as u16 & 0x7FFF,
                subtract: random.chance(50),
                divide: random.chance(50),
            }),
        }
    }

    /// The pictures as the first version of the code drew them, a sub-pixel at a time.
    fn draw_pictures_reference(
        rgba: &mut [u8],
        scale: usize,
        frame_width: usize,
        pixels: &[ArtPixel],
        images: &FxHashMap<(u32, u8), Arc<Image>>,
    ) -> u64 {
        let row_bytes = frame_width * scale * 4;
        let mut drawn = 0_u64;
        for (line, block) in rgba.chunks_mut(row_bytes * scale).enumerate() {
            for x in 0..frame_width {
                let pixel = pixels[line * frame_width + x];
                if pixel.picture == NO_PICTURE {
                    continue;
                }
                let Some(image) = images.get(&(pixel.picture, pixel.row)) else { continue };
                let (cell_x, cell_y) = (usize::from(pixel.cell % 4), usize::from(pixel.cell / 4));
                let (col, row) = (usize::from(pixel.pos & 7), usize::from((pixel.pos >> 3) & 7));
                let (x_flip, y_flip) = (pixel.pos & 0x40 != 0, pixel.pos & 0x80 != 0);
                for sy in 0..scale {
                    for sx in 0..scale {
                        let u = if x_flip { scale - 1 - sx } else { sx };
                        let v = if y_flip { scale - 1 - sy } else { sy };
                        let at = ((cell_y * 8 + row) * scale + v) * image.width
                            + (cell_x * 8 + col) * scale
                            + u;
                        let source = &image.rgba[at * 4..at * 4 + 4];
                        let color =
                            shade(pixel.plan, pixel.brightness, [source[0], source[1], source[2]]);
                        let target = (sy * frame_width * scale + x * scale + sx) * 4;
                        blend(&mut block[target..target + 4], color, source[3]);
                    }
                }
                drawn += 1;
            }
        }
        drawn
    }

    /// The backgrounds as the first version of the code drew them, a sub-pixel at a time.
    #[allow(clippy::too_many_arguments)]
    fn draw_backgrounds_reference(
        rgba: &mut [u8],
        scale: usize,
        frame_width: usize,
        pixels: &[ArtPixel],
        images: &[Option<Arc<crate::bgart::BgImage>>],
        colourings: &[Colouring],
        fills: &[bool],
        hidden: u128,
    ) -> u64 {
        let row_bytes = frame_width * scale * 4;
        let mut drawn = 0_u64;
        for (line, block) in rgba.chunks_mut(row_bytes * scale).enumerate() {
            for x in 0..frame_width {
                let pixel = pixels[line * frame_width + x];
                if !drawable(&pixel, hidden) {
                    continue;
                }
                let mut any = false;
                for (j, image) in images.iter().enumerate() {
                    let (pix, Some(image)) = (pixel.bg.pix[j], image) else { continue };
                    if !pix.is_set() {
                        continue;
                    }
                    let (gx, gy) = (usize::from(pix.x), usize::from(pix.y));
                    let Some((art, ox, oy)) = image.block(gx, gy, scale) else { continue };
                    for sy in 0..scale {
                        for sx in 0..scale {
                            let (ty, tx) = if pix.flat { (scale / 2, scale / 2) } else { (sy, sx) };
                            let at = ((oy + ty) * art.width + ox + tx) * 4;
                            let Some(source) = art.rgba.get(at..at + 4) else { continue };
                            let alpha = if fills[j] { 255 } else { source[3] };
                            if alpha == 0 {
                                continue;
                            }
                            let mut color = [source[0], source[1], source[2]];
                            match &colourings[j] {
                                Colouring::Same => {}
                                Colouring::Each(transfer) => color = transfer.apply(color),
                                Colouring::Numbered { colours, transferred } => {
                                    color = transferred[usize::from(colours.number[at / 4])];
                                }
                            }
                            let color = shade(pix.plan, pixel.brightness, color);
                            let target = (sy * frame_width * scale + x * scale + sx) * 4;
                            blend(&mut block[target..target + 4], color, alpha);
                            any = true;
                        }
                    }
                }
                drawn += u64::from(any && pixel.bg.battle);
            }
        }
        drawn
    }

    #[test]
    fn the_pictures_equal_the_first_version_on_random_frames() {
        let mut random = Random(0x1234_5678_9ABC_DEF1);
        for scale in [1_usize, 2, 4, 5] {
            for plain in [0, 70, 100] {
                let (frame_width, lines) = (13, 9);
                let side = 32 * scale;
                let mut images = FxHashMap::default();
                for picture in 0..2_u32 {
                    for row in 0..2_u8 {
                        images
                            .insert((picture, row), Arc::new(random_art(&mut random, side, side)));
                    }
                }
                let pixels: Vec<ArtPixel> = (0..frame_width * lines)
                    .map(|_| {
                        let mut pixel = ArtPixel::NONE;
                        if random.chance(80) {
                            pixel.picture = random.below(3);
                            pixel.row = random.below(2) as u8;
                            pixel.cell = random.below(16) as u8;
                            pixel.pos = random.below(64) as u8
                                | if random.chance(40) { 0x40 } else { 0 }
                                | if random.chance(40) { 0x80 } else { 0 };
                            pixel.plan = random_plan(&mut random, plain);
                            pixel.brightness =
                                if random.chance(plain) { 15 } else { random.below(16) as u8 };
                        }
                        pixel
                    })
                    .collect();
                let size = frame_width * scale * lines * scale * 4;
                let start: Vec<u8> = (0..size).map(|_| random.next() as u8).collect();
                let (mut fast, mut slow) = (start.clone(), start);
                let counted = draw_pictures(&mut fast, scale, frame_width, &pixels, &images);
                let expected =
                    draw_pictures_reference(&mut slow, scale, frame_width, &pixels, &images);
                assert_eq!(counted, expected, "scale {scale}, plain {plain}");
                assert!(fast == slow, "scale {scale}, plain {plain}");
            }
        }
    }

    #[test]
    fn the_backgrounds_equal_the_first_version_on_random_frames() {
        use crate::bgart::{BgArt, BgImage, BgPix, Kind, NO_COLOUR};
        use crate::transfer::{Colours, Pairs, Transfer};
        let mut random = Random(0x0FED_CBA9_8765_4321);
        for scale in [1_usize, 2, 3, 4] {
            for plain in [0, 60, 100] {
                let (frame_width, lines) = (11, 10);
                let (art_w, art_h) = (20 * scale, 14 * scale);
                let whole = Arc::new(BgImage {
                    art: BgArt::Whole(random_art(&mut random, art_w, art_h)),
                    base: None,
                    source: None,
                });
                let mut tiles = FxHashMap::default();
                // (two whole tiles, one cut short, one missing)
                let side = crate::mapart::TILE * scale;
                tiles.insert((0, 0), Arc::new(random_art(&mut random, side, side)));
                tiles.insert((1, 0), Arc::new(random_art(&mut random, side, side)));
                tiles.insert((1, 1), Arc::new(random_art(&mut random, 30 * scale, 20 * scale)));
                let tiled =
                    Arc::new(BgImage { art: BgArt::Tiled(tiles), base: None, source: None });
                let images = [Some(Arc::clone(&whole)), Some(tiled)];
                let numbered = |random: &mut Random| {
                    let BgArt::Whole(art) = &whole.art else { unreachable!() };
                    let colours = Colours::of(art).expect("few colours");
                    let transferred = colours
                        .list
                        .iter()
                        .map(|c| [c[0] / 2 + random.below(3) as u8, c[1], c[2]])
                        .collect();
                    Colouring::Numbered { colours: Arc::new(colours), transferred }
                };
                let mut pairs = Pairs::default();
                pairs.add([255, 0, 0], [0, 255, 0]);
                for colourings in [
                    [Colouring::Same, Colouring::Same],
                    [Colouring::Same, Colouring::Each(Transfer::Same)],
                    [numbered(&mut random), Colouring::Same],
                    [Colouring::Same, Colouring::Each(pairs.transfer())],
                ] {
                    for fills in [[true, false], [false, true], [false, false]] {
                        let pixels: Vec<ArtPixel> = (0..frame_width * lines)
                            .map(|_| {
                                let mut pixel = ArtPixel::NONE;
                                pixel.bg.kind = match random.below(5) {
                                    0 => Kind::Hidden,
                                    1 => Kind::Under,
                                    2 => Kind::Object,
                                    _ => Kind::Layer,
                                };
                                pixel.oam = random.below(128) as u8;
                                pixel.bg.battle = random.chance(70);
                                pixel.brightness =
                                    if random.chance(plain) { 15 } else { random.below(16) as u8 };
                                for slot in 0..2 {
                                    // (some positions are outside the art, and some of the
                                    // tiles are missing)
                                    pixel.bg.pix[slot] = if random.chance(85) {
                                        BgPix {
                                            x: random.below(if slot == 0 { 22 } else { 300 })
                                                as u16,
                                            y: random.below(if slot == 0 { 15 } else { 300 })
                                                as u16,
                                            colour: NO_COLOUR,
                                            index: 0,
                                            plan: random_plan(&mut random, plain),
                                            flat: random.chance(10),
                                        }
                                    } else {
                                        BgPix::NONE
                                    };
                                }
                                pixel
                            })
                            .collect();
                        let hidden = u128::from(random.next()) | u128::from(random.next()) << 64;
                        let size = frame_width * scale * lines * scale * 4;
                        let start: Vec<u8> = (0..size).map(|_| random.next() as u8).collect();
                        let (mut fast, mut slow) = (start.clone(), start);
                        let counted = draw_backgrounds(
                            &mut fast,
                            scale,
                            frame_width,
                            &pixels,
                            &images,
                            &colourings,
                            &fills,
                            hidden,
                        );
                        let expected = draw_backgrounds_reference(
                            &mut slow,
                            scale,
                            frame_width,
                            &pixels,
                            &images,
                            &colourings,
                            &fills,
                            hidden,
                        );
                        assert_eq!(counted, expected, "scale {scale}, plain {plain}");
                        assert!(fast == slow, "scale {scale}, plain {plain}, fills {fills:?}");
                    }
                }
            }
        }
    }
}
