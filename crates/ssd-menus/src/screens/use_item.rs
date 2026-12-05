//! The use of an item: what the original asks and says after the Use (the fighter it is for, the card to change, its
//! refusal, its line) drawn as one HD screen, so that its windows are never seen. The original runs under it and takes
//! the player's buttons; the screen only draws what it reads (`ssd-game`'s `menu/item_use.rs`).
//!
//! The member list is at the left, the object at the top right as on the Items screen, the member under the cursor with
//! its figures under it, and a strip along the bottom with the original's line or the buttons.

use super::cards::{Place, back, selection};
use super::detail;
use crate::draw::{Align, CardPart, Color, DrawList, Op, Rect};
use crate::layout::{
    CURSOR_HEIGHT, CURSOR_WIDTH, FRAME, HEIGHT, LARGE_TEXT, LINE, PADDING, SMALL_TEXT, WIDTH, fit,
    palette,
};
use crate::numbers::bp_text;
use crate::view::{Member, Picture, Selected};

/// What the original is doing with the object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsePhase {
    /// Its party list: `cursor` is the row of the member it works on, which the player chooses while it `asks`; once
    /// the effect runs, the list shows it at work.
    Members { cursor: usize, asks: bool },
    /// Its hand of cards, for an object that changes a card.
    Cards { hand: Vec<Place>, cursor: usize },
    /// Its Use or Drop window, which it comes back to after a refusal.
    Choice { cursor: usize },
    /// Its "Drop item?" with Yes and No.
    DropAsk { cursor: usize },
    /// Its line, which waits for A: a refusal, or that the object was used.
    Message(String),
    /// Its list of the enemies, for an object that works on one: `cursor` is the row of `foes` under its cursor.
    Target { foes: Vec<Foe>, cursor: Option<usize> },
    /// Nothing is asked: the object works, or the menu closes.
    Working,
}

/// One enemy of the original's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foe {
    pub name: String,
    pub hp: u16,
    pub max_hp: u16,
}

/// The screen as it shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UseView {
    /// The object in use.
    pub object: Option<Selected>,
    /// The party in party order, which is the order of the original's list.
    pub members: Vec<Member>,
    pub phase: UsePhase,
}

const LIST: Rect = Rect::new(40.0, 36.0, 640.0, 570.0);
const PANEL: Rect = Rect::new(702.0, 298.0, 538.0, 308.0);
const STRIP: Rect = Rect::new(40.0, 624.0, 1200.0, 72.0);
/// The sheet of the two choices, over the foot of the list.
const SHEET: Rect = Rect::new(400.0, 420.0, 280.0, 186.0);
/// The distance between two members of the list (nine fit), and the side of a portrait of it.
const ROW: f32 = 54.0;
const FACE: f32 = 44.0;
/// The rows of the list: the party records hold nine.
const ROWS: usize = 9;
const LIST_TEXT: f32 = 24.0;
const FIGURE_TEXT: f32 = 20.0;
const TINT: Color = Color([0xFF, 0x52, 0x00, 40]);
/// The plain ground in a battle: a deep brown, opaque, so that none of the original's windows is seen beside the HD
/// ones.
const GROUND: Color = Color::rgb(0x2A, 0x14, 0x0C);
/// The cards of the hand: their size and the distance between two.
const CARD_W: f32 = 108.0;
const CARD_H: f32 = 162.0;
const CARD_PITCH: f32 = 120.0;

