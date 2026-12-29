use super::*;
use crate::cheats::CheatSidecar;
use crate::draw::{Align, DrawList, Op, Rect};
use crate::layout::{HEIGHT, SMALL_TEXT, WIDTH};
use crate::mods_state::{ModState, ModsSidecar};
use crate::options::Values;
use crate::view::{CharacterLabel, ObjectLabel};

/// The table of a test character: BP of level `n` is `100 n`, but level 20 is 8050 and level 30 is 16409 (the owner's example
/// for Gohan), HP is `10 n`, KI is `2 n`, EXP starts at `n * n * 10`.
fn growth(cap: u8, min: u8) -> Growth {
    let levels = 1..=u32::from(cap);
    // Rising: 402.5 a level up to 20 (8050 at 20), then 835.9 up to 30 (16409), then 900.
    let bp: Vec<u32> = levels
        .clone()
        .map(|n| match n {
            ..=20 => n * 402 + n / 2,
            21..=30 => 8050 + (n - 20) * 8359 / 10,
            _ => 16409 + (n - 30) * 900,
        })
        .collect();
    Growth {
        bp,
        max_hp: levels.clone().map(|n| (n * 10) as u16).collect(),
        max_ki: levels.clone().map(|n| (n * 2) as u16).collect(),
        exp: levels.clone().map(|n| n * n * 10).collect(),
        byte_0e: levels.map(|n| (n % 7) as u8).collect(),
        cap,
        min,
    }
}

fn labels() -> Labels {
    let names = [
        "Goku", "Gohan", "Piccolo", "Krillin", "Tien", "Yamcha", "Chiaotzu", "Vegeta", "Nail",
        "Tsumuri", "Maima", "Dende",
    ];
    let characters = names
        .iter()
        .enumerate()
        .map(|(id, name)| CharacterLabel {
            name: (*name).to_owned(),
            face: Some(id as u8),
            class: None,
        })
        .collect();
    let objects = (0..OBJECTS as u8)
        .map(|id| ObjectLabel {
            name: format!("Obj{id}"),
            attribute: if id == 26 { 0x21 } else { 0xC9 },
            story: id == 26,
            ally: id % 2 == 0,
            help: vec![format!("Help {id}")],
            ..ObjectLabel::default()
        })
        .collect();
    let mut growth_table = vec![growth(47, 1), growth(48, 1), growth(47, 1)];
    growth_table.extend((3..7).map(|_| growth(48, 1)));
    growth_table.push(growth(47, 17)); // Vegeta
    growth_table.extend([Growth::default(), Growth::default(), Growth::default()]); // Nail, Tsumuri, Maima
    growth_table.push(growth(3, 1)); // Dende
    Labels { characters, objects, growth: growth_table, ..Labels::default() }
}

fn record(id: u8, level: u8, bp: u32) -> Record {
    let mut r = Record::blank();
    r.set_flags(0xC0);
    r.set_unit_id(id);
    r.set_character_id(id);
    r.set_level(level);
    r.set_bp(bp);
    r.set_max_hp(1);
    r.set_hp(1);
    r
}

/// A cartridge whose slot 0 holds Goku (LV 10) and Gohan (LV 20, 8050 BP, the game's own), five items and 120 zeni.
fn cartridge() -> Vec<u8> {
    let mut file = SaveFile::blank();
    let mut slot = Slot::empty();
    slot.set_record(0, &record(0, 10, 1000)).unwrap();
    slot.set_record(1, &record(1, 20, 8050)).unwrap();
    slot.set_party(&[0, 1]).unwrap();
    let items: Vec<(Item, u16)> = [2_u8, 2, 4, 33, 15]
        .iter()
        .map(|&id| (Item { id, attr: 0xC8 }, if id == 15 { 0x9600 } else { 0 }))
        .collect();
    slot.set_item_list(&items).unwrap();
    slot.set_zeni(120).unwrap();
    file.set_slot(0, &slot).unwrap();
    file.as_bytes().to_vec()
}

fn editor() -> Editor {
    Editor::open(&cartridge(), &labels(), &Sidecar::empty(), [false; 3]).unwrap()
}

/// An editor on slot 0, on Gohan.
fn on_gohan() -> Editor {
    let mut e = editor();
    e.key(Key::A);
    e.key(Key::R);
    assert_eq!(e.session().unwrap().members[e.session().unwrap().member].id, 1);
    e
}

fn gohan(e: &Editor) -> Record {
    e.session().unwrap().members[1].record
}

#[test]
fn the_picker_shows_the_slots_and_opens_a_game_only() {
    let mut e = editor();
    assert!(matches!(e.cards()[0], Card::Game { .. }));
    assert_eq!(e.cards()[1], Card::Empty);
    let Card::Game { summary, cheats } = &e.cards()[0] else { panic!() };
    assert_eq!((summary.level, summary.zeni, summary.items, *cheats), (10, 120, 5, false));
    e.key(Key::Down);
    e.key(Key::A);
    assert_eq!(e.stage(), Stage::Slots, "an empty slot does not open");
    e.key(Key::Up);
    e.key(Key::A);
    assert_eq!(e.stage(), Stage::Edit);
    assert_eq!(e.session().unwrap().members.len(), 2);
}

#[test]
fn a_damaged_slot_is_refused_with_its_line() {
    let mut sram = cartridge();
    sram[SLOT_BASES[0] + 5] ^= 0xFF;
    sram[SLOT_BASES[0] + ssd_save::BACKUP_OFFSET + 5] ^= 0xFF;
    let mut e = Editor::open(&sram, &labels(), &Sidecar::empty(), [false; 3]).unwrap();
    assert_eq!(e.cards()[0], Card::Damaged);
    e.key(Key::A);
    assert_eq!(e.stage(), Stage::Slots);
    assert_eq!(e.notice(), Some("Slot 01 is damaged and cannot be edited."));
}

#[test]
fn a_level_change_sets_the_stats_from_the_rows_and_the_bp_to_the_table_plus_the_delta() {
    let mut e = on_gohan();
    // 10 presses up from 20 to 30: BP is the table's 16409, HP and KI full, EXP at the start of the level.
    for _ in 0..10 {
        e.key(Key::Right);
    }
    let r = gohan(&e);
    assert_eq!((r.level(), r.bp()), (30, 16409));
    assert_eq!((r.max_hp(), r.hp(), r.max_ki(), r.ki(), r.exp()), (300, 300, 60, 60, 9000));
    // Down to BP, +3000 by hand.
    e.key(Key::Down);
    for _ in 0..3000 {
        e.key(Key::Right);
    }
    assert_eq!(gohan(&e).bp(), 19409);
    let g = e.labels().growth[1].clone();
    assert_eq!(delta_of(&g, &gohan(&e)), 3000);
    // Back on the level row: the delta follows the level.
    e.key(Key::Up);
    e.key(Key::Left);
    let r = gohan(&e);
    let table29 = e.labels().growth[1].bp[28];
    assert_eq!((r.level(), r.bp()), (29, table29 + 3000));
    // Y on the BP row: the level's own value.
    e.key(Key::Down);
    e.key(Key::Y);
    assert_eq!(gohan(&e).bp(), table29);
    assert_eq!(delta_of(&g, &gohan(&e)), 0);
}

