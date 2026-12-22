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
use ssd_menus::nav::Key;
use ssd_menus::{Labels, Screen};
use ssd_oracle::{HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio};
use ssd_save::{CHECKSUM_OFFSET, Item, SLOT_BASES, SaveFile};

/// `game_mode`; the cursor of the title's menu ($FF on Continue); the word the slot loader leaves after the page (the
/// checksum of the slot it copied).
const GAME_MODE: usize = 0x24;
const TITLE_CURSOR: usize = 0x82;
const LOADED_CHECKSUM: usize = 0x01FE;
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