/// The draw list of the screen.
#[must_use]
pub fn use_screen(view: &UseView) -> DrawList {
    let mut list = DrawList::new();
    list.push(Op::Backdrop);
    detail(&mut list, view.object.as_ref());
    list.push(Op::Window { rect: LIST });
    let cursor = match view.phase {
        UsePhase::Members { cursor, .. } => Some(cursor),
        _ => None,
    };
    match &view.phase {
        UsePhase::Cards { hand, cursor } => cards(&mut list, hand, *cursor),
        UsePhase::Target { foes, cursor } => enemies(&mut list, foes, *cursor),
        _ => members(&mut list, &view.members, cursor),
    }
    // The member the cursor is on, or the first while the original shows none.
    if !matches!(view.phase, UsePhase::Cards { .. } | UsePhase::Target { .. })
        && let Some(member) = view.members.get(cursor.unwrap_or(0))
    {
        panel(&mut list, member);
    }
    match view.phase {
        UsePhase::Choice { cursor } => sheet(&mut list, ["Use", "Drop"], cursor),
        UsePhase::DropAsk { cursor } => sheet(&mut list, ["Yes", "No"], cursor),
        _ => {}
    }
    strip(&mut list, &view.phase, view.object.as_ref());
    list
}

/// Puts an item screen (the list, or the use) that stands over a battle on an opaque ground: the battle's frame behind
/// it holds the original's windows, none of which may show beside the HD ones.
pub fn over_battle(list: &mut DrawList) {
    list.underlay(Rect::new(0.0, 0.0, WIDTH, HEIGHT), GROUND);
}

/// The title of the left window and the rule under it.
fn title(list: &mut DrawList, text: &str) {
    list.text(LIST.x + 28.0, LIST.y + 34.0, text, LARGE_TEXT, palette::BLACK, Align::Left);
    list.fill(Rect::new(LIST.x + 28.0, LIST.y + 58.0, LIST.w - 56.0, LINE), palette::DARK_RED);
}

fn members(list: &mut DrawList, members: &[Member], cursor: Option<usize>) {
    title(list, "Party");
    for (label, right) in [("HP", 530.0), ("KI", 652.0)] {
        list.text(right, LIST.y + 38.0, label, SMALL_TEXT, palette::DARK_RED, Align::Right);
    }
    for (row, member) in members.iter().take(ROWS).enumerate() {
        let top = LIST.y + 70.0 + ROW * row as f32;
        let middle = top + FACE / 2.0;
        let face = Rect::new(LIST.x + 44.0, top, FACE, FACE);
        if cursor == Some(row) {
            list.fill(Rect::new(LIST.x + 14.0, top - 4.0, LIST.w - 28.0, ROW - 2.0), TINT);
            list.push(Op::Cursor { x: LIST.x + 18.0, y: middle - CURSOR_HEIGHT / 2.0 });
        }
        list.push(Op::Portrait { rect: face, picture: member.face.map(Picture::Face) });
        let name = fit(&member.name, LIST_TEXT, 190.0);
        list.text(face.right() + 16.0, middle, &name, LIST_TEXT, palette::BLACK, Align::Left);
        let level = format!("LV {}", member.level);
        list.text(392.0, middle, &level, SMALL_TEXT, palette::DARK_RED, Align::Right);
        for (value, right) in [(member.hp, 530.0), (member.ki, 652.0)] {
            let value = value.to_string();
            list.text(right, middle, &value, FIGURE_TEXT, palette::BLACK, Align::Right);
        }
    }
}

/// The enemies of the original's list: name and HP bar, as it shows them.
fn enemies(list: &mut DrawList, foes: &[Foe], cursor: Option<usize>) {
    title(list, "Enemies");
    list.text(
        LIST.right() - 40.0,
        LIST.y + 38.0,
        "HP",
        SMALL_TEXT,
        palette::DARK_RED,
        Align::Right,
    );
    for (row, foe) in foes.iter().take(ROWS).enumerate() {
        let top = LIST.y + 76.0 + 72.0 * row as f32;
        let middle = top + 28.0;
        if cursor == Some(row) {
            list.fill(Rect::new(LIST.x + 14.0, top, LIST.w - 28.0, 56.0), TINT);
            list.push(Op::Cursor { x: LIST.x + 18.0, y: middle - CURSOR_HEIGHT / 2.0 });
        }
        let name = fit(&foe.name, LARGE_TEXT, 260.0);
        list.text(LIST.x + 56.0, middle, &name, LARGE_TEXT, palette::BLACK, Align::Left);
        let rect = Rect::new(LIST.right() - 280.0, middle - 9.0, 240.0, 18.0);
        let fraction = if foe.max_hp == 0 {
            0.0
        } else {
            (f32::from(foe.hp) / f32::from(foe.max_hp)).min(1.0)
        };
        list.fill(rect.grow(1.0), palette::DARK_RED);
        list.push(Op::Bar { rect, fraction, color: palette::KI });
    }
}