#[test]
fn the_originals_level_up_adds_the_row_so_the_delta_survives_it() {
    // The game's level-up adds the row of the new level to the record's BP (`03:851B`).
    let g = growth(48, 1);
    let mut r = record(1, 20, 8050 + 3000);
    let before = delta_of(&g, &r);
    for level in 21..=30_u8 {
        let gain = g.bp[usize::from(level) - 1] - g.bp[usize::from(level) - 2];
        // The original's add, with the 24-bit wrap of the record.
        r.set_bp((r.bp() + gain) & 0xFF_FFFF);
        r.set_level(level);
    }
    assert_eq!(r.bp(), 16409 + 3000);
    assert_eq!(delta_of(&g, &r), before, "the delta is the same after ten level-ups");
    // A negative delta is kept too.
    let mut low = record(1, 20, 8050 - 1000);
    let gain = g.bp[20] - g.bp[19];
    low.set_bp(low.bp() + gain);
    low.set_level(21);
    assert_eq!(delta_of(&g, &low), -1000);
}

#[test]
fn the_caps_the_floor_and_the_fixed_levels_are_refused_with_their_lines() {
    let mut e = editor();
    e.key(Key::A);
    // Goku (cap 47) at 10: up to 47, then refused.
    for _ in 0..40 {
        e.key(Key::Right);
    }
    assert_eq!(e.session().unwrap().members[0].record.level(), 47);
    assert_eq!(e.notice(), Some("Goku stops at LV 47."));
    // Gohan stops at 48.
    e.key(Key::R);
    for _ in 0..40 {
        e.key(Key::Right);
    }
    assert_eq!(gohan(&e).level(), 48);
    assert_eq!(e.notice(), Some("Gohan stops at LV 48."));
    // The first row is LV 1.
    for _ in 0..60 {
        e.key(Key::Left);
    }
    assert_eq!(gohan(&e).level(), 1);
    assert_eq!(e.notice(), Some("Gohan starts at LV 1."));
    // Vegeta starts at 17, Dende stops at 3, Nail has no table.
    let g = |id: usize| e.labels().growth[id].clone();
    assert_eq!((g(7).min, g(11).cap, g(8).has_levels()), (17, 3, false));
}

#[test]
fn a_member_without_a_level_table_edits_the_bp_only() {
    let mut sram = SaveFile::from_bytes(&cartridge()).unwrap();
    let mut slot = sram.slot(0).unwrap();
    slot.set_record(8, &record(8, 36, 5000)).unwrap();
    slot.set_party(&[0, 8]).unwrap();
    sram.set_slot(0, &slot).unwrap();
    let mut e = Editor::open(sram.as_bytes(), &labels(), &Sidecar::empty(), [false; 3]).unwrap();
    e.key(Key::A);
    e.key(Key::R);
    e.key(Key::Right);
    assert_eq!(e.notice(), Some("Nail has no level table."));
    assert_eq!(e.session().unwrap().members[1].record.level(), 36);
    e.key(Key::Down);
    e.key(Key::Right);
    assert_eq!(e.session().unwrap().members[1].record.bp(), 5001);
}

#[test]
fn the_bp_is_held_between_zero_and_nine_million_nine_hundred_ninety_nine_thousand() {
    let mut e = on_gohan();
    e.key(Key::Down);
    e.change_bp(i64::from(BP_MAX));
    assert_eq!(gohan(&e).bp(), BP_MAX);
    assert_eq!(e.notice(), Some("BP stops at 9999999."));
    e.change_bp(-20_000_000);
    assert_eq!(gohan(&e).bp(), 0);
    // Holding the right key accelerates: after the delay the steps are 1, then 10, 100 and 1000.
    e.change_bp(1000);
    e.key(Key::Right);
    let start = gohan(&e).bp();
    for _ in 0..200 {
        e.held(1);
    }
    assert!(gohan(&e).bp() > start + 7_000, "{}", gohan(&e).bp());
    // A level change keeps the value at the cap too.
    e.change_bp(i64::from(BP_MAX));
    e.key(Key::Up);
    e.key(Key::Left);
    assert!(gohan(&e).bp() <= BP_MAX);
}

fn on_bag() -> Editor {
    let mut e = editor();
    e.key(Key::A);
    e.key(Key::L); // Party, first member: L goes to the last page (Tools)
    e
}

#[test]
fn the_pages_are_walked_with_l_and_r_through_the_members_and_the_tabs() {
    let mut e = editor();
    e.key(Key::A);
    assert_eq!(e.session().unwrap().page, Page::Party);
    e.key(Key::R);
    assert_eq!(e.session().unwrap().member, 1);
    e.key(Key::R);
    assert_eq!(e.session().unwrap().page, Page::All);
    e.key(Key::R);
    e.key(Key::R);
    assert_eq!(e.session().unwrap().page, Page::Tools);
    e.key(Key::R);
    assert_eq!((e.session().unwrap().page, e.session().unwrap().member), (Page::Party, 0));
    e.key(Key::L);
    assert_eq!(e.session().unwrap().page, Page::Tools);
    e.key(Key::L);
    e.key(Key::L);
    e.key(Key::L);
    assert_eq!((e.session().unwrap().page, e.session().unwrap().member), (Page::Party, 1));
}

#[test]
fn the_count_stepper_removes_at_zero_stops_at_ninety_nine_and_leaves_key_items_alone() {
    let mut e = editor();
    e.key(Key::A);
    e.key(Key::R);
    e.key(Key::R); // All
    // Stacks in bag order: the key items first (Dragon Ball 33), then Obj2 x2, Obj4, Obj15.
    let all = e.stacks(Page::All);
    assert_eq!(
        all.iter().map(|s| (s.object, s.count)).collect::<Vec<_>>(),
        [(33, 1), (2, 2), (4, 1), (15, 1)]
    );
    // Cursor on the Dragon Ball: one at a time.
    e.key(Key::Right);
    assert_eq!(e.notice(), Some("\"Obj33\": one at a time."));
    e.key(Key::Down);
    for _ in 0..200 {
        e.key(Key::Right);
    }
    assert_eq!(e.stacks(Page::All)[1].count, 99);
    assert_eq!(e.notice(), Some("Obj2: 99 is the most a stack holds."));
    for _ in 0..98 {
        e.key(Key::Left);
    }
    assert_eq!(e.stacks(Page::All)[1].count, 1);
    e.key(Key::Left);
    assert_eq!(e.stacks(Page::All).len(), 3, "0 removes the stack");
}

