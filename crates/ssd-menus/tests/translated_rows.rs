//! The words of the Remastered screens that stand over the original's rooms (the training rooms, the gravity machine, the
//! healing pod, the shop's counter), of Load game and Restart game, and of the choices for the battles: a table with one row for each of them leaves no
//! English on the screens but what is the game's own (names, messages). The rows are those of `docs/ui-rows.txt`.

use ssd_menus::DrawList;
use ssd_menus::cheats::{Cheats, Row};
use ssd_menus::options::{Category, RowDef, difficulty};
use ssd_menus::screens::power::{PowerLine, PowerView, power_screen};
use ssd_menus::screens::shop::{Count, Entry, Message, ShopView, Trade, shop_screen};
use ssd_menus::screens::training::{
    Behind, Fighter, Fighters, TrainingView, gravity_screen, message_screen, training_screen,
};
use ssd_menus::screens::{
    ContinueView, SlotState, Summary, cheats_screen, load_list, loading_screen, options_screen,
};
use ssd_menus::ui_text::UiText;
use ssd_menus::view::{CheatsView, Member, OptionsView};

/// The list of rows a translation starts from.
const ROWS: &str = include_str!("../../../docs/ui-rows.txt");
/// What the screens show of the game's: a translation of the game's text has them.
const OF_THE_GAME: [&str; 5] = ["Yamcha", "Gohan", "Senzu", "Which?", "Namek"];

fn rows() -> Vec<&'static str> {
    ROWS.lines().filter(|line| !line.trim().is_empty() && !line.starts_with('#')).collect()
}

