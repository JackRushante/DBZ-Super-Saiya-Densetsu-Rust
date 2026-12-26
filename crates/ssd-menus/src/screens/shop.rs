//! The HD shop: the shopkeeper's window over the original's shop, which stays in charge. The screen draws what the
//! original's state says (its list, its cursor, its message and its question) and writes nothing. It stands on a ground
//! of its own, so nothing of the original's windows shows around it.

use crate::draw::{Align, DrawList, Op, Rect};
use crate::layout::{
    CURSOR_HEIGHT, LARGE_TEXT, LINE, PORTRAIT_FRAME, SMALL_TEXT, fit, palette, text_width,
};
use crate::view::Picture;

use super::parts::{choice_chips, ground, message_window, money};

/// The entries of one page of the original's lists: three rows of two.
pub const PAGE: usize = 6;

/// Which list the shop shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trade {
    Buy,
    Sell,
}

/// One entry of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub object: u8,
    pub name: String,
    /// The price the shop asks or pays; `None` for an object it does not take.
    pub price: Option<u16>,
    /// The units of the bag's stack (the Sell list); `None` on the Buy list.
    pub units: Option<u16>,
}

/// The message the original shows, with the question under it when it asks one.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Message {
    /// The text as one sentence (the screen wraps it).
    pub text: String,
    /// The page waits for A.
    pub more: bool,
    /// The two answers of a question, and the one under the cursor.
    pub question: Option<([&'static str; 2], u8)>,
}

/// How many units the trade is for, while the player chooses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Count {
    pub units: u16,
    /// The most there can be.
    pub max: u16,
    /// The money the units give or cost, and the money the player has after them.
    pub zeni: u16,
    pub after: u16,
    /// The money after them is the most the game holds.
    pub full: bool,
}

/// What the shop screen shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShopView {
    /// The shopkeeper's name; empty for a shop with nobody in it.
    pub keeper: String,
    /// The shopkeeper's face.
    pub face: Option<u8>,
    pub zeni: u16,
    /// The list, once the original shows one.
    pub list: Option<Trade>,
    /// The entries of the whole list.
    pub entries: Vec<Entry>,
    /// The entry under the cursor.
    pub cursor: usize,
    /// The help of the object under the cursor.
    pub help: Vec<String>,
    /// The units of it the bag holds.
    pub held: u32,
    /// The counter, in the place of the message.
    pub count: Option<Count>,
    pub message: Message,
}

const LEFT: f32 = 176.0;
const WIDTH: f32 = 928.0;
const HEADER: Rect = Rect::new(LEFT, 22.0, WIDTH, 84.0);
const LIST: Rect = Rect::new(LEFT, 120.0, 608.0, 360.0);
const DETAIL: Rect = Rect::new(798.0, 120.0, 306.0, 360.0);
const MESSAGE: Rect = Rect::new(LEFT, 494.0, WIDTH, 144.0);
const HINTS: Rect = Rect::new(LEFT, 652.0, WIDTH, 52.0);
const ROW_TOP: f32 = 190.0;
const ROW_HEIGHT: f32 = 86.0;
const COLUMN: f32 = 280.0;

/// The shop screen.
#[must_use]
pub fn shop_screen(view: &ShopView) -> DrawList {
    let mut list = DrawList::new();
    ground(&mut list);
    header(&mut list, view);
    if let Some(trade) = view.list {
        entries(&mut list, view, trade);
        detail(&mut list, view);
    }
    if let (Some(trade), Some(count)) = (view.list, view.count) {
        counter(&mut list, trade, count);
        hints(&mut list, view);
        return list;
    }
    message_window(&mut list, MESSAGE, None, &view.message.text, view.message.more);
    if let Some((answers, choice)) = view.message.question {
        choice_chips(&mut list, MESSAGE.right() - 200.0, MESSAGE.bottom() - 44.0, answers, choice);
    }
    hints(&mut list, view);
    list
}

fn header(list: &mut DrawList, view: &ShopView) {
    list.push(Op::Window { rect: HEADER });
    // A face only for a keeper whose picture is a corner face (a data pack's shop may give one).
    let mut left = LEFT + 28.0;
    if let Some(face) = view.face {
        let rect = Rect::new(LEFT + 22.0, HEADER.y + 14.0, 56.0, 56.0);
        list.push(Op::Portrait { rect, picture: Some(Picture::Face(face)) });
        left = LEFT + 94.0;
    }
    let middle = HEADER.middle_y();
    // With nobody behind the counter the window says what the place is.
    let title = if view.keeper.is_empty() { "Shop" } else { &view.keeper };
    let name = fit(title, LARGE_TEXT, 300.0);
    list.text(left, middle, &name, LARGE_TEXT, palette::BLACK, Align::Left);
    let right = HEADER.right() - 28.0;
    list.text(right, middle, &money(view.zeni), LARGE_TEXT, palette::BLACK, Align::Right);
}