/// The member under the cursor: portrait, name and level, HP and KI with their maximum, and BP.
fn panel(list: &mut DrawList, member: &Member) {
    list.push(Op::Window { rect: PANEL });
    let left = PANEL.x + FRAME + 22.0;
    let right = PANEL.right() - FRAME - 22.0;
    let face = Rect::new(left, PANEL.y + 24.0, 104.0, 104.0);
    list.push(Op::Portrait { rect: face, picture: member.face.map(Picture::Face) });
    let name = fit(&member.name, LARGE_TEXT, right - face.right() - 22.0);
    list.text(face.right() + 22.0, face.y + 30.0, &name, LARGE_TEXT, palette::BLACK, Align::Left);
    let level = format!("LV {}", member.level);
    list.text(
        face.right() + 22.0,
        face.y + 74.0,
        &level,
        LARGE_TEXT,
        palette::DARK_RED,
        Align::Left,
    );
    let gauges = [
        ("HP", member.hp, member.max_hp, palette::HP),
        ("KI", member.ki, member.max_ki, palette::KI),
    ];
    for (at, (label, value, max, colour)) in gauges.into_iter().enumerate() {
        let y = PANEL.y + 160.0 + 48.0 * at as f32;
        list.text(left, y, label, LARGE_TEXT, palette::BLACK, Align::Left);
        let rect = Rect::new(left + 50.0, y - 8.0, 220.0, 16.0);
        let fraction = if max == 0 { 0.0 } else { (f32::from(value) / f32::from(max)).min(1.0) };
        list.fill(rect.grow(1.0), palette::DARK_RED);
        list.push(Op::Bar { rect, fraction, color: colour });
        let figures = format!("{value}/{max}");
        list.text(right, y, &figures, LIST_TEXT, palette::BLACK, Align::Right);
    }
    let y = PANEL.y + 160.0 + 48.0 * 2.0;
    list.text(left, y, "BP", LARGE_TEXT, palette::BLACK, Align::Left);
    list.text(right, y, &bp_text(member.bp), LARGE_TEXT, palette::BLACK, Align::Right);
}

fn cards(list: &mut DrawList, hand: &[Place], cursor: usize) {
    title(list, "Choose a card");
    let first = LIST.x + (LIST.w - CARD_PITCH * 4.0 - CARD_W) / 2.0;
    for (at, place) in hand.iter().enumerate().take(5) {
        let rect = Rect::new(first + CARD_PITCH * at as f32, LIST.y + 170.0, CARD_W, CARD_H);
        match place {
            Place::Back => back(list, rect),
            Place::Card(card) => {
                list.push(Op::HandCard { rect, tiles: card.tiles.clone(), part: CardPart::Whole });
            }
        }
        if at == cursor {
            selection(list, rect);
            list.push(Op::CursorDown { x: rect.x + rect.w / 2.0 - 9.0, y: rect.y - 24.0 });
        }
    }
}

fn sheet(list: &mut DrawList, rows: [&str; 2], cursor: usize) {
    list.push(Op::Window { rect: SHEET });
    let left = SHEET.x + FRAME + 22.0;
    for (row, label) in rows.into_iter().enumerate() {
        let middle = SHEET.y + FRAME + PADDING + 36.0 + 60.0 * row as f32;
        if cursor == row {
            list.push(Op::Cursor { x: left, y: middle - CURSOR_HEIGHT / 2.0 });
        }
        let x = left + CURSOR_WIDTH + 14.0;
        list.text(x, middle, label, LARGE_TEXT, palette::BLACK, Align::Left);
    }
}

