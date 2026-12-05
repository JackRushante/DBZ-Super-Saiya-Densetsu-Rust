//! Porunga's wishes: the HD window over the original's wish list and its fighter choice. The original stays in charge
//! (its cursor, its wishes and their effects); the screen draws what its state says, on a ground of its own that hides
//! the battle's windows.

use crate::draw::{Align, DrawList, Op, Rect};
use crate::layout::{CURSOR_HEIGHT, LARGE_TEXT, LINE, SMALL_TEXT, fit, palette};
use crate::numbers::bp_text;
use crate::view::{Member, Picture};

use super::parts::{ground, message_window};

/// The wishes, in the order of the original's list.
pub const WISHES: [(&str, &str); 3] = [
    ("All KI cards", "Every card of the hand becomes a KI card."),
    ("Level up", "One fighter gains a level."),
    ("Weaken the enemies", "Takes HP off every enemy."),
];

/// What the wish screen shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wishing {
    /// The list: the wish under the cursor (`None` before the original has a cursor), and the wishes already made.
    List { cursor: Option<u8>, made: [bool; 3] },
    /// The fighter of the level wish: the party in the original's order and the row under its cursor.
    Fighter { party: Vec<Member>, cursor: u8 },
    /// A wish under way, with the wishes already made.
    Granting { made: [bool; 3] },
}

/// The screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WishView {
    pub state: Wishing,
    /// The wishes Porunga still grants.
    pub left: u8,
    /// The original's message over the wish, when one waits.
    pub message: Option<(String, bool)>,
}

const WINDOW: Rect = Rect::new(256.0, 64.0, 768.0, 440.0);
const MESSAGE: Rect = Rect::new(256.0, 520.0, 768.0, 130.0);
const HINTS: Rect = Rect::new(256.0, 662.0, 768.0, 48.0);

/// The wish screen.
#[must_use]
pub fn wish_screen(view: &WishView) -> DrawList {
    let mut list = DrawList::new();
    ground(&mut list);
    list.push(Op::Window { rect: WINDOW });
    let left = WINDOW.x + 34.0;
    let right = WINDOW.right() - 34.0;
    let title = match view.state {
        Wishing::Fighter { .. } => "Level up: who?",
        _ => "Porunga's wishes",
    };
    list.text(left, 106.0, title, LARGE_TEXT, palette::BLACK, Align::Left);
    let count = format!("Wishes left: {}", view.left);
    list.text(right, 106.0, &count, SMALL_TEXT, palette::DARK_RED, Align::Right);
    list.fill(Rect::new(left, 132.0, right - left, LINE), palette::DARK_RED);
    match &view.state {
        Wishing::List { cursor, made } => wishes(&mut list, *cursor, *made),
        Wishing::Granting { made } => wishes(&mut list, None, *made),
        Wishing::Fighter { party, cursor } => fighters(&mut list, party, *cursor),
    }
    let (text, more) = match (&view.message, &view.state) {
        (Some((text, more)), _) => (text.clone(), *more),
        (None, Wishing::List { cursor, .. }) => (
            cursor
                .and_then(|row| WISHES.get(usize::from(row)))
                .map_or_else(|| "Make your wish.".to_owned(), |wish| wish.1.to_owned()),
            false,
        ),
        (None, Wishing::Fighter { .. }) => (WISHES[1].1.to_owned(), false),
        (None, Wishing::Granting { .. }) => ("Porunga grants the wish.".to_owned(), false),
    };
    message_window(&mut list, MESSAGE, None, &text, more);
    list.push(Op::Window { rect: HINTS });
    list.text(left, HINTS.middle_y(), "A  Choose", SMALL_TEXT, palette::DARK_RED, Align::Left);
    list
}

fn wishes(list: &mut DrawList, cursor: Option<u8>, made: [bool; 3]) {
    for (row, (name, _)) in WISHES.iter().enumerate() {
        let y = 192.0 + 86.0 * row as f32;
        if cursor == Some(row as u8) {
            list.push(Op::Cursor { x: WINDOW.x + 34.0, y: y - CURSOR_HEIGHT / 2.0 });
        }
        let colour = if made[row] { palette::GREY } else { palette::BLACK };
        let line = format!("{}. {name}", row + 1);
        list.text(WINDOW.x + 62.0, y, &line, LARGE_TEXT, colour, Align::Left);
        if made[row] {
            let right = WINDOW.right() - 34.0;
            list.text(right, y, "Made", SMALL_TEXT, palette::DARK_RED, Align::Right);
        }
    }
}

/// The party with its figures; five rows fit, so a longer party scrolls with the cursor.
fn fighters(list: &mut DrawList, party: &[Member], cursor: u8) {
    let first = usize::from(cursor).saturating_sub(4).min(party.len().saturating_sub(5));
    for (row, member) in party.iter().enumerate().skip(first).take(5) {
        let y = 174.0 + 66.0 * (row - first) as f32;
        let x = WINDOW.x + 34.0;
        if row == usize::from(cursor) {
            list.push(Op::Cursor { x, y: y - CURSOR_HEIGHT / 2.0 });
        }
        list.push(Op::Portrait {
            rect: Rect::new(x + 24.0, y - 28.0, 56.0, 56.0),
            picture: member.face.map(Picture::Face),
        });
        let name = fit(&member.name, LARGE_TEXT, 180.0);
        list.text(x + 96.0, y - 12.0, &name, LARGE_TEXT, palette::BLACK, Align::Left);
        let level = format!("LV {}", member.level);
        list.text(x + 96.0, y + 18.0, &level, SMALL_TEXT, palette::DARK_RED, Align::Left);
        let hp = format!("HP {}/{}", member.hp, member.max_hp);
        list.text(x + 292.0, y - 12.0, &hp, 22.0, palette::BLACK, Align::Left);
        let ki = format!("KI {}/{}", member.ki, member.max_ki);
        list.text(x + 292.0, y + 16.0, &ki, 22.0, palette::BLACK, Align::Left);
        let bp = format!("BP {}", bp_text(member.bp));
        list.text(WINDOW.right() - 34.0, y, &bp, 22.0, palette::BLACK, Align::Right);
    }
}
