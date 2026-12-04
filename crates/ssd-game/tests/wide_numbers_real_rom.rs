//! Wide numbers on the battle screens (`mods::wide_numbers`) against the real game: the routines that draw the numbers (the
//! HUD of an attack, the command window's level and BP, the enemy list's BP and the number of the level-up message) are run in
//! the game's own code, staged in the upper work RAM, on the machine of the example pack `examples/free-progression` and on a
//! machine with the hooks and no pack. Within the old limits both must write the same tiles; past them the pack's machine
//! writes the whole number.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test wide_numbers_real_rom -- --ignored --nocapture`.

use ssd_game::mods::state::{
    BLOCK, LEVELS_MARK, LEVELS_MARKER_AT, MARKER, MARKER_AT, wide_level_at,
};
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, Joypad, Machine, MemorySaveStore, NullAudio, StatusRegister,
    Stopped, Stops,
};
use std::path::Path;

const CALL: u32 = 0x7F_FE00;
const BACK: u32 = CALL + 4;
const BOOT_FRAMES: u64 = 400;
const TILEMAP: u32 = 0x7E_3000;
const TILEMAP_LEN: usize = 0x400;
const PARTY: u32 = 0x7E_0B00;
const ENEMIES: u32 = 0x7E_0E00;
const SIDES: [u32; 2] = [0x7E_1400, 0x7E_1440];
const NUMBER_SLOT: u32 = 0x7E_1610;

/// The routines: the HUD of side A and side B, the party's and an enemy's BP, the level of a party member.
const HUD: [u32; 2] = [0x1D_8453, 0x1D_84E8];
const PARTY_BP: u32 = 0x01_C02F;
const ENEMY_BP: u32 = 0x01_C052;
const LEVEL: u32 = 0x01_BF8B;
/// The level-up message's number, after a fight and after a gravity trial: where each starts and where it is done.
const MESSAGE: (u32, u32) = (0x05_8F97, 0x05_8FA4);
const TRIAL_MESSAGE: (u32, u32) = (0x05_8E55, 0x05_8E62);

/// The tile words of the digit 0 and of the blank cell, in the HUD and in a window.
const HUD_ZERO: u16 = 0x0480;
const HUD_BLANK: u16 = 0x0001;
const WINDOW_ZERO: u16 = 0x2480;
const WINDOW_BLANK: u16 = 0x2801;

struct Rig {
    machine: Machine,
    state: Vec<u8>,
}

impl Rig {
    fn new(rom: &[u8], pack: bool) -> Self {
        let saves = Box::new(MemorySaveStore::default());
        let mut machine = if pack {
            let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/free-progression");
            let packs = [ssd_mod::Pack::open(&dir).unwrap()];
            let options = ssd_mod::CheckOptions { allow_rom_bytes: false, chapter: None };
            ssd_mod::check_set(rom, &packs, options).expect("the pack is accepted");
            let image = ssd_mod::build(rom, &packs, None).unwrap().bytes;
            Machine::with_image(image, ssd_rom::crc32(rom), saves, DEFAULT_WRAM_SEED).unwrap()
        } else {
            Machine::new(rom.to_vec(), saves).unwrap()
        };
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        machine.set_hook_table(Some(table));
        while machine.frame_count() < BOOT_FRAMES {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        let stops = Stops { instructions: Some(1), ..Stops::default() };
        let stopped = machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 4).unwrap();
        assert!(matches!(stopped, Stopped::Instructions), "{stopped:?}");
        let state = machine.save_state();
        Self { machine, state }
    }

    /// The booted machine again, with no mod state, empty records and a tilemap of `blank` cells.
    fn reset(&mut self, blank: u16) {
        self.machine.load_state(&self.state).unwrap();
        self.write(PARTY, &[0; 0x120]);
        self.write(ENEMIES, &[0; 0xA0]);
        for side in SIDES {
            self.write(side, &[0; 0x20]);
        }
        self.write(MARKER_AT, &[0; 4]);
        self.write(LEVELS_MARKER_AT, &[0; 4]);
        self.write(TILEMAP, &blank.to_le_bytes().repeat(TILEMAP_LEN / 2));
        // The enemy HUD draws its numbers only with bit 7 of `$01AE`.
        self.write(0x7E_01AE, &[0x80]);
    }

    fn write(&mut self, address: u32, bytes: &[u8]) {
        self.machine.write_wram(address, bytes).unwrap();
    }

    fn bytes(&self, address: u32, len: usize) -> Vec<u8> {
        let at = (address - 0x7E_0000) as usize;
        self.machine.wram()[at..at + len].to_vec()
    }