#[test]
fn y_removes_a_stack_without_a_question_but_a_story_stack_asks_with_the_cursor_on_cancel() {
    let mut e = editor();
    e.key(Key::A);
    e.key(Key::R);
    e.key(Key::R);
    e.key(Key::Down); // Obj2
    e.key(Key::Y);
    assert_eq!(e.stage(), Stage::Edit);
    assert!(e.stacks(Page::All).iter().all(|s| s.object != 2));
    e.key(Key::Up); // the Dragon Ball
    e.key(Key::Y);
    assert!(matches!(e.stage(), Stage::Ask(Ask::Remove { .. }, 1)), "the cursor starts on Cancel");
    e.key(Key::A);
    assert_eq!(e.stage(), Stage::Edit);
    assert!(e.stacks(Page::All).iter().any(|s| s.object == 33), "Cancel keeps it");
    e.key(Key::Y);
    e.key(Key::Left);
    e.key(Key::A);
    assert!(e.stacks(Page::All).iter().all(|s| s.object != 33), "Remove anyway takes it");
}

#[test]
fn the_picker_adds_units_to_the_stack_and_asks_before_a_story_object() {
    let mut e = on_bag();
    e.key(Key::X);
    assert_eq!(e.stage(), Stage::Add);
    // Pick Obj2 (id 2): R twice from 0, three units.
    e.key(Key::R);
    e.key(Key::R);
    for _ in 0..2 {
        e.key(Key::Right);
    }
    e.key(Key::A);
    assert_eq!(e.session().unwrap().bag.units_of(2), 5, "2 + 3 join the stack");
    assert_eq!(e.stage(), Stage::Add, "the picker stays");
    // Y back to 1.
    e.key(Key::Y);
    assert_eq!(e.session().unwrap().how_many, 1);
    // A story object (26, Gohan): a question, Cancel by default.
    for _ in 0..24 {
        e.key(Key::R);
    }
    assert_eq!(e.session().unwrap().pick, 26);
    e.key(Key::A);
    assert!(matches!(e.stage(), Stage::Ask(Ask::Add { object: 26, count: 1 }, 1)));
    e.key(Key::A);
    assert_eq!(e.session().unwrap().bag.units_of(26), 0, "Cancel adds nothing");
    e.key(Key::A);
    e.key(Key::Left);
    e.key(Key::A);
    assert_eq!(e.session().unwrap().bag.units_of(26), 1);
    // A key item already held is one at a time; the Moon (20) is a story object too.
    for _ in 0..7 {
        e.key(Key::R);
    }
    assert_eq!(e.session().unwrap().pick, 33);
    e.key(Key::A);
    assert_eq!(e.notice(), Some("\"Obj33\": one at a time."));
    assert!(story(e.labels(), 20) && story(e.labels(), 23) && !story(e.labels(), 2));
}

#[test]
fn a_bag_of_sixty_stacks_refuses_a_new_object_but_still_stacks_the_ones_it_has() {
    let mut e = on_bag();
    {
        let session = e.session.as_mut().unwrap();
        session.bag = Bag::new(Rules { slots: 2, stack: 99 });
        session.bag.add(2, 0, Class::of(2, false)).unwrap();
        session.bag.add(4, 0, Class::of(4, false)).unwrap();
        session.pick = 6;
    }
    e.stage = Stage::Add;
    e.key(Key::A);
    assert_eq!(e.notice(), Some("Bag full: no slot left for a new object."));
    assert_eq!(e.session().unwrap().bag.units_of(6), 0);
    e.session.as_mut().unwrap().pick = 4;
    e.key(Key::A);
    assert_eq!(e.session().unwrap().bag.units_of(4), 2);
}

#[test]
fn finishing_with_no_change_leaves_with_a_line_and_with_a_change_asks_with_the_cursor_on_keep_editing()
 {
    let mut e = editor();
    e.key(Key::A);
    e.key(Key::Start);
    assert_eq!((e.stage(), e.notice()), (Stage::Slots, Some("Nothing changed.")));
    e.key(Key::A);
    e.key(Key::B);
    assert_eq!(e.stage(), Stage::Slots, "B with nothing changed just leaves");
    e.key(Key::A);
    e.key(Key::Right);
    assert!(e.changed());
    e.key(Key::B);
    assert_eq!(e.stage(), Stage::Write(2), "Keep editing is the first choice");
    e.key(Key::A);
    assert_eq!(e.stage(), Stage::Edit);
    e.key(Key::Start);
    e.key(Key::Up);
    e.key(Key::A);
    assert_eq!(e.stage(), Stage::Slots);
    assert!(e.take_commit().is_none(), "Write was not chosen");
    e.key(Key::A);
    assert!(!e.changed(), "Discard dropped the edit");
}

