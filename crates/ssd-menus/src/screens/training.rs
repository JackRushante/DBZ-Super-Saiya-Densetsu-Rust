//! The HD screens over the original's own questions on the map: the training rooms (what to train, who trains, the price of
//! a fight), the gravity machine of the ship, and the plain question or message that Talk and Look bring up. The original
//! stays in charge of all of them: a screen draws what its state says and writes nothing. They stand over the field as it
//! was when the menu opened.

use crate::draw::{Align, Color, DrawList, Op, Rect};
use crate::layout::{CURSOR_HEIGHT, LARGE_TEXT, SMALL_TEXT, fit, palette, text_width};
use crate::options::video::Aspect;
use crate::view::{Member, Picture};

use super::parts::{choice_chips, message_window, money};
use super::shop::Message;

/// The columns and the rows of the original's fighter choice: one cell per record of the party.
pub const COLUMNS: usize = 3;
const ROWS: usize = 3;
/// The cells of the fighter choice.
pub const CELLS: usize = COLUMNS * ROWS;

/// What is behind a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Behind {
    /// The field as it was when the menu opened, over everything of the original's.
    Field,
    /// The game's picture as it is: the screen covers the original's message window alone.
    Game(Aspect),
}

impl Behind {
    fn window(self) -> Rect {
        match self {
            Self::Field => WHOLE,
            Self::Game(aspect) => super::over_picture(WHOLE, aspect),
        }
    }
}

/// A cell of the fighter choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fighter {
    pub member: Member,
    /// The trainer takes this fighter.
    pub trains: bool,
}

/// The fighters to choose from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fighters {
    /// The cells row by row; an empty one has nobody.
    pub cells: Vec<Option<Fighter>>,
    /// The cell under the cursor, once the original takes the choice.
    pub cursor: Option<u8>,
}

/// What the training room's screen shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrainingView {
    /// The trainer's name; empty when it is not known.
    pub trainer: String,
    /// The trainings the room still gives.
    pub left: u8,
    pub zeni: u16,
    /// What the fight about to begin costs.
    pub cost: Option<u8>,
    pub fighters: Option<Fighters>,
    /// The line about the answer under the cursor.
    pub help: &'static str,
    /// The original's message and question; `None` once the room has closed its windows.
    pub message: Option<Message>,
}

const LEFT: f32 = 176.0;
const WIDTH: f32 = 928.0;
const HEADER: Rect = Rect::new(LEFT, 22.0, WIDTH, 84.0);
const LIST: Rect = Rect::new(LEFT, 120.0, WIDTH, 360.0);
const MESSAGE: Rect = Rect::new(LEFT, 494.0, WIDTH, 144.0);
const HINTS: Rect = Rect::new(LEFT, 652.0, WIDTH, 52.0);
/// The one window of a message or a question on the map, its hints inside: it covers the original's window whole, which
/// may still be behind it.
const WHOLE: Rect = Rect::new(LEFT, 494.0, WIDTH, 210.0);

/// The field alone: the original's windows are out of sight until its own picture is the one to show.
#[must_use]
pub fn field_screen() -> DrawList {
    let mut list = DrawList::new();
    list.push(Op::Backdrop);
    list
}

/// The original's windows on the field menu, in its pixels (left, top, right, bottom), with room around: the faces of the
/// party on both sides and the command window. The party, in the middle, is in none of them.
const FIELD_WINDOWS: [[f32; 4]; 3] =
    [[8.0, 8.0, 56.0, 239.0], [56.0, 119.0, 100.0, 239.0], [200.0, 8.0, 248.0, 208.0]];

/// The room a party that rises or comes down takes round its place, its shadow included (left, top, right, bottom).
const FLIGHT_ROOM: [f32; 4] = [-24.0, -72.0, 24.0, 16.0];