    /// The BP of the record at `record`, its high part at the block offset `high`.
    fn bp(&mut self, record: u32, high: u32, bp: u64) {
        self.write(record + 7, &bp.to_le_bytes()[..3]);
        let mut block = [0_u8; 0x40];
        block[high as usize..high as usize + 2].copy_from_slice(&((bp >> 24) as u16).to_le_bytes());
        self.write(BLOCK, &block);
        if bp >> 24 != 0 {
            self.write(MARKER_AT, &MARKER);
        }
    }

    /// Party slot 1, a Piccolo of `level`: the byte saturates at 99 and the wide level is kept past it.
    fn member(&mut self, level: u16) {
        self.write(PARTY + 0x20, &[0xC0, 2, level.min(99) as u8]);
        self.write(PARTY + 0x20 + 0x1C, &[2]);
        if level > 99 {
            self.write(wide_level_at(0), &[0; 36]);
            self.write(wide_level_at(2), &level.to_le_bytes());
            self.write(LEVELS_MARKER_AT, &LEVELS_MARK);
        }
    }

    /// Runs from `entry` until `done`, with the direct page and the data bank at 0 and `y` in Y.
    fn run(&mut self, entry: u32, done: u32, y: u16) {
        let mut registers = self.machine.cpu_registers();
        registers.pbr = (entry >> 16) as u8;
        registers.pc = (entry & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.y = y;
        registers.p = StatusRegister::from(0x24);
        self.machine.set_cpu_registers(registers);
        for stale in self.machine.breakpoints().clone() {
            self.machine.clear_breakpoint(stale);
        }
        self.machine.set_breakpoint(done);
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        for _ in 0..6 {
            let stopped =
                self.machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
            if matches!(stopped, Stopped::Breakpoint { .. }) {
                return;
            }
        }
        panic!("${entry:06X} did not reach ${done:06X}");
    }

    /// Calls the routine at `entry` by a `JSL` staged in the upper work RAM.
    fn call(&mut self, entry: u32) {
        let jsl = [0x22, entry as u8, (entry >> 8) as u8, (entry >> 16) as u8];
        self.write(CALL, &jsl);
        self.run(CALL, BACK, 0);
    }

    /// A window's printer: the record offset in `$22` and the tilemap offset in `$20`.
    fn print(&mut self, entry: u32, record: u16, at: u16) {
        self.write(0x7E_0020, &at.to_le_bytes());
        self.write(0x7E_0022, &record.to_le_bytes());
        self.call(entry);
    }

    fn tilemap(&self) -> Vec<u8> {
        self.bytes(TILEMAP, TILEMAP_LEN)
    }

    fn cell(&self, row: u16, column: u16) -> u16 {
        let b = self.bytes(TILEMAP + u32::from(64 * row + 2 * column), 2);
        u16::from_le_bytes([b[0], b[1]])
    }

    /// Asserts that the cells of `row` from `column` are the digits of `text`.
    fn reads(&self, row: u16, column: u16, text: &str, zero: u16) {
        let found: Vec<u16> = (0..text.len() as u16).map(|k| self.cell(row, column + k)).collect();
        let expected: Vec<u16> = text.bytes().map(|d| zero + u16::from(d - b'0')).collect();
        assert_eq!(found, expected, "row {row}, column {column}: {text}");
    }
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn the_battle_screens_show_wide_levels_and_bp_and_draw_the_rest_as_the_original() {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let rom = ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap().bytes;
    let mut plain = Rig::new(&rom, false);
    let mut pack = Rig::new(&rom, true);

    // 1. Within the old limits the two machines write the same tiles.
    for bp in [0_u64, 416, 4_999_999, 9_999_999] {
        for side in 0..2 {
            let maps = [&mut plain, &mut pack].map(|rig| {
                rig.reset(HUD_BLANK);
                rig.bp(SIDES[side], 0x1C + 2 * side as u32, bp);
                rig.call(HUD[side]);
                rig.tilemap()
            });
            assert_eq!(maps[1], maps[0], "the HUD of side {side} at {bp}");
        }
    }
    for bp in [0_u64, 416, 9_999_999] {
        for (entry, record, high) in [(PARTY_BP, PARTY, 2), (ENEMY_BP, ENEMIES, 0x14)] {
            let maps = [&mut plain, &mut pack].map(|rig| {
                rig.reset(WINDOW_BLANK);
                rig.bp(record + 0x20, high, bp);
                rig.print(entry, 0x20, 0x228);
                rig.tilemap()
            });
            assert_eq!(maps[1], maps[0], "${entry:06X} at {bp}");
        }
    }
    for level in [1_u16, 47, 99] {
        let maps = [&mut plain, &mut pack].map(|rig| {
            rig.reset(WINDOW_BLANK);
            rig.member(level);
            rig.print(LEVEL, 0x20, 0x196);
            rig.tilemap()
        });
        assert_eq!(maps[1], maps[0], "the level {level}");
    }

    // Without the pack, a BP past seven digits within 24 bits is left as the original draws it: its converter keeps
    // the millions in one cell, so 12 345 678 starts with the tile twelve past the digit 0.
    plain.reset(HUD_BLANK);
    plain.bp(SIDES[0], 0x1C, 12_345_678);
    plain.call(HUD[0]);
    assert_eq!(plain.cell(6, 6), HUD_ZERO + 12);
    assert_eq!(plain.cell(5, 12), HUD_BLANK);

    // 2. The HUD's seven cells and the label's line, on both sides.
    for (side, column) in [(0, 6), (1, 19)] {
        let high = 0x1C + 2 * side as u32;
        pack.reset(HUD_BLANK);
        pack.bp(SIDES[side], high, 20_000_000);
        pack.call(HUD[side]);
        pack.reads(6, column, "0000000", HUD_ZERO);
        pack.reads(5, column + 6, "2", HUD_ZERO);
        pack.bp(SIDES[side], high, 1_872_038_440);
        pack.call(HUD[side]);
        pack.reads(6, column, "2038440", HUD_ZERO);
        pack.reads(5, column + 4, "187", HUD_ZERO);
        // The next BP within the limits leaves nothing of it on the label's line.
        pack.bp(SIDES[side], high, 416);
        pack.call(HUD[side]);
        pack.reads(6, column, "416", HUD_ZERO);
        for k in 4..7 {
            assert_eq!(pack.cell(5, column + k), HUD_BLANK, "side {side}, cell {k}");
        }
    }

    // 3. The command window: the party's BP from column 20 of row 8, from column 19 with ten digits.
    pack.reset(WINDOW_BLANK);
    pack.bp(PARTY + 0x20, 2, 20_000_000);
    pack.print(PARTY_BP, 0x20, 0x228);
    pack.reads(8, 20, "20000000", WINDOW_ZERO);
    assert_eq!(pack.cell(8, 28), WINDOW_BLANK);
    pack.reset(WINDOW_BLANK);
    pack.bp(PARTY + 0x20, 2, 1_872_038_440);
    pack.print(PARTY_BP, 0x20, 0x228);
    pack.reads(8, 19, "1872038440", WINDOW_ZERO);
    // A BP of eight digits within 24 bits is whole too, with the pack's level cap.
    pack.reset(WINDOW_BLANK);
    pack.bp(PARTY + 0x20, 2, 12_345_678);
    pack.print(PARTY_BP, 0x20, 0x228);
    pack.reads(8, 20, "12345678", WINDOW_ZERO);

    // 4. The enemy list's BP, wrapped past its eight cells.
    pack.reset(WINDOW_BLANK);
    pack.bp(ENEMIES + 0x20, 0x14, 68_012_345_678);
    pack.print(ENEMY_BP, 0x20, 0x22A);
    pack.reads(8, 21, "12345678", WINDOW_ZERO);
    pack.reads(7, 26, "680", WINDOW_ZERO);

    // 5. The level 120: three digits on the line under the level's, whose two cells are blank (the card's frame, drawn
    // after them, takes the cell a third digit would need there).
    pack.reset(WINDOW_BLANK);
    pack.member(120);
    pack.print(LEVEL, 0x20, 0x196);
    pack.reads(8, 11, "120", WINDOW_ZERO);
    assert_eq!([pack.cell(6, 11), pack.cell(6, 12), pack.cell(6, 13)], [WINDOW_BLANK; 3]);

    // 6. The level-up message: the number slot holds the wide level (the tiles of the digits, then `$FF`).
    for (slot, (from, done)) in [(1_u32, MESSAGE), (0, TRIAL_MESSAGE)] {
        pack.reset(WINDOW_BLANK);
        pack.member(120);
        if slot == 0 {
            let record = pack.bytes(PARTY + 0x20, 0x20);
            pack.write(PARTY, &record);
        }
        // What the fight's award loop leaves: the level's byte in side A, and the offset of the next record in `$14F9`.
        pack.write(SIDES[0] + 2, &[99]);
        pack.write(0x7E_14F9, &(0x20 * (slot as u16 + 1)).to_le_bytes());
        pack.run(from, done, 0);
        assert_eq!(pack.bytes(NUMBER_SLOT, 4), [0x81, 0x82, 0x80, 0xFF], "slot {slot}");
        // A level the byte holds is the byte.
        pack.reset(WINDOW_BLANK);
        pack.member(57);
        let record = pack.bytes(PARTY + 0x20, 0x20);
        pack.write(PARTY, &record);
        pack.write(SIDES[0] + 2, &[57]);
        pack.write(0x7E_14F9, &(0x20 * (slot as u16 + 1)).to_le_bytes());
        pack.run(from, done, 0);
        assert_eq!(pack.bytes(NUMBER_SLOT, 3), [0x85, 0x87, 0xFF], "slot {slot}");
    }
}
