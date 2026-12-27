//! The word wrap of the battle's messages (`ssd_game::mods`, module `wrap`) in the game's own message engine: the string
//! reader `01:CF3A` is run on the battle's strings with a pack's unit in the name slots, and the string it points at is
//! read back.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test battle_wrap_real_rom -- --ignored --nocapture`.

use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, Joypad, Machine, MemorySaveStore, NullAudio, StatusRegister,
    Stopped, Stops,
};
use std::fmt::Write as _;

const CALL: u32 = 0x7F_FE00;
const BACK: u32 = CALL + 4;
const BOOT_FRAMES: u64 = 400;
/// Where the wrapped string is written, and a dialogue laid out again.
const SCRATCH: u32 = 0x7F_F700;
const TEXT_SCRATCH: u32 = 0x7F_F500;
const POINTER: u32 = 0x7E_0000;
const GAME_MODE: u32 = 0x7E_0024;
/// A battle: its strings are wrapped for packs' names only (out of one, a dialogue is laid out inside its box).
const BATTLE: u8 = 0x02;
const MESSAGE_TABLE: u32 = 0x7E_0733;
const MESSAGE_STRING: u32 = 0x7E_0723;
const COUNTERS: u32 = 0x7E_071D;
const MESSAGE_LINE: u32 = 0x7E_071E;
const MESSAGE_TEXT_BASE: u32 = 0x7E_0721;
const MESSAGE_INDENT: u32 = 0x7E_0731;
const NUMBER: u32 = 0x7E_1610;
const NAMES: u32 = 0x7E_1640;
/// The window's cells in a line.
const WIDTH: usize = 17;

/// The pack's units and their names.
const UNITS: [(u8, &str); 3] = [(105, "Android 19"), (106, "Perfect Cell"), (107, "Dr. Gero")];
/// A unit of the game: Goku.
const GOKU: u8 = 0;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    ssd_rom::normalize(&bytes, None).unwrap().bytes
}

fn tables() -> String {
    let mut text = String::new();
    for (id, name) in UNITS {
        write!(
            text,
            "[[unit]]\nid = {id}\nname = \"{name}\"\nclass = 1\nlevel = 60\nhp = 1000\nbp = 100000\nki = 40\n\
             defence = 30\ntie = 7\nexp = 10\nsprite_like = 4\n\
             [[unit.command]]\nid = 0\nattr = 16\nfactor = 4\n"
        )
        .unwrap();
    }
    text
}