/// The take-off and the landing: the field goes over the original's windows, and the party, at `party` on the original's
/// screen, is seen to move. Near an edge of the map it stands where the windows were, which would cut it in two: there the
/// whole field stands still until it is free.
#[must_use]
pub fn flight_screen(party: [f32; 2]) -> DrawList {
    let [left, top, right, bottom] = FLIGHT_ROOM;
    let [x, y] = party;
    let under = |window: &[f32; 4]| {
        x + left < window[2]
            && x + right > window[0]
            && y + top < window[3]
            && y + bottom > window[1]
    };
    if FIELD_WINDOWS.iter().any(under) {
        return field_screen();
    }
    let mut list = DrawList::new();
    for pixels in FIELD_WINDOWS {
        list.push(Op::FieldPatch { pixels });
    }
    list
}

/// The training room.
#[must_use]
pub fn training_screen(view: &TrainingView) -> DrawList {
    let mut list = field_screen();
    let Some(message) = &view.message else { return list };
    list.push(Op::Window { rect: HEADER });
    let middle = HEADER.middle_y();
    let title = if view.trainer.is_empty() { "Training" } else { &view.trainer };
    let name = fit(title, LARGE_TEXT, 300.0);
    list.text(LEFT + 28.0, middle, &name, LARGE_TEXT, palette::BLACK, Align::Left);
    let left = format!("Trainings left: {}", view.left);
    let centre = HEADER.x + HEADER.w / 2.0;
    list.text(centre, middle, &left, SMALL_TEXT, palette::DARK_RED, Align::Centre);
    let right = HEADER.right() - 28.0;
    list.text(right, middle, &money(view.zeni), LARGE_TEXT, palette::BLACK, Align::Right);
    if let Some(fighters) = &view.fighters {
        grid(&mut list, fighters);
    }
    said(&mut list, MESSAGE, MESSAGE.bottom() - 44.0, message);
    let line = view.cost.map_or_else(|| view.help.to_owned(), |cost| format!("Cost: {cost} Zeni"));
    if !line.is_empty() {
        let y = MESSAGE.bottom() - 44.0;
        list.text(MESSAGE.x + 30.0, y, &line, SMALL_TEXT, palette::DARK_RED, Align::Left);
    }
    let picking = view.fighters.as_ref().is_some_and(|fighters| fighters.cursor.is_some());
    let hints: &[&str] = match message {
        // The price is asked with the last question, which has no way back but its No
        Message { question: Some(_), .. } if view.cost.is_some() => {
            &["Left/Right  Choose", "A  OK"]
        }
        Message { question: Some(_), .. } => &["Left/Right  Choose", "A  OK", "B  Back"],
        _ if picking => &["Arrows  Choose", "A  Train", "B  Back"],
        _ => &["A  Next"],
    };
    list.push(Op::Window { rect: HINTS });
    key_hints(&mut list, HINTS.middle_y(), hints);
    list
}

/// The party in the original's grid: the face, the name, the level and the KI of each fighter.
fn grid(list: &mut DrawList, fighters: &Fighters) {
    list.push(Op::Window { rect: LIST });
    let (width, height) = ((LIST.w - 48.0) / COLUMNS as f32, (LIST.h - 40.0) / ROWS as f32);
    for (index, cell) in fighters.cells.iter().enumerate().take(CELLS) {
        let Some(Fighter { member, trains }) = cell else { continue };
        let x = LIST.x + 24.0 + width * (index % COLUMNS) as f32;
        let y = LIST.y + 20.0 + height * ((index / COLUMNS) as f32 + 0.5);
        if fighters.cursor.map(usize::from) == Some(index) {
            list.fill(Rect::new(x, y - 48.0, width - 4.0, 96.0), CHOSEN);
            list.push(Op::Cursor { x: x + 6.0, y: y - CURSOR_HEIGHT / 2.0 });
        }
        let face = Rect::new(x + 32.0, y - 36.0, 72.0, 72.0);
        list.push(Op::Portrait { rect: face, picture: member.face.map(Picture::Face) });
        let left = face.right() + 14.0;
        let room = x + width - left - 8.0;
        let (ink, figures) = if *trains {
            (palette::BLACK, palette::DARK_RED)
        } else {
            (palette::GREY, palette::GREY)
        };
        let name = fit(&member.name, LARGE_TEXT, room);
        list.text(left, y - 22.0, &name, LARGE_TEXT, ink, Align::Left);
        let level = format!("LV {}", member.level);
        list.text(left, y + 6.0, &level, SMALL_TEXT, figures, Align::Left);
        let ki = if *trains {
            format!("KI {}/{}", member.ki, member.max_ki)
        } else {
            "Guest".to_owned()
        };
        list.text(left, y + 28.0, &fit(&ki, SMALL_TEXT, room), SMALL_TEXT, figures, Align::Left);
    }
}

