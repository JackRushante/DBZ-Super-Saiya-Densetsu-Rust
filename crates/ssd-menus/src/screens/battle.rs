//! The battle's menus: the command window, "Atk." with its Pick and Auto, the Menu list, the Run message, the enemy
//! list of an attack, and along the top the party's panel or Pick's list of fighters. They are small windows over the
//! battle, each where the original has its own and at least as big, so the original's is not seen. The card row, the
//! fighters and the scene are the battle's and stay as they are.

use super::{FRAME_HEIGHT, FRAME_WIDTH, SNES_LEFT, SNES_WIDTH, wrap};
use crate::draw::{Align, Color, DrawList, Op, Rect};
use crate::layout::{
    ADVANCE, CURSOR_HEIGHT, CURSOR_WIDTH, FRAME, HEIGHT, LARGE_TEXT, LINE, SMALL_TEXT, WIDTH, fit,
    palette, text_width,
};
use crate::nav::{BATTLE_MENU_ROWS, Entry};
use crate::numbers::{bp_short_text, bp_text};
use crate::options::video::Aspect;
use crate::screens::Foe;
use crate::view::{Member, Picture};

/// The window of the column at the left: what the original's has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Column {
    /// Atk., Item, Run, Menu, with the cursor on a row.
    Commands { cursor: u8 },
    /// "Atk." over Pick and Auto, with the cursor on one of the two.
    Attack { cursor: u8 },
}

/// The window beside the column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Panel {
    /// The HD's Menu list: [`BATTLE_MENU_ROWS`].
    Menu { cursor: u8 },
    /// A line of the original's menu ("You were unable to escape!"); `more` while it waits for A.
    Message { text: String, more: bool },
    /// The enemies an attack can go to, and the one under the cursor.
    Targets { foes: Vec<Foe>, cursor: Option<usize> },
}

/// The window along the top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Top {
    /// The party's panel: the name, HP, KI and BP of each member, up to five (the original lists the first three).
    Party(Vec<Member>),
    /// "Pick": a page of the fighters with the cursor on one, and that member's figures.
    Pick {
        names: Vec<Choice>,
        cursor: usize,
        page: usize,
        pages: usize,
        /// The member under the cursor, and his class (the symbol under the portrait).
        member: Option<(Member, Option<u8>)>,
    },
}

/// One fighter of Pick's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub name: String,
    /// The original marks him "E": he has his card.
    pub done: bool,
}

/// The battle's menu windows on screen.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BattleView {
    pub column: Option<Column>,
    pub panel: Option<Panel>,
    pub top: Option<Top>,
    /// The picture the windows must cover.
    pub aspect: Aspect,
}

/// The width over height of an original pixel.
const PIXEL_ASPECT: f32 = 8.0 / 7.0;

/// Where the original's pixels lie in the logical space.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    x: (f32, f32),
    y: (f32, f32),
    unit: f32,
}

impl Place {
    fn new(aspect: Aspect) -> Self {
        let across = WIDTH / SNES_WIDTH;
        let wide = WIDTH / FRAME_WIDTH;
        let y = (HEIGHT / FRAME_HEIGHT, 0.0);
        match aspect {
            Aspect::Wide => Self { x: (wide, SNES_LEFT * wide), y, unit: wide },
            // Fill widens the windows, but the rows still have the height of the wide view.
            Aspect::Fill => Self { x: (across, 0.0), y, unit: wide },
            Aspect::Original => {
                // The logical space fits the width of the narrow picture, whose top is above it.
                let down = across / PIXEL_ASPECT;
                Self {
                    x: (across, 0.0),
                    y: (down, (HEIGHT - down * FRAME_HEIGHT) / 2.0),
                    unit: across,
                }
            }
        }
    }

    fn x(self, x: f32) -> f32 {
        x * self.x.0 + self.x.1
    }

    fn y(self, y: f32) -> f32 {
        y * self.y.0 + self.y.1
    }