#[test]
fn writing_the_slot_projects_the_bag_with_attributes_state_words_count_and_a_good_checksum() {
    let mut e = on_gohan();
    for _ in 0..10 {
        e.key(Key::Right);
    }
    e.key(Key::Down);
    for _ in 0..3000 {
        e.key(Key::Right);
    }
    // Bag: remove the Dragon Ball? No: add 2 of Obj6 and one Obj8.
    e.key(Key::R);
    e.key(Key::X);
    for _ in 0..6 {
        e.key(Key::R);
    }
    e.key(Key::Right);
    e.key(Key::A);
    e.key(Key::Y);
    e.key(Key::R);
    e.key(Key::R);
    e.key(Key::A);
    e.key(Key::B);
    e.key(Key::Start);
    assert_eq!(e.stage(), Stage::Write(2));
    e.key(Key::Up);
    e.key(Key::Up);
    e.key(Key::A);
    let commit = e.take_commit().expect("a write");
    assert_eq!((commit.slot, commit.edited.clone()), (0, vec![(Some(1), 1)]));
    let file = SaveFile::from_bytes(&commit.sram).unwrap();
    assert_eq!(file.status(0), Ok(SlotStatus::Good));
    let slot = file.slot(0).unwrap();
    let g = slot.record(1).unwrap();
    assert_eq!((g.level(), g.bp(), g.exp(), g.max_hp()), (30, 16409 + 3000, 9000, 300));
    assert_eq!(slot.record(0).unwrap().bp(), 1000, "an unchanged member is untouched");
    let items = slot.items();
    assert_eq!(slot.page()[0xB2], items.len() as u8);
    assert_eq!(
        items.iter().map(|i| i.id).collect::<Vec<_>>(),
        [33, 2, 4, 15, 6, 8],
        "key items first, then in order"
    );
    assert_eq!(items[0].attr, 0xC8, "the ROM attribute without its low bit");
    assert_eq!(slot.item_words()[3], 0x9600, "Porunga's state word follows its entry");
    assert_eq!(slot.page()[0xB3], 6, "the rows of the first page");
    assert_eq!(slot.zeni(), 120);
    // The backup copy is the same.
    let b = SLOT_BASES[0];
    assert_eq!(
        commit.sram[b..b + ssd_save::SLOT_LEN],
        commit.sram[b + ssd_save::BACKUP_OFFSET..b + ssd_save::BACKUP_OFFSET + ssd_save::SLOT_LEN]
    );
    assert_ne!(commit.old_checksum, commit.new_checksum);
    assert_eq!(commit.new_checksum, checksum_word(&commit.sram, 0));
    assert_eq!(commit.bag.units_of(6), 2);
    // The picker shows the new slot with the CHEATS badge and "Slot 01 written."
    assert_eq!(e.stage(), Stage::Slots);
    assert_eq!(e.written(), Some(0));
    assert!(matches!(e.cards()[0], Card::Game { cheats: true, .. }));
}

#[test]
fn at_most_twenty_one_entries_are_projected_and_twenty_four_when_the_bag_is_full() {
    let mut e = editor();
    e.key(Key::A);
    {
        let session = e.session.as_mut().unwrap();
        session.bag = Bag::new(Rules { slots: 30, stack: 99 });
        for object in 0..30 {
            session.bag.add(object, 0, Class::of(object, false)).unwrap();
        }
        // Make the bag count as changed.
        session.members[0].record.set_bp(1);
    }
    e.stage = Stage::Write(0);
    e.key(Key::A);
    let commit = e.take_commit().unwrap();
    let slot = SaveFile::from_bytes(&commit.sram).unwrap().slot(0).unwrap();
    assert_eq!(slot.items().len(), 24, "a full bag shows the original's 24");
    assert_eq!(commit.bag.stacks().len(), 30);
}

#[test]
fn a_write_rekeys_every_sidecar_to_the_new_checksum_and_drops_the_wide_bp_of_the_edited_members() {
    let mut e = on_gohan();
    e.key(Key::Right);
    e.stage = Stage::Write(0);
    e.key(Key::A);
    let commit = e.take_commit().unwrap();
    let (old, new) = (commit.old_checksum, commit.new_checksum);
    let mut bags = Sidecar::empty();
    let mut cheats = CheatSidecar::empty();
    cheats.store(0, old, Cheats::default());
    let mut mods = ModsSidecar::empty();
    let mut high = vec![0_u8; HIGH_BYTES];
    high[2] = 5; // party position 1 (Gohan)
    high[0x20 + 2] = 5; // snapshot of character 1
    high[0] = 7; // party position 0 stays
    mods.store(
        0,
        old,
        ModState {
            flags: Some(vec![1; crate::mods_state::FLAG_BYTES]),
            high: Some(high),
            levels: None,
            door: None,
            party: None,
        },
    );
    let mut options = SlotOptions::empty();
    let mut values = Values::new();
    values.set("difficulty.preset", 2);
    options.store(0, old, values.clone());
    // Another slot is not touched.
    options.store(2, 9, values.clone());
    commit.rekey(&mut Sidecars {
        bags: &mut bags,
        cheats: &mut cheats,
        mods: &mut mods,
        options: &mut options,
    });
    assert_eq!(bags.bag_for(0, new).map(Bag::units), Some(5));
    assert!(cheats.marked(0, new), "the badge");
    assert_eq!(options.entry_for(0, new), Some(&values));
    // The files are written before the edited save: until it is there, the save as it was finds its own entries.
    assert!(!cheats.marked(0, old) && cheats.entry_for(0, old).is_some());
    assert_eq!(options.entry_for(0, old), Some(&values));
    assert_eq!(mods.entry_for(0, old).and_then(|state| state.high.as_ref()).unwrap()[2], 5);
    assert_eq!(options.entry_for(2, 9), Some(&values));
    let state = mods.entry_for(0, new).unwrap();
    let high = state.high.as_ref().unwrap();
    assert_eq!(
        (high[0], high[2], high[0x22]),
        (7, 0, 0),
        "Gohan's high parts are gone, Goku's stay"
    );
    assert!(state.flags.is_some(), "the extended flags follow the slot");
    // A slot with no entries gets a bag and the badge, nothing else.
    let (mut bags, mut cheats, mut mods, mut options) =
        (Sidecar::empty(), CheatSidecar::empty(), ModsSidecar::empty(), SlotOptions::empty());
    commit.rekey(&mut Sidecars {
        bags: &mut bags,
        cheats: &mut cheats,
        mods: &mut mods,
        options: &mut options,
    });
    assert!(bags.bag_for(0, new).is_some() && cheats.marked(0, new));
    assert!(mods.entry_for(0, new).is_none() && options.entry_for(0, new).is_none());
}

#[test]
fn a_slot_that_moves_to_a_new_checksum_takes_its_sidecar_entries_unchanged() {
    let mut bag = Bag::new(Rules::default());
    bag.add(40, 0, Class::of(40, false)).unwrap();
    bag.add(40, 0, Class::of(40, false)).unwrap();
    let mut bags = Sidecar::empty();
    bags.store(1, 7, &bag);
    let mut cheats = CheatSidecar::empty();
    cheats.store(1, 7, Cheats::default());
    let mut mods = ModsSidecar::empty();
    let state = ModState {
        flags: Some(vec![1; crate::mods_state::FLAG_BYTES]),
        high: Some(vec![5; HIGH_BYTES]),
        levels: None,
        door: None,
        party: None,
    };
    mods.store(1, 7, state.clone());
    let mut options = SlotOptions::empty();
    let mut values = Values::new();
    values.set("difficulty.preset", 2);
    options.store(1, 7, values.clone());
    let mut sidecars =
        Sidecars { bags: &mut bags, cheats: &mut cheats, mods: &mut mods, options: &mut options };
    sidecars.follow(1, 7, 8);
    sidecars.follow(1, 7, 8); // again, as after a run cut short before the save was written: nothing changes
    assert_eq!(bags.bag_for(1, 8).map(Bag::units), Some(2));
    assert_eq!(mods.entry_for(1, 8), Some(&state), "flags and wide BP as they were");
    assert!(cheats.entry_for(1, 8).is_some() && !cheats.marked(1, 8), "no badge is added");
    assert_eq!(options.entry_for(1, 8), Some(&values));
    assert_eq!(
        mods.entry_for(1, 7),
        Some(&state),
        "the save as it was keeps its own until it is replaced"
    );
}

