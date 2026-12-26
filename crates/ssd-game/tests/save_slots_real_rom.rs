//! The save slot a run belongs to, against the real game: three saves with the same item list and the same money, and a bag
//! of its own for each. Continue gives the bag of the slot that was chosen, and a Save to another slot keeps the bag for
//! that slot too. A state loaded after a newer Save leaves that save and its bag alone until the next Save.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test save_slots_real_rom -- --ignored --nocapture`.

use ssd_game::data as d;
use ssd_game::menu::driver::{Driver, Frame};
use ssd_game::scripts::{MENUS_FRAMES, menus_input};
use ssd_menus::bag::{Bag, Class, Rules, Sidecar};
use ssd_menus::cheats::{CheatSidecar, Cheats};
use ssd_menus::nav::{Key, Leave};
use ssd_menus::options::{Category, SlotOptions, Values, difficulty};
use ssd_menus::{Labels, Screen};
use ssd_oracle::{HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio};
use ssd_save::{CHECKSUM_OFFSET, Item, SLOT_BASES, SaveFile};

/// `game_mode`; the cursor of the title's menu ($FF on Continue); the word the slot loader leaves after the page (the
/// checksum of the slot it copied).
const GAME_MODE: usize = 0x24;
const TITLE_CURSOR: usize = 0x82;
const LOADED_CHECKSUM: usize = 0x01FE;
/// The choices the battle hooks read: a marker and a byte of flags (`docs/mods/state.md`), and what each slot of
/// [`choices`] makes of it.
const CHOICES: usize = 0x1_FBDA;
const CHOICE_FLAGS: [u8; 3] = [0, 0x04, 0x18];
/// The object the three bags have different counts of.
const OBJECT: u8 = 3;

/// No button.
fn none() -> Joypad {
    Joypad::default()
}

fn machine(sram: Option<Vec<u8>>) -> Machine {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let rom = ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    let mut saves = MemorySaveStore::default();
    if let Some(sram) = sram {
        saves.0.insert("sav".to_owned(), sram);
    }
    let mut machine = Machine::new(rom.bytes, Box::new(saves)).unwrap();
    let mut table = HookTable::new();
    ssd_game::mods::install(&mut table);
    ssd_game::cheats::install(&mut table);
    machine.set_hook_table(Some(table));
    machine
}

fn checksum(sram: &[u8], slot: usize) -> u16 {
    let at = SLOT_BASES[slot] + CHECKSUM_OFFSET;
    u16::from_le_bytes([sram[at], sram[at + 1]])
}

/// The save of the reference script's Save, three times: the same list and money, another byte of the page each.
fn three_saves() -> Vec<u8> {
    let mut machine = machine(None);
    while machine.frame_count() < MENUS_FRAMES {
        let pad = menus_input(machine.frame_count());
        machine.run_frame(pad, &mut NullAudio).unwrap();
    }
    let mut file = SaveFile::from_bytes(machine.sram().unwrap()).unwrap();
    let mut slot = file.slot(0).unwrap();
    slot.set_items(&[Item { id: 2, attr: 0xC0 }, Item { id: OBJECT, attr: 0xC0 }]).unwrap();
    slot.set_zeni(100).unwrap();
    for k in 0..3_u8 {
        slot.set_page_byte(0x10, k + 1);
        file.set_slot(usize::from(k), &slot).unwrap();
    }
    file.as_bytes().to_vec()
}

fn bag(units: u8) -> Bag {
    let mut bag = Bag::new(Rules::default());
    bag.add(2, 0, Class::of(2, false)).unwrap();
    for _ in 0..units {
        bag.add(OBJECT, 0, Class::of(OBJECT, false)).unwrap();
    }
    bag
}

/// The game with the menus' driver, frame by frame as the application runs them.
struct Run {
    machine: Machine,
    driver: Driver,
}

impl Run {
    fn new(sram: Vec<u8>, bags: Sidecar) -> Self {
        let driver = Driver::with_bag(Labels::default(), Rules::default(), bags);
        Self { machine: machine(Some(sram)), driver }
    }

    fn frame(&mut self, pad: Joypad) -> Frame {
        let sram = self.machine.sram().map(<[u8]>::to_vec);
        let frame = self.driver.frame(self.machine.wram(), sram.as_deref(), pad);
        for event in &frame.events {
            if let HostEvent::Wram { address, bytes } = event {
                self.machine.write_wram(*address, bytes).unwrap();
            }
        }
        self.machine.run_frame(frame.pad, &mut NullAudio).unwrap();
        frame
    }

