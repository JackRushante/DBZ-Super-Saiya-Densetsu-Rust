//! The ending wrappers of the packs (M10, Task 8) against the real game: each ending's mode init writes the completion marker,
//! and the frame reports it as the application event. And what a chapter's pack units need of the game: their own class,
//! defence factor and EXP, each read in the original's own routine, called by a `JSL` staged in the upper work RAM. And a
//! chapter's cast: the name, unit, face and levels of a character slot, in the original's routines that read them.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test chapter_real_rom -- --ignored --nocapture`.

use ssd_game::mods::chapter::{
    COMPLETED_TAG, ENDING_11, ENDING_12, MARKER, MARKER_AT, completion_events,
};
use ssd_menus::cheats::{Cheats, RANDOM_ONLY, Setting};
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
    StatusRegister, Stopped, Stops,
};

/// Where the test stages its call: the upper work RAM, which the game's boot does not clear.
const CALL: u32 = 0x7F_FE00;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

fn game() -> Machine {
    Machine::new(rom(), Box::new(MemorySaveStore::default())).unwrap()
}

/// Boots the game (with the redirectors when `install`), then calls `entry` (a `JSL` staged at [`CALL`]) and runs one frame.
/// The wrapper runs at the entry, before the original init, so one frame shows its marker; the original's credits go on for
/// thousands of frames after it, which the test does not run.
fn call_ending(entry: u32, install: bool) -> Machine {
    let mut machine = game();
    let mut table = HookTable::new();
    if install {
        ssd_game::mods::install(&mut table);
    }
    machine.set_hook_table(Some(table));
    for _ in 0..600 {
        machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
    }
    let jsl = [0x22, entry as u8, (entry >> 8) as u8, (entry >> 16) as u8];
    machine.write_wram(CALL, &jsl).unwrap();
    let mut registers = machine.cpu_registers();
    registers.pbr = (CALL >> 16) as u8;
    registers.pc = (CALL & 0xFFFF) as u16;
    registers.dbr = 0;
    registers.d = 0;
    registers.p = StatusRegister::from(0x24);
    machine.set_cpu_registers(registers);
    let stops = Stops { frame_end: true, ..Stops::default() };
    let input = &mut |_frame: u64| Joypad::default();
    machine.run(&stops, input, &mut NullAudio, 1).unwrap();
    machine
}

/// The marker's bytes of a machine's work RAM.
fn marker_of(machine: &Machine) -> &[u8] {
    let at = (MARKER_AT - 0x7E_0000) as usize;
    &machine.wram()[at..at + MARKER.len()]
}

/// Each ending's init writes the marker, and the frame reports the completion once; without the wrapper there is no marker.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn each_ending_init_marks_the_game_completed_and_the_frame_reports_it() {
    for entry in [ENDING_11, ENDING_12] {
        let without = call_ending(entry, false);
        assert_ne!(
            marker_of(&without),
            &MARKER[..],
            "without the wrapper, no marker (${entry:06X})"
        );
        let machine = call_ending(entry, true);
        assert_eq!(marker_of(&machine), &MARKER[..], "the wrapper of ${entry:06X} sets the marker");
        let events = completion_events(machine.wram());
        assert!(
            events.contains(&HostEvent::App { tag: COMPLETED_TAG, payload: Vec::new() }),
            "${entry:06X}: {events:?}"
        );
    }
}

// ---- A pack unit's class, defence factor and EXP ----

/// A call that returns here has run its routine to the `RTL`.
const BACK: u32 = CALL + 4;
const PARTY: u32 = 0x7E_0B00;
/// The unit ids of the enemies in their slots, as the reward reads them (`1D:17C1`, a mirror of the low work RAM).
const REWARD_UNITS: u32 = 0x7E_17C1;
/// The offset of the defeated enemy's record (`$14C5`, 32 bytes a slot) and the EXP of the battle (`$14F3`, 24 bits).
const DEFEATED: u32 = 0x7E_14C5;
const BATTLE_EXP: u32 = 0x7E_14F3;

/// The pack unit 105 of the tests: its class, defence factor, level and EXP (past 16 bits, so that both halves are read).
const CLASS: u8 = 5;
const DEFENCE: u8 = 77;
const UNIT_LEVEL: u8 = 20;
const EXP: u32 = 200_001;
/// The pack group of the tests: one unit 105.
const GROUP: u8 = 112;

/// A booted machine on the image of a pack with unit 105 (and `extra` in its manifest), saved where a call can be staged.
struct Rig {
    machine: Machine,
    state: Vec<u8>,
}

impl Rig {
    fn new(extra: &str) -> Self {
        let rom = rom();
        let manifest = format!(
            "[pack]\nid = \"test.unit\"\nname = \"Unit\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n[[tables]]\nfile = \"tables.toml\"\n{extra}",
            ssd_rom::crc32(&rom)
        );
        let tables = format!(
            "[[unit]]\nid = 105\nname = \"Guard\"\nclass = {CLASS}\nlevel = {UNIT_LEVEL}\nhp = 300\nbp = 1000\nki = 50\n\
             defence = {DEFENCE}\ntie = 7\nexp = {EXP}\nsprite_like = 4\n\n[[unit.command]]\nid = 0\nattr = 16\nfactor = 4\n\n[[group]]\nid = {GROUP}\nunits = [105]\n"
        );
        let dir = std::env::temp_dir().join(format!(
            "ssd-unit-pack-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pack.toml"), manifest).unwrap();
        std::fs::write(dir.join("tables.toml"), tables).unwrap();
        Self::on_pack(rom, &dir, None)
    }