/// The ground of the row or cell under the cursor, as the Options screen has it.
const CHOSEN: Color = Color([0xFF, 0x52, 0x00, 40]);

/// A message of the original in the window `rect`, with its question, the answers on the line `middle`.
fn said(list: &mut DrawList, rect: Rect, middle: f32, message: &Message) {
    message_window(list, rect, None, &message.text, message.more);
    if let Some((answers, choice)) = message.question {
        choice_chips(list, rect.right() - 220.0, middle, answers, choice);
    }
}

fn key_hints(list: &mut DrawList, middle: f32, hints: &[&str]) {
    let mut x = LEFT + 28.0;
    for hint in hints {
        list.text(x, middle, hint, SMALL_TEXT, palette::DARK_RED, Align::Left);
        x += text_width(hint, SMALL_TEXT) + 40.0;
    }
}

fn begin(behind: Behind) -> DrawList {
    match behind {
        Behind::Field => field_screen(),
        Behind::Game(_) => DrawList::new(),
    }
}

/// The window of [`message_screen`] with nothing in it, over the original's before its text and after it.
#[must_use]
pub fn empty_screen(aspect: Aspect) -> DrawList {
    let mut list = DrawList::new();
    list.push(Op::Window { rect: super::over_picture(WHOLE, aspect) });
    list
}

/// A message or a question of Talk or Look with nobody speaking.
#[must_use]
pub fn message_screen(message: &Message, behind: Behind) -> DrawList {
    let mut list = begin(behind);
    said(&mut list, behind.window(), WHOLE.y + 122.0, message);
    let choose: &[&str] = &["Left/Right  Choose", "A  OK"];
    let hints = if message.question.is_some() { choose } else { &["A  Next"] };
    key_hints(&mut list, WHOLE.bottom() - 30.0, hints);
    list
}