#[test]
fn a_slot_that_changed_under_the_editor_is_not_written_over() {
    let mut e = on_gohan();
    e.key(Key::Right);
    let mut other = cartridge();
    other[SLOT_BASES[0] + 0x10] ^= 1;
    e.observe(&other);
    assert_eq!(e.stage(), Stage::Slots);
    assert_eq!(e.notice(), Some("Slot 01 changed. Open it again."));
    assert!(e.session().is_none());
}

#[test]
fn the_saved_bag_of_a_slot_is_the_one_the_editor_edits() {
    let sram = cartridge();
    let checksum = checksum_word(&sram, 0);
    let mut bag = Bag::new(Rules::default());
    bag.add(2, 0, Class::of(2, false)).unwrap();
    for _ in 0..40 {
        bag.add(7, 0, Class::of(7, false)).unwrap();
    }
    let mut sidecar = Sidecar::empty();
    sidecar.store(0, checksum, &bag);
    let mut e = Editor::open(&sram, &labels(), &sidecar, [false; 3]).unwrap();
    let Card::Game { summary, .. } = &e.cards()[0] else { panic!() };
    assert_eq!(summary.items, 41, "the units of the bag");
    e.key(Key::A);
    assert_eq!(e.session().unwrap().bag.units_of(7), 40);
    // A sidecar for another checksum is not the slot's: the bag is rebuilt from the list.
    let mut stale = Sidecar::empty();
    stale.store(0, checksum ^ 1, &bag);
    let mut e = Editor::open(&sram, &labels(), &stale, [false; 3]).unwrap();
    e.key(Key::A);
    assert_eq!(e.session().unwrap().bag.units_of(7), 0);
    assert_eq!(e.session().unwrap().bag.units_of(2), 2);
}

#[test]
fn every_screen_draws_inside_the_space_with_the_texts_of_the_design() {
    let mut e = editor();
    let texts =
        |e: &Editor| -> Vec<String> { scene(e).texts().map(|(_, _, t)| t.to_owned()).collect() };
    assert!(texts(&e).contains(&"Edit saves".to_owned()));
    e.key(Key::A);
    let party = texts(&e);
    assert!(
        party.iter().any(|t| t == "Slot 01") && party.iter().any(|t| t.starts_with("Left Right"))
    );
    e.key(Key::R);
    e.key(Key::Right);
    e.key(Key::Down);
    e.key(Key::Right);
    let party = texts(&e);
    assert!(party.iter().any(|t| t.contains("over the game's")), "{party:?}");
    for _ in 0..2 {
        e.key(Key::R);
    }
    assert!(texts(&e).iter().any(|t| t == "Bag"));
    e.key(Key::X);
    assert!(texts(&e).iter().any(|t| t == "-- Add object --"));
    e.key(Key::B);
    e.key(Key::Start);
    let sheet = texts(&e);
    assert!(sheet.iter().any(|t| t.starts_with("Write the changes to slot 01")), "{sheet:?}");
    assert!(sheet.iter().any(|t| t == "Keep editing"));
    // Nothing leaves the 1280 x 720 space.
    for op in scene(&e).ops() {
        if let Op::Text { x, y, .. } = op {
            assert!((0.0..=WIDTH).contains(x) && (0.0..=HEIGHT).contains(y), "{x} {y}");
        }
    }
    assert_eq!(title_strip(true, 0.0, |_| true).texts().count(), 4);
    assert_eq!(title_strip(false, 0.0, |_| true).texts().count(), 2);
}

/// The horizontal extent of each text run: (left, right, y, text).
fn extents(list: &DrawList) -> Vec<(f32, f32, f32, String)> {
    list.ops()
        .iter()
        .filter_map(|op| match op {
            Op::Text { x, y, text, size, align, .. } => {
                let width = crate::layout::text_width(text, *size);
                let left = match align {
                    Align::Left => *x,
                    Align::Right => x - width,
                    Align::Centre => x - width / 2.0,
                };
                Some((left, left + width, *y, text.clone()))
            }
            _ => None,
        })
        .collect()
}

/// No two runs of one line touch each other (the old value, the arrow and the new value of a row were one blur).
fn assert_no_collision(list: &DrawList) {
    let runs = extents(list);
    for (n, a) in runs.iter().enumerate() {
        for b in &runs[n + 1..] {
            if (a.2 - b.2).abs() < 1.0 {
                assert!(a.1 + 2.0 <= b.0 || b.1 + 2.0 <= a.0, "{a:?} runs into {b:?}");
            }
        }
    }
}

#[test]
fn the_old_value_the_arrow_and_the_new_value_of_a_row_keep_their_own_columns() {
    // Six digits of the new value (28 px) and of the old one (16 px) still sit apart, whatever the figures.
    use crate::layout::text_width;
    let old_left = super::draw::OLD_RIGHT - text_width("999999", SMALL_TEXT);
    assert!(old_left > super::draw::RIGHT_WINDOW.x, "{old_left}");
    let (old_right, arrow_left) = (super::draw::OLD_RIGHT, super::draw::ARROW_LEFT);
    assert!(old_right + 8.0 <= arrow_left);
    assert!(
        super::draw::ARROW_LEFT + text_width(">", SMALL_TEXT) + 8.0
            <= super::draw::NEW_RIGHT - text_width("999999", 28.0)
    );
    // And a member whose level, HP, KI, EXP and next-level figures all change draws no run into another.
    let mut e = on_gohan();
    e.key(Key::Right);
    e.key(Key::Right);
    assert_no_collision(&scene(&e));
}

