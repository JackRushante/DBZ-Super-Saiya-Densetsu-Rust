//! The cheat "Cards on map" against the real game: the Kaio and Guru cards used from the Item list of the map, driven with
//! the pad on a new game's field, and what they leave compared with the card's own routine run from a healing object's Use
//! (the cartridge's glitch: the fighter's BP is raised for good, the healing object is spent and the card stays).
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test field_cards_real_rom -- --ignored --nocapture`.

use ssd_game::mods::{self, BattleChoices, battle_choices_event};
use ssd_game::{cheats, scripts};
use ssd_oracle::{DEFAULT_WRAM_SEED, HookTable, Joypad, Machine, MemorySaveStore, NullAudio};
use std::path::Path;

const ITEM_LIST: u32 = 0x7E_0100;
const ITEM_COUNT: u32 = 0x7E_01B2;
const PARTY: u32 = 0x7E_0B00;
const ITEM_ID: u32 = 0x7E_0D7C;
const PARTY_SIZE: u32 = 0x7E_01BB;
/// The healing object of the list, and the two cards.
const HEAL: u8 = 1;
const KAIO: u8 = 5;
const GURU: u8 = 6;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap().bytes
}

fn peek(machine: &Machine, address: u32) -> u8 {
    machine.peek(address).unwrap()
}

/// The first party record's flags and BP.
fn fighter(machine: &Machine) -> (u8, u32) {
    let byte = |k| u32::from(peek(machine, PARTY + k));
    (peek(machine, PARTY), byte(7) | byte(8) << 8 | byte(9) << 16)
}

/// The nine party records.
fn party(machine: &Machine) -> Vec<u8> {
    (0..0x120).map(|k| peek(machine, PARTY + k)).collect()
}

/// The objects on the list.
fn items(machine: &Machine) -> Vec<u8> {
    (0..u32::from(peek(machine, ITEM_COUNT))).map(|k| peek(machine, ITEM_LIST + 2 * k)).collect()
}

fn frames(machine: &mut Machine, pad: Joypad, count: u32) {
    for _ in 0..count {
        machine.run_frame(pad, &mut NullAudio).unwrap();
    }
}

fn press(machine: &mut Machine, pad: Joypad) {
    frames(machine, pad, 4);
    frames(machine, Joypad::default(), 150);
}

const A: Joypad = joypad(true, false);
const DOWN: Joypad = joypad(false, true);

const fn joypad(a: bool, down: bool) -> Joypad {
    Joypad {
        a,
        down,
        b: false,
        x: false,
        y: false,
        l: false,
        r: false,
        up: false,
        left: false,
        right: false,
        start: false,
        select: false,
    }
}

/// A new game played to the free field, with `list` as its objects and, `with_cheat`, the cheat's hooks and its choice;
/// then the Item screen opened from the command menu.
fn item_screen(list: &[u8], with_cheat: bool) -> Machine {
    let mut machine = Machine::new(rom(), Box::new(MemorySaveStore::default())).unwrap();
    if with_cheat {
        let mut table = HookTable::new();
        cheats::install(&mut table);
        machine.set_hook_table(Some(table));
    }
    open_items(machine, list, with_cheat, false)
}

/// [`item_screen`] with the cheat on, on the image of the pack "Party boosts" and with a second fighter in the party.
fn item_screen_with_party_boosts(list: &[u8]) -> Machine {
    let rom = rom();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/party-boosts");
    let image = ssd_mod::build(&rom, &[ssd_mod::Pack::open(&dir).unwrap()], None).unwrap().bytes;
    let saves = Box::new(MemorySaveStore::default());
    let mut machine =
        Machine::with_image(image, ssd_rom::crc32(&rom), saves, DEFAULT_WRAM_SEED).unwrap();
    let mut table = HookTable::new();
    mods::install(&mut table);
    cheats::install(&mut table);
    machine.set_hook_table(Some(table));
    open_items(machine, list, true, true)
}

/// Plays `machine` to the field and opens its Item screen. `two` adds a second fighter, a copy of the first.
fn open_items(mut machine: Machine, list: &[u8], with_cheat: bool, two: bool) -> Machine {
    let mut frame = 0;
    while !(frame > 1000 && peek(&machine, 0x7E_0024) == 6 && peek(&machine, 0x7E_0025) == 0) {
        machine.run_frame(scripts::menus_input(frame), &mut NullAudio).unwrap();
        frame += 1;
        assert!(frame < 4000, "the field");
    }
    frames(&mut machine, Joypad::default(), 120);
    if two {
        let first: Vec<u8> = (0..0x20).map(|k| peek(&machine, PARTY + k)).collect();
        machine.write_wram(PARTY + 0x20, &first).unwrap();
        machine.write_wram(PARTY_SIZE, &[2]).unwrap();
    }
    for (k, &object) in list.iter().enumerate() {
        machine.write_wram(ITEM_LIST + 2 * k as u32, &[object, 0]).unwrap();
    }
    machine.write_wram(ITEM_COUNT, &[list.len() as u8]).unwrap();
    if with_cheat {
        let choices = BattleChoices { field_cards: true, ..BattleChoices::default() };
        let event = battle_choices_event(machine.wram(), choices).expect("a change");
        ssd_oracle::apply_events(&mut machine, &[event]).unwrap();
    }
    press(&mut machine, A);
    for _ in 0..3 {
        press(&mut machine, DOWN);
    }
    press(&mut machine, A);
    assert_eq!((peek(&machine, 0x7E_0D5F), peek(&machine, 0x7E_0D68)), (2, 1), "the list");
    machine
}

/// From the list: the object `down` rows under the cursor is used on the first fighter. `card` puts that card's id over
/// the one the Use is made with, which is what the cartridge's glitch does.
fn use_object(machine: &mut Machine, down: u32, card: Option<u8>) {
    for _ in 0..down {
        press(machine, DOWN);
    }
    press(machine, A); // Use or Drop
    if let Some(card) = card {
        machine.write_wram(ITEM_ID, &[card]).unwrap();
    }
    for _ in 0..4 {
        press(machine, A);
    }
}

#[test]
#[ignore = "needs the ROM"]
fn a_card_used_on_the_map_leaves_what_the_glitch_left_and_stays_in_the_list() {
    for (card, part) in [(KAIO, 4), (GURU, 2)] {
        let list = [HEAL, card];
        let mut glitch = item_screen(&list, false);
        let before = fighter(&glitch);
        use_object(&mut glitch, 0, Some(card));
        let mut cheat = item_screen(&list, true);
        use_object(&mut cheat, 1, None);
        let after = fighter(&cheat);
        println!("card {card}: {before:02X?} -> {after:02X?}");
        assert_eq!(after.1, before.1 + before.1 / part, "card {card}");
        assert_eq!(party(&cheat), party(&glitch), "card {card}: the party's records");
        assert_eq!(items(&glitch), [card], "the glitch spends the healing object");
        assert_eq!(items(&cheat), list, "the cheat spends nothing");
    }
}

#[test]
#[ignore = "needs the ROM"]
fn a_fighter_takes_one_card_until_a_battle_ends_and_without_the_cheat_the_map_takes_none() {
    let list = [HEAL, GURU];
    let mut off = item_screen(&list, false);
    let before = party(&off);
    use_object(&mut off, 1, None);
    assert_eq!((party(&off), items(&off)), (before, list.to_vec()), "can't use on the map");

    let mut on = item_screen(&list, true);
    use_object(&mut on, 1, None);
    let once = party(&on);
    // Back to the list, on the same card again.
    let mut frame = 0;
    while peek(&on, 0x7E_0025) != 0 {
        press(&mut on, Joypad { a: false, b: true, ..DOWN });
        frame += 1;
        assert!(frame < 8, "the menu closes");
    }
    press(&mut on, A);
    for _ in 0..3 {
        press(&mut on, DOWN);
    }
    press(&mut on, A);
    use_object(&mut on, 1, None);
    assert_eq!(party(&on), once, "refused: the fighter has had his card");
    assert_eq!(items(&on), list);
}

#[test]
#[ignore = "needs the ROM"]
fn with_party_boosts_the_guru_card_of_the_map_raises_the_whole_party() {
    let list = [HEAL, GURU];
    let mut machine = item_screen_with_party_boosts(&list);
    let bp = |machine: &Machine, member: u32| {
        let byte = |k| u32::from(peek(machine, PARTY + 0x20 * member + k));
        byte(7) | byte(8) << 8 | byte(9) << 16
    };
    let before = [bp(&machine, 0), bp(&machine, 1)];
    use_object(&mut machine, 1, None);
    assert_eq!([bp(&machine, 0), bp(&machine, 1)], before.map(|bp| bp + bp / 2));
    assert_eq!(items(&machine), list);
}
