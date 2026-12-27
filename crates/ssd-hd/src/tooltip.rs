//! The card tooltip (Enhanced mode only): while the pick cursor (a down arrow, one of the cards'
//! tiles) is over a card, a small window in the game's style says what the card's kanji means.
//!
//! The cursor is the arrow tile of the UI set drawn in the row above the hand; the card it is on is
//! the one whose kanji tile sits 24 pixels under it. The arrow blinks, so the tooltip is kept for a
//! few frames after the arrow was last seen, as long as the card's kanji is still on the screen.
//! The window has the colours of the game's own windows (cream, an orange band, a dark red line,
//! corner caps), the text is the HD font, and the kanji (or the emblem) is the art store's picture;
//! without the pack's card art it is the card's own symbol, from the cartridge image ([`picture_of`]).
//! What each symbol of a card is called and means is in `docs/re/data/cards.md`.

use crate::cards::{CARD_BASE, CURSOR_CODE, CardArt, TIP_PX};
use crate::font::{Font, MARGIN, TextCell};

/// One symbol of the cards: the code of the tile at the top left of its kanji in the UI set, the
/// reading (the first line, after the picture) and a short meaning (the second line). Only the
/// letters the HD font has: a-z, A-Z, digits, `-`, `.`, `,`, `?`, `!`.
pub(crate) struct Tip {
    pub code: u16,
    pub reading: &'static str,
    pub meaning: &'static str,
}

/// The seven symbols a card can carry (symbol 0 to 6 of `docs/re/data/cards.md`).
pub(crate) const TIPS: [Tip; 7] = [
    Tip { code: 0xF4, reading: "Kai", meaning: "World" },
    Tip { code: 0xF8, reading: "Kami", meaning: "God" },
    Tip { code: 0xF2, reading: "Ma", meaning: "Demon" },
    Tip { code: 0xF6, reading: "Waku", meaning: "Doubt" },
    Tip { code: 0xFA, reading: "Ginyu", meaning: "Force" },
    Tip { code: 0xF0, reading: "Hitsu", meaning: "Sure" },
    Tip { code: 0xFC, reading: "Chou", meaning: "Super" },
];

/// The reading and the meaning of each of the seven symbols, symbol 0 to 6, as the tooltip says them: the HD Cards screen
/// of the menus says the same words.
#[must_use]
pub fn symbol_words() -> [(&'static str, &'static str); 7] {
    std::array::from_fn(|symbol| (TIPS[symbol].reading, TIPS[symbol].meaning))
}

/// The symbol 必, whose ink is colour 1 on a dark square; the other kanji are colour 3 on a light one.
const LIGHT_INK: u16 = 0xF0;
/// The emblem, a picture of three colours.
const EMBLEM: u16 = 0xFA;
/// The emblem's colours 1, 2 and 3 on a card.
const EMBLEM_COLOURS: [[u8; 3]; 3] = [[0xFF; 3], [0xFF, 0x8B, 0x00], [0; 3]];

/// The tooltip picture of the symbol whose top left tile is `code`, from the tiles of the cartridge image `rom`: the
/// 14 x 14 pixels inside its ring, [`TIP_PX`] art pixels square. `None` when the image is too short.
pub(crate) fn picture_of(rom: &[u8], code: u16) -> Option<Vec<u8>> {
    // The lower half of a symbol is 14 tiles on; 必 has its own place (14 tiles on is a ball's)
    let under = if code == LIGHT_INK { 0x12D } else { code + 14 };
    let mut quad = [[0_u16; 8]; 4];
    for (words, code) in quad.iter_mut().zip([code, code + 1, under, under + 1]) {
        *words = crate::font::tile_words(rom, code)?;
    }
    let pixel = |x: usize, y: usize| {
        let word = quad[y / 8 * 2 + x / 8][y % 8];
        let bit = 7 - x % 8;
        (word >> bit & 1 | (word >> (8 + bit) & 1) << 1) as usize
    };
    let ink = if code == LIGHT_INK { 1 } else { 3 };
    let edge = TIP_PX / PICTURE as usize;
    let mut rgba = Vec::with_capacity(TIP_PX * TIP_PX * 4);
    for y in 0..TIP_PX {
        for x in 0..TIP_PX {
            let colour = pixel(x / edge + 1, y / edge + 1);
            let shown = match colour {
                0 => None,
                _ if code == EMBLEM => Some(EMBLEM_COLOURS[colour - 1]),
                _ => (colour == ink).then_some(INK),
            };
            let [r, g, b] = shown.unwrap_or_default();
            rgba.extend([r, g, b, if shown.is_some() { 255 } else { 0 }]);
        }
    }
    Some(rgba)
}

