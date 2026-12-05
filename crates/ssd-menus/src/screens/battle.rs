//! The battle's menus: the command window, "Atk." with its Pick and Auto, the Menu list, the Run message and the enemy
//! list of an attack. They are small windows over the battle, each where the original has its own and at least as big, so
//! the original's is not seen. The card row, the fighters and the scene are the battle's and stay as they are.

use super::wrap;
use crate::draw::{Align, DrawList, Op, Rect};
use crate::layout::{
    ADVANCE, CURSOR_HEIGHT, CURSOR_WIDTH, FRAME, HEIGHT, LARGE_TEXT, LINE, SMALL_TEXT, WIDTH, fit,
    palette,
};
use crate::nav::{BATTLE_MENU_ROWS, Entry};
use crate::screens::Foe;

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

/// The battle's menu windows on screen.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BattleView {
    pub column: Option<Column>,
    pub panel: Option<Panel>,
    /// The picture is the original's 256 pixels (the 4:3 view), not the 16:9 one.
    pub narrow: bool,
}

/// The columns of the 16:9 view left of the original's picture, its width and the lines of the picture: as the badges
/// of the slot lists have them.
const MARGIN_LEFT: f32 = 58.0;
const VIEW_WIDTH: f32 = 372.0;
const VIEW_LINES: f32 = 239.0;
/// The original's width, and the width over height of one of its pixels: the 4:3 view's picture.
const NARROW_WIDTH: f32 = 256.0;
const PIXEL_ASPECT: f32 = 8.0 / 7.0;

/// Where the original's pixels lie in the logical space.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Place {
    x: (f32, f32),
    y: (f32, f32),
}

impl Place {
    fn new(narrow: bool) -> Self {
        if narrow {
            // The 4:3 picture is narrower than the logical space, which is fitted to its width: the picture's top is
            // above the space's.
            let across = WIDTH / NARROW_WIDTH;
            let down = across / PIXEL_ASPECT;
            Self { x: (across, 0.0), y: (down, (HEIGHT - down * VIEW_LINES) / 2.0) }
        } else {
            let across = WIDTH / VIEW_WIDTH;
            Self { x: (across, MARGIN_LEFT * across), y: (HEIGHT / VIEW_LINES, 0.0) }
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
        size * self.x.0 / (WIDTH / VIEW_WIDTH)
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
/// The HD's Menu list: two rows more than the original's, upwards.
const MENU: [f32; 4] = [80.0, 135.0, 152.0, 231.0];

/// The words of the command window.
const COMMAND_WORDS: [&str; 4] = ["Atk.", "Item", "Run", "Menu"];
/// The middle of the bottom row of the original's windows, and the distance between two rows, in its pixels.
const LAST_ROW: f32 = 219.0;
const ROW: f32 = 16.0;

/// The label of a row of the battle's Menu: the original calls the Status "Stats".
fn menu_label(entry: Entry) -> &'static str {
    if entry == Entry::Status { "Stats" } else { entry.label() }
}

/// The draw list of the battle's menu windows.
#[must_use]
pub fn battle_screen(view: &BattleView) -> DrawList {
    let place = Place::new(view.narrow);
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
    list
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
        BattleView { column, panel, narrow: false }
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
    fn the_narrow_picture_has_the_windows_at_the_originals_pixels_too() {
        let narrow =
            BattleView { column: Some(Column::Commands { cursor: 0 }), panel: None, narrow: true };
        let window = windows(&battle_screen(&narrow))[0];
        // The 4:3 picture: 256 pixels across the logical width, 239 lines about its middle
        assert!(window.x <= 16.0 * 5.0 && window.right() >= 80.0 * 5.0, "{window:?}");
        let down = |y: f32| 360.0 + (y - 239.0 / 2.0) * 5.0 * 7.0 / 8.0;
        assert!(window.y <= down(151.0) && window.bottom() >= down(231.0), "{window:?}");
    }
}