fn said(question: Option<([&'static str; 2], u8)>) -> Message {
    Message { text: "Which?".into(), more: false, question }
}

fn training() -> Vec<DrawList> {
    let member = Member {
        name: "Gohan".into(),
        level: 20,
        hp: 100,
        max_hp: 120,
        ki: 90,
        max_ki: 100,
        bp: 1000,
        face: Some(1),
    };
    let view = TrainingView {
        trainer: "Yamcha".into(),
        left: 9,
        zeni: 300,
        cost: None,
        fighters: None,
        help: "",
        message: Some(said(None)),
    };
    let what = |choice, help| TrainingView {
        help,
        message: Some(said(Some((["Fight", "Raise KI"], choice)))),
        ..view.clone()
    };
    let cells = [true, false].map(|trains| Some(Fighter { member: member.clone(), trains }));
    let fighters = Some(Fighters { cells: cells.to_vec(), cursor: Some(0) });
    [
        view.clone(),
        TrainingView { trainer: String::new(), ..view.clone() },
        what(0, "Fight the monsters here and earn Zeni."),
        what(1, "One warrior trains to raise the KI."),
        TrainingView {
            cost: Some(40),
            message: Some(said(Some((["Yes", "No"], 0)))),
            ..view.clone()
        },
        TrainingView { fighters, ..view },
    ]
    .iter()
    .map(training_screen)
    .collect()
}

fn shop() -> Vec<DrawList> {
    let count = |full| Some(Count { units: 3, max: 12, zeni: 30, after: 999, full });
    [
        (Trade::Buy, None),
        (Trade::Buy, count(false)),
        (Trade::Sell, None),
        (Trade::Sell, count(true)),
    ]
    .into_iter()
    .map(|(trade, count)| {
        let entry = Entry { object: 1, name: "Senzu".into(), price: Some(10), units: Some(12) };
        shop_screen(&ShopView {
            keeper: String::new(),
            face: None,
            zeni: 990,
            list: Some(trade),
            entries: vec![entry.clone(), Entry { price: None, ..entry }],
            cursor: 0,
            help: Vec::new(),
            held: 12,
            count,
            message: Message { text: "The Senzu can't be sold.".into(), ..said(None) },
        })
    })
    .collect()
}

/// The screens of Load game and Restart game. The rest of the Options page is not listed: its words are older.
fn game_page() -> Vec<DrawList> {
    let saved =
        |items| Summary { faces: vec![Some(1)], place: Some("Namek"), level: 24, zeni: 300, items };
    let slots = [SlotState::Used(Some(saved(2))), SlotState::Used(None), SlotState::Empty];
    let view = |cursor| ContinueView { slots: slots.clone(), badges: [true, false, false], cursor };
    let mut lists: Vec<_> = (0..3).map(|cursor| load_list(&view(cursor), None)).collect();
    lists.extend([load_list(&view(0), Some(1)), loading_screen(1)]);
    lists
}

fn powers() -> Vec<DrawList> {
    let line = PowerLine { name: "Gohan".into(), now: 2000, after: 1000 };
    [vec![line.clone()], vec![line; 2]]
        .map(|lines| power_screen(&PowerView { lines, restore: false }))
        .into()
}

#[test]
fn every_word_of_the_screens_has_its_row() {
    let rows = rows();
    // Each row says itself between marks, with its holes: a translation as a player writes it
    let text: Vec<_> = rows.iter().map(|row| format!("{row}\t\u{ab}{row}\u{bb}")).collect();
    let table = UiText::parse(&text.join("\n"));
    assert_eq!(table.len(), rows.len(), "no row twice");
    let mut lists = training();
    for behind in [Behind::Field, Behind::Game(ssd_menus::options::video::Aspect::Wide)] {
        lists.push(gravity_screen(20, behind));
        for question in [None, Some((["Yes", "No"], 0)), Some((["Eat", "Nothing"], 1))] {
            lists.push(message_screen(&said(question), behind));
        }
    }
    lists.extend(shop());
    lists.extend(game_page());
    lists.extend(powers());
    let mut shown = Vec::new();
    for list in &mut lists {
        list.map_text(|text| table.get_in(None, text));
        shown.extend(list.texts().map(|(_, _, text)| text.to_owned()));
    }
    for text in &shown {
        let words = text.chars().any(char::is_alphabetic);
        let done = text.starts_with('\u{ab}') && text.ends_with('\u{bb}');
        assert!(done || !words || OF_THE_GAME.contains(&text.as_str()), "{text:?} has no row");
    }
}

#[test]
fn the_words_of_the_game_page_have_their_rows() {
    let rows = rows();
    let category = Category::Game;
    let values = category.rows().iter().map(RowDef::default_index).collect();
    let mut view = OptionsView {
        category,
        row: 0,
        values,
        confirm: None,
        restart: None,
        video: None,
        controls: None,
    };
    let before = options_screen(&view);
    view.restart = Some(1);
    let asked = options_screen(&view);
    let known: Vec<&str> = before.texts().map(|(_, _, text)| text).collect();
    for (_, _, text) in asked.texts().filter(|(_, _, text)| !known.contains(text)) {
        assert!(rows.contains(&text), "{text:?} has no row");
    }
    view.restart = None;
    for (index, row) in category.rows().iter().enumerate() {
        assert!(rows.contains(&row.label), "{:?} has no row", row.label);
        assert!(rows.contains(&row.help), "{:?} has no row", row.help);
        // A help the page breaks in two lines would need a row for each
        view.row = index;
        let shown = options_screen(&view);
        assert!(shown.texts().any(|(_, _, text)| text == row.help), "{:?} is broken", row.help);
    }
}

#[test]
fn the_words_of_the_fill_aspect_have_their_rows() {
    let rows = rows();
    let category = Category::Video;
    let values: Vec<_> = category.rows().iter().map(RowDef::default_index).collect();
    let index = category.rows().iter().position(|row| row.key == "video.aspect").unwrap();
    let view = OptionsView {
        category,
        row: index,
        values,
        confirm: None,
        restart: None,
        video: None,
        controls: None,
    };
    let shown = options_screen(&view);
    for text in ["16:9 Fill", category.rows()[index].help] {
        assert!(rows.contains(&text), "{text:?} has no row");
        assert!(shown.texts().any(|(_, _, drawn)| drawn == text), "{text:?} is broken");
    }
}

#[test]
fn the_words_of_the_battle_choices_have_their_rows() {
    let rows = rows();
    let category = Category::Difficulty;
    let values: Vec<_> = category.rows().iter().map(RowDef::default_index).collect();
    for key in [difficulty::BATTLE_ZENI_KEY, difficulty::QUICK_WIN_KEY] {
        let index = category.rows().iter().position(|row| row.key == key).unwrap();
        let row = &category.rows()[index];
        let view = OptionsView {
            category,
            row: index,
            values: values.clone(),
            confirm: None,
            restart: None,
            video: None,
            controls: None,
        };
        let shown = options_screen(&view);
        for text in [row.label, row.help] {
            assert!(rows.contains(&text), "{text:?} has no row");
            assert!(shown.texts().any(|(_, _, drawn)| drawn == text), "{text:?} is broken");
        }
    }
    // Every text the cheat adds to its screen, under the cursor and on
    let mut view =
        CheatsView { cheats: Cheats::neutral(), row: Row::Exp, names: Vec::new(), spawner: None };
    view.cheats.set_random_battles_off(true);
    let before = cheats_screen(&view);
    view.cheats.set_random_battles_off(false);
    let known: Vec<&str> = before.texts().map(|(_, _, text)| text).collect();
    assert!(known.contains(&Row::AlwaysDrop.label()) && rows.contains(&Row::AlwaysDrop.label()));
    view.row = Row::AlwaysDrop;
    view.cheats.set_always_drop(true);
    let on = cheats_screen(&view);
    let added: Vec<_> = on.texts().map(|(_, _, t)| t).filter(|t| !known.contains(t)).collect();
    assert!(added.contains(&Row::AlwaysDrop.help()));
    for text in added {
        assert!(rows.contains(&text), "{text:?} has no row");
    }
}

#[test]
fn the_words_of_the_weakest_fighters_row_have_their_rows() {
    let rows = rows();
    // A boss offset no number stands for: the page that also has the pack's own choice.
    let row = difficulty::rows_of_the_weakest(0).last().expect("the Enemy levels row");
    let ssd_menus::options::Kind::Choice(choices) = row.kind else { panic!("a choice") };
    assert!(rows.contains(&row.help), "{:?} has no row", row.help);
    assert!(rows.contains(&choices[0]), "{:?} has no row", choices[0]);
    difficulty::offer_enemy_levels(true);
    difficulty::offer_weakest(Some(0));
    let category = Category::Difficulty;
    let view = OptionsView {
        category,
        row: category.rows().len() - 1,
        values: category.rows().iter().map(RowDef::default_index).collect(),
        confirm: None,
        restart: None,
        video: None,
        controls: None,
    };
    let shown = options_screen(&view);
    difficulty::offer_weakest(None);
    difficulty::offer_enemy_levels(false);
    // A help the page breaks in two lines would need a row for each.
    assert!(shown.texts().any(|(_, _, text)| text == row.help), "{:?} is broken", row.help);
}