/// Draws that follow the cursor for this many frames after it was last seen.
const KEEP: u32 = 48;
/// The cards of a hand and the width of one, in pixels: the hand spans five of them, whatever is
/// hidden of it at the moment.
const HAND_CARDS: i32 = 5;
const CARD_WIDTH: i32 = 32;
/// The original's own message for a favourite card ("Attack everyone!", seen with the pick
/// cursor on a card whose kanji is the fighter's class) opens a window to the right of that card
/// that covers the cards after it; its top edge is 7 pixels above the cursor's tile row. The
/// tooltip never reaches into it: it ends this many pixels above the cursor's tile row.
const ABOVE_CURSOR: i32 = 9;
/// How far above the cursor's row the words of a list over the hand are looked for: below the party's panel.
const LIST_REACH: i32 = 80;
/// The kanji tile is this many pixels under the cursor tile.
const BELOW: i32 = 24;
/// Pixels of the frame (cream edge, orange band, dark red line) and of padding inside it.
const FRAME: i32 = 4;
const PAD: i32 = 3;
const PICTURE: i32 = 14;
/// Pixels of a character cell, and from one line to the next.
const LINE: i32 = 8;
const PITCH: i32 = 9;
/// The height of the two lines.
const TEXT: i32 = PITCH + LINE;

const CREAM: [u8; 3] = [0xFF, 0xEF, 0xCE];
const ORANGE: [u8; 3] = [0xFF, 0x52, 0x00];
const DARK: [u8; 3] = [0x84, 0x00, 0x00];
const INK: [u8; 3] = [0x00, 0x00, 0x31];

/// The tooltip being shown: the card's kanji cell, the cursor's row and the tint of the cursor
/// (a fade darkens it), and how many frames ago the cursor was seen.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Seen {
    kanji: (i32, i32),
    cursor_y: i32,
    tip: usize,
    white: [u8; 3],
    /// The right edge of the hand, in 1x pixels: its five cards from its left edge, or the last
    /// card tile on the screen when that is further right.
    hand_right: i32,
    age: u32,
}