    /// Holds `pad` for four frames and lets go for `wait`; the bag a Save kept in that time.
    fn press(&mut self, pad: Joypad, wait: u32) -> Option<(u8, u16)> {
        let mut saved = None;
        for k in 0..4 + wait {
            let frame = self.frame(if k < 4 { pad } else { none() });
            saved = frame.saved.map(|saved| (saved.slot, saved.checksum)).or(saved);
        }
        saved
    }

    fn byte(&self, at: usize) -> u8 {
        self.machine.wram()[at]
    }

    /// The game gives the party one more of [`OBJECT`], as a find does: an entry at the end of its list.
    fn find_one(&mut self) {
        let count = self.byte((d::ITEM_COUNT - 0x7E_0000) as usize);
        let at = d::ITEM_LIST + 2 * u32::from(count);
        self.machine.write_wram(at, &[OBJECT, 0xC0]).unwrap();
        self.machine.write_wram(d::ITEM_COUNT, &[count + 1]).unwrap();
        self.press(none(), 4);
    }

    fn units(&self) -> Option<u32> {
        self.driver.bag().map(|bag| bag.units_of(OBJECT))
    }

    /// Continue of `slot` from the boot, up to the field.
    fn continue_from(&mut self, slot: usize) {
        let mut presses = 0;
        while self.byte(TITLE_CURSOR) != 0xFF {
            assert!(presses < 40, "the title's menu is reached");
            let start = presses % 2 == 1 && self.machine.frame_count() < 1_600;
            self.press(Joypad { start, right: !start, ..none() }, 156);
            presses += 1;
        }
        self.press(Joypad { start: true, ..none() }, 156);
        assert_eq!(self.byte(GAME_MODE), 0x0E, "the slot list");
        assert!(
            self.driver.bag().is_none(),
            "the list has loaded every slot, and none is the run's"
        );
        for _ in 0..slot {
            self.press(Joypad { down: true, ..none() }, 30);
        }
        self.press(Joypad { a: true, ..none() }, 180);
        assert!(self.driver.bag().is_none(), "\"Load game?\" has loaded the slot, and waits");
        self.press(Joypad { a: true, ..none() }, 200);
        assert_eq!(self.byte(GAME_MODE) & 0x7F, 0, "the map");
    }

    /// A key of the menus, and the frames it takes.
    fn key(&mut self, key: Key) -> Option<(u8, u16)> {
        self.driver.key(key, self.machine.wram());
        self.press(none(), 40)
    }

