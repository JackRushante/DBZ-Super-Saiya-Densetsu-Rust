//! The parts the screens over the original's own windows share (the shop, Porunga's wishes, the Dragon Radar, the
//! title): the ground, the money, the message window and the two answers of a question.

use super::wrap;
use crate::draw::{Align, Color, DrawList, Op, Rect};
use crate::layout::{ADVANCE, LARGE_TEXT, LINE, palette, text_width};
use crate::view::Picture;

/// The plain ground of a screen that stands over one of the original's: a deep brown, opaque, so that none of the
/// original's windows is seen beside the HD ones.
const GROUND: Color = Color::rgb(0x2A, 0x14, 0x0C);

/// Covers the whole screen with the ground.
pub(super) fn ground(list: &mut DrawList) {
    list.fill(Rect::new(0.0, 0.0, crate::layout::WIDTH, crate::layout::HEIGHT), GROUND);
}

/// A sum of money as every HD screen writes it: the figure without leading zeros, then the unit the original's
/// messages name.
pub(super) fn money(zeni: u16) -> String {
    format!("{zeni} Zeni")
}

/// A window with the original's message: the speaker's face when there is one, the text wrapped to the window (three
/// lines at most) and the mark of a page that waits for A.
pub(super) fn message_window(
    list: &mut DrawList,
    rect: Rect,
    face: Option<u8>,
    text: &str,
    more: bool,
) {
    list.push(Op::Window { rect });
    let mut left = rect.x + 30.0;
    if let Some(face) = face {
        let picture = Rect::new(rect.x + 22.0, rect.y + 22.0, 72.0, 72.0);
        list.push(Op::Portrait { rect: picture, picture: Some(Picture::Face(face)) });
        left = picture.right() + 22.0;
    }
    let chars = ((rect.right() - 30.0 - left) / (ADVANCE * LARGE_TEXT)).floor() as usize;
    for (line, words) in wrap(text, chars).into_iter().take(3).enumerate() {
        let y = rect.y + 34.0 + 38.0 * line as f32;
        list.text(left, y, &words, LARGE_TEXT, palette::BLACK, Align::Left);
    }
    if more {
        list.push(Op::CursorDown { x: rect.right() - 40.0, y: rect.bottom() - 34.0 });
    }
}

/// The width of an answer's cell, for the short ones; a long answer has a wider one.
const CHIP_WIDTH: f32 = 140.0;

/// The two answers of a question side by side, centred on (`centre`, `middle`), the chosen one in the orange cell.
pub(super) fn choice_chips(
    list: &mut DrawList,
    centre: f32,
    middle: f32,
    answers: [&str; 2],
    choice: u8,
) {
    let width =
        answers.iter().map(|label| text_width(label, LARGE_TEXT) + 40.0).fold(CHIP_WIDTH, f32::max);
    let apart = width / 2.0 + 20.0;
    for (index, label) in answers.into_iter().enumerate() {
        let x = centre + if index == 0 { -apart } else { apart };
        let on = usize::from(choice) == index;
        if on {
            let chip = Rect::new(x - width / 2.0, middle - 22.0, width, 44.0);
            list.fill(chip, palette::ORANGE);
            list.push(Op::Outline { rect: chip, width: LINE, color: palette::DARK_RED });
        }
        let colour = if on { palette::CREAM } else { palette::BLACK };
        list.text(x, middle, label, LARGE_TEXT, colour, Align::Centre);
    }
}