/// The tooltip for the cards in `cells`, over the picture `rgba` (`width` pixels wide, `scale`
/// times the 1x frame). Does nothing without card art, a cursor or a card under it.
pub(crate) fn draw(font: &Font, rgba: &mut [u8], width: usize, scale: usize, cells: &[TextCell]) {
    let Some(cards) = font.cards() else { return };
    if !(2..=crate::MAX_SCALE as usize).contains(&scale) || cards.tips.is_empty() {
        return;
    }
    let Some(cursor) = cards.glyph_of(CURSOR_CODE) else { return };
    let tip_of = |cell: &TextCell| -> Option<usize> {
        let code = cards.code_of(cell.glyph)?;
        TIPS.iter().position(|tip| tip.code == code)
    };
    let found = cells.iter().filter(|cell| cell.glyph == cursor && cell.mask != 0).find_map(|c| {
        let kanji =
            cells.iter().find(|k| k.x == c.x && k.y == c.y + BELOW && k.glyph >= CARD_BASE)?;
        Some(Seen {
            kanji: (kanji.x, kanji.y),
            cursor_y: c.y,
            tip: tip_of(kanji)?,
            white: c.white?,
            hand_right: {
                let hand = || cells.iter().filter(|k| k.glyph >= CARD_BASE && k.y > c.y);
                let seen = hand().map(|k| k.x + 8).max().unwrap_or(0);
                // The original's message hides the cards after the one under the cursor: the
                // hand is as wide as its five cards, whatever shows
                let full = hand().map(|k| k.x).min().map_or(0, |x| x + HAND_CARDS * CARD_WIDTH);
                seen.max(full)
            },
            age: 0,
        })
    });
    let shown = {
        let mut seen = cards.seen.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match (found, seen.as_mut()) {
            (Some(now), _) => *seen = Some(now),
            (None, Some(last)) => {
                last.age += 1;
                // The card must still be there, under the same symbol
                let there = cells
                    .iter()
                    .any(|cell| (cell.x, cell.y) == last.kanji && tip_of(cell) == Some(last.tip));
                if last.age > KEEP || !there {
                    *seen = None;
                }
            }
            (None, None) => {}
        }
        *seen
    };
    if let Some(seen) = shown
        && !under_a_list(&seen, cells)
    {
        paint(font, cards, rgba, width, scale, &seen);
    }
}

/// A list of the original's is open above the hand (the attacks of a KI card, the enemies of an attack), where the
/// tooltip stands: the arrow stays on the chosen card, so the list's words tell.
fn under_a_list(seen: &Seen, cells: &[TextCell]) -> bool {
    let left = seen.hand_right - HAND_CARDS * CARD_WIDTH;
    let above = seen.cursor_y - LIST_REACH..seen.cursor_y;
    cells.iter().any(|cell| {
        cell.glyph < CARD_BASE && cell.mask != 0 && cell.x >= left && above.contains(&cell.y)
    })
}

/// A canvas over the picture: coordinates in pixels of the 1x frame (the window's), the colours
/// tinted by the cursor's white.
struct Canvas<'a> {
    rgba: &'a mut [u8],
    width: usize,
    height: usize,
    scale: usize,
    tint: [u8; 3],
}

impl Canvas<'_> {
    fn put(&mut self, x: i32, y: i32, colour: [u8; 3], alpha: u32) {
        if alpha == 0 || x < 0 || y < 0 || x as usize >= self.width || y as usize >= self.height {
            return;
        }
        let at = (y as usize * self.width + x as usize) * 4;
        for (channel, (&colour, &tint)) in colour.iter().zip(&self.tint).enumerate() {
            let ink = u32::from(colour) * u32::from(tint) / 255;
            let under = u32::from(self.rgba[at + channel]);
            self.rgba[at + channel] = ((under * (255 - alpha) + ink * alpha + 127) / 255) as u8;
        }
    }

    /// Fills the 1x pixels `x0..x1`, `y0..y1`.
    fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, colour: [u8; 3]) {
        let s = self.scale as i32;
        for y in y0 * s..y1 * s {
            for x in x0 * s..x1 * s {
                self.put(x, y, colour, 255);
            }
        }
    }

    /// A disc of radius `r` (1x pixels) at (`cx`, `cy`), anti-aliased, over `colour`.
    fn disc(&mut self, cx: f32, cy: f32, r: f32, colour: [u8; 3]) {
        let s = self.scale as f32;
        let (x0, x1) = (((cx - r - 1.0) * s) as i32, ((cx + r + 1.0) * s) as i32);
        let (y0, y1) = (((cy - r - 1.0) * s) as i32, ((cy + r + 1.0) * s) as i32);
        for y in y0..y1 {
            for x in x0..x1 {
                let (dx, dy) = ((x as f32 + 0.5) / s - cx, (y as f32 + 0.5) / s - cy);
                let edge = (r - (dx * dx + dy * dy).sqrt()) * s;
                let alpha = (edge + 0.5).clamp(0.0, 1.0);
                self.put(x, y, colour, (alpha * 255.0) as u32);
            }
        }
    }
}

