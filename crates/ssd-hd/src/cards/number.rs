//! The defence value of a card as a western digit (Options, Accessibility, "Card numbers"): the ball keeps its
//! art, the kanji numeral is painted out with the ball's own colours around it and the digit is drawn in its
//! place. The Z ball is no number and stays.

use ab_glyph::{Font as _, FontRef, PxScale, point};

/// The values with a numeral (1 to 7; 8 is the Z).
pub(crate) const VALUES: u16 = 7;
/// The reach of the numeral from the middle of its ball, of half the ball's side: the sphere's outline is past it.
const REACH: f32 = 0.88;
/// A pixel this dark in red is the numeral's ink, or its soft edge: the ball's orange and its shine are not.
const INK_BELOW: u8 = 170;
/// The digit's size, of the ball's side.
const DIGIT: f32 = 0.86;

/// The codes of the four tiles of the defence ball of `value` (1 to 7): top left, top right, bottom left, right.
pub(crate) const fn quad(value: u16) -> [u16; 4] {
    let top = 0xB0 + 2 * (value - 1);
    [top, top + 1, top + 16, top + 17]
}

/// The value whose defence ball the four tiles `codes` are.
pub(crate) fn value_of(codes: [u16; 4]) -> Option<u16> {
    (1..=VALUES).find(|&value| quad(value) == codes)
}

/// Paints the digit of `value` over the numeral of the ball in the square of `side` pixels whose top left corner is
/// (`x0`, `y0`) of the picture `rgba`, `width` pixels wide. Only the pixels `shown` says are the ball's change.
pub(crate) fn paint(
    rgba: &mut [u8],
    width: usize,
    (x0, y0): (i32, i32),
    side: usize,
    value: u16,
    shown: impl Fn(usize, usize) -> bool,
) {
    let height = rgba.len() / 4 / width;
    // The pixel of the picture at (x, y) of the ball's square, when it may change
    let at = |x: usize, y: usize| -> Option<usize> {
        let (px, py) = (x0 + x as i32, y0 + y as i32);
        let inside = (0..width as i32).contains(&px) && (0..height as i32).contains(&py);
        (inside && shown(x, y)).then(|| (py as usize * width + px as usize) * 4)
    };
    erase(rgba, side, &at);
    let Some(digit) = char::from_digit(u32::from(value), 10) else { return };
    let Ok(font) = FontRef::try_from_slice(crate::font::SHARE_TECH_MONO) else { return };
    let glyph = font
        .glyph_id(digit)
        .with_scale_and_position(PxScale::from(side as f32 * DIGIT), point(0.0, 0.0));
    let Some(outline) = font.outline_glyph(glyph) else { return };
    let bounds = outline.px_bounds();
    let left = ((side as f32 - bounds.width()) / 2.0).round() as i32;
    let top = ((side as f32 - bounds.height()) / 2.0).round() as i32;
    // Drawn twice, a little apart, for a stroke as heavy as the numeral's
    let heavier = (side / 32).max(1) as i32;
    for shift in [0, heavier] {
        outline.draw(|x, y, cover| {
            let (x, y) = (left + shift + x as i32, top + y as i32);
            if x < 0 || y < 0 || x as usize >= side || y as usize >= side {
                return;
            }
            if let Some(at) = at(x as usize, y as usize) {
                for channel in &mut rgba[at..at + 3] {
                    *channel = (f32::from(*channel) * (1.0 - cover.clamp(0.0, 1.0))).round() as u8;
                }
            }
        });
    }
}