    /// The rig of the pack in the folder `dir` (which it removes), in the session of `chapter`.
    fn on_pack(rom: Vec<u8>, dir: &std::path::Path, chapter: Option<&str>) -> Self {
        let pack = ssd_mod::Pack::open(dir);
        std::fs::remove_dir_all(dir).unwrap();
        let packs = [pack.unwrap()];
        let options =
            ssd_mod::CheckOptions { chapter: chapter.map(str::to_owned), ..Default::default() };
        ssd_mod::check_set(&rom, &packs, options).expect("accepted");
        let image = ssd_mod::build(&rom, &packs, chapter).unwrap().bytes;
        let saves = Box::new(MemorySaveStore::default());
        let mut machine =
            Machine::with_image(image, ssd_rom::crc32(&rom), saves, DEFAULT_WRAM_SEED).unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        ssd_game::cheats::install(&mut table);
        machine.set_hook_table(Some(table));
        for _ in 0..400 {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        let stops = Stops { instructions: Some(1), ..Stops::default() };
        let stopped = machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 4).unwrap();
        assert!(matches!(stopped, Stopped::Instructions), "{stopped:?}");
        let state = machine.save_state();
        Self { machine, state }
    }

    fn reset(&mut self) {
        self.machine.load_state(&self.state).unwrap();
        self.write(PARTY, &[0; 0x120]);
    }

    fn write(&mut self, address: u32, bytes: &[u8]) {
        self.machine.write_wram(address, bytes).unwrap();
    }

    fn byte(&self, address: u32) -> u8 {
        self.machine.wram()[(address - 0x7E_0000) as usize]
    }

    fn triple(&self, address: u32) -> u32 {
        u32::from_le_bytes([self.byte(address), self.byte(address + 1), self.byte(address + 2), 0])
    }

    /// A member in party slot 0: its unit, character 0 at `level`.
    fn member(&mut self, unit: u8, level: u8) {
        let mut record = [0_u8; 0x20];
        record[0] = 0xC0;
        record[1] = unit;
        record[2] = level;
        self.write(PARTY, &record);
    }