#[test]
fn the_write_sheet_and_the_story_question_keep_their_lines_in_their_windows() {
    let mut e = on_bag();
    e.key(Key::X);
    for _ in 0..3 {
        e.key(Key::R);
    }
    e.key(Key::A);
    e.key(Key::B);
    e.key(Key::Start);
    // The runs painted after the window itself (what lies under it is the editor's page).
    let inside = |list: &DrawList, window: Rect, what: &str| {
        let from = list
            .ops()
            .iter()
            .position(|op| matches!(op, Op::Window { rect } if *rect == window))
            .expect(what);
        let mut above = DrawList::new();
        // Up to the next window (the foot of the picker comes after the question).
        for op in list.ops()[from..]
            .iter()
            .enumerate()
            .take_while(|(n, op)| *n == 0 || !matches!(op, Op::Window { .. }))
            .map(|(_, op)| op)
        {
            above.push(op.clone());
        }
        for (left, right, _, text) in extents(&above) {
            assert!(
                left >= window.x && right <= window.right() - 8.0,
                "{what}: {text:?} {left} {right}"
            );
        }
    };
    assert!(matches!(e.stage(), Stage::Write(_)), "{:?}", e.stage());
    inside(&scene(&e), Rect::new(320.0, 150.0, 640.0, 400.0), "write sheet");
    // The question of the picker (26 is the story object of the fixture).
    let mut e = on_bag();
    e.key(Key::X);
    for _ in 0..26 {
        e.key(Key::R);
    }
    e.key(Key::A);
    assert!(matches!(e.stage(), Stage::Ask(..)));
    let list = scene(&e);
    inside(&list, Rect::new(760.0, 438.0, 480.0, 170.0), "story question");
    assert!(extents(&list).iter().any(|(_, _, _, text)| text == "! STORY ITEM"));
    assert!(list.texts().any(|(_, _, t)| t.contains("Add anyway or Cancel")));
}

/// An editor on slot 0 with the pack's level cap and the mod state `mods`, on Gohan (the character with the 48-level table).
fn with_the_pack(cap: u16, mods: &ModsSidecar, sram: &[u8]) -> Editor {
    let mut e = Editor::open(sram, &labels(), &Sidecar::empty(), [false; 3]).unwrap();
    e.set_progression(Some(cap), mods);
    e.key(Key::A);
    e.key(Key::R);
    assert_eq!(e.session().unwrap().members[e.session().unwrap().member].id, 1);
    e
}

fn rekeyed(commit: &Commit, mods: &mut ModsSidecar) {
    commit.rekey(&mut Sidecars {
        bags: &mut Sidecar::empty(),
        cheats: &mut CheatSidecar::empty(),
        mods,
        options: &mut SlotOptions::empty(),
    });
}

#[test]
fn without_the_pack_a_level_past_the_games_cap_is_refused_and_the_state_is_untouched() {
    let mut e = on_gohan();
    e.change_level(100);
    assert_eq!(e.session().unwrap().members[1].level(), 48, "the game's cap");
    e.change_level(1);
    assert_eq!(e.notice(), Some("Gohan stops at LV 48."));
    assert_eq!(e.bp_max(), u64::from(BP_MAX));
    // A level cap of the game's own (48) is no pack with the parameter, and a held key does not stride the levels.
    let mut also = Editor::open(&cartridge(), &labels(), &Sidecar::empty(), [false; 3]).unwrap();
    also.set_progression(Some(48), &ModsSidecar::empty());
    assert_eq!(also.level_cap(), None);
    also.key(Key::A);
    also.key(Key::R);
    also.step(1, 100);
    assert_eq!(
        also.session().unwrap().members[1].level(),
        21,
        "one level a press, whatever the scale"
    );
    // A write leaves the mod state alone.
    e.stage = Stage::Write(0);
    e.key(Key::A);
    let commit = e.take_commit().unwrap();
    assert_eq!(commit.wide.len(), 0);
    let mut mods = ModsSidecar::empty();
    rekeyed(&commit, &mut mods);
    assert!(mods.entry_for(0, commit.new_checksum).is_none());
}

#[test]
fn with_the_pack_a_level_up_to_its_cap_is_set_on_the_games_curves_and_written_to_the_mod_state() {
    let sram = cartridge();
    let mut e = with_the_pack(999, &ModsSidecar::empty(), &sram);
    assert_eq!(e.bp_max(), BP_MAX_WIDE);
    // The owner's delta: +3000 at level 20 (the game's own BP, 8050).
    e.key(Key::Down);
    for _ in 0..3000 {
        e.key(Key::Right);
    }
    e.key(Key::Up);
    e.change_level(979);
    let growth = e.labels().growth[1].clone();
    let point = growth.anchor().unwrap().at(999);
    let member = e.session().unwrap().members[1].clone();
    assert_eq!((member.level(), member.record.level(), member.wide.level), (999, 99, 999));
    assert_eq!(member.bp(), point.bp + 3000, "BP = curve(level) + delta");
    assert!(member.bp() > 1 << 24, "a wide BP: its high part is in the mod state");
    assert_eq!(member.wide.bp_high, (member.bp() >> 24) as u16);
    assert_eq!(member.exp(), point.exp, "the EXP the level begins at, with its high byte");
    assert_eq!(member.wide.exp_high, (point.exp >> 24) as u8);
    assert_eq!(
        (member.record.max_hp(), member.record.max_ki(), member.record.hp()),
        (point.max_hp, point.ki as u16, point.max_hp)
    );
    // Down a level and up again: the delta is kept.
    e.change_level(-1);
    assert_eq!(e.session().unwrap().members[1].bp(), growth.anchor().unwrap().at(998).bp + 3000);
    e.change_level(1);
    // The cap holds, and says so.
    e.change_level(1);
    assert_eq!(e.notice(), Some("Gohan stops at LV 999."));
    // Write: the record, then the state re-keyed to the new checksum word.
    e.stage = Stage::Write(0);
    e.key(Key::A);
    let commit = e.take_commit().unwrap();
    let written = SaveFile::from_bytes(&commit.sram).unwrap().slot(0).unwrap().record(1).unwrap();
    assert_eq!((written.level(), u64::from(written.bp())), (99, member.bp() & 0xFF_FFFF));
    assert_eq!(u64::from(written.exp()), member.exp() & 0xFF_FFFF);
    let mut mods = ModsSidecar::empty();
    rekeyed(&commit, &mut mods);
    assert!(mods.entry_for(0, commit.old_checksum).is_none());
    let state = mods.entry_for(0, commit.new_checksum).expect("the state follows the slot");
    let levels = state.levels.as_ref().unwrap();
    assert_eq!(u16::from_le_bytes([levels[2], levels[3]]), 999, "Gohan's wide level");
    assert_eq!(levels[24 + 1], member.wide.exp_high);
    let high = state.high.as_ref().unwrap();
    assert_eq!(u16::from_le_bytes([high[2], high[3]]), member.wide.bp_high, "party position 1");
    // Opened again, the slot reads back as it was written, in the picker too.
    let mut again = Editor::open(&commit.sram, &labels(), &Sidecar::empty(), [false; 3]).unwrap();
    again.set_progression(Some(999), &mods);
    again.key(Key::A);
    again.key(Key::R);
    let back = again.session().unwrap().members[1].clone();
    assert_eq!((back.level(), back.bp(), back.exp()), (999, member.bp(), member.exp()));
    assert!(!back.changed());
    // And a second member edited later keeps Gohan's part of the state.
    again.key(Key::L);
    again.change_level(190);
    again.stage = Stage::Write(0);
    again.key(Key::A);
    let second = again.take_commit().unwrap();
    rekeyed(&second, &mut mods);
    let state = mods.entry_for(0, second.new_checksum).unwrap();
    let levels = state.levels.as_ref().unwrap();
    assert_eq!(u16::from_le_bytes([levels[0], levels[1]]), 200, "Goku's");
    assert_eq!(u16::from_le_bytes([levels[2], levels[3]]), 999, "Gohan's is kept");
}

