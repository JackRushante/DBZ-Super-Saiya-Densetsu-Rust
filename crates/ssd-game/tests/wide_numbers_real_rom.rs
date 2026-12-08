//! Wide numbers on the battle screens (`mods::wide_numbers`) against the real game: the routines that draw the numbers (the
//! HUD of an attack, the command window's level and BP, the enemy list's BP and the number of the level-up message) are run in
//! the game's own code, staged in the upper work RAM, on the machine of the example pack `examples/free-progression` and on a
//! machine with the hooks and no pack. Within the old limits both must write the same tiles; past them the pack's machine
//! writes the whole number. The second test runs the arithmetic the packs keep from wrapping (`mods::limits`).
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

/// Status bytes: 8-bit or 16-bit accumulator, 16-bit indexes, interrupts off.
const M8: u8 = 0x24;
const M16: u8 = 0x04;
const CARRY: u8 = 0x01;
const NEGATIVE: u8 = 0x80;

/// The tile code of a character of a number.
fn code(c: char) -> u16 {
    match c {
        '0'..='9' => 0x80 + (c as u16 - '0' as u16),
        ',' => 0x7B,
        '.' => 0x7C,
        '/' => 0x8F,
        'B' => 0x8C,
        _ => panic!("{c}"),
    }
}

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
        self.run_with(entry, done, 0, y, M8);
    }

    /// [`Self::run`] with `x` in X and the status byte `p`; the status byte at `done`.
    fn run_with(&mut self, entry: u32, done: u32, x: u16, y: u16, p: u8) -> u8 {
        // The hooks act on an instruction that is reached, so a start elsewhere than the staged call goes through a `JML`.
        let entry = if entry == CALL {
            entry
        } else {
            let jml = [0x5C, entry as u8, (entry >> 8) as u8, (entry >> 16) as u8];
            self.write(CALL + 0x20, &jml);
            CALL + 0x20
        };
        let mut registers = self.machine.cpu_registers();
        registers.pbr = (entry >> 16) as u8;
        registers.pc = (entry & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.x = x;
        registers.y = y;
        registers.p = StatusRegister::from(p);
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
                return u8::from(self.machine.cpu_registers().p);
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

    /// Asserts that the cells of `row` from `column` are the characters of `text`.
    fn reads(&self, row: u16, column: u16, text: &str, zero: u16) {
        let found: Vec<u16> = (0..text.len() as u16).map(|k| self.cell(row, column + k)).collect();
        let expected: Vec<u16> = text.chars().map(|c| zero - 0x80 + code(c)).collect();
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
    for bp in [0_u64, 416, 999] {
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
    for bp in [0_u64, 416, 999] {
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

    // A BP past seven digits is whole without the pack too: the original's converter keeps the millions in one cell.
    plain.reset(HUD_BLANK);
    plain.bp(SIDES[0], 0x1C, 12_345_678);
    plain.call(HUD[0]);
    plain.reads(6, 6, "345,678", HUD_ZERO);
    plain.reads(5, 10, "12,", HUD_ZERO);

    // 2. The HUD's seven cells and the label's line, on both sides.
    for (side, column) in [(0, 6), (1, 19)] {
        let high = 0x1C + 2 * side as u32;
        pack.reset(HUD_BLANK);
        pack.bp(SIDES[side], high, 20_000_000);
        pack.call(HUD[side]);
        pack.reads(6, column, "000,000", HUD_ZERO);
        pack.reads(5, column + 4, "20,", HUD_ZERO);
        // The next BP within the limits leaves nothing of it on the label's line.
        pack.bp(SIDES[side], high, 416);
        pack.call(HUD[side]);
        pack.reads(6, column, "416", HUD_ZERO);
        // (The first two cells of that line are the "BP" label's.)
        for k in 2..7 {
            assert_eq!(pack.cell(5, column + k), HUD_BLANK, "side {side}, cell {k}");
        }
        pack.bp(SIDES[side], high, 1_872_038_440);
        pack.call(HUD[side]);
        pack.reads(6, column, "1.8B", HUD_ZERO);
    }

    // 3. The command window: the party's BP from column 20 of row 8, from column 19 with ten characters (the label moves).
    for (bp, column, text) in [
        (12_345_u64, 20, "12,345"),
        (9_999_999, 20, "9,999,999"),
        (20_000_000, 19, "20,000,000"),
        (999_999_999, 18, "999,999,999"),
        (1_872_038_440, 20, "1.8B"),
    ] {
        pack.reset(WINDOW_BLANK);
        pack.write(TILEMAP + 0x222, &[0x11, 0x24, 0x22, 0x24]);
        pack.bp(PARTY + 0x20, 2, bp);
        pack.print(PARTY_BP, 0x20, 0x228);
        pack.reads(8, column, text, WINDOW_ZERO);
        let label = if text.len() > 9 { 15 } else { 17 };
        assert_eq!([pack.cell(8, label), pack.cell(8, label + 1)], [0x2411, 0x2422], "{text}");
    }

    // 4. The enemy list's BP: up to eight characters on its line, else the leading group above.
    pack.reset(WINDOW_BLANK);
    pack.bp(ENEMIES + 0x20, 0x14, 68_012_345_678);
    pack.print(ENEMY_BP, 0x20, 0x22A);
    pack.reads(8, 21, "68.0B", WINDOW_ZERO);
    pack.reset(WINDOW_BLANK);
    pack.bp(ENEMIES + 0x20, 0x14, 999_999_999);
    pack.print(ENEMY_BP, 0x20, 0x22A);
    pack.reads(8, 21, "999,999", WINDOW_ZERO);
    pack.reads(7, 25, "999,", WINDOW_ZERO);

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

    // 7. A message's number past seven digits.
    for (value, text) in [(65_535_u32, "65535"), (9_999_999, "9999999"), (16_000_000, "16000000")] {
        for rig in [&mut plain, &mut pack] {
            rig.reset(WINDOW_BLANK);
            rig.write(0x7E_0000, &value.to_le_bytes()[..3]);
            rig.call(0x1C_8044);
        }
        let slot = |rig: &Rig| rig.bytes(NUMBER_SLOT, text.len() + 1);
        let mut expected: Vec<u8> = text.bytes().map(|d| 0x80 + d - b'0').collect();
        expected.push(0xFF);
        assert_eq!(slot(&pack), expected, "{value}");
        if value <= 9_999_999 {
            assert_eq!(slot(&plain), expected, "{value}");
        }
    }

    // 8. The command window's HP and KI: the original's up to four digits, else whole, the maximum below when it has to be.
    let stats = |rig: &mut Rig, [hp, max_hp, ki, max_ki]: [u16; 4]| {
        rig.reset(WINDOW_BLANK);
        for (at, value) in [(3, hp), (0x0A, max_hp), (5, ki), (0x0C, max_ki)] {
            rig.write(PARTY + 0x20 + at, &value.to_le_bytes());
        }
        rig.write(0x7E_0022, &0x20_u16.to_le_bytes());
        rig.run(0x01_9A8E, 0x01_9AB4, 0);
        rig.tilemap()
    };
    let narrow = [80, 9_999, 0, 120];
    assert_eq!(stats(&mut pack, narrow), stats(&mut plain, narrow));
    stats(&mut pack, [12, 65_535, 54_321, 54_321]);
    pack.reads(4, 20, "12/65535", WINDOW_ZERO);
    pack.reads(6, 20, "54321", WINDOW_ZERO);
    pack.reads(7, 20, "/54321", WINDOW_ZERO);

    // 10. The fighter of issue #23: level 140 with 30,000,000 BP, on the HUD, the command window and the level-up message.
    pack.reset(HUD_BLANK);
    pack.bp(SIDES[0], 0x1C, 30_000_000);
    pack.call(HUD[0]);
    pack.reads(6, 6, "000,000", HUD_ZERO);
    pack.reads(5, 10, "30,", HUD_ZERO);
    pack.reset(WINDOW_BLANK);
    pack.bp(PARTY + 0x20, 2, 30_000_000);
    pack.print(PARTY_BP, 0x20, 0x228);
    pack.reads(8, 19, "30,000,000", WINDOW_ZERO);
    pack.reset(WINDOW_BLANK);
    pack.member(140);
    pack.print(LEVEL, 0x20, 0x196);
    pack.reads(8, 11, "140", WINDOW_ZERO);
    pack.reset(WINDOW_BLANK);
    pack.member(140);
    pack.write(SIDES[0] + 2, &[99]);
    pack.write(0x7E_14F9, &0x40_u16.to_le_bytes());
    pack.run(MESSAGE.0, MESSAGE.1, 0);
    assert_eq!(pack.bytes(NUMBER_SLOT, 4), [0x81, 0x84, 0x80, 0xFF], "the level-up message's 140");

    // 9. The shared four-digit printer of a window.
    let one = |rig: &mut Rig, hp: u16| {
        rig.reset(WINDOW_BLANK);
        rig.write(PARTY + 0x23, &hp.to_le_bytes());
        rig.print(0x01_BFA9, 0x20, 0x128);
        rig.tilemap()
    };
    assert_eq!(one(&mut pack, 9_999), one(&mut plain, 9_999));
    one(&mut pack, 65_535);
    pack.reads(4, 20, "65535", WINDOW_ZERO);
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn the_games_own_arithmetic_takes_wide_numbers_without_wrapping() {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let rom = ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap().bytes;
    let mut rig = Rig::new(&rom, true);
    // A member's record at offset `$20`, an enemy's at `$20`, and their BP.
    let member = PARTY + 0x20;
    let enemy = ENEMIES + 0x20;
    let side = SIDES[0];
    let read_bp = |rig: &Rig, record: u32, high: u32| {
        let low = rig.bytes(record + 7, 3);
        let high = rig.bytes(BLOCK + high, 2);
        let live = rig.bytes(MARKER_AT, 4) == MARKER;
        u64::from(low[0])
            | u64::from(low[1]) << 8
            | u64::from(low[2]) << 16
            | if live { u64::from(u16::from_le_bytes([high[0], high[1]])) << 24 } else { 0 }
    };
    // Both BPs in one block: the member's high part at 2, the enemy's at $14, side A's at $1C, side B's at $1E.
    let two = |rig: &mut Rig, first: (u32, u32, u64), second: (u32, u32, u64)| {
        rig.reset(WINDOW_BLANK);
        let mut block = [0_u8; 0x40];
        for (record, high, bp) in [first, second] {
            rig.write(record + 7, &bp.to_le_bytes()[..3]);
            block[high as usize..high as usize + 2]
                .copy_from_slice(&((bp >> 24) as u16).to_le_bytes());
        }
        rig.write(BLOCK, &block);
        rig.write(MARKER_AT, &MARKER);
    };

    // The form changes and the power-up, within 24 bits (the original's code) and past them.
    let side_y = (side & 0xFFFF) as u16;
    for bp in [1_000_000_u64, 3_000_000, 40_000_000, 5_000_000_000] {
        for (entry, done, expected) in [
            (0x05_A548, 0x05_A57D, bp / 10),
            (0x05_A620, 0x05_A64C, bp * 10),
            (0x05_A725, 0x05_A768, bp + bp / 2),
        ] {
            if bp <= 0xFF_FFFF && expected > 0xFF_FFFF && entry != 0x05_A620 {
                continue;
            }
            rig.reset(WINDOW_BLANK);
            rig.bp(side, 0x1C, bp);
            rig.run(entry, done, side_y);
            assert_eq!(read_bp(&rig, side, 0x1C), expected, "${entry:06X} of {bp}");
        }
    }

    // The sums stop at 24 bits.
    for (entry, record, high) in [(0x03_8050, member, 2), (0x03_8084, enemy, 0x14)] {
        rig.reset(WINDOW_BLANK);
        rig.write(record, &[0xC0]);
        rig.bp(record, high, 40_000_000);
        rig.run(entry, if entry == 0x03_8050 { 0x03_807F + 4 } else { 0x03_80B7 }, 0);
        assert_eq!(rig.bytes(0x7E_0000, 3), [0xFF; 3], "${entry:06X}");
    }

    // The tests of one BP against another, with both narrow (the original's code) and with either side wide.
    let pairs = [
        (500_u64, 900_u64),
        (900, 500),
        (900, 900),
        (20_000_000, 900),
        (900, 20_000_000),
        (16_777_300, 33_554_500),
    ];
    for (left, right) in pairs {
        two(&mut rig, (member, 2, left), (enemy, 0x14, right));
        let p = rig.run_with(0x03_8D01, 0x03_8D10, 0x20, 0x20, M16);
        assert_eq!(p & CARRY != 0, left >= right, "auto {left} {right}");

        two(&mut rig, (member, 2, left), (side, 0x1C, right));
        let p = rig.run_with(0x05_BCF2, 0x05_BD05, 0x20, side_y, M8);
        assert_eq!(p & CARRY != 0, left >= right, "counter {left} {right}");

        two(&mut rig, (member, 2, left), (PARTY + 0x40, 4, right));
        let p = rig.run_with(0x03_82C9, 0x03_82DA, 0x20, 0x40, M8);
        assert_eq!(p & NEGATIVE != 0, left < right, "largest {left} {right}");
    }

    // Auto's pick of the strongest member judges by the sign of a difference: past 8,388,608 the original is wrong.
    for (left, right) in [
        (700_000_u64, 1_000_u64),
        (1_000, 700_000),
        (9_000_000, 1_000),
        (1_000, 9_000_000),
        (16_800_000, 1_000_000),
        (12_000_000, 5_000_000),
        (16_000_000, 15_000_000),
    ] {
        two(&mut rig, (member, 2, left), (PARTY + 0x40, 4, right));
        let p = rig.run_with(0x03_82C9, 0x03_82DA, 0x20, 0x40, M8);
        assert_eq!(p & NEGATIVE != 0, left < right, "largest {left} {right}");
    }
    // The Spirit Bomb's twin of the Auto test, and the escape test's threshold (at `$00`).
    for (left, right) in [(500_u64, 900_u64), (900, 500), (900, 20_000_000), (20_000_000, 900)] {
        two(&mut rig, (member, 2, left), (enemy, 0x14, right));
        let p = rig.run_with(0x03_8D75, 0x03_8D84, 0x20, 0x20, M16);
        assert_eq!(p & CARRY != 0, left >= right, "bomb {left} {right}");
    }
    for (party, other, threshold) in [
        (1_000_u64, 9_000_000_u64, 25_u8),
        (10_000_000, 9_000_000, 40),
        (20_000_000, 9_000_000, 50),
        (50_000_000, 9_000_000, 77),
    ] {
        two(&mut rig, (member, 2, party), (enemy, 0x14, other));
        rig.write(PARTY + 0x20, &[0xC0]);
        rig.write(ENEMIES + 0x20, &[0x40]);
        rig.run(0x03_80CA, 0x03_8105, 0);
        assert_eq!(rig.bytes(0x7E_0000, 1), [threshold], "escape {party} {other}");
    }

    // Gohan's rage: an enemy at ten times the member's BP or more.
    for (own, other, rage) in [
        (100_u64, 999_u64, false),
        (100, 1_000, true),
        (100, 16_777_300, true),
        (1_000_000, 16_777_300, true),
        (20_000_000, 900_000_000, false),
    ] {
        two(&mut rig, (member, 2, own), (enemy, 0x14, other));
        rig.write(ENEMIES + 0x20, &[0x40]);
        rig.write(0x7E_14EA, &[0]);
        rig.run_with(0x05_AC4D, 0x05_ACA0, 0x20, 0, M8);
        assert_eq!(rig.bytes(0x7E_14EA, 1)[0] & 1 != 0, rage, "rage {own} {other}");
    }

    // Both sides from 10,000 on.
    for (a, b, both) in [
        (9_999_u64, 20_000_u64, false),
        (10_000, 10_000, true),
        (16_777_300, 20_000, true),
        (20_000, 16_777_300, true),
    ] {
        two(&mut rig, (side, 0x1C, a), (SIDES[1], 0x1E, b));
        let p = rig.run_with(0x05_DDD1, 0x05_DDF3, 0, 0, M8);
        assert_eq!(p & CARRY != 0, both, "sides {a} {b}");
    }

    // The copy of a member into an enemy's slot, a quarter less.
    for bp in [1_000_u64, 40_000_000] {
        rig.reset(WINDOW_BLANK);
        rig.bp(member, 2, bp);
        rig.run_with(0x05_D389, 0x05_D3B6, 0x20, (enemy & 0xFFFF) as u16, M16);
        assert_eq!(read_bp(&rig, enemy, 0x14), bp - bp / 4, "copy of {bp}");
    }

    // The enemy's HP bar, in pixels at `$00`.
    for (hp, maximum) in [
        (1_u16, 8_000_u16),
        (4_000, 8_000),
        (8_000, 8_000),
        (1, 65_535),
        (32_768, 65_535),
        (65_534, 65_535),
        (65_535, 65_535),
    ] {
        rig.reset(WINDOW_BLANK);
        rig.write(enemy + 3, &hp.to_le_bytes());
        rig.write(enemy + 0x0A, &maximum.to_le_bytes());
        rig.write(0x7E_0022, &0x20_u16.to_le_bytes());
        rig.run(0x01_AFE4, 0x01_B03C, 0);
        let pixels = rig.bytes(0x7E_0000, 2);
        let share = u32::from(hp) * 32 / u32::from(maximum);
        let expected = if hp < maximum { share.clamp(1, 31) } else { share };
        assert_eq!(
            u32::from(u16::from_le_bytes([pixels[0], pixels[1]])),
            expected,
            "bar {hp}/{maximum}"
        );
    }
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn the_bp_objects_the_level_wish_and_the_scouter_take_a_wide_bp() {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let rom = ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap().bytes;
    let mut rig = Rig::new(&rom, true);
    let member = PARTY + 0x20;
    let target = |rig: &Rig| {
        let b = rig.bytes(0x7E_0744, 3);
        u64::from(u32::from_le_bytes([b[0], b[1], b[2], 0]))
    };
    // The whole BP of the member: slot 1's high part is at the block offset 2.
    let bp = |rig: &Rig| {
        let low = rig.bytes(member + 7, 3);
        let low = u64::from(u32::from_le_bytes([low[0], low[1], low[2], 0]));
        let live = rig.bytes(MARKER_AT, 4) == MARKER;
        let high = rig.bytes(BLOCK + 2, 2);
        low | if live { u64::from(u16::from_le_bytes([high[0], high[1]])) << 24 } else { 0 }
    };
    // Runs the count-up to its end, as the effect's next step does every frame.
    let count_up = |rig: &mut Rig| {
        for _ in 0..2_000 {
            if rig.run_with(0x01_E54B, 0x01_E5A1, 0, 0x20, M8) & CARRY != 0 {
                return;
            }
        }
        panic!("the count-up did not end");
    };

    // Guru's object (6, half again) and King Kai's (5, a quarter more).
    for (object, before, after) in [
        (6_u8, 1_000_000_u64, 1_500_000_u64),
        (6, 8_000_000, 12_000_000),
        (6, 12_000_000, 18_000_000),
        (6, 17_187_928, 25_781_892),
        (5, 20_000_000, 25_000_000),
        (6, 40_000_000, 60_000_000),
    ] {
        rig.reset(WINDOW_BLANK);
        rig.member(1);
        rig.bp(member, 2, before);
        rig.write(0x7E_0748, &0x20_u16.to_le_bytes());
        rig.write(0x7E_0D7C, &[object]);
        // The whole step, to its `RTL`: with the pack's level cap the boost is given at it, once.
        rig.call(0x01_DF13);
        assert_eq!(target(&rig), after & 0xFF_FFFF, "object {object} on {before}");
        count_up(&mut rig);
        assert_eq!(bp(&rig), after, "object {object} on {before}");
    }
    // A count-up whose next step would pass 24 bits ends at its target.
    rig.reset(WINDOW_BLANK);
    rig.bp(member, 2, 0xFF_FF00);
    rig.write(0x7E_0744, &[0x80, 0xFF, 0xFF]);
    count_up(&mut rig);
    assert_eq!(bp(&rig), 0xFF_FF80);

    // The level wish: its sum into the record and into the snapshot of character 2 carry into the high parts.
    rig.reset(WINDOW_BLANK);
    rig.bp(member, 2, 16_000_000);
    rig.write(0x7E_0070, &2_000_000_u32.to_le_bytes()[..3]);
    rig.run_with(0x01_E4AC, 0x01_E4C1, 0x20, 0, M8);
    assert_eq!(bp(&rig), 18_000_000);
    rig.reset(WINDOW_BLANK);
    rig.write(0x7E_4C06, &16_000_000_u32.to_le_bytes()[..3]);
    rig.write(0x7E_0070, &2_000_000_u32.to_le_bytes()[..3]);
    rig.run_with(0x01_E492, 0x01_E4AC, 6, 0, M8);
    assert_eq!(rig.bytes(0x7E_4C06, 3), 18_000_000_u32.to_le_bytes()[..3]);
    // The snapshot's high parts begin at the block offset $20, two bytes a character.
    assert_eq!(rig.bytes(BLOCK + 0x24, 2), [1, 0]);

    // The scouter's reading of a wide enemy: it counts up to the whole BP, high byte in the block, in the frames of the
    // original's largest reading at most, and does not break.
    for target in [19_000_000_u64, 1_800_000_000] {
        rig.reset(WINDOW_BLANK);
        rig.bp(ENEMIES + 0x20, 0x14, target);
        rig.write(0x7E_0740, &[0; 3]);
        rig.write(0x7E_073C, &[4]);
        let mut frames = 0;
        while rig.bytes(0x7E_073C, 1) == [4] {
            rig.run(0x01_E6BD, 0x01_E70D, 0x20);
            frames += 1;
            assert!(frames <= 377, "{target}");
        }
        let low = rig.bytes(0x7E_0740, 3);
        let count =
            u64::from(u32::from_le_bytes([low[0], low[1], low[2], rig.bytes(BLOCK + 0xF0, 1)[0]]));
        assert_eq!((count, rig.bytes(0x7E_073C, 1)[0]), (target, 5), "{target} in {frames}");
        rig.run(0x01_E709, 0x01_E70D, 0x20);
        assert_eq!(rig.bytes(0x7E_073C, 1), [5], "{target}: not broken");
    }
}