    /// `JSL entry` with the accumulator 8-bit, the index registers 16-bit, `a` and the record offset `0` in `X` and `Y`;
    /// runs until it returns.
    fn call(&mut self, entry: u32, a: u16) {
        self.write(CALL, &[0x22, entry as u8, (entry >> 8) as u8, (entry >> 16) as u8]);
        let mut registers = self.machine.cpu_registers();
        registers.pbr = (CALL >> 16) as u8;
        registers.pc = (CALL & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.a = a;
        registers.x = 0;
        registers.y = 0;
        registers.p = StatusRegister::from(0x24);
        self.machine.set_cpu_registers(registers);
        self.machine.set_breakpoint(BACK);
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        for _ in 0..6 {
            let stopped =
                self.machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
            if matches!(stopped, Stopped::Breakpoint { .. }) {
                return;
            }
        }
        panic!("${entry:06X} did not return");
    }

    /// The card pick's weights for unit `unit`: `05:94A1` run up to `05:94D0`, where they are in `$03` and about to be read.
    fn card_weights(&mut self, unit: u8) -> u16 {
        self.reset();
        self.write(CALL, &[0x22, 0xA1, 0x94, 0x05]);
        let mut registers = self.machine.cpu_registers();
        registers.pbr = (CALL >> 16) as u8;
        registers.pc = (CALL & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.a = u16::from(unit);
        registers.p = StatusRegister::from(0x24);
        self.machine.set_cpu_registers(registers);
        self.machine.set_breakpoint(0x05_94D0);
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        let stopped =
            self.machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
        assert!(matches!(stopped, Stopped::Breakpoint { .. }), "{stopped:?}");
        u16::from_le_bytes([self.byte(0x7E_0003), self.byte(0x7E_0004)])
    }

    /// The reward of one defeated enemy of unit `unit` (`1D:8C33`): what the battle's EXP gains.
    fn reward(&mut self, unit: u8) -> u32 {
        let before = 0x01_FFF0_u32;
        self.write(REWARD_UNITS, &[unit]);
        self.write(DEFEATED, &[0, 0]);
        self.write(BATTLE_EXP, &before.to_le_bytes()[..3]);
        self.call(0x1D_8C33, 0);
        self.triple(BATTLE_EXP).wrapping_sub(before)
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_pack_unit_pays_its_own_exp() {
    let mut rig = Rig::new("");
    rig.reset();
    assert_eq!(rig.reward(105), EXP);
    // A unit without a pack row pays its original row's.
    let rom = rom();
    let at = 0x02 * 0x8000 + (0xB214 - 0x8000) + 4 * 14 + 11;
    let original = u32::from_le_bytes([rom[at], rom[at + 1], rom[at + 2], 0]);
    rig.reset();
    assert_eq!(rig.reward(4), original);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_enemy_scaling_scales_a_pack_units_own_exp() {
    let mut rig = Rig::new("\n[[feature]]\nname = \"enemy_scaling\"\ndifficulty = \"normal\"\n");
    // A party at the unit's own level: the ratio is 1, so the reward is the pack row's.
    rig.reset();
    rig.member(0, UNIT_LEVEL);
    assert_eq!(rig.reward(105), EXP);
    // At level 45 the ratio is (45 + 5) / (20 + 5) = 2, and the EXP goes with its square.
    rig.reset();
    rig.member(0, 45);
    assert_eq!(rig.reward(105), 4 * EXP);
}

/// Each routine that reads a unit's row by its id gives a pack unit's class and defence factor.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_pack_unit_has_its_own_class_and_defence() {
    let mut rig = Rig::new("");
    let (defence, class) = (PARTY + 0x17, PARTY + 0x1B);
    let mut wrong = Vec::new();
    // The battle's start (`06:E8EE`): both.
    rig.reset();
    rig.member(105, 5);
    rig.call(0x06_E8EE, 0);
    if (rig.byte(defence), rig.byte(class)) != (DEFENCE, CLASS) {
        wrong.push("06:E8EE");
    }
    // The class refresh (`01:C0FD`).
    rig.reset();
    rig.member(105, 5);
    rig.call(0x01_C0FD, 0);
    if rig.byte(class) != CLASS {
        wrong.push("01:C0FD");
    }
    // The two routines that set the defence factor (entered at their own load of the record's unit).
    for (entry, name) in [(0x03_8660, "03:8660"), (0x03_B247, "03:B248")] {
        rig.reset();
        rig.member(105, 5);
        rig.call(entry, 0);
        if rig.byte(defence) != DEFENCE {
            wrong.push(name);
        }
    }
    // The class by id of the card pick (`05:94A1`, the unit in A), which keeps it in `$05`.
    rig.reset();
    rig.call(0x05_94A1, 105);
    if rig.byte(0x7E_0005) != CLASS {
        wrong.push("05:94A1");
    }
    assert!(wrong.is_empty(), "not the pack unit's: {wrong:?}");
}

/// The weights of the card pick are a second table by unit id (`0D:829E`), which a pack row does not give: a pack unit takes
/// those of the unit it borrows its picture from.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_pack_unit_draws_cards_with_its_sprite_likes_weights() {
    let rom = rom();
    let weights = |unit: usize| {
        let at = 0x0D * 0x8000 + (0x829E - 0x8000) + 2 * unit;
        u16::from_le_bytes([rom[at], rom[at + 1]])
    };
    let mut rig = Rig::new("");
    // Unit 105 borrows unit 4's picture (see [`Rig::new`]).
    assert_eq!(rig.card_weights(105), weights(4));
    assert_eq!(rig.card_weights(5), weights(5), "an original unit keeps its own");
}

/// The enemies-per-battle cheat rebuilds a random encounter from the group's units: a pack group's are the pack's.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_enemies_cheat_rebuilds_a_pack_group_from_its_own_units() {
    let mut rig = Rig::new("");
    rig.reset();
    let mut cheats = Cheats::default();
    let double = Setting::Enemies.steps().iter().position(|m| (m.num, m.den) == (2, 1)).unwrap();
    cheats.set_index(Setting::Enemies, double);
    rig.write(ssd_game::cheats::BLOCK, &cheats.to_block());
    rig.write(ssd_game::cheats::BLOCK + RANDOM_ONLY as u32, &[1]);
    rig.write(0x7E_0EA3, &[GROUP]);
    rig.call(0x01_F692, 0);
    let live: Vec<u8> = (0..5)
        .map(|slot| 0x7E_0E00 + 0x20 * slot)
        .filter(|&record| rig.byte(record) != 0)
        .map(|record| rig.byte(record + 1))
        .collect();
    assert_eq!(live, [105, 105]);
}

// ---- A chapter's cast ----

/// The cast of the tests: slot 9 (Tsumuri) is Trunks, unit 107 with its own pack row, face 80, a cap of 60.
const CAST_SLOT: u8 = 9;
const CAST_UNIT: u8 = 107;
const CAST_FACE: u8 = 80;
const CAST_NAME: &str = "Trunks";
/// The unit of the original character 9 (`party_unit_ids`).
const ORIGINAL_UNIT: u8 = 0x23;

/// Row `level` of the cast's curve: the BP gain, the EXP the level begins at and the maximum HP.
fn cast_row(level: u16) -> (u32, u32, u16) {
    (100 * u32::from(level), 10 * u32::from(level) - 10, 80 + 10 * level)
}

impl Rig {
    /// A booted machine on a pack with the cast above in chapter `c1` (and `extra` in its manifest), in the session of
    /// `chapter`.
    fn cast(chapter: Option<&str>, extra: &str) -> Self {
        Self::cast_on(CAST_SLOT, chapter, extra)
    }

    /// [`Rig::cast`] with the cast on `slot`.
    fn cast_on(slot: u8, chapter: Option<&str>, extra: &str) -> Self {
        let rom = rom();
        let manifest = format!(
            "[pack]\nid = \"test.cast\"\nname = \"Cast\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
             [[chapters]]\nfile = \"chapters.toml\"\n\n[[tables]]\nfile = \"tables.toml\"\nchapters = [\"c1\"]\n{extra}",
            ssd_rom::crc32(&rom)
        );
        let chapters = format!(
            "[[chapter]]\nid = \"c1\"\nname = \"Cast\"\nmap = 0\nleader = [1, 1]\nfollower = [1, 1]\n\
             party = [{{ character = {slot}, level = 3 }}]\n\n[[chapter.cast]]\nslot = {slot}\n\
             name = \"{CAST_NAME}\"\nface = {CAST_FACE}\nunit = {CAST_UNIT}\ncap = 60\n[chapter.cast.curve]\n\
             hp = {{ a = 80, b = 10, c = 1 }}\nki = {{ a = 4, b = 0, c = 1 }}\nbp = {{ a = 0, b = 100, c = 1 }}\n\
             exp = {{ a = -10, b = 10, c = 1 }}\ntie = 7\n"
        );
        let tables = format!(
            "[[unit]]\nid = {CAST_UNIT}\nname = \"{CAST_NAME}\"\nclass = {CLASS}\nlevel = {UNIT_LEVEL}\nhp = 999\n\
             bp = 9999\nki = 99\ndefence = {DEFENCE}\ntie = 1\nexp = 1\nsprite_like = 80\n\n[[unit.command]]\nid = 0\n\
             attr = 16\nfactor = 4\n"
        );
        let dir = std::env::temp_dir().join(format!(
            "ssd-cast-pack-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pack.toml"), manifest).unwrap();
        std::fs::write(dir.join("chapters.toml"), chapters).unwrap();
        std::fs::write(dir.join("tables.toml"), tables).unwrap();
        Self::on_pack(rom, &dir, chapter)
    }

    fn pair(&self, address: u32) -> u16 {
        u16::from_le_bytes([self.byte(address), self.byte(address + 1)])
    }

    /// The record of slot 9 built the way the game builds one at `level`: `00:89B8` (the level's row, then the override of
    /// the characters 8 and up) and `00:8AD6` (its unit). Returns the unit, the BP and the maximum HP.
    fn join(&mut self, level: u8) -> (u8, u32, u16) {
        self.reset();
        let mut record = [0_u8; 0x20];
        record[0] = 0xC0;
        record[2] = level;
        record[0x1C] = CAST_SLOT;
        self.write(PARTY, &record);
        self.call(0x00_89B8, 0);
        self.call(0x00_8AD6, 0);
        (self.byte(PARTY + 1), self.triple(PARTY + 7), self.pair(PARTY + 0x0A))
    }

    /// The record of character `slot` at level 3 with 50 BP and the EXP its level 4 begins at, then the level-up check of a won battle
    /// (`03:841E`). Returns the level, the BP and the maximum HP.
    fn win_a_level(&mut self, slot: u8) -> (u8, u32, u16) {
        self.reset();
        let mut record = [0_u8; 0x20];
        record[0] = 0xC0;
        record[1] = CAST_UNIT;
        record[2] = 3;
        record[7] = 50;
        record[0x0F] = cast_row(4).1 as u8;
        record[0x1C] = slot;
        self.write(PARTY, &record);
        self.call(0x03_841E, 0);
        (self.byte(PARTY + 2), self.triple(PARTY + 7), self.pair(PARTY + 0x0A))
    }

    /// The name of string 9 as the game copies it to its buffer (`01:BC0B`, the string number in `$03`): the tiles, each
    /// followed there by its attribute byte `$24`.
    fn string_name(&mut self) -> Vec<u8> {
        const BUFFER: u32 = 0x7E_3000;
        self.reset();
        self.write(BUFFER, &[0; 0x20]);
        self.write(0x7E_0003, &[CAST_SLOT]);
        self.call(0x01_BC0B, 0);
        (0..16)
            .take_while(|cell| self.byte(BUFFER + 2 * cell + 1) == 0x24)
            .map(|cell| self.byte(BUFFER + 2 * cell))
            .collect()
    }

    /// The face index the portrait routine draws for a request of face `index`: `01:C987` up to `01:C9A6`, where `X` is
    /// 3 times the index it took.
    fn portrait(&mut self, index: u8) -> u16 {
        self.portrait_until(index, 0x01_C9A6);
        self.machine.cpu_registers().x / 3
    }

    /// [`Rig::portrait`] with `battle` in the game's context byte `$61`.
    fn portrait_in(&mut self, index: u8, battle: bool) -> u16 {
        self.request_until(index, battle, 0x01_C9A6);
        self.machine.cpu_registers().x / 3
    }

    /// [`Rig::portrait`] with `context` in the game's byte `$61` and `state` in the main loop's `$24`.
    fn portrait_at(&mut self, index: u8, context: u8, state: u8) -> u16 {
        self.request_with(index, context, state, 0x01_C9A6);
        self.machine.cpu_registers().x / 3
    }

    /// Runs the portrait routine for a request of face `index` from `01:C987` until `stop`.
    fn portrait_until(&mut self, index: u8, stop: u32) {
        self.request_until(index, false, stop);
    }

    fn request_until(&mut self, index: u8, battle: bool, stop: u32) {
        self.request_with(index, u8::from(battle), 0, stop);
    }

    fn request_with(&mut self, index: u8, context: u8, state: u8, stop: u32) {
        self.reset();
        self.write(0x7E_0061, &[context]);
        self.write(0x7E_0024, &[state]);
        self.write(0x7E_0D75, &[0xC0]);
        self.write(0x7E_0D01, &[index]);
        self.write(CALL, &[0x22, 0x87, 0xC9, 0x01]);
        let mut registers = self.machine.cpu_registers();
        registers.pbr = (CALL >> 16) as u8;
        registers.pc = (CALL & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.y = 0;
        registers.p = StatusRegister::from(0x24);
        self.machine.set_cpu_registers(registers);
        self.machine.set_breakpoint(stop);
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        let stopped =
            self.machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
        assert!(matches!(stopped, Stopped::Breakpoint { .. }), "{stopped:?}");
    }
}

impl Rig {
    /// The palette pointer a face request loads (`01:C95A`, up to the palette routine `01:C885`), by the two kinds of face
    /// request (`$0D00` bit 6 or 5).
    fn face_palette_pointers(&mut self, index: u8) -> [u16; 2] {
        [0xC0, 0xA0].map(|kind| {
            self.reset();
            self.write(0x7E_0D00, &[kind]);
            self.write(0x7E_0004, &[index]);
            self.write(CALL, &[0x22, 0x5A, 0xC9, 0x01]);
            let mut registers = self.machine.cpu_registers();
            registers.pbr = (CALL >> 16) as u8;
            registers.pc = (CALL & 0xFFFF) as u16;
            registers.dbr = 0;
            registers.d = 0;
            registers.x = 0;
            registers.p = StatusRegister::from(0x24);
            self.machine.set_cpu_registers(registers);
            self.machine.set_breakpoint(0x01_C885);
            let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
            let stopped =
                self.machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
            assert!(matches!(stopped, Stopped::Breakpoint { .. }), "{stopped:?}");
            self.pair(0x7E_0000)
        })
    }
}

/// The ROM's word at `bank 2:address + 2 * index`: the palette pointers of the faces (`02:A284`, 105 of them) and of the
/// objects (`02:A356`) after them.
fn palette_pointer(rom: &[u8], address: usize, index: usize) -> u16 {
    let at = 0x02 * 0x8000 + address - 0x8000 + 2 * index;
    u16::from_le_bytes([rom[at], rom[at + 1]])
}

/// The game's table of face palettes ends at face 104. A face a pack gives is drawn in the row its tiles are derived in
/// (object 28's), and a unit portrayed by another face in that face's palette.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_new_face_is_drawn_in_its_pictures_palette() {
    let rom = rom();
    let derived = palette_pointer(&rom, 0xA356, 28);
    let face = |index| palette_pointer(&rom, 0xA284, index);
    // The cast of the tests: unit 107 is portrayed by the original face 80.
    let mut rig = Rig::cast(
        Some("c1"),
        "
[[data]]
family = \"face\"
id = 150
file = \"chapters.toml\"
",
    );
    assert_eq!(rig.face_palette_pointers(150), [derived; 2], "a pack face");
    assert_eq!(
        rig.face_palette_pointers(CAST_UNIT),
        [face(usize::from(CAST_FACE)); 2],
        "the cast's"
    );
    assert_eq!(rig.face_palette_pointers(1), [face(1); 2], "another face is its own");
}

/// The tiles of the cast's name, as the pack's encoder makes them (the name slot of a unit of that name).
fn cast_name() -> Vec<u8> {
    let unit = format!(
        "[[unit]]
id = 0
name = \"{CAST_NAME}\"
class = 0
level = 1
hp = 1
bp = 1
ki = 1
                        defence = 1
tie = 1
exp = 1
"
    );
    let slots = ssd_mod::tables::compile(&unit).unwrap();
    let name = slots.into_iter().find(|slot| slot.family == ssd_mod::Family::UnitName).unwrap();
    name.bytes[1..].to_vec()
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_cast_slot_levels_up_like_a_character() {
    // Slot 9, which the original leaves out of the level-up check, and slot 3, which has a table of the game's; with and
    // without the level cap of free progression, whose own level-up check must leave the cast's table alone.
    let free = "\n[[feature]]\nname = \"free_progression\"\nginyu_arrival = 3\nlevel_cap = 999\n";
    for slot in [CAST_SLOT, 3] {
        for extra in ["", free] {
            let mut rig = Rig::cast_on(slot, Some("c1"), extra);
            let (bp_gain, _, max_hp) = cast_row(4);
            assert_eq!(rig.win_a_level(slot), (4, 50 + bp_gain, max_hp), "{slot} {extra:?}");
        }
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_cast_slot_has_its_name_unit_stats_and_face() {
    let mut rig = Rig::cast(Some("c1"), "");
    // Its level's row, not the unit row of the override of the characters 8 and up.
    let (bp_gain, _, max_hp) = cast_row(3);
    assert_eq!(rig.join(3), (CAST_UNIT, bp_gain, max_hp));
    assert_eq!(rig.string_name(), cast_name());
    assert_eq!(rig.portrait(CAST_UNIT), u16::from(CAST_FACE));
    assert_eq!(rig.portrait(1), 1, "another face is its own");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_cast_is_absent_outside_the_chapter() {
    let rom = rom();
    let mut rig = Rig::cast(None, "");
    let (unit, _, max_hp) = rig.join(3);
    // The original: its unit, and the stats of unit row 35.
    let word = |at: usize| u16::from_le_bytes([rom[at], rom[at + 1]]);
    let bank_2 = |address: usize| 0x02 * 0x8000 + address - 0x8000;
    assert_eq!((unit, max_hp), (ORIGINAL_UNIT, word(bank_2(0xB214) + 35 * 14 + 2)));
    let at = bank_2(usize::from(word(bank_2(0xAB66) + 2 * usize::from(CAST_SLOT))));
    assert_eq!(rig.string_name(), rom[at + 1..at + 1 + usize::from(rom[at])], "Tsumuri's name");
    assert_eq!(rig.portrait(CAST_UNIT), u16::from(CAST_UNIT));
    // The original leaves character 9 out of the level-up check.
    assert_eq!(rig.win_a_level(CAST_SLOT).0, 3);
}

impl Rig {
    /// Runs the bank-5 code from `from` up to `until` with the accumulator 8-bit and `a` in it and `y` in `Y`. It is
    /// reached by a jump staged at [`CALL`], so that a hook at `from` runs.
    fn run_bank_5(&mut self, from: u32, until: u32, a: u16, y: u16) {
        self.write(CALL, &[0x5C, from as u8, (from >> 8) as u8, (from >> 16) as u8]);
        let mut registers = self.machine.cpu_registers();
        registers.pbr = (CALL >> 16) as u8;
        registers.pc = (CALL & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.a = a;
        registers.x = 0;
        registers.y = y;
        registers.p = StatusRegister::from(0x24);
        self.machine.set_cpu_registers(registers);
        self.machine.set_breakpoint(until);
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        let stopped =
            self.machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
        assert!(matches!(stopped, Stopped::Breakpoint { .. }), "${from:06X}: {stopped:?}");
    }
}

/// A cast member is drawn in a battle as the unit its pack unit borrows a picture from (`sprite_like = 80`): the side
/// record names the cast unit, and every read of the picture table (`1E:CB06`, the units 0 to 104 only) takes unit 80's.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_cast_member_fights_with_the_picture_of_its_sprite_like() {
    const SIDE: u16 = 0x1400;
    const LIKE: u8 = 80;
    let rom = rom();
    let row = 0x1E * 0x8000 + (0xCB06 - 0x8000) + 4 * usize::from(LIKE);
    let (palette, poseset) = (&rom[row..row + 3], rom[row + 3]);
    let side = 0x7E_0000 + u32::from(SIDE);
    let mut rig = Rig::cast(Some("c1"), "");
    // The party record's unit is the cast's, and a turn copies it to the side record's unit and picture unit.
    let (unit, ..) = rig.join(3);
    assert_eq!(unit, CAST_UNIT);
    let stage = |rig: &mut Rig| {
        rig.reset();
        rig.write(side + 1, &[unit]);
        rig.write(side + 0x20, &[unit, 0, 0]);
    };
    // The load of the fighter's palette pointer and pose set (`05:C07B`).
    stage(&mut rig);
    rig.run_bank_5(0x05_C07B, 0x05_C0BA, 0, SIDE);
    assert_eq!(rig.byte(side + 0x34), poseset, "the pose set");
    assert_eq!(
        [rig.byte(0x7E_0000), rig.byte(0x7E_0001), rig.byte(0x7E_0002)],
        palette,
        "the palette's pointer"
    );
    // The three calls of the pose graphics' lookup (`05:BEAB`), which keeps 4 x the unit in `$12`: the staging list's
    // entry (the unit in A), and the two that read the side record.
    for (call, a) in
        [(0x05_BE7A, u16::from(unit)), (0x05_BEE2, u16::from(unit)), (0x05_BF31, u16::from(unit))]
    {
        stage(&mut rig);
        rig.run_bank_5(call, call + 3, a, SIDE);
        assert_eq!(rig.pair(0x7E_0012), 4 * u16::from(LIKE), "${call:06X}");
    }
}

/// With the level cap, Goku's curve past 47 goes on in a chapter from his row of 48, so a level gained there raises the
/// maximum HP of that row; in the main story it goes on from level 47.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn in_a_chapter_goku_levels_up_from_the_row_of_48() {
    let free = "
[[feature]]
name = \"free_progression\"
ginyu_arrival = 3
level_cap = 999
";
    // Past the EXP of level 49 (183 316) and short of level 50's. The row of 48 gives 800 HP, level 47 gives 745; each record
    // starts at its own row's maximum, since a level never takes maximum HP away.
    let exp = 185_000_u32;
    for (chapter, start, max_hp) in
        [(Some("c1"), 800_u16, (800_u32 * 54 + 26) / 53), (None, 745, (745 * 54 + 26) / 52)]
    {
        let mut rig = Rig::cast(chapter, free);
        rig.reset();
        let mut record = [0_u8; 0x20];
        record[0] = 0xC0;
        record[2] = 48;
        record[0x0A..0x0C].copy_from_slice(&start.to_le_bytes());
        record[0x0F..0x12].copy_from_slice(&exp.to_le_bytes()[..3]);
        rig.write(PARTY, &record);
        rig.call(0x03_841E, 0);
        assert_eq!(
            (rig.byte(PARTY + 2), u32::from(rig.pair(PARTY + 0x0A))),
            (49, max_hp),
            "{chapter:?}"
        );
    }
}

/// A face index past the 105 rows of the ROM's table: the portrait routine reads the pack's picture for it.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_face_index_past_the_games_table_draws_the_packs_picture() {
    let rom = rom();
    let manifest = format!(
        "[pack]\nid = \"test.face\"\nname = \"Face\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
         [[data]]\nfamily = \"face\"\nid = 150\nfile = \"face.bin\"\n",
        ssd_rom::crc32(&rom)
    );
    let dir = std::env::temp_dir().join(format!("ssd-face-pack-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("pack.toml"), manifest).unwrap();
    std::fs::write(dir.join("face.bin"), [0xA5_u8; 40]).unwrap();
    let mut rig = Rig::on_pack(rom, &dir, None);
    // `01:CA0D`: the instruction after the face redirector, the pointer of the picture in `$0D77..$0D79`.
    rig.portrait_until(150, 0x01_CA0D);
    let pointer = rig.triple(0x7E_0D77);
    let slot =
        ssd_mod::find(|address| rig.machine.peek(address).unwrap_or(0), ssd_mod::Family::Face, 150);
    assert_eq!(Some(pointer), slot);
}

impl Rig {
    /// A portrait of a battle's action, asked as the battle asks it (`1D:8583` for side A, `1D:859B` for side B) with the
    /// side's unit and the unit it is drawn as: the face index kept in `$12` once the request is resolved (`01:C99F`).
    fn battle_portrait(&mut self, side: u16, unit: u8, drawn_as: u8) -> u8 {
        let (entry, record) =
            if side == 0 { (0x1D_8583, 0x7E_1400) } else { (0x1D_859B, 0x7E_1440) };
        self.reset();
        self.write(record + 1, &[unit]);
        self.write(record + 0x20, &[drawn_as]);
        self.run_bank_5(entry, 0x01_C99F, 0, 0);
        self.byte(0x7E_0012)
    }
}

/// A battle's action shows a new unit by its own face when the set has one (a cast unit too, whose menus keep the slot's
/// face), by the face of the unit it is drawn as otherwise, and another form of a unit by that form.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_battle_portrays_a_pack_unit_by_its_own_face() {
    // The pack unit borrows unit 80's picture, so a side of it is drawn as 80.
    const LIKE: u8 = 80;
    let own =
        format!("\n[[data]]\nfamily = \"face\"\nid = {CAST_UNIT}\nfile = \"chapters.toml\"\n");
    let mut with = Rig::cast(Some("c1"), &own);
    let mut without = Rig::cast(Some("c1"), "");
    // The menus' request of the same index is still the slot's face. It is asked first: its breakpoint is later in the
    // routine than the battle's, and breakpoints stay set.
    assert_eq!(with.portrait(CAST_UNIT), u16::from(CAST_FACE));
    with.machine.clear_breakpoint(0x01_C9A6);
    // The command window of a battle asks with the menus' kind of request: in a battle it is the unit's own face, as in
    // the battle's actions (`$61` is not 0 there).
    assert_eq!(with.portrait_in(CAST_UNIT, true), u16::from(CAST_UNIT), "the command window");
    assert_eq!(with.portrait_in(CAST_UNIT, false), u16::from(CAST_FACE), "back in the menus");
    // `$61` is 2 in a battle's actions, and on the title's "Load game?" screen too, which is no battle: the main
    // loop's state `$24` tells them apart.
    for (state, face) in
        [(0x04, CAST_UNIT), (0x84, CAST_UNIT), (0x03, CAST_FACE), (0x0E, CAST_FACE)]
    {
        assert_eq!(
            with.portrait_at(CAST_UNIT, 2, state),
            u16::from(face),
            "$61 2, $24 {state:02X}"
        );
    }
    with.machine.clear_breakpoint(0x01_C9A6);
    for side in [0, 1] {
        assert_eq!(with.battle_portrait(side, CAST_UNIT, LIKE), CAST_UNIT, "side {side}");
        assert_eq!(without.battle_portrait(side, CAST_UNIT, LIKE), LIKE, "side {side}");
        assert_eq!(with.battle_portrait(side, CAST_UNIT, 59), 59, "another form, side {side}");
        assert_eq!(with.battle_portrait(side, 1, 1), 1, "an original unit, side {side}");
    }
}

impl Rig {
    /// `JSL entry` with the 8-bit accumulator `a` and the record offset 0, run until `stop`.
    fn run_to(&mut self, entry: u32, stop: u32, a: u16) {
        self.write(CALL, &[0x22, entry as u8, (entry >> 8) as u8, (entry >> 16) as u8]);
        let mut registers = self.machine.cpu_registers();
        registers.pbr = (CALL >> 16) as u8;
        registers.pc = (CALL & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.a = a;
        registers.x = 0;
        registers.y = 0;
        registers.p = StatusRegister::from(0x24);
        self.machine.set_cpu_registers(registers);
        self.machine.set_breakpoint(stop);
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        let stopped =
            self.machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
        assert!(matches!(stopped, Stopped::Breakpoint { .. }), "${stop:06X}: {stopped:?}");
        self.machine.clear_breakpoint(stop);
    }

    /// A member in party slot 0 for the portrait routines, with `battle` in the game's context byte `$61`.
    fn pictured(&mut self, unit: u8, character: u8, battle: bool) {
        self.reset();
        let mut record = [0_u8; 0x20];
        record[0] = 0xC0;
        record[1] = unit;
        record[0x1C] = character;
        self.write(PARTY, &record);
        self.write(0x7E_0061, &[u8::from(battle)]);
        self.write(0x7E_15F1, &[0]);
        self.write(0x7E_0D96, &[0, 0]);
    }

    /// The attribute word of a party portrait's tiles (`01:C75B`, kept in `$02`): its palette row.
    fn portrait_row(&mut self, unit: u8, character: u8) -> u16 {
        self.pictured(unit, character, false);
        self.run_to(0x01_C75B, 0x01_C791, 0);
        self.pair(0x7E_0002)
    }

    /// The face whose picture the one-by-one loader (`01:C7CE`: the field menu's, and a battle's command window) loads
    /// for a member, in or out of a battle: `X` is 3 times it.
    fn window_face(&mut self, unit: u8, battle: bool) -> u16 {
        self.pictured(unit, CAST_SLOT, battle);
        self.run_to(0x01_C7CE, 0x01_C9FB, 0);
        self.machine.cpu_registers().x / 3
    }

    /// The face whose picture the field menu (`01:C7CE`) or the battle (`00:8DB2`) loads for a member: `X` is 3 times it.
    fn corner_face(&mut self, unit: u8, battle: bool) -> u16 {
        self.pictured(unit, CAST_SLOT, battle);
        if battle {
            self.run_to(0x00_8DAC, 0x01_C9FB, 0);
        } else {
            self.run_to(0x01_C7CE, 0x01_C9FB, 0);
        }
        self.machine.cpu_registers().x / 3
    }

    /// The pointer of the palette `01:C796` loads for the member of record 0.
    fn member_palette(&mut self, unit: u8) -> u16 {
        self.pictured(unit, CAST_SLOT, true);
        self.run_to(0x01_C796, 0x01_C7AF, 0);
        self.pair(0x7E_0000)
    }
}

/// The party's portraits take their palette row by the character slot (`01:C865`: slot 9, Tsumuri's, is the green row of
/// the Namekians). A face of the pack is drawn in the row it is derived in, and a cast slot with an original face in that
/// face's row. The field menu shows the cast's face, the battle the unit's own, each in its own colours.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_cast_slots_portraits_have_its_faces_colours() {
    const SKIN: u16 = 0x1800;
    const GREEN: u16 = 0x1C00;
    const SHOWN: u8 = 150;
    let rom = rom();
    let derived = palette_pointer(&rom, 0xA356, 28);
    let face = |index: u8| palette_pointer(&rom, 0xA284, usize::from(index));
    let data = |id| {
        format!(
            "
[[data]]
family = \"face\"
id = {id}
file = \"chapters.toml\"
"
        )
    };

    // A cast with an original face that is not green.
    let mut plain = Rig::cast(Some("c1"), "");
    assert_eq!(plain.portrait_row(CAST_UNIT, CAST_SLOT), SKIN, "the cast's face 80");
    assert_eq!(plain.portrait_row(1, 2), GREEN, "Piccolo keeps his row");
    assert_eq!(plain.portrait_row(9, 1), SKIN, "Gohan keeps his row");
    assert_eq!(plain.corner_face(CAST_UNIT, false), u16::from(CAST_FACE), "the menus");
    assert_eq!(plain.corner_face(CAST_UNIT, true), u16::from(CAST_FACE), "a battle, no own face");
    assert_eq!(plain.member_palette(CAST_UNIT), face(CAST_FACE));
    assert_eq!(plain.member_palette(1), face(1));

    // The unit has a face of its own in the pack: the battle shows it, the menus the cast's.
    let mut own = Rig::cast(Some("c1"), &data(CAST_UNIT));
    assert_eq!(own.corner_face(CAST_UNIT, false), u16::from(CAST_FACE));
    assert_eq!(own.corner_face(CAST_UNIT, true), u16::from(CAST_UNIT));
    assert_eq!(own.window_face(CAST_UNIT, true), u16::from(CAST_UNIT), "a battle's command window");
    assert_eq!(own.member_palette(CAST_UNIT), derived);

    // A pack face on a slot of the green row.
    let mut packed = Rig::cast(Some("c1"), &data(SHOWN));
    assert_eq!(packed.portrait_row(SHOWN, 2), SKIN, "a pack face on a green slot");

    // Outside the chapter the slot is Tsumuri's.
    let mut outside = Rig::cast(None, "");
    assert_eq!(outside.portrait_row(ORIGINAL_UNIT, CAST_SLOT), GREEN);
}

/// With `vegeta_obeys`, Vegeta carries out his command. The original's party Vegeta (unit 80) may refuse a turn: with the
/// turn's bit of his record set, `05:ACDE` draws from a table by the frame counter, and the draw `$81` is on the way to
/// "I don't want to!". With the feature the routine leaves the draw out, whatever the frame.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn with_vegeta_obeys_vegeta_is_never_drawn_to_refuse() {
    /// The routine, its two returns, the frame counter, the draw and what comes of it.
    const REFUSAL: u32 = 0x05_ACDE;
    const LEFT: u32 = 0x05_AD38;
    const DRAWN: u32 = 0x05_AD1C;
    const FRAME: u32 = 0x7E_004F;
    const DRAW: u32 = 0x7E_14EB;
    const COMES: u32 = 0x7E_14ED;
    for (extra, obeys) in [("", false), ("\n[[feature]]\nname = \"vegeta_obeys\"\non = 1\n", true)]
    {
        let mut rig = Rig::new(extra);
        rig.reset();
        let mut vegeta = [0_u8; 0x20];
        vegeta[0] = 0xC0;
        vegeta[1] = 80;
        vegeta[0x18] = 0x80;
        vegeta[0x1C] = 7;
        rig.write(PARTY, &vegeta);
        // The frame whose entry of the table is `$81`.
        rig.write(FRAME, &[1]);
        rig.write(DRAW, &[0]);
        rig.write(COMES, &[0]);
        rig.machine.set_breakpoint(DRAWN);
        rig.run_bank_5(REFUSAL, LEFT, 0, 0);
        let (draw, comes) = (rig.byte(DRAW), rig.byte(COMES));
        if obeys {
            assert_eq!((draw, comes), (0, 0), "he obeys");
        } else {
            assert_eq!(draw, 0x81, "the original draws");
            assert_ne!(comes, 0, "and the refusal is on its way");
        }
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_porunga_card_raises_a_cast_slot_up_to_its_own_cap() {
    // The card's own cap is 47 (`$00` at `05:C8D5`): a cast slot has its own, here 60.
    let mut rig = Rig::cast(Some("c1"), "");
    for (level, until) in [(47, 0x05_C8E9), (59, 0x05_C8E9), (60, 0x05_C8F3)] {
        rig.reset();
        let mut record = [0_u8; 0x20];
        record[0] = 0xC0;
        record[1] = CAST_UNIT;
        record[2] = level;
        record[0x1C] = CAST_SLOT;
        rig.write(PARTY, &record);
        rig.write(0x7E_0000, &[47]);
        rig.run_bank_5(0x05_C8D5, until, 0, 0);
        let want = if until == 0x05_C8E9 { level + 1 } else { level };
        assert_eq!(rig.byte(PARTY + 2), want, "from level {level}");
    }
}