#[test]
fn a_level_inside_the_games_table_clears_the_wide_level_and_a_pack_cap_below_999_is_the_limit() {
    let mut e = with_the_pack(150, &ModsSidecar::empty(), &cartridge());
    e.change_level(500);
    assert_eq!(e.session().unwrap().members[1].level(), 150, "clamped to the pack's cap");
    assert_eq!(e.notice(), Some("Gohan stops at LV 150."));
    e.change_level(-110);
    let member = e.session().unwrap().members[1].clone();
    assert_eq!((member.level(), member.record.level(), member.wide.level), (40, 40, 0));
    assert_eq!((member.wide.exp_high, member.wide.bp_high), (0, 0));
    // A held key strides the levels with the pack: 100 at the longest.
    e.step(1, 1000);
    assert_eq!(e.session().unwrap().members[1].level(), 140);
    // The wide level counts only while the record's byte agrees with it.
    let mut record = record(1, 99, 5);
    assert_eq!(level_of(&record, &Wide { level: 150, ..Wide::default() }), 150);
    record.set_level(60);
    assert_eq!(level_of(&record, &Wide { level: 150, ..Wide::default() }), 60);
}

#[test]
fn the_levels_of_a_character_the_pack_does_not_extend_stay_at_the_games_cap() {
    let e = with_the_pack(999, &ModsSidecar::empty(), &cartridge());
    assert!(e.extended(1) && !e.extended(8) && !e.extended(11), "Nail and Dende are not extended");
    assert_eq!(e.cap_of(11), 3);
    assert_eq!(e.cap_of(1), 999);
}

#[test]
fn the_editor_draws_three_digit_levels_and_a_ten_digit_bp_inside_its_windows() {
    let mut e = with_the_pack(999, &ModsSidecar::empty(), &cartridge());
    e.change_level(979);
    e.change_bp(1_700_000_000);
    let bp = e.session().unwrap().members[1].bp();
    assert!(bp > 1_000_000_000, "{bp}");
    let list = scene(&e);
    assert!(list.texts().any(|(_, _, t)| t == "LV 999"), "the list row");
    assert!(list.texts().any(|(_, _, t)| t == format!("BP {}", crate::numbers::bp_text(bp))));
    for (left, right, _, text) in extents(&list) {
        assert!(left >= 0.0 && right <= WIDTH, "{text:?} {left} {right}");
    }
    assert_no_collision(&list);
}

// ---- Members who are not in the party ----

/// A cartridge whose slot 0 has Goku alone in the party, Krillin (LV 8) who joined and waits outside it (his flags cleared, as the
/// game does while Piccolo is back), and in Tien's place of the roster what the memory held at power-on (a character byte that is not
/// his, a level of 200).
fn cartridge_with_a_bench() -> Vec<u8> {
    let mut file = SaveFile::blank();
    let mut slot = Slot::empty();
    slot.set_record(0, &record(0, 10, 1000)).unwrap();
    let mut krillin = record(3, 8, 500);
    krillin.set_flags(0);
    krillin.set_max_hp(80);
    krillin.set_hp(80);
    slot.set_record(3, &krillin).unwrap();
    let mut noise = Record::blank();
    noise.set_character_id(0x77);
    noise.set_level(200);
    noise.set_max_hp(0x5555);
    slot.set_record(4, &noise).unwrap();
    slot.set_party(&[0]).unwrap();
    file.set_slot(0, &slot).unwrap();
    file.as_bytes().to_vec()
}

fn with_a_bench() -> Editor {
    let mut e =
        Editor::open(&cartridge_with_a_bench(), &labels(), &Sidecar::empty(), [false; 3]).unwrap();
    e.key(Key::A);
    e
}

#[test]
fn a_character_who_joined_and_waits_outside_the_party_is_listed_after_the_party() {
    let e = with_a_bench();
    let members = &e.session().unwrap().members;
    assert_eq!(members.iter().map(|m| m.id).collect::<Vec<_>>(), [0, 3], "Goku, then Krillin");
    assert_eq!(members.iter().map(|m| m.position).collect::<Vec<_>>(), [Some(0), None]);
    assert!(members[0].in_party() && !members[1].in_party());
    assert_eq!((members[1].name.as_str(), members[1].level()), ("Krillin", 8));
    // The noise of a character who never joined is not a member; nor is a blank record (the test cartridge's other records).
    assert!(!joined(&Record::blank(), 5));
    let mut noise = Record::blank();
    noise.set_character_id(4);
    noise.set_level(30);
    assert!(!joined(&noise, 4), "no maximum HP");
    noise.set_max_hp(300);
    noise.set_hp(301);
    assert!(!joined(&noise, 4), "HP above its maximum");
    noise.set_hp(300);
    assert!(joined(&noise, 4));
    assert!(!joined(&noise, 5), "the record is another character's");
    // A party of two with no bench is what it was.
    let mut plain = editor();
    plain.key(Key::A);
    assert_eq!(plain.session().unwrap().members.len(), 2);
}

#[test]
fn l_and_r_walk_the_members_outside_the_party_before_the_bag_pages() {
    let mut e = with_a_bench();
    assert_eq!(e.session().unwrap().member, 0);
    e.key(Key::R);
    let session = e.session().unwrap();
    assert_eq!((session.page, session.member), (Page::Party, 1), "Krillin, not the bag");
    e.key(Key::R);
    assert_eq!(e.session().unwrap().page, Page::All);
    e.key(Key::L);
    assert_eq!(
        (e.session().unwrap().page, e.session().unwrap().member),
        (Page::Party, 1),
        "back from the bag to the last member"
    );
    assert_eq!(Page::Allies.label(), "Ally cards", "the bag's tab of the cards of the allies");
}