    /// A size of the 16:9 view's design at this picture's scale.
    fn size(self, size: f32) -> f32 {
        size * self.unit / (WIDTH / FRAME_WIDTH)
    }

    /// The window over the original's window of the pixels `[left, top, right, bottom]`, a pixel larger on every side.
    fn window(self, [left, top, right, bottom]: [f32; 4]) -> Rect {
        let (x, y) = (self.x(left - 1.0), self.y(top - 1.0));
        Rect::new(x, y, self.x(right + 1.0) - x, self.y(bottom + 1.0) - y)
    }
}

/// The original's windows, in its pixels: left, top, right, bottom (the tile rows are drawn one line up).
pub const COMMANDS: [f32; 4] = [16.0, 151.0, 80.0, 231.0];
pub const ATTACK_TITLE: [f32; 4] = [16.0, 151.0, 80.0, 191.0];
pub const ATTACK_CHOICE: [f32; 4] = [16.0, 183.0, 80.0, 231.0];
pub const LIST: [f32; 4] = [80.0, 167.0, 152.0, 231.0];
pub const MESSAGE: [f32; 4] = [80.0, 167.0, 240.0, 231.0];
pub const TARGETS: [f32; 4] = [112.0, 135.0, 240.0, 231.0];
/// The window along the top: the party's panel, or Pick's list with the member beside it.
pub const TOP: [f32; 4] = [16.0, 15.0, 240.0, 79.0];
/// Where Pick's names end and the member's window begins: wide enough for a long name.
const PICK_SPLIT: f32 = 94.0;
/// The panel's columns: the names' left edge, the right edges of HP, KI and BP, and the room of the BP.
const NAME_AT: f32 = 24.0;
const HP_END: f32 = 132.0;
const KI_END: f32 = 164.0;
const BP_END: f32 = 232.0;
const BP_ROOM: f32 = BP_END - KI_END - 4.0;
/// The panel's heights for up to three members, and for four and five, whose rows are closer.
const PANEL: PanelLines =
    PanelLines { header: 24.0, rule: 31.0, rows: &[40.0, 55.0, 69.0], bottom: TOP[3] };
const PANEL_OF_FOUR: PanelLines =
    PanelLines { header: 22.0, rule: 28.5, rows: &[36.5, 47.5, 58.5, 69.5], bottom: TOP[3] };
/// A row more than the original's window has room for: it grows downwards, still well above the fighters.
const PANEL_OF_FIVE: PanelLines =
    PanelLines { header: 22.0, rule: 28.5, rows: &[36.0, 47.0, 58.0, 69.0, 80.0], bottom: 88.0 };
/// The middles of Pick's rows, in the original's pixels.
const PICK_ROWS: [f32; 3] = [30.0, 47.0, 64.0];
/// The HD's Menu list: two rows more than the original's, upwards.
const MENU: [f32; 4] = [80.0, 135.0, 152.0, 231.0];

/// The words of the command window.
const COMMAND_WORDS: [&str; 4] = ["Atk.", "Item", "Run", "Menu"];
/// The middle of the bottom row of the original's windows, and the distance between two rows, in its pixels.
const LAST_ROW: f32 = 219.0;
const ROW: f32 = 16.0;

/// Where the panel's lines are, in the original's pixels: the middle of the header, the rule under it, the middle of
/// each member's row and the window's bottom edge.
struct PanelLines {
    header: f32,
    rule: f32,
    rows: &'static [f32],
    bottom: f32,
}

/// The label of a row of the battle's Menu: the original calls the Status "Stats".
fn menu_label(entry: Entry) -> &'static str {
    if entry == Entry::Status { "Stats" } else { entry.label() }
}