fn entries(list: &mut DrawList, view: &ShopView, trade: Trade) {
    list.push(Op::Window { rect: LIST });
    let left = LIST.x + 28.0;
    let right = LIST.right() - 28.0;
    let title = match trade {
        Trade::Buy => "Buy",
        Trade::Sell => "Sell",
    };
    list.text(left, 152.0, title, LARGE_TEXT, palette::BLACK, Align::Left);
    let pages = view.entries.len().div_ceil(PAGE).max(1);
    let page = view.cursor / PAGE;
    let footer = format!("Page {}/{pages}", page + 1);
    list.text(right, 152.0, &footer, SMALL_TEXT, palette::DARK_RED, Align::Right);
    list.fill(Rect::new(left, 174.0, right - left, LINE), palette::DARK_RED);
    for (slot, entry) in view.entries.iter().skip(page * PAGE).take(PAGE).enumerate() {
        let x = left + (slot % 2) as f32 * (COLUMN + 4.0);
        let y = ROW_TOP + (slot / 2) as f32 * ROW_HEIGHT;
        let on = page * PAGE + slot == view.cursor;
        if on {
            list.push(Op::Cursor { x: x - 8.0, y: y + 20.0 - CURSOR_HEIGHT / 2.0 });
        }
        let colour = if entry.price.is_some() { palette::BLACK } else { palette::GREY };
        let name = fit(&entry.name, LARGE_TEXT, COLUMN - 24.0);
        list.text(x + 18.0, y + 20.0, &name, LARGE_TEXT, colour, Align::Left);
        let price = entry.price.map_or_else(|| "Not bought".to_owned(), money);
        list.text(x + 18.0, y + 52.0, &price, 22.0, palette::DARK_RED, Align::Left);
        if let Some(units) = entry.units {
            let units = format!("\u{d7}{units:02}");
            list.text(x + COLUMN - 24.0, y + 52.0, &units, 22.0, palette::DARK_RED, Align::Right);
        }
    }
}

fn detail(list: &mut DrawList, view: &ShopView) {
    list.push(Op::Window { rect: DETAIL });
    let Some(entry) = view.entries.get(view.cursor) else { return };
    let picture = Rect::new(DETAIL.x + (DETAIL.w - 132.0) / 2.0, DETAIL.y + 20.0, 132.0, 132.0);
    list.push(Op::Portrait { rect: picture, picture: Some(Picture::Object(entry.object)) });
    let price = Rect::new(picture.x, picture.bottom() + 4.0, picture.w, 40.0);
    list.fill(price, palette::PRICE);
    list.push(Op::Outline { rect: price, width: PORTRAIT_FRAME, color: palette::BLACK });
    if let Some(figure) = entry.price {
        list.text(
            price.x + price.w / 2.0,
            price.middle_y(),
            &money(figure),
            LARGE_TEXT,
            palette::PRICE_DIGITS,
            Align::Centre,
        );
    }
    let left = DETAIL.x + 22.0;
    let room = DETAIL.w - 44.0;
    let mut y = price.bottom() + 30.0;
    for line in view.help.iter().take(3) {
        list.text(left, y, &fit(line, 22.0, room), 22.0, palette::BLACK, Align::Left);
        y += 30.0;
    }
    let held = format!("In bag: {}", view.held);
    list.text(left, DETAIL.bottom() - 26.0, &held, SMALL_TEXT, palette::DARK_RED, Align::Left);
}