#[test]
fn a_member_outside_the_party_is_edited_and_written_back_like_the_others() {
    let mut e = with_a_bench();
    e.key(Key::R);
    for _ in 0..4 {
        e.key(Key::Right);
    }
    let krillin = e.session().unwrap().members[1].clone();
    assert_eq!(krillin.level(), 12);
    assert_eq!(krillin.record.exp(), 12 * 12 * 10, "the row's own EXP");
    e.key(Key::Down);
    for _ in 0..50 {
        e.key(Key::Right);
    }
    assert_eq!(e.session().unwrap().members[1].bp(), krillin.bp() + 50);
    assert!(e.changed());
    assert_eq!(e.change_count(), 1);
    e.key(Key::Start);
    assert_eq!(e.stage(), Stage::Write(2));
    e.key(Key::Up);
    e.key(Key::Up);
    e.key(Key::A);
    let commit = e.take_commit().expect("a write");
    assert_eq!(commit.edited, [(None, 3)], "no party position");
    let slot = SaveFile::from_bytes(&commit.sram).unwrap().slot(0).unwrap();
    let written = slot.record(3).unwrap();
    assert_eq!(
        (written.level(), written.bp(), written.max_hp()),
        (12, krillin.bp() as u32 + 50, 120)
    );
    assert_eq!(slot.party(), [0], "the party is as it was");
    assert_eq!(slot.record(0).unwrap().bp(), 1000, "an unchanged member is untouched");
    assert_eq!(slot.record(4).unwrap().level(), 200, "the noise is left as it was");
    // Opened again, he reads back as written, and is not marked as changed.
    let mut again = Editor::open(&commit.sram, &labels(), &Sidecar::empty(), [false; 3]).unwrap();
    again.key(Key::A);
    assert_eq!(again.session().unwrap().members[1].level(), 12);
    assert!(!again.changed());
}

#[test]
fn a_member_outside_the_party_shows_edits_and_keeps_his_whole_bp() {
    // Krillin (3) waits with a high part of 2 in his snapshot's part; Goku (party position 0) has 9.
    let sram = cartridge_with_a_bench();
    let sum = checksum_word(&sram, 0);
    let mut high = vec![0_u8; HIGH_BYTES];
    high[0] = 9;
    high[SNAPSHOT_HIGH_AT + 6] = 2;
    let mut mods = ModsSidecar::empty();
    mods.store(0, sum, ModState { high: Some(high), ..ModState::default() });
    let mut e = Editor::open(&sram, &labels(), &Sidecar::empty(), [false; 3]).unwrap();
    e.set_progression(Some(999), &mods);
    e.key(Key::A);
    e.key(Key::R);
    let before = e.session().unwrap().members[1].clone();
    assert_eq!(before.id, 3);
    assert_eq!(before.bp(), (2 << 24) + u64::from(before.record.bp()), "the whole BP is shown");
    e.key(Key::Down);
    e.key(Key::Right);
    let member = e.session().unwrap().members[1].clone();
    assert_eq!(member.bp(), before.bp() + 1, "an edit keeps the high part");
    e.stage = Stage::Write(0);
    e.key(Key::A);
    let commit = e.take_commit().unwrap();
    assert_eq!(commit.edited, [(None, 3)]);
    rekeyed(&commit, &mut mods);
    let state = mods.entry_for(0, commit.new_checksum).unwrap();
    let high = state.high.as_ref().unwrap();
    assert_eq!((high[0], high[SNAPSHOT_HIGH_AT + 6]), (9, 2), "Goku's stays, Krillin's is kept");
    // The slot opened again reads the BP back.
    let mut again = Editor::open(&commit.sram, &labels(), &Sidecar::empty(), [false; 3]).unwrap();
    again.set_progression(Some(999), &mods);
    again.key(Key::A);
    assert_eq!(again.session().unwrap().members[1].bp(), member.bp());
}

#[test]
fn a_member_outside_the_party_gets_a_wide_bp_by_character_and_keeps_his_wide_level() {
    let mut e =
        Editor::open(&cartridge_with_a_bench(), &labels(), &Sidecar::empty(), [false; 3]).unwrap();
    e.set_progression(Some(999), &ModsSidecar::empty());
    e.key(Key::A);
    e.key(Key::R);
    assert_eq!(e.session().unwrap().members[1].id, 3);
    e.change_level(500);
    let member = e.session().unwrap().members[1].clone();
    assert_eq!(
        (member.level(), member.wide.level),
        (508, 508),
        "the wide level is kept by character"
    );
    e.change_bp(50_000_000);
    let member = e.session().unwrap().members[1].clone();
    assert!(member.wide.bp_high > 0, "past the record's 24 bits");
    e.stage = Stage::Write(0);
    e.key(Key::A);
    let commit = e.take_commit().unwrap();
    let mut mods = ModsSidecar::empty();
    rekeyed(&commit, &mut mods);
    let state = mods.entry_for(0, commit.new_checksum).unwrap();
    let high = state.high.as_ref().unwrap();
    assert_eq!(high[..SNAPSHOT_HIGH_AT], [0; SNAPSHOT_HIGH_AT], "no party slot's part");
    let at = SNAPSHOT_HIGH_AT + 6;
    assert_eq!(u16::from_le_bytes([high[at], high[at + 1]]), member.wide.bp_high);
    let levels = state.levels.as_ref().unwrap();
    assert_eq!(u16::from_le_bytes([levels[6], levels[7]]), 508, "Krillin's wide level");
}

#[test]
fn the_ally_cards_tab_has_room_and_the_list_scrolls_with_more_members_than_rows() {
    // The four tabs, laid out one after the other.
    let positions = super::draw::tab_positions();
    assert!(positions[3] > positions[2] + crate::layout::text_width("Ally cards", SMALL_TEXT));
    assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
    let list = scene(&with_a_bench());
    let texts: Vec<&str> = list
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Text { text, .. } => Some(text.as_str()),
            _ => None,
        })
        .collect();
    assert!(texts.contains(&"Ally cards") && !texts.contains(&"Allies"));
    assert!(texts.contains(&"LV 8  \u{b7}  not in the party"), "the bench is marked in the list");
    assert!(texts.contains(&"1/9"), "the count is the party's");
    let mut e = with_a_bench();
    e.key(Key::R);
    let texts: Vec<String> = scene(&e)
        .ops()
        .iter()
        .filter_map(|op| match op {
            Op::Text { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect();
    assert!(texts.iter().any(|t| t == "Not in the party"), "the panel says so");
}