fn image(rom: &[u8]) -> Vec<u8> {
    let dir = std::env::temp_dir().join(format!("ssd-battle-wrap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = format!(
        "[pack]\nid = \"test.wrap\"\nname = \"Wrap\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\
         description = \"A test.\"\n\n[[tables]]\nfile = \"tables.toml\"\n",
        ssd_rom::crc32(rom)
    );
    std::fs::write(dir.join("pack.toml"), manifest).unwrap();
    std::fs::write(dir.join("tables.toml"), tables()).unwrap();
    let packs = [ssd_mod::Pack::open(&dir)];
    std::fs::remove_dir_all(&dir).unwrap();
    let packs = packs.map(Result::unwrap);
    let options = ssd_mod::CheckOptions { allow_rom_bytes: false, chapter: None };
    ssd_mod::check_set(rom, &packs, options).expect("the pack is accepted");
    ssd_mod::build(rom, &packs, None).unwrap().bytes
}

/// The length of the name of a unit of the game (`02:ACE8`, `LoROM` bank 2).
fn game_name_len(rom: &[u8], unit: u8) -> usize {
    let at = |address: usize| 0x10000 + (address & 0x7FFF);
    let pointer = at(0xACE8 + 2 * usize::from(unit));
    let name = at(usize::from(rom[pointer]) | usize::from(rom[pointer + 1]) << 8);
    usize::from(rom[name])
}

struct Rig {
    machine: Machine,
}

impl Rig {
    fn new(rom: &[u8]) -> Self {
        let saves = Box::new(MemorySaveStore::default());
        let mut machine =
            Machine::with_image(image(rom), ssd_rom::crc32(rom), saves, DEFAULT_WRAM_SEED).unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        machine.set_hook_table(Some(table));
        while machine.frame_count() < BOOT_FRAMES {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        let stops = Stops { instructions: Some(1), ..Stops::default() };
        let stopped = machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 4).unwrap();
        assert!(matches!(stopped, Stopped::Instructions), "{stopped:?}");
        Self { machine }
    }

    fn write(&mut self, address: u32, bytes: &[u8]) {
        self.machine.write_wram(address, bytes).unwrap();
    }

    fn bytes(&self, address: u32, len: usize) -> Vec<u8> {
        let at = (address - 0x7E_0000) as usize;
        self.machine.wram()[at..at + len].to_vec()
    }

    /// Runs `01:CF3A` (the string's address and the place of the next cell) for the string `string` of the table `table`,
    /// with the unit `first` in the first name slot and `second` in the second, and a number of two digits. Returns the
    /// pointer it leaves in `$00..$02`.
    fn pointer(&mut self, table: u8, string: u16, first: u8, second: u8) -> u32 {
        self.write(GAME_MODE, &[BATTLE]);
        self.write(MESSAGE_TABLE, &[table]);
        self.write(MESSAGE_STRING, &string.to_le_bytes());
        self.write(COUNTERS, &[0]);
        self.write(MESSAGE_LINE, &[0]);
        self.write(MESSAGE_TEXT_BASE, &0x0610_u16.to_le_bytes());
        self.write(MESSAGE_INDENT, &[0, 0]);
        self.write(NAMES, &[first, 0x80, second, 0x80, 0, 0]);
        self.write(NUMBER, &[0x85, 0x85, 0xFF]);
        let jsl = [0x22, 0x3A, 0xCF, 0x01];
        self.write(CALL, &jsl);
        let mut registers = self.machine.cpu_registers();
        registers.pbr = (CALL >> 16) as u8;
        registers.pc = (CALL & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.p = StatusRegister::from(0x24);
        self.machine.set_cpu_registers(registers);
        for stale in self.machine.breakpoints().clone() {
            self.machine.clear_breakpoint(stale);
        }
        self.machine.set_breakpoint(BACK);
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        for _ in 0..12 {
            let stopped =
                self.machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
            if matches!(stopped, Stopped::Breakpoint { .. }) {
                let at = self.bytes(POINTER, 3);
                return u32::from(at[0]) | u32::from(at[1]) << 8 | u32::from(at[2]) << 16;
            }
        }
        panic!("01:CF3A did not return");
    }

    /// The string at `address`, up to its `FF FF` or `FD` (the battle's strings are short).
    fn string(&self, address: u32) -> Vec<u8> {
        let bytes = if address >> 16 == 0x7F || address >> 16 == 0x7E {
            self.bytes(address, 96)
        } else {
            panic!("a string in the ROM is read through the ROM's bytes");
        };
        let mut string = Vec::new();
        for byte in bytes {
            string.push(byte);
            let n = string.len();
            if byte == 0xFD || (byte == 0xFF && n > 1 && string[n - 2] == 0xFF) {
                break;
            }
        }
        string
    }
}

/// The lines of each page of `string` (`FE` ends a page, with the `FF` after it).
fn pages(string: &[u8]) -> Vec<usize> {
    let mut pages = vec![1];
    for (at, &byte) in string.iter().enumerate() {
        match byte {
            0xFF if string.get(at + 1) == Some(&0xFF) => break,
            0xFD => break,
            0xFF if at > 0 && string[at - 1] == 0xFE => pages.push(1),
            0xFF => *pages.last_mut().unwrap() += 1,
            _ => {}
        }
    }
    pages
}

/// The cells each line of `string` draws, with the names of `first` and `second` cells and a number of two.
fn rows(string: &[u8], first: usize, second: usize) -> Vec<usize> {
    let (mut rows, mut spaces) = (vec![0], 0);
    let mut at = 0;
    while at < string.len() {
        match string[at] {
            0xFF if string.get(at + 1) == Some(&0xFF) => break,
            0xFD => break,
            0xFF => (rows.push(0), spaces = 0).0,
            0x01 => spaces += 1,
            0xFE => {}
            code => {
                let cells = match code {
                    0xFB => first,
                    0xFA => second,
                    0xF8 => 2,
                    _ => 1,
                };
                *rows.last_mut().unwrap() += spaces + cells;
                spaces = 0;
            }
        }
        at += 1;
    }
    rows
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn a_battle_message_with_a_pack_name_wraps_at_a_word() {
    let rom = rom();
    let mut rig = Rig::new(&rom);
    let goku = game_name_len(&rom, GOKU);
    // Battle message 84 "{name:1} drained\n{num:1} HP from\n{name:2}!", the case that overflowed.
    let drained = rig.pointer(1, 84, 105, GOKU);
    assert_eq!(drained, SCRATCH, "Android 19 drained: wrapped");
    let string = rig.string(drained);
    assert_eq!(string[..2], [0xFB, 0xFF], "the name, then a line end in place of the space");
    let lines = rows(&string, 10, goku);
    assert!(lines.iter().all(|&cells| cells <= WIDTH), "{lines:?}");
    println!("battle 84 with Android 19: {lines:?}");

    // Two long names would make it four lines: the fourth is a page of its own.
    let long = rig.pointer(1, 84, 106, 106);
    assert_eq!(long, SCRATCH);
    assert_eq!(pages(&rig.string(long)), [3, 1]);

    // The same message with a unit of the game, or with a short pack name, is the ROM's own string.
    let plain = rig.pointer(1, 84, GOKU, GOKU);
    assert_eq!(plain >> 16, 0x07, "Goku: the ROM's string");
    let short = rig.pointer(1, 84, 107, GOKU);
    assert_eq!(short, plain, "Dr. Gero fits: the ROM's string");

    // Message 149 of the original has three apostrophes before the second name: a Remastered run (its cheat block is in
    // work RAM) reads it without them, any other run as it is. No other string of the original is copied there.
    let quoted = rig.pointer(1, 149, GOKU, GOKU);
    assert_eq!(quoted >> 16, 0x07, "no block: the ROM's string");
    for event in ssd_game::cheats::block_events(&ssd_menus::cheats::Cheats::neutral()) {
        let ssd_oracle::HostEvent::Wram { address, bytes } = event else { panic!("a WRAM event") };
        rig.write(address, &bytes);
    }
    for message in 0..338_u16 {
        let copied = rig.pointer(1, message, GOKU, GOKU) == SCRATCH;
        assert_eq!(copied, message == 149, "message {message}");
    }
    assert_eq!(rig.pointer(1, 149, GOKU, GOKU), SCRATCH);
    let string = rig.string(SCRATCH);
    assert_eq!((string[0], string.contains(&0x42)), (0xFB, false), "{string:02X?}");
    assert_eq!(rows(&string, goku, goku), [goku, "attacks".len(), goku + 1]);

    // The dialogues that leave their box are read from the copy of their own (`dialogue_boxes_real_rom` measures them);
    // the one with a second sentence in the middle of a line also gets the page end it lacks.
    let laid: Vec<u16> =
        (0..366).filter(|&dialogue| rig.pointer(2, dialogue, GOKU, GOKU) == TEXT_SCRATCH).collect();
    assert_eq!(laid.len(), 19, "{laid:03X?}");
    assert_eq!(rig.pointer(2, 0x117, GOKU, GOKU), TEXT_SCRATCH);
    assert_eq!(pages(&rig.string(TEXT_SCRATCH)), [2, 2]);

    // A string of another table is left alone, whatever the slots hold.
    let narration = rig.pointer(3, 5, 105, GOKU);
    assert_eq!(narration >> 16, 0x07, "table 3");

    // Every message that names a unit first, with each pack name, in the first slot: no line passes the window.
    let mut wrapped = 0;
    for string in 0..338_u16 {
        for (id, name) in UNITS {
            let pointer = rig.pointer(1, string, id, GOKU);
            if pointer == SCRATCH {
                wrapped += 1;
                let lines = rows(&rig.string(pointer), name.len(), goku);
                assert!(lines.iter().all(|&cells| cells <= WIDTH), "{string} {name}: {lines:?}");
                let pages = pages(&rig.string(pointer));
                assert!(pages.iter().all(|&lines| lines <= 3), "{string} {name}: {pages:?}");
            }
        }
    }
    assert!(wrapped > 0);
    println!("{wrapped} fillings of the 338 strings wrapped");
}
