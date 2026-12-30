//! The question about fighters who kept the battle power of a transformation, over the map: why, each with his battle power
//! now and as it would be, and the two answers.

use super::parts::choice_chips;
use crate::draw::{Align, DrawList, Op, Rect};
use crate::layout::{LARGE_TEXT, LINE, SMALL_TEXT, palette};
use crate::numbers::bp_text;

/// A fighter of the question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerLine {
    pub name: String,
    pub now: u64,
    pub after: u64,
}

/// What the question shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerView {
    pub lines: Vec<PowerLine>,
    /// The cursor is on "Restore", else on "Keep it".
    pub restore: bool,
}

const LEFT: f32 = 250.0;
const WIDTH: f32 = 780.0;
const PAD: f32 = 36.0;
/// The right edges of the two columns of numbers.
const NOW: f32 = 760.0;
const AFTER: f32 = LEFT + WIDTH - PAD;
const TEXT: f32 = 24.0;
const ROW: f32 = 42.0;

#[must_use]
pub fn power_screen(view: &PowerView) -> DrawList {
    let mut list = DrawList::new();
    let rows = ROW * view.lines.len() as f32;
    let height = 330.0 + rows;
    let window = Rect::new(LEFT, (720.0 - height) / 2.0, WIDTH, height);
    list.push(Op::Window { rect: window });
    let (x, y) = (window.x + PAD, window.y);
    list.text(x, y + 40.0, "Restore the battle power?", LARGE_TEXT, palette::BLACK, Align::Left);
    let who = match view.lines.as_slice() {
        [one] => format!("{} kept the battle power of a transformation", one.name),
        _ => "These fighters kept the battle power of a transformation".to_owned(),
    };
    for (line, text) in [&who, "after a knockout, a bug fixed in 0.7.15."].into_iter().enumerate() {
        let y = y + 86.0 + 30.0 * line as f32;
        list.text(x, y, text, TEXT, palette::BLACK, Align::Left);
    }
    for (right, title) in [(NOW, "Now"), (AFTER, "Restored")] {
        list.text(right, y + 158.0, title, SMALL_TEXT, palette::DARK_RED, Align::Right);
    }
    list.fill(Rect::new(x, y + 172.0, AFTER - x, LINE), palette::DARK_RED);
    for (row, line) in view.lines.iter().enumerate() {
        let y = y + 198.0 + ROW * row as f32;
        list.text(x, y, &line.name, LARGE_TEXT, palette::BLACK, Align::Left);
        for (right, bp) in [(NOW, line.now), (AFTER, line.after)] {
            list.text(right, y, &bp_text(bp), LARGE_TEXT, palette::BLACK, Align::Right);
        }
    }
    let foot = y + 198.0 + rows;
    let centre = window.x + window.w / 2.0;
    choice_chips(&mut list, centre, foot + 24.0, ["Restore", "Keep it"], u8::from(!view.restore));
    let small = [
        (72.0, "Your save changes only when you save the game."),
        (100.0, "Left/Right  Choose   A  OK   B  Ask me next time"),
    ];
    for (down, text) in small {
        list.text(centre, foot + down, text, SMALL_TEXT, palette::DARK_RED, Align::Centre);
    }
    list
}