/// The counter: how many of the object under the cursor, between the arrows that change it, and what they come to.
fn counter(list: &mut DrawList, trade: Trade, count: Count) {
    list.push(Op::Window { rect: MESSAGE });
    let left = MESSAGE.x + 30.0;
    let (ask, sum) = match trade {
        Trade::Buy => ("How many do you buy?", format!("You pay {}", money(count.zeni))),
        Trade::Sell => ("How many do you sell?", format!("You get {}", money(count.zeni))),
    };
    list.text(left, MESSAGE.y + 36.0, ask, LARGE_TEXT, palette::BLACK, Align::Left);
    let chip = Rect::new(left + 40.0, MESSAGE.y + 72.0, 220.0, 48.0);
    list.fill(chip, palette::ORANGE);
    list.push(Op::Outline { rect: chip, width: LINE, color: palette::DARK_RED });
    let (centre, middle) = (chip.x + chip.w / 2.0, chip.middle_y());
    let units = format!("{} / {}", count.units, count.max);
    list.text(centre, middle, &units, LARGE_TEXT, palette::CREAM, Align::Centre);
    let y = middle - CURSOR_HEIGHT / 2.0;
    list.push(Op::Arrow { x: chip.x - 34.0, y, left: true });
    list.push(Op::Arrow { x: chip.right() + 16.0, y, left: false });
    let right = MESSAGE.right() - 30.0;
    list.text(right, chip.y + 8.0, &sum, LARGE_TEXT, palette::BLACK, Align::Right);
    let after = if count.full {
        format!("You will have {}, the most there can be", money(count.after))
    } else {
        format!("You will have {}", money(count.after))
    };
    list.text(right, chip.bottom() - 4.0, &after, SMALL_TEXT, palette::DARK_RED, Align::Right);
}

fn hints(list: &mut DrawList, view: &ShopView) {
    list.push(Op::Window { rect: HINTS });
    let hints: &[&str] = match (view.message.question, view.list) {
        (_, Some(Trade::Buy)) if view.count.is_some() => {
            &["Left/Right  1", "Up/Down  10", "A  Buy", "B  Back"]
        }
        (_, Some(Trade::Sell)) if view.count.is_some() => {
            &["Left/Right  1", "Up/Down  10", "A  Sell", "B  Back"]
        }
        (None, _) if view.message.more => &["A  Next"],
        (Some(_), _) => &["Left/Right  Choose", "A  OK"],
        (None, Some(Trade::Buy)) => &["A  Buy", "B  Back"],
        (None, Some(Trade::Sell)) => &["A  Sell", "B  Back"],
        (None, None) => &["A  Next"],
    };
    let mut x = LEFT + 28.0;
    for hint in hints {
        list.text(x, HINTS.middle_y(), hint, SMALL_TEXT, palette::DARK_RED, Align::Left);
        x += text_width(hint, SMALL_TEXT) + 40.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(trade: Trade, count: Option<Count>) -> ShopView {
        let entry = Entry { object: 1, name: "Senzu".into(), price: Some(10), units: Some(12) };
        ShopView {
            keeper: "Baba".into(),
            face: None,
            zeni: 990,
            list: Some(trade),
            entries: vec![entry],
            cursor: 0,
            help: Vec::new(),
            held: 12,
            count,
            message: Message { text: "\"What do you want?\"".into(), ..Message::default() },
        }
    }

    #[test]
    fn the_counter_takes_the_place_of_the_message_and_tells_the_money() {
        let count = Count { units: 5, max: 12, zeni: 9, after: 999, full: true };
        let list = shop_screen(&view(Trade::Sell, Some(count)));
        let shown: Vec<&str> = list.texts().map(|(_, _, text)| text).collect();
        for text in [
            "5 / 12",
            "You get 9 Zeni",
            "You will have 999 Zeni, the most there can be",
            "Up/Down  10",
            "A  Sell",
        ] {
            assert!(shown.contains(&text), "{text}: {shown:?}");
        }
        assert!(!shown.iter().any(|text| text.contains("What do you want")));
        let count = Count { units: 2, max: 9, zeni: 20, after: 970, full: false };
        let list = shop_screen(&view(Trade::Buy, Some(count)));
        let shown: Vec<&str> = list.texts().map(|(_, _, text)| text).collect();
        for text in ["2 / 9", "You pay 20 Zeni", "You will have 970 Zeni", "A  Buy"] {
            assert!(shown.contains(&text), "{text}: {shown:?}");
        }
    }

    #[test]
    fn the_counters_two_sides_never_meet() {
        // The widest lines at the right start after the arrow at the right of the number
        let arrow = MESSAGE.x + 30.0 + 40.0 + 220.0 + 16.0 + 20.0;
        for (text, size) in [
            ("You will have 999 Zeni, the most there can be", SMALL_TEXT),
            ("You get 999 Zeni", LARGE_TEXT),
        ] {
            assert!(MESSAGE.right() - 30.0 - text_width(text, size) > arrow, "{text}");
        }
    }
}