    /// Menu > Save into `slot`, from the field: the original's own Save runs under the menus' screen.
    fn save_into(&mut self, slot: usize) -> Option<(u8, u16)> {
        self.press(Joypad { a: true, ..none() }, 60);
        for _ in 0..2 {
            for _ in 0..4 {
                self.key(Key::Down);
            }
            self.key(Key::Confirm);
        }
        assert_eq!(self.driver.nav().screen(), Screen::Save);
        for _ in 0..slot {
            self.key(Key::Down);
        }
        self.key(Key::Confirm);
        assert!(self.driver.nav().save().ask().is_some(), "the slot holds a game: it asks");
        self.key(Key::Left);
        self.key(Key::Confirm).or_else(|| self.press(none(), 200))
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn each_of_three_saves_that_look_alike_keeps_its_own_bag() {
    let sram = three_saves();
    let mut bags = Sidecar::empty();
    for slot in 0..3_u8 {
        bags.store(slot, checksum(&sram, usize::from(slot)), &bag(4 * (slot + 1)));
    }
    let mut run = Run::new(sram.clone(), bags);
    run.continue_from(1);
    assert_eq!(run.units(), Some(8), "the bag of slot 2, the slot that was chosen");
    let word =
        |run: &Run| u16::from_le_bytes([run.byte(LOADED_CHECKSUM), run.byte(LOADED_CHECKSUM + 1)]);
    assert_eq!(word(&run), checksum(&sram, 1), "the loader leaves the checksum of its slot");
    let saved = run.save_into(2);
    let written = run.machine.sram().unwrap().to_vec();
    assert_eq!(saved, Some((2, checksum(&written, 2))), "the bag is kept for slot 3");
    assert_eq!(word(&run), checksum(&sram, 1), "and a Save leaves the loader's word as it was");
    assert_eq!(run.units(), Some(8));

    let mut next = Run::new(written, run.driver.sidecar().clone());
    next.continue_from(2);
    assert_eq!(next.units(), Some(8), "slot 3 has the bag it was saved with");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_state_loaded_after_a_newer_save_leaves_it_until_the_next_save() {
    let sram = three_saves();
    let mut bags = Sidecar::empty();
    bags.store(1, checksum(&sram, 1), &bag(8));
    let mut run = Run::new(sram, bags);
    run.continue_from(1);
    let (state, session) = (run.machine.save_state(), run.driver.session_bytes().unwrap());
    run.find_one();
    assert_eq!(run.units(), Some(9));
    let newer = run.save_into(1).expect("a save");
    let kept = run.machine.sram().unwrap().to_vec();

    // The window's load in Remastered: the state, the battery save of now, the menus' part.
    run.machine.load_state(&state).unwrap();
    run.machine.write_sram(0, &kept).unwrap();
    run.driver.reset();
    let events =
        run.driver.restore_session(&session, run.machine.wram(), run.machine.sram()).unwrap();
    ssd_oracle::apply_events(&mut run.machine, &events).unwrap();
    assert_eq!(run.press(none(), 60), None, "nothing is written by the load");
    assert_eq!(run.units(), Some(8), "the game is the state's");
    assert_eq!(run.machine.sram(), Some(&kept[..]), "the saves are the newer ones");
    let mut next = Run::new(kept, run.driver.sidecar().clone());
    next.continue_from(1);
    assert_eq!(next.units(), Some(9), "and Continue has the newer save with its bag");

    let older = run.save_into(1).expect("a save");
    assert_ne!(older, newer);
    let written = run.machine.sram().unwrap().to_vec();
    let mut next = Run::new(written, run.driver.sidecar().clone());
    next.continue_from(1);
    assert_eq!(next.units(), Some(8), "a Save from the state writes the game of the state");
}

/// Three saves that differ, each with its bag and with a cheat of its own (the Zeni gained, the random battles).
fn three_games() -> (Vec<u8>, Sidecar, CheatSidecar) {
    let mut file = SaveFile::from_bytes(&three_saves()).unwrap();
    for k in 0..3_u8 {
        let mut slot = file.slot(usize::from(k)).unwrap();
        slot.set_zeni(100 * (u16::from(k) + 1)).unwrap();
        file.set_slot(usize::from(k), &slot).unwrap();
    }
    let sram = file.as_bytes().to_vec();
    let (mut bags, mut cheats) = (Sidecar::empty(), CheatSidecar::empty());
    for slot in 0..3_u8 {
        let word = checksum(&sram, usize::from(slot));
        bags.store(slot, word, &bag(4 * (slot + 1)));
        let mut own = Cheats::neutral();
        own.set_random_battles_off(slot == 1);
        own.set_gain_index(usize::from(slot));
        cheats.store(slot, word, own);
    }
    (sram, bags, cheats)
}

/// The rules for the battles each of the three saves was made with: none, Zeni from battles, and Quick win with Always drop.
fn choices(sram: &[u8]) -> SlotOptions {
    let mut options = SlotOptions::empty();
    let keys: [&[&str]; 3] = [
        &[],
        &[difficulty::BATTLE_ZENI_KEY],
        &[difficulty::QUICK_WIN_KEY, difficulty::ALWAYS_DROP_KEY],
    ];
    for (slot, keys) in keys.into_iter().enumerate() {
        let mut values = Values::new();
        for key in keys {
            values.set(key, 1);
        }
        options.store(slot as u8, checksum(sram, slot), values);
    }
    options
}

/// The frames of `Run::frame`, with the joypads the game got.
fn frames(run: &mut Run, pads: impl IntoIterator<Item = Joypad>) -> Vec<Joypad> {
    pads.into_iter().map(|pad| run.frame(pad).pad).collect()
}

/// Options > Game > Load game, from the field, down to the question of `slot`.
fn ask_to_load(run: &mut Run, slot: u8) {
    run.press(Joypad { a: true, ..none() }, 60);
    for downs in [4, 6] {
        for _ in 0..downs {
            run.key(Key::Down);
        }
        run.key(Key::Confirm);
    }
    assert_eq!(run.driver.nav().screen(), Screen::Options);
    run.key(Key::TabBack);
    assert_eq!(run.driver.nav().options_category(), Category::Game);
    run.key(Key::Confirm);
    for _ in 0..slot {
        run.key(Key::Down);
    }
    run.key(Key::Confirm);
    assert_eq!(run.driver.nav().leave(), Some(Leave::Load { slot, ask: Some(1) }), "on No");
}

/// What the application does with the request: a new machine with the cartridge as it is, the same menus.
fn load(run: &mut Run) -> Vec<Joypad> {
    let slot = run.driver.take_load_request().expect("a load is asked for");
    let sram = run.machine.sram().unwrap().to_vec();
    run.machine = machine(Some(sram));
    run.driver.load_slot(slot);
    let mut pads = Vec::new();
    while run.driver.loading() {
        assert!(pads.len() < 3_600, "the party is on its map");
        // The player's own buttons do nothing meanwhile.
        pads.extend(frames(run, [Joypad { b: true, down: true, ..none() }]));
    }
    pads
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_game_loaded_from_the_options_is_the_one_continue_loads() {
    let (sram, bags, cheats) = three_games();
    for slot in 0..3_u8 {
        let new = || {
            let mut run = Run::new(sram.clone(), bags.clone());
            run.driver =
                run.driver.with_cheats(cheats.clone()).with_options(choices(&sram), Values::new());
            run
        };
        // A game in progress, from another slot, with something in it that no save has.
        let mut run = new();
        run.continue_from(usize::from(slot + 1) % 3);
        run.find_one();
        ask_to_load(&mut run, slot);
        run.key(Key::Left);
        run.driver.key(Key::Confirm, run.machine.wram());
        let pads = load(&mut run);
        println!("slot {}: {} frames from power-on to the map", slot + 1, pads.len());
        assert_eq!(run.machine.sram(), Some(&sram[..]), "nothing is saved");
        frames(&mut run, [none(); 120]);

        // The player at the title who presses the same buttons: the same machine, byte for byte, and the same menus.
        let mut title = new();
        frames(&mut title, pads);
        assert!(title.driver.bag().is_some());
        frames(&mut title, [none(); 120]);
        assert!(run.machine.wram() == title.machine.wram(), "the same work RAM");
        assert_eq!(run.machine.sram(), title.machine.sram());

        // And the player in their own time: the same game (the page a save keeps), bag and cheats.
        let mut own = new();
        own.continue_from(usize::from(slot));
        let page = |run: &Run| run.machine.wram()[0x100..0x200].to_vec();
        assert_eq!(page(&run), page(&own), "the page of the save");
        for other in [&title, &own] {
            assert_eq!(run.driver.bag(), other.driver.bag());
            assert_eq!(run.driver.cheats(), other.driver.cheats());
        }
        assert_eq!(run.units(), Some(4 * (u32::from(slot) + 1)), "the bag of the slot");
        assert_eq!(run.driver.cheats().gain_index(), usize::from(slot), "the cheats of the slot");
        for run in [&run, &own] {
            let block = &run.machine.wram()[CHOICES..];
            let flags = if block.starts_with(b"SSDo") { block[4] } else { 0 };
            assert_eq!(flags, CHOICE_FLAGS[usize::from(slot)], "the battle rules of slot {slot}");
        }

        // The game goes on: a Save from it writes the loaded game, under the slot it is saved to.
        let saved = run.save_into(usize::from(slot)).expect("a save");
        assert_eq!(saved.0, slot);
        let mut next = Run::new(run.machine.sram().unwrap().to_vec(), run.driver.sidecar().clone());
        next.continue_from(usize::from(slot));
        assert_eq!(next.units(), Some(4 * (u32::from(slot) + 1)));
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_load_refused_with_no_or_b_leaves_the_game_as_it_is() {
    let (sram, bags, cheats) = three_games();
    let mut run = Run::new(sram.clone(), bags);
    run.driver = run.driver.with_cheats(cheats);
    run.continue_from(0);
    run.find_one();
    ask_to_load(&mut run, 2);
    // (the menu that opened has put its own marks into the list of objects)
    let page = run.machine.wram()[0x100..0x200].to_vec();
    run.key(Key::Confirm);
    assert_eq!(run.driver.nav().leave(), Some(Leave::Load { slot: 2, ask: None }), "No: the slots");
    run.key(Key::Cancel);
    assert_eq!(run.driver.nav().leave(), None);
    for _ in 0..3 {
        run.key(Key::Cancel);
    }
    run.press(none(), 60);
    assert_eq!(run.driver.take_load_request(), None);
    assert_eq!(run.driver.screen(), None, "the field again");
    assert_eq!(run.units(), Some(5), "with what was found");
    assert_eq!(run.machine.wram()[0x100..0x200], page[..]);
    assert_eq!(run.machine.sram(), Some(&sram[..]));
}
