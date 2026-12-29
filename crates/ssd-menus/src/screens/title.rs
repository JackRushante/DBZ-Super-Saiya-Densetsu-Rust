//! The title's menu and the question after a slot of Continue, over the original's own title, which stays in charge.
//! The title menu keeps the title's art and covers its two labels; the question is a screen of its own with the party of
//! the slot that was read.

use crate::draw::{Align, DrawList, Op, Rect};
use crate::layout::{CURSOR_HEIGHT, LARGE_TEXT, LINE, SMALL_TEXT, fit, palette};
use crate::numbers::bp_text;
use crate::options::video::Aspect;
use crate::view::{Member, Picture};

use super::parts::{choice_chips, money};

/// The window over the title's two labels, at the foot of the picture and above the host's hints.
const MENU: Rect = Rect::new(260.0, 562.0, 760.0, 80.0);

/// The title menu: "New game" and "Continue" side by side, as the original sets them (Left and Right move the cursor),
/// with the cursor on `cursor` (0 New game, 1 Continue).
#[must_use]
pub fn title_menu(cursor: u8, aspect: Aspect) -> DrawList {
    let mut list = DrawList::new();
    list.push(Op::Window { rect: super::over_picture(MENU, aspect) });
    for (index, (x, label)) in [(380.0, "New game"), (720.0, "Continue")].into_iter().enumerate() {
        if usize::from(cursor) == index {
            list.push(Op::Cursor { x: x - 32.0, y: MENU.middle_y() - CURSOR_HEIGHT / 2.0 });
        }
        list.text(x, MENU.middle_y(), label, LARGE_TEXT, palette::BLACK, Align::Left);
    }
    list
}

/// What the "Load game?" screen shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadView {
    /// The party of the slot, in order.
    pub party: Vec<Member>,
    pub zeni: u16,
    /// The answer under the original's cursor: 0 Yes and 1 No.
    pub choice: u8,
}

const WINDOW: Rect = Rect::new(176.0, 30.0, 928.0, 590.0);
const LEFT: f32 = 206.0;
const RIGHT: f32 = 1074.0;
/// The rows of the party: five as large as this, a longer party closer.
const ROW: f32 = 76.0;
const ROWS_TOP: f32 = 148.0;
const ROWS_HEIGHT: f32 = 380.0;

/// The question before a slot is loaded.
#[must_use]
pub fn load_screen(view: &LoadView) -> DrawList {
    let mut list = DrawList::new();
    list.fill(crate::layout::COVER, palette::BLACK);
    list.push(Op::Window { rect: WINDOW });
    list.text(LEFT, 69.0, "Continue", LARGE_TEXT, palette::BLACK, Align::Left);
    list.text(RIGHT, 69.0, &money(view.zeni), SMALL_TEXT, palette::DARK_RED, Align::Right);
    list.fill(Rect::new(LEFT, 96.0, RIGHT - LEFT, LINE), palette::DARK_RED);
    for (x, title) in [(430.0, "LV"), (520.0, "HP"), (700.0, "KI")] {
        list.text(x, 122.0, title, SMALL_TEXT, palette::DARK_RED, Align::Left);
    }
    list.text(RIGHT, 122.0, "BP", SMALL_TEXT, palette::DARK_RED, Align::Right);
    let pitch = (ROWS_HEIGHT / view.party.len().max(1) as f32).min(ROW);
    let side = (pitch - 8.0).min(60.0);
    for (index, member) in view.party.iter().enumerate() {
        let middle = ROWS_TOP + pitch * index as f32 + pitch / 2.0;
        list.push(Op::Portrait {
            rect: Rect::new(LEFT, middle - side / 2.0, side, side),
            picture: member.face.map(Picture::Face),
        });
        let name = fit(&member.name, LARGE_TEXT, 150.0);
        list.text(LEFT + 70.0, middle, &name, LARGE_TEXT, palette::BLACK, Align::Left);
        let level = member.level.to_string();
        list.text(430.0, middle, &level, 24.0, palette::BLACK, Align::Left);
        let hp = format!("{}/{}", member.hp, member.max_hp);
        list.text(520.0, middle, &hp, 24.0, palette::BLACK, Align::Left);
        let ki = format!("{}/{}", member.ki, member.max_ki);
        list.text(700.0, middle, &ki, 24.0, palette::BLACK, Align::Left);
        list.text(RIGHT, middle, &bp_text(member.bp), 24.0, palette::BLACK, Align::Right);
    }
    list.fill(Rect::new(LEFT, 536.0, RIGHT - LEFT, LINE), palette::DARK_RED);
    list.text(LEFT, 578.0, "Load this game?", LARGE_TEXT, palette::BLACK, Align::Left);
    choice_chips(&mut list, 900.0, 578.0, ["Yes", "No"], view.choice);
    let help = Rect::new(176.0, 636.0, 928.0, 60.0);
    list.push(Op::Window { rect: help });
    list.text(
        LEFT,
        help.middle_y(),
        "Left/Right  Choose",
        SMALL_TEXT,
        palette::DARK_RED,
        Align::Left,
    );
    list.text(420.0, help.middle_y(), "A  OK", SMALL_TEXT, palette::DARK_RED, Align::Left);
    list
}
