//! The card under the portrait in a battle's status window, against the real game: the game draws the picture of the
//! record's card class (`+1B`, 0 to 6). A record whose byte is not a class (one made for a chapter holds the member's
//! place in the party) would be drawn with whatever follows the pictures: a broken square under the portrait.
//!
//! Needs the game's ROM: `SSD_ROM_PATH=... cargo test -p ssd-game --release --test card_class_real_rom -- --ignored`.

use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, Joypad, Machine, MemorySaveStore, NullAudio, StatusRegister,
    Stopped, Stops,
};

const CALL: u32 = 0x7F_FE00;
const BACK: u32 = CALL + 4;
/// `01:C0CE`: draws the card of the party record at Y, at the place X of the windows' tile map (`$7E:3000`).
const DRAW: u32 = 0x01_C0CE;
const PLACE: u16 = 0x019A;
const RECORD: u32 = 0x7E_0B00;
const MAP: u32 = 0x7E_3000;
/// Vegeta in the party, and his class.
const VEGETA: u8 = 80;
const CLASS: u8 = 3;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap().bytes
}

/// The 6 x 6 cells the card covers, and the record's class afterwards, when the record says `class` before.
fn drawn(rom: &[u8], class: u8) -> (Vec<u8>, u8) {
    let saves = Box::new(MemorySaveStore::default());
    let mut machine =
        Machine::with_image(rom.to_vec(), ssd_rom::crc32(rom), saves, DEFAULT_WRAM_SEED).unwrap();
    let mut table = HookTable::new();
    ssd_game::mods::install(&mut table);
    machine.set_hook_table(Some(table));
    while machine.frame_count() < 400 {
        machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
    }
    let stops = Stops { instructions: Some(1), ..Stops::default() };
    let stopped = machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 4).unwrap();
    assert!(matches!(stopped, Stopped::Instructions), "{stopped:?}");
    let mut record = [0_u8; 0x20];
    (record[0], record[1], record[0x1B]) = (0xC0, VEGETA, class);
    machine.write_wram(RECORD, &record).unwrap();
    machine.write_wram(MAP, &[0; 0x800]).unwrap();
    let jsl = [0x22, DRAW as u8, (DRAW >> 8) as u8, (DRAW >> 16) as u8];
    machine.write_wram(CALL, &jsl).unwrap();
    let mut registers = machine.cpu_registers();
    registers.pbr = (CALL >> 16) as u8;
    registers.pc = (CALL & 0xFFFF) as u16;
    (registers.dbr, registers.d, registers.x, registers.y) = (0, 0, PLACE, 0);
    registers.p = StatusRegister::from(0x24);
    machine.set_cpu_registers(registers);
    machine.set_breakpoint(BACK);
    let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
    let back = (0..12).any(|_| {
        let stopped = machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
        matches!(stopped, Stopped::Breakpoint { .. })
    });
    assert!(back, "the routine returns");
    let wram = machine.wram();
    let at = |address: u32| (address - 0x7E_0000) as usize;
    let cells = (0..6)
        .flat_map(|row| {
            let from = at(MAP) + usize::from(PLACE) + row * 0x40;
            wram[from..from + 12].to_vec()
        })
        .collect();
    (cells, wram[at(RECORD) + 0x1B])
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn a_record_with_no_class_is_given_its_units_before_its_card_is_drawn() {
    let rom = rom();
    let (good, class) = drawn(&rom, CLASS);
    assert_eq!(class, CLASS, "a class stays");
    let (cells, class) = drawn(&rom, 7);
    assert_eq!(class, CLASS, "the record has the unit's class");
    assert_eq!(cells, good, "the card of that class is drawn");
    let (cells, class) = drawn(&rom, 2);
    assert_eq!(class, 2, "a class that is not the unit's stays");
    assert_ne!(cells, good);
}