fn paint(font: &Font, cards: &CardArt, rgba: &mut [u8], width: usize, scale: usize, seen: &Seen) {
    let tip = &TIPS[seen.tip];
    let chars = tip.reading.len().max(tip.meaning.len()) as i32;
    let inner_w = PICTURE + PAD + LINE * chars;
    let (win_w, win_h) = (inner_w + 2 * (FRAME + PAD), TEXT + 2 * (FRAME + PAD));
    let frame_w = (width / scale) as i32;
    // Left edge on the card's, kept within the hand's span (and the picture)
    let hand_right = seen.hand_right.min(frame_w);
    let win_x = (seen.kanji.0 - 8).min(hand_right - win_w).clamp(0, (frame_w - win_w).max(0));
    let win_y = seen.cursor_y - ABOVE_CURSOR - win_h;
    let height = rgba.len() / 4 / width;
    let mut canvas = Canvas { rgba, width, height, scale, tint: seen.white };
    // The frame: a cream edge, the orange band, the dark red line, the cream inside
    canvas.rect(win_x, win_y, win_x + win_w, win_y + win_h, CREAM);
    canvas.rect(win_x + 1, win_y + 1, win_x + win_w - 1, win_y + win_h - 1, ORANGE);
    canvas.rect(win_x + 3, win_y + 3, win_x + win_w - 3, win_y + win_h - 3, DARK);
    canvas.rect(win_x + FRAME, win_y + FRAME, win_x + win_w - FRAME, win_y + win_h - FRAME, CREAM);
    // The corner caps: an orange disc in a dark red ring over each corner
    for (cx, cy) in [
        (win_x + 3, win_y + 3),
        (win_x + win_w - 3, win_y + 3),
        (win_x + 3, win_y + win_h - 3),
        (win_x + win_w - 3, win_y + win_h - 3),
    ] {
        canvas.disc(cx as f32, cy as f32, 3.4, DARK);
        canvas.disc(cx as f32, cy as f32, 2.5, ORANGE);
    }
    let (left, top) = (win_x + FRAME + PAD, win_y + FRAME + PAD);
    // The kanji (or emblem), centred in its 14 x 14 box
    if let Some(picture) = cards.tip_picture(scale, tip.code) {
        let side = PICTURE as usize * scale;
        for py in 0..side {
            for px in 0..side {
                let pixel = &picture[(py * side + px) * 4..][..4];
                let at = (
                    (top + (TEXT - PICTURE) / 2) * scale as i32 + py as i32,
                    left * scale as i32 + px as i32,
                );
                canvas.put(at.1, at.0, [pixel[0], pixel[1], pixel[2]], u32::from(pixel[3]));
            }
        }
    }
    // The two lines of text, a character to a cell of 8 pixels
    let text_x = left + PICTURE + PAD;
    for (row, line) in [tip.reading, tip.meaning].into_iter().enumerate() {
        for (column, ch) in line.chars().enumerate() {
            let Some(mask) = font.char_mask(scale, ch) else { continue };
            let side = (8 + 2 * MARGIN) * scale;
            let origin = (
                (text_x + column as i32 * LINE - MARGIN as i32) * scale as i32,
                (top + row as i32 * PITCH - MARGIN as i32) * scale as i32,
            );
            for my in 0..side {
                for mx in 0..side {
                    let alpha = u32::from(mask[my * side + mx]);
                    canvas.put(origin.0 + mx as i32, origin.1 + my as i32, INK, alpha);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A font over a cartridge image with the UI tiles empty but for their own codes, with card art
    /// for the cursor tile and the kanji of Kami (`0xF8`) and its tooltip picture.
    fn font() -> (Font, u8, u8) {
        let mut rom = vec![0_u8; crate::font::FONT_OFFSET + 384 * 16];
        for code in 0..384 {
            rom[crate::font::FONT_OFFSET + code * 16 + 15] = (code % 250) as u8 + 1;
        }
        let tips =
            vec![(0xF8_u16, [0, 0, 49, 255].repeat(crate::cards::TIP_PX * crate::cards::TIP_PX))];
        let cards = CardArt::flat(&[CURSOR_CODE, 0xF8], tips);
        let font = Font::standard(&rom).unwrap().with_cards(&rom, cards).unwrap();
        (font, CARD_BASE, CARD_BASE + 1)
    }

    fn cell(x: i32, y: i32, glyph: u8) -> TextCell {
        TextCell {
            x,
            y,
            glyph,
            half: 0,
            clear: false,
            bold: false,
            layer: 0,
            fg: [0; 3],
            bg: [255; 3],
            mid: [255; 3],
            white: Some([255; 3]),
            mask: !0,
        }
    }

    const WIDTH: usize = 256 * 2;

    fn picture() -> Vec<u8> {
        vec![7_u8; WIDTH * 224 * 2 * 4]
    }

    /// Whether the picture holds any pixel the tooltip's window drew (its cream).
    fn drawn(rgba: &[u8]) -> bool {
        rgba.chunks(4).any(|p| p[..3] == CREAM)
    }

    #[test]
    fn the_tooltip_shows_over_the_card_under_the_cursor_and_stays_when_the_cursor_blinks() {
        let (font, cursor, kanji) = font();
        let cards = font.cards().unwrap();
        // The cursor at (88, 176), the card's kanji 24 pixels below it
        let both = [cell(88, 176, cursor), cell(88, 200, kanji)];
        let mut rgba = picture();
        draw(&font, &mut rgba, WIDTH, 2, &both);
        assert!(drawn(&rgba));
        // The window is above the cursor row and its left edge is the card's
        let rows: Vec<usize> =
            (0..224 * 2).filter(|&y| rgba[(y * WIDTH + 2 * 80 + 2) * 4..][..3] == CREAM).collect();
        assert!(rows.iter().all(|&y| y < 176 * 2), "above the cursor: {rows:?}");
        // The cursor blinks off: the card is still there, so the window stays
        let card_only = [cell(88, 200, kanji)];
        let mut rgba = picture();
        draw(&font, &mut rgba, WIDTH, 2, &card_only);
        assert!(drawn(&rgba), "kept while the cursor blinks");
        // ... but not for ever
        let mut gone = false;
        for _ in 0..=KEEP {
            let mut rgba = picture();
            draw(&font, &mut rgba, WIDTH, 2, &card_only);
            gone = !drawn(&rgba);
        }
        assert!(gone, "dropped after {KEEP} frames without the cursor");
        assert!(cards.seen.lock().unwrap().is_none());
    }

    #[test]
    fn the_originals_message_for_a_favourite_card_stays_visible_beside_the_tooltip() {
        let (font, cursor, kanji) = font();
        // The first card of the hand is under the cursor (arrow tile row 174, kanji 24 below).
        // The original's message window opens to its right, from x 112 and y 167 to the bottom,
        // and hides the other cards: only the first card is on screen. The tooltip must neither
        // reach into that window nor cover the command window to the left of the hand (x < 80)
        let cells = [cell(88, 174, cursor), cell(88, 198, kanji), cell(80, 198, CARD_BASE + 2)];
        let mut rgba = picture();
        draw(&font, &mut rgba, WIDTH, 2, &cells);
        assert!(drawn(&rgba));
        let tinted = |x: usize, y: usize| rgba[(y * WIDTH + x) * 4..][..3] == CREAM;
        let message = (112 * 2..WIDTH).any(|x| (167 * 2..224 * 2).any(|y| tinted(x, y)));
        assert!(!message, "the tooltip stays out of the message window");
        let command = (0..80 * 2).any(|x| (0..224 * 2).any(|y| tinted(x, y)));
        assert!(!command, "the tooltip stays off the command window");
    }

    #[test]
    fn a_list_that_opens_above_the_hand_takes_the_tooltip_away() {
        let (font, cursor, kanji) = font();
        // The first card was chosen: its arrow stays on it, and a list opens above the hand
        let card = [cell(80, 198, CARD_BASE + 2), cell(88, 198, kanji), cell(88, 174, cursor)];
        // A line of the list of the attacks, and the head of the list of the enemies
        for (x, y) in [(128, 98), (192, 143)] {
            let mut rgba = picture();
            draw(&font, &mut rgba, WIDTH, 2, &card);
            assert!(drawn(&rgba));
            let mut cells = card.to_vec();
            cells.push(cell(x, y, 1));
            let mut rgba = picture();
            draw(&font, &mut rgba, WIDTH, 2, &cells);
            assert!(!drawn(&rgba), "a text at {x}, {y}");
        }
        // The words of the command window, of the party's panel and of the favourite card's message are elsewhere
        let mut cells = card.to_vec();
        cells.extend([cell(24, 158, 1), cell(128, 72, 1), cell(128, 176, 1)]);
        let mut rgba = picture();
        draw(&font, &mut rgba, WIDTH, 2, &cells);
        assert!(drawn(&rgba));
    }

    #[test]
    fn no_tooltip_without_a_cursor_on_a_card_or_when_the_card_is_gone() {
        let (font, cursor, kanji) = font();
        // A cursor with no card under it (a dialogue's arrow), a card with no cursor
        for cells in [vec![cell(88, 176, cursor)], vec![cell(88, 200, kanji)]] {
            let mut rgba = picture();
            draw(&font, &mut rgba, WIDTH, 2, &cells);
            assert!(!drawn(&rgba));
        }
        // The cursor was on a card; the card is played, the window goes at once
        let mut rgba = picture();
        draw(&font, &mut rgba, WIDTH, 2, &[cell(88, 176, cursor), cell(88, 200, kanji)]);
        assert!(drawn(&rgba));
        let mut rgba = picture();
        draw(&font, &mut rgba, WIDTH, 2, &[]);
        assert!(!drawn(&rgba));
        // At scale 1 nothing is drawn
        let mut rgba = picture();
        draw(&font, &mut rgba, WIDTH, 1, &[cell(88, 176, cursor), cell(88, 200, kanji)]);
        assert!(!drawn(&rgba));
    }

    #[test]
    fn the_window_stays_within_the_hand_and_the_picture() {
        let (font, cursor, kanji) = font();
        // A hand of five cards from x 80 (their kanji 8 pixels in), the cursor on the last: the
        // window's right edge is the hand's (x 240)
        let mut cells: Vec<TextCell> =
            (0..5).map(|slot| cell(88 + 32 * slot, 198, kanji)).collect();
        cells.push(cell(80, 198, CARD_BASE + 2)); // the first card's frame
        cells.push(cell(88 + 32 * 4, 174, cursor));
        let mut rgba = picture();
        draw(&font, &mut rgba, WIDTH, 2, &cells);
        let columns: Vec<usize> = (0..WIDTH)
            .filter(|&x| (0..224 * 2).any(|y| rgba[(y * WIDTH + x) * 4..][..3] == CREAM))
            .collect();
        assert!(*columns.last().unwrap() < 2 * 240 + 2, "{columns:?}");
        assert!(*columns.last().unwrap() >= 2 * 240 - 4, "{columns:?}");
    }

    /// A cartridge image whose UI tiles are each their own, the ring of a symbol's square around them, with
    /// the pixel (`x`, `y`) of the symbol `code` in colour `colour`.
    fn rom_with(code: u16, (x, y): (usize, usize), colour: u8) -> Vec<u8> {
        let mut rom = vec![0_u8; crate::font::FONT_OFFSET + 384 * 16];
        for tile in 0..384 {
            rom[crate::font::FONT_OFFSET + tile * 16] = tile as u8;
            rom[crate::font::FONT_OFFSET + tile * 16 + 2] = (tile >> 8) as u8 + 1;
        }
        let under = if code == LIGHT_INK { 0x12D } else { code + 14 };
        let tile = if y < 8 { code } else { under } + (x / 8) as u16;
        let at = crate::font::FONT_OFFSET + usize::from(tile) * 16 + y % 8 * 2;
        rom[at] = (colour & 1) << (7 - x % 8);
        rom[at + 1] = (colour >> 1) << (7 - x % 8);
        rom
    }

    #[test]
    fn without_a_pack_the_tooltip_names_the_card_and_the_cards_stay_as_drawn() {
        let rom = rom_with(0xF8, (4, 5), 3);
        let font = Font::standard_with_pack(&rom, None).unwrap();
        let cards = font.cards().expect("the hand is read without art");
        let (cursor, kanji) = (cards.glyph_of(CURSOR_CODE).unwrap(), cards.glyph_of(0xF8).unwrap());
        // The frame tells the span of the hand
        assert!(cards.glyph_of(0x92).is_some());
        // The card's tiles draw nothing over the original's
        let mut rgba = picture();
        cards.draw(&mut rgba, WIDTH, 2, &cell(88, 200, kanji));
        assert_eq!(rgba, picture());
        let mut rgba = picture();
        draw(&font, &mut rgba, WIDTH, 2, &[cell(88, 176, cursor), cell(88, 200, kanji)]);
        assert!(drawn(&rgba));
        // The plain font has no tooltip: the pack's absence is said by `standard_with_pack`
        assert!(Font::standard(&rom).unwrap().cards().is_none());
    }

    #[test]
    fn the_picture_of_a_symbol_is_its_ink_inside_the_ring() {
        let at = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] {
            let edge = TIP_PX / 14;
            let at = ((y - 1) * edge * TIP_PX + (x - 1) * edge) * 4;
            rgba[at..at + 4].try_into().unwrap()
        };
        let ink = [INK[0], INK[1], INK[2], 255];
        // A kanji's ink is colour 3, in the upper half and in the lower one
        for (x, y) in [(4, 5), (12, 13)] {
            let rgba = picture_of(&rom_with(0xF8, (x, y), 3), 0xF8).unwrap();
            assert_eq!(rgba.len(), TIP_PX * TIP_PX * 4);
            assert_eq!(at(&rgba, x, y), ink);
            assert_eq!(at(&rgba, x - 1, y)[3], 0);
        }
        let ground = picture_of(&rom_with(0xF8, (4, 5), 1), 0xF8).unwrap();
        assert_eq!(at(&ground, 4, 5)[3], 0, "colour 1 is the ground");
        // The ink of the light kanji is colour 1, and its lower half is elsewhere
        let light = picture_of(&rom_with(LIGHT_INK, (3, 12), 1), LIGHT_INK).unwrap();
        assert_eq!(at(&light, 3, 12), ink);
        // The emblem keeps its three colours
        let emblem = picture_of(&rom_with(EMBLEM, (9, 9), 2), EMBLEM).unwrap();
        assert_eq!(at(&emblem, 9, 9), [0xFF, 0x8B, 0x00, 255]);
        assert!(picture_of(&[0; 100], 0xF8).is_none());
    }

    #[test]
    fn every_symbol_has_text_the_font_can_draw() {
        let rom = vec![0_u8; crate::font::FONT_OFFSET + 384 * 16];
        let font = Font::standard(&rom).unwrap();
        for tip in &TIPS {
            for ch in tip.reading.chars().chain(tip.meaning.chars()) {
                assert!(font.char_mask(2, ch).is_some(), "{} has no glyph for {ch:?}", tip.reading);
            }
        }
        let mut codes: Vec<u16> = TIPS.iter().map(|tip| tip.code).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), 7, "seven distinct symbols");
    }
}