/// Paints out the numeral: the dark pixels in the middle of the ball take the colours of what is round them, from
/// their edge inwards.
fn erase(rgba: &mut [u8], side: usize, at: &impl Fn(usize, usize) -> Option<usize>) {
    let half = side as f32 / 2.0;
    let near = |x: usize, y: usize, reach: f32| {
        (x as f32 + 0.5 - half).hypot(y as f32 + 0.5 - half) <= half * reach
    };
    let mut ink = vec![false; side * side];
    // The ink and a margin of its soft edge
    let margin = (side / 40).max(1);
    for y in 0..side {
        for x in 0..side {
            let Some(pixel) = at(x, y) else { continue };
            if near(x, y, REACH) && rgba[pixel] < INK_BELOW {
                for my in y.saturating_sub(margin)..(y + margin + 1).min(side) {
                    for mx in x.saturating_sub(margin)..(x + margin + 1).min(side) {
                        ink[my * side + mx] |= near(mx, my, REACH);
                    }
                }
            }
        }
    }
    loop {
        let mut filled = Vec::new();
        for y in 0..side {
            for x in 0..side {
                if !ink[y * side + x] {
                    continue;
                }
                let around =
                    [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)];
                let (mut sum, mut count) = ([0_u32; 3], 0);
                for (nx, ny) in around {
                    if nx >= side || ny >= side || ink[ny * side + nx] {
                        continue;
                    }
                    let Some(pixel) = at(nx, ny) else { continue };
                    for (channel, total) in sum.iter_mut().enumerate() {
                        *total += u32::from(rgba[pixel + channel]);
                    }
                    count += 1;
                }
                if count > 0 {
                    filled.push((x, y, sum.map(|total| ((total + count / 2) / count) as u8)));
                }
            }
        }
        if filled.is_empty() {
            break;
        }
        for (x, y, colour) in filled {
            ink[y * side + x] = false;
            if let Some(pixel) = at(x, y) {
                rgba[pixel..pixel + 3].copy_from_slice(&colour);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORANGE: [u8; 4] = [255, 139, 0, 255];

    /// A ball of `side` pixels: orange, with a black bar across its middle and a black pixel at its rim.
    fn ball(side: usize) -> Vec<u8> {
        let mut rgba = ORANGE.repeat(side * side);
        for y in side / 2 - 4..side / 2 + 4 {
            for x in side / 4..3 * side / 4 {
                rgba[(y * side + x) * 4..][..4].copy_from_slice(&[0, 0, 0, 255]);
            }
        }
        rgba[(side / 2 * side + 1) * 4..][..3].copy_from_slice(&[0, 0, 0]);
        rgba
    }

    fn pixel(rgba: &[u8], side: usize, x: usize, y: usize) -> [u8; 4] {
        rgba[(y * side + x) * 4..][..4].try_into().expect("four bytes")
    }

    #[test]
    fn the_numeral_goes_the_digit_comes_and_the_outline_stays() {
        let side = 128;
        let mut one = ball(side);
        paint(&mut one, side, (0, 0), side, 1, |_, _| true);
        assert_eq!(pixel(&one, side, side / 4 + 2, side / 2), ORANGE, "the end of the bar is gone");
        assert_eq!(pixel(&one, side, 1, side / 2), [0, 0, 0, 255], "the rim is not touched");
        let dark = |rgba: &[u8]| rgba.as_chunks::<4>().0.iter().filter(|p| p[0] < 60).count();
        assert!(dark(&one) > 200, "the digit is drawn: {}", dark(&one));
        let mut two = ball(side);
        paint(&mut two, side, (0, 0), side, 2, |_, _| true);
        assert_ne!(one, two);
        // Nothing changes where the ball does not show
        let mut covered = ball(side);
        paint(&mut covered, side, (0, 0), side, 1, |_, _| false);
        assert_eq!(covered, ball(side));
    }

    #[test]
    fn the_defence_balls_are_told_by_their_four_tiles() {
        assert_eq!(value_of(quad(7)), Some(7));
        assert_eq!(value_of([0xBC, 0xBD, 0xCC, 0xCD]), Some(7));
        assert_eq!(value_of([0xBE, 0xBF, 0xCE, 0xCF]), None, "the Z stays");
        assert_eq!(value_of([0x96, 0x97, 0xA6, 0xA7]), None, "an attack ball");
    }
}