/// The gravity machine: `gravity` times the Earth's, between the arrows that change it.
#[must_use]
pub fn gravity_screen(gravity: u16, behind: Behind) -> DrawList {
    let mut list = begin(behind);
    let text = "Choose the level of gravity training.";
    message_window(&mut list, behind.window(), None, text, false);
    let (centre, middle) = (WHOLE.x + WHOLE.w / 2.0, WHOLE.y + 110.0);
    let chip = Rect::new(centre - 150.0, middle - 24.0, 300.0, 48.0);
    list.fill(chip, palette::ORANGE);
    let label = format!("{gravity}x Gravity");
    list.text(centre, middle, &label, LARGE_TEXT, palette::CREAM, Align::Centre);
    let y = middle - CURSOR_HEIGHT / 2.0;
    list.push(Op::Arrow { x: chip.x - 34.0, y, left: true });
    list.push(Op::Arrow { x: chip.right() + 16.0, y, left: false });
    key_hints(&mut list, WHOLE.bottom() - 30.0, &["Left/Right  Change", "A  Train"]);
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(name: &str) -> Member {
        Member {
            name: name.to_owned(),
            level: 20,
            hp: 100,
            max_hp: 120,
            ki: 9_999,
            max_ki: 9_999,
            bp: 1000,
            face: Some(1),
        }
    }

    fn view(fighters: Option<Fighters>, message: Option<Message>) -> TrainingView {
        TrainingView {
            trainer: "Yamcha".into(),
            left: 9,
            zeni: 300,
            cost: None,
            fighters,
            help: "",
            message,
        }
    }

    fn texts(list: &DrawList) -> Vec<String> {
        list.texts().map(|(_, _, text)| text.to_owned()).collect()
    }

    #[test]
    fn every_name_of_the_party_stays_in_its_cell() {
        let names = ["Gohan", "Piccolo", "Krillin", "Yamcha", "Tien", "Chiaotzu", "Vegeta"];
        let cells = names
            .iter()
            .map(|name| Some(Fighter { member: member(name), trains: true }))
            .chain([None, None])
            .collect();
        let fighters = Fighters { cells, cursor: Some(5) };
        let asked = Message { text: "Which warrior?".into(), ..Message::default() };
        let list = training_screen(&view(Some(fighters), Some(asked)));
        let width = (LIST.w - 48.0) / 3.0;
        for (index, name) in names.iter().enumerate() {
            // The header may name the same person as the trainer
            let mut inside = list.texts().filter(|(_, y, _)| *y > LIST.y && *y < LIST.bottom());
            let (x, _, _) = inside.find(|(_, _, text)| text == name).expect("whole");
            let left = LIST.x + 24.0 + width * (index % 3) as f32;
            assert!(x > left && x + text_width(name, LARGE_TEXT) < left + width, "{name}");
        }
        let cursors = list.ops().iter().filter(|op| matches!(op, Op::Cursor { .. })).count();
        assert_eq!(cursors, 1);
    }

    #[test]
    fn a_party_that_flies_under_the_originals_windows_is_never_cut() {
        let patches = |party| {
            let list = flight_screen(party);
            list.ops().iter().filter(|op| matches!(op, Op::FieldPatch { .. })).count()
        };
        assert_eq!(patches([128.0, 120.0]), FIELD_WINDOWS.len(), "in the middle, as nearly always");
        for party in [[60.0, 120.0], [204.0, 120.0], [40.0, 60.0], [90.0, 180.0]] {
            assert_eq!(flight_screen(party).ops(), [Op::Backdrop], "{party:?}");
        }
    }

    #[test]
    fn a_guest_says_so_and_the_room_closes_to_the_field() {
        let cells = vec![Some(Fighter { member: member("Nail"), trains: false })];
        let fighters = Fighters { cells, cursor: None };
        let shown = texts(&training_screen(&view(Some(fighters), Some(Message::default()))));
        assert!(shown.iter().any(|text| text == "Guest"), "{shown:?}");
        assert_eq!(training_screen(&view(None, None)).ops(), [Op::Backdrop]);
    }

    #[test]
    fn the_answers_are_apart_and_the_chosen_one_is_marked() {
        let question = Some((["Fight", "Raise KI"], 1));
        let asked = Message { text: "Which?".into(), more: false, question };
        let list = training_screen(&view(None, Some(asked)));
        let chips: Vec<Rect> = list
            .ops()
            .iter()
            .filter_map(|op| match op {
                Op::Fill { rect, color } if *color == palette::ORANGE => Some(*rect),
                _ => None,
            })
            .collect();
        let [chip] = chips[..] else { panic!("{chips:?}") };
        let (x, _, _) = list.texts().find(|(_, _, text)| *text == "Raise KI").expect("shown");
        assert!((chip.x..chip.right()).contains(&x));
        assert!(
            chip.w > text_width("Raise KI", LARGE_TEXT) + 20.0 && chip.right() < MESSAGE.right()
        );
    }

    #[test]
    fn the_whole_word_gravity_is_shown_at_the_highest_number_too() {
        for gravity in [10, 100, 9_999] {
            let list = gravity_screen(gravity, Behind::Game(Aspect::Wide));
            assert!(!list.ops().contains(&Op::Backdrop));
            assert!(texts(&list).contains(&format!("{gravity}x Gravity")));
        }
        assert!(text_width("9999x Gravity", LARGE_TEXT) < 280.0);
    }

    #[test]
    fn the_message_covers_the_originals_window() {
        // The original's window of a message: 16 to 240 across, 167 to 231 down, in the 372 x 239 pixels of the view
        let (x, y) = (1280.0 / 372.0, 720.0 / 239.0);
        assert!(WHOLE.x <= (58.0 + 16.0) * x && WHOLE.right() >= (58.0 + 240.0) * x);
        assert!(WHOLE.y <= 167.0 * y && WHOLE.bottom() >= 231.0 * y);
        let filled = Behind::Game(Aspect::Fill).window();
        assert!(filled.x <= 16.0 * 5.0 && filled.right() >= 240.0 * 5.0);
    }
}