/// The draw list of the battle's menu windows.
#[must_use]
pub fn battle_screen(view: &BattleView) -> DrawList {
    let place = Place::new(view.aspect);
    let mut list = DrawList::new();
    list.set_over_game();
    match view.column {
        Some(Column::Commands { cursor }) => {
            list.push(Op::Window { rect: place.window(COMMANDS) });
            for (at, word) in COMMAND_WORDS.into_iter().enumerate() {
                let middle = LAST_ROW - ROW * (3 - at) as f32;
                row(&mut list, place, COMMANDS, middle, word, usize::from(cursor) == at);
            }
        }
        Some(Column::Attack { cursor }) => {
            list.push(Op::Window { rect: place.window(ATTACK_TITLE) });
            row(&mut list, place, ATTACK_TITLE, LAST_ROW - ROW * 3.0, "Atk.", true);
            list.push(Op::Window { rect: place.window(ATTACK_CHOICE) });
            for (at, word) in ["Pick", "Auto"].into_iter().enumerate() {
                let middle = LAST_ROW - ROW * (1 - at) as f32;
                row(&mut list, place, ATTACK_CHOICE, middle, word, usize::from(cursor) == at);
            }
        }
        None => {}
    }
    match &view.panel {
        Some(Panel::Menu { cursor }) => {
            list.push(Op::Window { rect: place.window(MENU) });
            let rows = BATTLE_MENU_ROWS.len();
            for (at, entry) in BATTLE_MENU_ROWS.into_iter().enumerate() {
                let middle = LAST_ROW - ROW * (rows - 1 - at) as f32;
                let on = usize::from(*cursor) == at;
                row(&mut list, place, MENU, middle, menu_label(entry), on);
            }
        }
        Some(Panel::Message { text, more }) => message(&mut list, place, text, *more),
        Some(Panel::Targets { foes, cursor }) => targets(&mut list, place, foes, *cursor),
        None => {}
    }
    match &view.top {
        Some(Top::Party(members)) => party(&mut list, place, members),
        Some(Top::Pick { names, cursor, page, pages, member }) => {
            pick_names(&mut list, place, names, *cursor, (*page, *pages));
            pick_member(&mut list, place, member.as_ref());
        }
        None => {}
    }
    list
}

/// `bp` as [`bp_text`] has it where that fits `room` logical pixels at `size`, else short ([`bp_short_text`]).
fn bp_in(bp: u64, size: f32, room: f32) -> String {
    let whole = bp_text(bp);
    if bp < 1_000_000 || text_width(&whole, size) <= room { whole } else { bp_short_text(bp) }
}

/// The colour of a member's figures: red once he has no HP left.
fn ink(member: &Member) -> Color {
    if member.hp == 0 { palette::DARK_RED } else { palette::BLACK }
}

fn party(list: &mut DrawList, place: Place, members: &[Member]) {
    let lines = match members.len() {
        0..=3 => PANEL,
        4 => PANEL_OF_FOUR,
        _ => PANEL_OF_FIVE,
    };
    let rect = place.window([TOP[0], TOP[1], TOP[2], lines.bottom]);
    list.push(Op::Window { rect });
    for (label, end) in [("HP", HP_END), ("KI", KI_END), ("BP", BP_END)] {
        let size = place.size(SMALL_TEXT);
        let y = place.y(lines.header);
        list.text(place.x(end), y, label, size, palette::DARK_RED, Align::Right);
    }
    list.fill(
        Rect::new(rect.x + 18.0, place.y(lines.rule), rect.w - 36.0, LINE),
        palette::DARK_RED,
    );
    let size = place.size(LARGE_TEXT * 0.9);
    let room = place.x(HP_END) - place.x(NAME_AT) - text_width("65535 ", size);
    for (member, &middle) in members.iter().zip(lines.rows) {
        let y = place.y(middle);
        let name = fit(&member.name, size, room);
        list.text(place.x(NAME_AT), y, &name, size, ink(member), Align::Left);
        let bp = bp_in(member.bp, size, place.x(BP_ROOM) - place.x(0.0));
        let figures =
            [(member.hp.to_string(), HP_END), (member.ki.to_string(), KI_END), (bp, BP_END)];
        for (text, end) in figures {
            list.text(place.x(end), y, &text, size, ink(member), Align::Right);
        }
    }
}