/// The line along the bottom: the original's, and the buttons it takes.
fn strip(list: &mut DrawList, phase: &UsePhase, object: Option<&Selected>) {
    list.push(Op::Window { rect: STRIP });
    let used = object.map_or_else(String::new, |object| format!("{} used.", object.name));
    let (line, hint): (&str, &str) = match phase {
        UsePhase::Members { asks: true, .. } => {
            ("Use on whom?", "Up/Down  Member    A  Use    B  Back")
        }
        UsePhase::Cards { .. } => ("Which card?", "Left/Right  Card    A  Use    B  Back"),
        UsePhase::Target { .. } => ("Which enemy?", "Up/Down  Enemy    A  Use    B  Back"),
        UsePhase::Choice { .. } => ("Use or drop it?", "A  Choose    B  Back"),
        UsePhase::DropAsk { .. } => ("Drop item?", "A  Choose    B  Back"),
        UsePhase::Message(line) => (line.as_str(), "A  OK"),
        UsePhase::Members { asks: false, .. } => (used.as_str(), ""),
        UsePhase::Working => ("", ""),
    };
    let middle = STRIP.middle_y();
    list.text(STRIP.x + 28.0, middle, line, LARGE_TEXT, palette::BLACK, Align::Left);
    list.text(STRIP.right() - 28.0, middle, hint, SMALL_TEXT, palette::DARK_RED, Align::Right);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::text_width;

    fn member(name: &str) -> Member {
        Member {
            name: name.to_owned(),
            level: 123,
            hp: 43210,
            max_hp: 65535,
            ki: 12345,
            max_ki: 54321,
            bp: 1_099_511_627_775,
            face: Some(1),
        }
    }

    fn view(phase: UsePhase) -> UseView {
        let members = ["Goku", "Gohan", "Piccolo", "Kuririn", "Yamcha"].map(member).to_vec();
        let object = Selected {
            object: 2,
            name: "Bulma".into(),
            price: Some(3),
            help: vec!["Restores 25".into(), "HP.".into()],
            battle: true,
            field: true,
        };
        UseView { object: Some(object), members, phase }
    }

    fn texts(list: &DrawList) -> Vec<String> {
        list.texts().map(|(_, _, text)| text.to_owned()).collect()
    }

    #[test]
    fn the_members_show_their_figures_and_the_one_under_the_cursor_its_maximums_and_bp() {
        let list = use_screen(&view(UsePhase::Members { cursor: 1, asks: true }));
        let texts = texts(&list);
        for wanted in ["Bulma", "Restores 25", "Gohan", "LV 123", "43210/65535", "12345/54321"] {
            assert!(texts.iter().any(|text| text == wanted), "{wanted}: {texts:?}");
        }
        assert!(texts.iter().any(|text| text == "1.0T"), "BP as everywhere else: {texts:?}");
        assert!(texts.iter().any(|text| text == "Use on whom?"));
        assert!(list.ops().iter().any(|op| matches!(op, Op::Cursor { .. })));
        assert_eq!(list.ops().first(), Some(&Op::Backdrop));
    }

    #[test]
    fn an_effect_at_work_asks_nothing() {
        let list = use_screen(&view(UsePhase::Members { cursor: 0, asks: false }));
        assert!(!texts(&list).iter().any(|text| text == "Use on whom?" || text.contains("Back")));
        assert!(
            texts(&list).iter().any(|text| text == "Bulma used."),
            "the strip is not left empty"
        );
    }

    #[test]
    fn a_line_of_the_original_is_in_the_strip_with_a_to_dismiss_it() {
        let list = use_screen(&view(UsePhase::Message("Can't use. You are at max!".into())));
        let texts = texts(&list);
        assert!(texts.iter().any(|text| text == "Can't use. You are at max!"), "{texts:?}");
        assert!(texts.iter().any(|text| text == "A  OK"));
        assert!(!list.ops().iter().any(|op| matches!(op, Op::Cursor { .. })), "nothing to choose");
    }

    #[test]
    fn the_two_choices_have_the_cursor_on_the_originals() {
        for (phase, words) in [
            (UsePhase::Choice { cursor: 1 }, ["Use", "Drop"]),
            (UsePhase::DropAsk { cursor: 0 }, ["Yes", "No"]),
        ] {
            let list = use_screen(&view(phase));
            let texts = texts(&list);
            assert!(words.iter().all(|word| texts.iter().any(|text| text == word)), "{texts:?}");
            assert_eq!(list.ops().iter().filter(|op| matches!(op, Op::Cursor { .. })).count(), 1);
        }
    }

    #[test]
    fn the_cards_are_the_hand_with_the_cursor_over_one() {
        let hand = vec![Place::Back; 5];
        let list = use_screen(&view(UsePhase::Cards { hand, cursor: 3 }));
        assert!(list.ops().iter().any(|op| matches!(op, Op::CursorDown { .. })));
        assert!(texts(&list).iter().any(|text| text == "Choose a card"));
    }

    #[test]
    fn over_a_battle_the_screen_stands_on_an_opaque_ground() {
        let mut list = use_screen(&view(UsePhase::Working));
        let ground = Op::Fill { rect: Rect::new(0.0, 0.0, WIDTH, HEIGHT), color: GROUND };
        assert!(!list.ops().contains(&ground), "the field stays behind");
        over_battle(&mut list);
        assert_eq!(&list.ops()[..2], [Op::Backdrop, ground]);
    }

    #[test]
    fn the_enemies_have_their_bars_and_the_cursor_and_no_member_panel() {
        let foe = |name: &str, hp| Foe { name: name.into(), hp, max_hp: 400 };
        let foes = vec![foe("Jeice", 400), foe("Burter", 100)];
        let list = use_screen(&view(UsePhase::Target { foes, cursor: Some(1) }));
        let texts = texts(&list);
        for wanted in ["Enemies", "Jeice", "Burter", "Which enemy?"] {
            assert!(texts.iter().any(|text| text == wanted), "{wanted}: {texts:?}");
        }
        assert!(!texts.iter().any(|text| text == "BP"), "no member panel");
        let bars: Vec<f32> = list
            .ops()
            .iter()
            .filter_map(|op| match op {
                Op::Bar { fraction, .. } => Some(*fraction),
                _ => None,
            })
            .collect();
        assert_eq!(bars, [1.0, 0.25]);
        assert_eq!(list.ops().iter().filter(|op| matches!(op, Op::Cursor { .. })).count(), 1);
    }

    #[test]
    fn everything_is_inside_the_space_and_no_text_runs_off_it() {
        let mut crowded = view(UsePhase::Members { cursor: 8, asks: true });
        crowded.members = vec![member("A very long name of a fighter"); 9];
        for list in [use_screen(&crowded), use_screen(&view(UsePhase::Working))] {
            for op in list.ops() {
                match op {
                    Op::Window { rect } | Op::Portrait { rect, .. } => {
                        assert!(rect.x >= 0.0 && rect.right() <= WIDTH, "{rect:?}");
                        assert!(rect.y >= 0.0 && rect.bottom() <= HEIGHT, "{rect:?}");
                    }
                    Op::Text { x, text, size, align, .. } => {
                        let width = text_width(text, *size);
                        let left = match align {
                            Align::Left => *x,
                            Align::Right => x - width,
                            Align::Centre => x - width / 2.0,
                        };
                        assert!(left >= 0.0 && left + width <= WIDTH, "{text}");
                    }
                    _ => {}
                }
            }
        }
    }
}