fn pick_names(
    list: &mut DrawList,
    place: Place,
    names: &[Choice],
    cursor: usize,
    (page, pages): (usize, usize),
) {
    let window = [TOP[0], TOP[1], PICK_SPLIT, TOP[3]];
    let rect = place.window(window);
    list.push(Op::Window { rect });
    let size = place.size(LARGE_TEXT * 0.8);
    let left = words_left(place, window);
    let mark = place.size(22.0);
    let mark_at = rect.right() - FRAME - 8.0 - mark;
    for (at, (choice, middle)) in names.iter().zip(PICK_ROWS).enumerate() {
        let y = place.y(middle);
        if cursor == at {
            let x = place.x(window[0]) + FRAME + 12.0;
            list.push(Op::Cursor { x, y: y - CURSOR_HEIGHT / 2.0 });
        }
        let name = fit(&choice.name, size, mark_at - 4.0 - left);
        list.text(left, y, &name, size, palette::BLACK, Align::Left);
        if choice.done {
            let disc = Rect::new(mark_at, y - mark / 2.0, mark, mark);
            list.push(Op::Disc { rect: disc, color: palette::HP });
            let x = disc.x + mark / 2.0;
            list.text(x, y, "E", mark * 0.8, palette::BLACK, Align::Centre);
        }
    }
    // The original's arrows: more fighters above, or below
    let middle = rect.x + rect.w / 2.0 - 9.0;
    if page > 0 {
        list.push(Op::CursorUp { x: middle, y: rect.y + FRAME + 3.0 });
    }
    if page + 1 < pages {
        list.push(Op::CursorDown { x: middle, y: rect.bottom() - FRAME - 19.0 });
    }
}

fn pick_member(list: &mut DrawList, place: Place, member: Option<&(Member, Option<u8>)>) {
    let rect = place.window([PICK_SPLIT, TOP[1], TOP[2], TOP[3]]);
    list.push(Op::Window { rect });
    let Some((member, class)) = member else { return };
    let side = place.size(128.0);
    let face = Rect::new(rect.x + FRAME + 14.0, rect.y + FRAME + 8.0, side, side);
    list.push(Op::Portrait { rect: face, picture: member.face.map(Picture::Face) });
    if let Some(symbol) = *class {
        let small = place.size(40.0);
        let x = face.x + (side - small) / 2.0;
        let symbol_at = Rect::new(x, face.bottom() + 4.0, small, small);
        list.push(Op::Symbol { rect: symbol_at, symbol });
    }
    let size = place.size(LARGE_TEXT * 0.9);
    let left = face.right() + place.size(28.0);
    let right = rect.right() - FRAME - 20.0;
    let figures = [
        ("LV", member.level.to_string()),
        ("HP", format!("{}/{}", member.hp, member.max_hp)),
        ("KI", format!("{}/{}", member.ki, member.max_ki)),
        ("BP", bp_in(member.bp, size, right - left - text_width("BP ", size))),
    ];
    for (at, (label, value)) in figures.into_iter().enumerate() {
        let y = rect.y + rect.h * (0.17 + 0.22 * at as f32);
        list.text(left, y, label, size, palette::DARK_RED, Align::Left);
        list.text(right, y, &value, size, ink(member), Align::Right);
    }
}

/// Where the words of a row start: after the room of the cursor.
fn words_left(place: Place, window: [f32; 4]) -> f32 {
    place.x(window[0]) + FRAME + 14.0 + CURSOR_WIDTH + 10.0
}

/// One row of a window: its word, with the cursor before it when it is the chosen one.
fn row(list: &mut DrawList, place: Place, window: [f32; 4], middle: f32, word: &str, on: bool) {
    let y = place.y(middle);
    if on {
        let x = place.x(window[0]) + FRAME + 12.0;
        list.push(Op::Cursor { x, y: y - CURSOR_HEIGHT / 2.0 });
    }
    let size = place.size(LARGE_TEXT);
    list.text(words_left(place, window), y, word, size, palette::BLACK, Align::Left);
}

fn message(list: &mut DrawList, place: Place, text: &str, more: bool) {
    let rect = place.window(MESSAGE);
    list.push(Op::Window { rect });
    let size = place.size(LARGE_TEXT);
    let left = rect.x + 28.0;
    let chars = ((rect.w - 56.0) / (ADVANCE * size)).floor() as usize;
    for (line, words) in wrap(text, chars).into_iter().take(2).enumerate() {
        let y = place.y(LAST_ROW - ROW * (2 - line) as f32);
        list.text(left, y, &words, size, palette::BLACK, Align::Left);
    }
    if more {
        list.push(Op::CursorDown { x: rect.right() - 40.0, y: rect.bottom() - 30.0 });
    }
}

/// The enemies, each with its HP bar.
fn targets(list: &mut DrawList, place: Place, foes: &[Foe], cursor: Option<usize>) {
    const HEAD: f32 = 150.0;
    const PITCH: f32 = 14.0;
    let rect = place.window(TARGETS);
    list.push(Op::Window { rect });
    let size = place.size(LARGE_TEXT * 0.8);
    let left = words_left(place, TARGETS);
    let bar_left = rect.right() - rect.w * 0.34;
    let bar_width = rect.right() - 22.0 - bar_left;
    list.text(bar_left, place.y(HEAD), "HP", SMALL_TEXT, palette::DARK_RED, Align::Left);
    list.fill(
        Rect::new(rect.x + 18.0, place.y(HEAD + 6.0), rect.w - 36.0, LINE),
        palette::DARK_RED,
    );
    for (at, foe) in foes.iter().take(5).enumerate() {
        let y = place.y(HEAD + 16.0 + PITCH * at as f32);
        if cursor == Some(at) {
            let x = place.x(TARGETS[0]) + FRAME + 12.0;
            list.push(Op::Cursor { x, y: y - CURSOR_HEIGHT / 2.0 });
        }
        let name = fit(&foe.name, size, bar_left - left - 12.0);
        list.text(left, y, &name, size, palette::BLACK, Align::Left);
        let max = foe.max_hp;
        let fraction = if max == 0 { 0.0 } else { (f32::from(foe.hp) / f32::from(max)).min(1.0) };
        let bar = Rect::new(bar_left, y - 7.0, bar_width, 14.0);
        list.push(Op::Bar { rect: bar, fraction, color: palette::HP });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(list: &DrawList) -> Vec<String> {
        list.texts().map(|(_, _, text)| text.to_owned()).collect()
    }

    fn windows(list: &DrawList) -> Vec<Rect> {
        list.ops()
            .iter()
            .filter_map(|op| match op {
                Op::Window { rect } => Some(*rect),
                _ => None,
            })
            .collect()
    }

    fn view(column: Option<Column>, panel: Option<Panel>) -> BattleView {
        BattleView { column, panel, top: None, aspect: Aspect::Wide }
    }

    fn member(name: &str, bp: u64) -> Member {
        Member {
            name: name.into(),
            level: 28,
            hp: 403,
            max_hp: 410,
            ki: 223,
            max_ki: 230,
            bp,
            face: Some(10),
        }
    }

    fn top(top: Top, aspect: Aspect) -> DrawList {
        battle_screen(&BattleView { column: None, panel: None, top: Some(top), aspect })
    }

    fn pick(cursor: usize, page: usize, pages: usize) -> Top {
        let choice = |name: &str, done| Choice { name: name.into(), done };
        Top::Pick {
            names: vec![choice("Gohan", true), choice("Krillin", false), choice("Chiaotzu", false)],
            cursor,
            page,
            pages,
            member: Some((member("Krillin", 15_884), Some(1))),
        }
    }

    /// Every text and portrait of `list` is inside one of its windows, and the texts of a line do not run into each
    /// other.
    fn kept_inside(list: &DrawList) {
        let windows = windows(list);
        let mut spans: Vec<(f32, f32, f32, String)> = Vec::new();
        for op in list.ops() {
            if let Op::Text { x, y, text, size, align, .. } = op {
                let width = text_width(text, *size);
                let left = match align {
                    Align::Left => *x,
                    Align::Right => x - width,
                    Align::Centre => x - width / 2.0,
                };
                let inside = |w: &Rect| left >= w.x && left + width <= w.right() && *y > w.y;
                assert!(windows.iter().any(inside), "{text} at {left} {y}: {windows:?}");
                for (other_left, other_right, other_y, other) in &spans {
                    let apart = left + width <= *other_left || left >= *other_right;
                    assert!(apart || (y - other_y).abs() > size * 0.6, "{text} runs into {other}");
                }
                spans.push((left, left + width, *y, text.clone()));
            }
            if let Op::Portrait { rect, .. } | Op::Symbol { rect, .. } = op {
                let inside = |w: &Rect| rect.y >= w.y && rect.bottom() <= w.bottom();
                assert!(windows.iter().any(inside), "{rect:?}: {windows:?}");
            }
        }
    }

    /// Whether the windows of `list` together cover the original's window of the top.
    fn covers_the_top(list: &DrawList) -> bool {
        let windows = windows(list);
        let left = windows.iter().map(|w| w.x).fold(f32::MAX, f32::min);
        let right = windows.iter().map(Rect::right).fold(0.0, f32::max);
        let all = |w: &Rect| {
            covers(Rect::new(left, w.y, right - left, w.h), TOP)
                && windows.windows(2).all(|pair| pair[1].x <= pair[0].right())
        };
        !windows.is_empty() && windows.iter().all(all)
    }

    #[test]
    fn the_party_panel_has_each_members_full_name_hp_ki_and_bp() {
        let rows = vec![member("Gohan", 15_255), member("Android 17", 999_999_999), {
            Member { hp: 65_535, ki: 65_535, ..member("Chiaotzu", 1_872_038_440) }
        }];
        for aspect in [Aspect::Wide, Aspect::Original, Aspect::Fill] {
            let list = top(Top::Party(rows.clone()), aspect);
            let shown = texts(&list);
            for text in [
                "HP",
                "KI",
                "BP",
                "Gohan",
                "Android 17",
                "Chiaotzu",
                "15,255",
                "999,999,999",
                "1.8B",
                "65535",
                "403",
                "223",
            ] {
                assert!(shown.iter().any(|one| one == text), "{text} in {shown:?}");
            }
            if aspect != Aspect::Original {
                assert!(covers_the_top(&list));
                kept_inside(&list);
            }
        }
    }

    #[test]
    fn the_panel_has_every_member_and_grows_only_past_four() {
        let names = ["Goku", "Gohan", "Piccolo", "Krillin", "Android 17"];
        for aspect in [Aspect::Wide, Aspect::Original, Aspect::Fill] {
            let place = Place::new(aspect);
            let mut bottoms = Vec::new();
            for count in 1..=5 {
                let mut rows: Vec<Member> =
                    names[..count].iter().map(|name| member(name, 1_872_038_440)).collect();
                rows[count - 1].hp = 0;
                let list = top(Top::Party(rows), aspect);
                let shown = texts(&list);
                for name in &names[..count] {
                    assert!(shown.iter().any(|one| one == name), "{name} in {shown:?}");
                }
                assert_eq!(shown.iter().filter(|one| *one == "1.8B").count(), count);
                kept_inside(&list);
                // A member with no HP left is written in red
                let red = |op: &Op| {
                    matches!(op, Op::Text { text, color, .. }
                    if text == names[count - 1] && *color == palette::DARK_RED)
                };
                assert!(list.ops().iter().any(red), "{count} members");
                bottoms.push(windows(&list)[0].bottom());
            }
            let original = place.window(TOP).bottom();
            assert_eq!(bottoms[..4], [original; 4], "up to four fit the original's window");
            // Five need a row more: well above the fighters and the lower windows (from line 135)
            assert!(bottoms[4] > original && bottoms[4] <= place.y(90.0), "{bottoms:?}");
        }
    }

    #[test]
    fn a_bp_too_long_for_its_column_takes_the_short_form() {
        assert_eq!(bp_in(164_556_445, 24.0, 1_000.0), "164,556,445");
        assert_eq!(bp_in(164_556_445, 24.0, 100.0), "164.5M");
        assert_eq!(bp_in(416, 24.0, 10.0), "416", "no short form under a million");
    }

    #[test]
    fn the_pick_list_has_full_names_the_cursor_the_done_mark_and_the_members_figures() {
        for aspect in [Aspect::Wide, Aspect::Original, Aspect::Fill] {
            let list = top(pick(1, 0, 1), aspect);
            let shown = texts(&list);
            for text in [
                "Gohan", "Krillin", "Chiaotzu", "E", "LV", "28", "HP", "403/410", "KI", "223/230",
                "BP", "15,884",
            ] {
                assert!(shown.iter().any(|one| one == text), "{text} in {shown:?}");
            }
            assert_eq!(under_cursor(&list), ["Krillin"]);
            let portrait = Op::Portrait {
                rect: Rect::new(0.0, 0.0, 0.0, 0.0),
                picture: Some(Picture::Face(10)),
            };
            let of = std::mem::discriminant(&portrait);
            let faces: Vec<&Op> =
                list.ops().iter().filter(|op| std::mem::discriminant(*op) == of).collect();
            assert!(matches!(faces[..], [Op::Portrait { picture: Some(Picture::Face(10)), .. }]));
            assert!(list.ops().iter().any(|op| matches!(op, Op::Symbol { symbol: 1, .. })));
            assert!(
                !list
                    .ops()
                    .iter()
                    .any(|op| matches!(op, Op::CursorDown { .. } | Op::CursorUp { .. })),
                "one page"
            );
            if aspect != Aspect::Original {
                assert!(covers_the_top(&list));
                kept_inside(&list);
            }
        }
    }

    #[test]
    fn the_pick_lists_pages_have_the_originals_arrows() {
        let arrows = |page| {
            let list = top(pick(0, page, 2), Aspect::Wide);
            let up = list.ops().iter().any(|op| matches!(op, Op::CursorUp { .. }));
            let down = list.ops().iter().any(|op| matches!(op, Op::CursorDown { .. }));
            (up, down)
        };
        assert_eq!((arrows(0), arrows(1)), ((false, true), (true, false)));
    }

    /// Whether `window` covers the original's `pixels` in the 16:9 view.
    fn covers(window: Rect, pixels: [f32; 4]) -> bool {
        let across = |x: f32| (x + 58.0) * 1280.0 / 372.0;
        let down = |y: f32| y * 720.0 / 239.0;
        window.x <= across(pixels[0])
            && window.right() >= across(pixels[2])
            && window.y <= down(pixels[1])
            && window.bottom() >= down(pixels[3])
    }

    /// The row of the cursor: the word on its line.
    fn under_cursor(list: &DrawList) -> Vec<String> {
        let cursors: Vec<f32> = list
            .ops()
            .iter()
            .filter_map(|op| match op {
                Op::Cursor { y, .. } => Some(*y + CURSOR_HEIGHT / 2.0),
                _ => None,
            })
            .collect();
        list.texts()
            .filter(|(_, y, _)| cursors.iter().any(|cursor| (cursor - y).abs() < 0.5))
            .map(|(_, _, text)| text.to_owned())
            .collect()
    }

    #[test]
    fn the_command_window_stands_over_the_originals_with_the_cursor_on_its_row() {
        let list = battle_screen(&view(Some(Column::Commands { cursor: 2 }), None));
        assert_eq!(texts(&list), ["Atk.", "Item", "Run", "Menu"]);
        assert_eq!(under_cursor(&list), ["Run"]);
        let windows = windows(&list);
        assert_eq!(windows.len(), 1);
        assert!(covers(windows[0], COMMANDS), "{windows:?}");
        assert!(!list.ops().contains(&Op::Backdrop), "the battle stays behind");
        let contrast = crate::style::Style { contrast: true, ..Default::default() };
        assert!(list.over_game() && contrast.apply(list.clone()).over_game());
        assert!(!list.ops().iter().any(|op| matches!(op, Op::Fill { .. })), "no ground");
    }

    #[test]
    fn atk_has_pick_and_auto_under_it_and_both_originals_are_covered() {
        let list = battle_screen(&view(Some(Column::Attack { cursor: 1 }), None));
        assert_eq!(texts(&list), ["Atk.", "Pick", "Auto"]);
        assert_eq!(under_cursor(&list), ["Atk.", "Auto"], "the original marks both");
        let windows = windows(&list);
        assert!(covers(windows[0], ATTACK_TITLE) && covers(windows[1], ATTACK_CHOICE));
    }

    #[test]
    fn the_menu_list_has_the_originals_three_rows_then_options_and_cheats() {
        let list = battle_screen(&view(
            Some(Column::Commands { cursor: 3 }),
            Some(Panel::Menu { cursor: 4 }),
        ));
        assert_eq!(texts(&list)[4..], ["Stats", "Order", "Text", "Options", "Cheats"]);
        assert_eq!(under_cursor(&list), ["Menu", "Cheats"]);
        assert!(covers(windows(&list)[1], LIST), "it hides the original's list");
    }

    #[test]
    fn a_refused_run_says_the_originals_line_and_waits_for_a() {
        let panel = Panel::Message { text: "You were unable to escape!".into(), more: true };
        let list = battle_screen(&view(Some(Column::Commands { cursor: 2 }), Some(panel)));
        assert!(texts(&list).iter().any(|text| text == "You were unable to escape!"));
        assert!(list.ops().iter().any(|op| matches!(op, Op::CursorDown { .. })));
        assert!(covers(windows(&list)[1], MESSAGE));
    }

    #[test]
    fn the_enemies_of_an_attack_have_their_bars_and_the_cursor() {
        let foes = vec![Foe { name: "Zarbon".into(), hp: 100, max_hp: 400 }; 5];
        let panel = Panel::Targets { foes, cursor: Some(4) };
        let list = battle_screen(&view(None, Some(panel)));
        assert_eq!(list.ops().iter().filter(|op| matches!(op, Op::Bar { .. })).count(), 5);
        assert_eq!(under_cursor(&list), ["Zarbon"]);
        let window = windows(&list)[0];
        assert!(covers(window, TARGETS));
        for (_, y, _) in list.texts() {
            assert!(y > window.y && y < window.bottom(), "{y} in {window:?}");
        }
    }

    #[test]
    fn fill_widens_the_command_window_and_keeps_the_rows_at_the_same_height() {
        let mut commands = view(Some(Column::Commands { cursor: 0 }), None);
        let wide = windows(&battle_screen(&commands))[0];
        commands.aspect = Aspect::Fill;
        let list = battle_screen(&commands);
        let filled = windows(&list)[0];
        assert_eq!((filled.x, filled.right()), (15.0 * 5.0, 81.0 * 5.0));
        assert_eq!((filled.y, filled.h), (wide.y, wide.h));
        assert_eq!(under_cursor(&list), ["Atk."]);
    }

    #[test]
    fn the_narrow_picture_has_the_windows_at_the_originals_pixels_too() {
        let narrow = BattleView {
            column: Some(Column::Commands { cursor: 0 }),
            panel: None,
            top: None,
            aspect: Aspect::Original,
        };
        let window = windows(&battle_screen(&narrow))[0];
        // The 4:3 picture: 256 pixels across the logical width, 239 lines about its middle
        assert!(window.x <= 16.0 * 5.0 && window.right() >= 80.0 * 5.0, "{window:?}");
        let down = |y: f32| 360.0 + (y - 239.0 / 2.0) * 5.0 * 7.0 / 8.0;
        assert!(window.y <= down(151.0) && window.bottom() >= down(231.0), "{window:?}");
    }
}
