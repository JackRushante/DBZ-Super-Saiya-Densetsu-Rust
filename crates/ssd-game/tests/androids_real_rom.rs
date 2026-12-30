//! The androids' battle rules (`absorbs_ki`, `absorb_bp_percent`, `endless_ki`, `docs/mods/tables.md`) against the real
//! game: the hit step (`05:A435`), the battle message's start (`05:93A9`), the KI payment of a move (`05:9CB9`) and the
//! choice of a move by what the fighter's KI pays (`03:8E7B` for the party, `03:8EC8` for an enemy) are run in the game's
//! own code, on a pack with one android, one unit like it without the rules and one that gains BP.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test androids_real_rom -- --ignored --nocapture`.

use ssd_game::cheats::BLOCK;
use ssd_game::mods::state;
use ssd_menus::cheats::{BLOCK_LEN, MARKER, MARKER_BYTES, SMART_AUTO};
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, Joypad, Machine, MemorySaveStore, NullAudio, StatusRegister,
    Stopped, Stops,
};
use std::fmt::Write as _;

const CALL: u32 = 0x7F_FE00;
const BACK: u32 = CALL + 4;
/// Where the hit step's `RTS` lands in these runs (an address of bank 5 that nothing else runs).
const LANDING: u32 = 0x05_8000;
const BOOT_FRAMES: u64 = 400;

const PARTY: u32 = 0x7E_0B00;
const ENEMIES: u32 = 0x7E_0E00;
const SIDE_A: u32 = 0x7E_1400;
const SIDE_B: u32 = 0x7E_1440;
const ACTIVE_SIDE: u32 = 0x7E_14C2;
const PARTY_OFFSET: u32 = 0x7E_14C3;
const ENEMY_OFFSET: u32 = 0x7E_14C5;
const STATUS: u32 = 0x7E_14C7;
const HIT_FLAG: u32 = 0x7E_14CC;
const HIT_CLASS: u32 = 0x7E_14CD;
const DAMAGE: u32 = 0x7E_14CF;
const MESSAGE: u32 = 0x7E_14E4;
const NAMES: u32 = 0x7E_1640;
const NUMBER: u32 = 0x7E_1610;
const FLAG_01D6: u32 = 0x7E_01D6;
const PROTECTION: u32 = 0x7E_1700;
const MOVE_SLOT: u32 = 0x7E_0D83;

/// The unit with both rules, and the same unit without them.
const ANDROID: u8 = 105;
const PLAIN: u8 = 106;
/// A unit that gains BP with each ki move it absorbs, and the percent.
const DRINKER: u8 = 107;
const PERCENT: u64 = 20;
/// The largest BP of a record alone, and with its high part in the mod state block.
const NARROW: u64 = 0xFF_FFFF;
const WIDE: u64 = (1 << 40) - 1;
/// The commands of the tests: the plain blow, an energy move (KI 8), the Kaioken (KI 10), and a pack's own ki attack.
const BLOW: u8 = 0;
const KI_MOVE: u8 = 5;
const KAIOKEN: u8 = 0x33;
const PACK_KI_MOVE: u8 = 69;
const PACK_BLOW: u8 = 70;
/// The battle messages: "took N damage!" and "drained N HP from".
const TOOK_DAMAGE: u16 = 1;
const DRAINED: u16 = 84;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    ssd_rom::normalize(&bytes, None).unwrap().bytes
}

fn tables() -> String {
    let mut text = String::new();
    let drinker = format!("absorbs_ki = true\nabsorb_bp_percent = {PERCENT}\n");
    for (id, rules) in [
        (ANDROID, "absorbs_ki = true\nendless_ki = true\n"),
        (PLAIN, ""),
        (DRINKER, drinker.as_str()),
    ] {
        write!(
            text,
            "[[unit]]\nid = {id}\nname = \"Android\"\nclass = 1\nlevel = 60\nhp = 1000\nbp = 100000\nki = 40\n\
             defence = 30\ntie = 7\nexp = 10\nsprite_like = 4\n{rules}\
             [[unit.command]]\nid = {BLOW}\nattr = 16\nfactor = 4\n\
             [[unit.command]]\nid = {KI_MOVE}\nattr = 16\nfactor = 12\n"
        )
        .unwrap();
    }
    for (id, ki) in [(PACK_KI_MOVE, 12), (PACK_BLOW, 0)] {
        write!(text, "[[attack]]\nid = {id}\nname = \"Move\"\nki = {ki}\nanimation_like = 0\n")
            .unwrap();
    }
    text
}

/// An image of the pack of [`tables`].
fn image(rom: &[u8]) -> Vec<u8> {
    // Each test builds its own image: the folder is the thread's.
    let unique = format!("ssd-androids-{}-{:?}", std::process::id(), std::thread::current().id());
    let dir = std::env::temp_dir().join(unique);
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = format!(
        "[pack]\nid = \"test.androids\"\nname = \"Androids\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\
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

struct Rig {
    machine: Machine,
    state: Vec<u8>,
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
        let state = machine.save_state();
        Self { machine, state }
    }

    fn reset(&mut self) {
        self.machine.load_state(&self.state).unwrap();
        self.write(PARTY, &[0; 0x120]);
        self.write(ENEMIES, &[0; 0xA0]);
        self.write(SIDE_A, &[0; 0x80]);
        for byte in [ACTIVE_SIDE, STATUS, PROTECTION] {
            self.write(byte, &[0]);
        }
        self.write(PARTY_OFFSET, &[0, 0]);
        self.write(ENEMY_OFFSET, &[0, 0]);
        // The gravity trial's flag: the hit step then skips the change of a fighter's drawn form (`05:A52E`).
        self.write(FLAG_01D6, &[0x80]);
    }

    fn write(&mut self, address: u32, bytes: &[u8]) {
        self.machine.write_wram(address, bytes).unwrap();
    }

    fn bytes(&self, address: u32, len: usize) -> Vec<u8> {
        let at = (address - 0x7E_0000) as usize;
        self.machine.wram()[at..at + len].to_vec()
    }

    fn byte(&self, address: u32) -> u8 {
        self.bytes(address, 1)[0]
    }

    fn word(&self, address: u32) -> u16 {
        let b = self.bytes(address, 2);
        u16::from_le_bytes([b[0], b[1]])
    }

    fn triple(&self, address: u32) -> u32 {
        u32::from(self.word(address)) | u32::from(self.byte(address + 2)) << 16
    }

    /// A fighter's record at `at`: the unit, HP and maximum HP, KI and the command chosen.
    fn record(&mut self, at: u32, unit: u8, hp: u16, maximum: u16, ki: u16, command: u8) {
        let mut record = [0_u8; 0x20];
        record[0] = 0xC0;
        record[1] = unit;
        record[3..5].copy_from_slice(&hp.to_le_bytes());
        record[5..7].copy_from_slice(&ki.to_le_bytes());
        record[0x0A..0x0C].copy_from_slice(&maximum.to_le_bytes());
        record[0x12] = command;
        self.write(at, &record);
    }

    /// Runs from `entry` (M8, X16, as the battle's code has it) with `a` and `y` until the CPU is about to fetch at
    /// `stop`; `ret` is the length of the return address pushed for it (2 for an `RTS`, which lands at [`LANDING`]).
    fn run(&mut self, entry: u32, a: u8, y: u16, rts: bool, stop: u32) -> u16 {
        let mut registers = self.machine.cpu_registers();
        registers.pbr = (entry >> 16) as u8;
        registers.pc = (entry & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.a = u16::from(a);
        registers.y = y;
        registers.p = StatusRegister::from(0x24);
        if rts {
            registers.s = registers.s.wrapping_sub(2);
            let at = 0x7E_0000 + u32::from(registers.s) + 1;
            let landing = ((LANDING & 0xFFFF) as u16).wrapping_sub(1);
            self.write(at, &landing.to_le_bytes());
        }
        self.machine.set_cpu_registers(registers);
        for stale in self.machine.breakpoints().clone() {
            self.machine.clear_breakpoint(stale);
        }
        self.machine.set_breakpoint(stop);
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        for _ in 0..12 {
            let stopped =
                self.machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
            if matches!(stopped, Stopped::Breakpoint { .. }) {
                return self.machine.cpu_registers().y;
            }
        }
        panic!("${entry:06X} did not reach ${stop:06X}");
    }

    /// Whether the mod state block, which holds the BP's high parts, is live.
    fn wide(&self) -> bool {
        self.bytes(state::MARKER_AT, 4) == state::MARKER
    }

    /// The hit step on a fighter of unit `target` at `hp` of 1000 with the BP `bp`, the `enemy` or the party's, by the other
    /// side's `command` for 300 damage; with the mod state block live when `block` is. Returns the
    /// message, the HP and the BP after it.
    #[allow(clippy::too_many_arguments)]
    fn absorb(
        &mut self,
        target: u8,
        enemy: bool,
        hp: u16,
        command: u8,
        block: bool,
        bp: u64,
        set: &[(u32, u8)],
    ) -> (u16, u16, u64) {
        self.reset();
        let (hit, by) = if enemy { (SIDE_B, SIDE_A) } else { (SIDE_A, SIDE_B) };
        self.record(by, 0, 500, 500, 100, command);
        self.record(hit, target, hp, 1000, 40, BLOW);
        let high = state::BLOCK + state::SIDE_HIGH as u32 + 2 * u32::from(enemy);
        let bytes = bp.to_le_bytes();
        self.write(hit + 7, &bytes[..3]);
        self.write(state::MARKER_AT, &[0; 4]);
        if block {
            self.write(state::BLOCK, &[0; 0x38]);
            self.write(state::MARKER_AT, &state::MARKER);
            self.write(high, &bytes[3..5]);
        }
        self.write(ACTIVE_SIDE, &[u8::from(!enemy)]);
        self.write(HIT_FLAG, &[1]);
        self.write(HIT_CLASS, &[2]);
        self.write(DAMAGE, &300_u32.to_le_bytes()[..3]);
        for &(address, value) in set {
            self.write(address, &[value]);
        }
        let message = self.run(0x05_A435, 0, 0, true, LANDING);
        let part = if self.wide() { u64::from(self.word(high)) } else { 0 };
        (message, self.word(hit + 3), u64::from(self.triple(hit + 7)) | part << 24)
    }

    /// A `JSL` to `entry`, staged in the upper work RAM.
    fn call(&mut self, entry: u32, a: u8, y: u16) {
        let jsl = [0x22, entry as u8, (entry >> 8) as u8, (entry >> 16) as u8];
        self.write(CALL, &jsl);
        self.run(CALL, a, y, false, BACK);
    }

    /// The hit step on a fight of a party member (side A) against `target` (side B) at `hp` of `maximum`, with the
    /// party member's command `command`. Returns the message the step gives, the target's HP and the damage word.
    fn hit(
        &mut self,
        target: u8,
        hp: u16,
        maximum: u16,
        command: u8,
        damage: u32,
        set: &[(u32, u8)],
    ) -> (u16, u16, u32) {
        self.reset();
        self.record(SIDE_A, 0, 500, 500, 100, command);
        self.record(SIDE_B, target, hp, maximum, 40, BLOW);
        self.write(HIT_FLAG, &[1]);
        self.write(HIT_CLASS, &[2]);
        self.write(DAMAGE, &damage.to_le_bytes()[..3]);
        for &(address, value) in set {
            self.write(address, &[value]);
        }
        let message = self.run(0x05_A435, 0, 0, true, LANDING);
        (message, self.word(SIDE_B + 3), self.triple(DAMAGE))
    }
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn the_androids_rules_in_the_games_own_battle_code() {
    let rom = rom();
    let mut rig = Rig::new(&rom);
    absorbed_hits(&mut rig);
    hits_that_still_hurt(&mut rig);
    the_message(&mut rig);
    the_ki_payment(&mut rig);
    the_choice_of_a_move(&mut rig);
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn an_absorbed_ki_move_raises_the_bp_up_to_what_the_record_holds() {
    let rom = rom();
    let mut rig = Rig::new(&rom);
    let start = 1003_u64;
    // On either side, at any HP: at 600 of 1000 HP and at full HP, where the HP gained is 0.
    for enemy in [true, false] {
        for (hp, gained) in [(600, 300), (1000, 0)] {
            let got = rig.absorb(DRINKER, enemy, hp, KI_MOVE, true, start, &[]);
            assert_eq!(got, (DRAINED, hp + gained, 1203), "enemy {enemy}, HP {hp}: 1003 + 200.6");
        }
        let got = rig.absorb(DRINKER, enemy, 1000, PACK_KI_MOVE, true, 1203, &[]);
        assert_eq!(got.2, 1443, "of the BP it has now: 1203 + 240.6");
        // No gain: a blow, a pack's attack without a KI cost, the Kaioken, a dodge, and a side the story protects.
        for command in [BLOW, PACK_BLOW, KAIOKEN] {
            let got = rig.absorb(DRINKER, enemy, 1000, command, true, start, &[]);
            assert_eq!(got, (TOOK_DAMAGE, 700, start), "enemy {enemy}, move {command}");
        }
        let side = if enemy { 2 } else { 1 };
        for set in [(HIT_FLAG, 0), (PROTECTION, side)] {
            let got = rig.absorb(DRINKER, enemy, 500, KI_MOVE, true, start, &[set]);
            assert_eq!((got.1, got.2), (500, start), "enemy {enemy}, {set:06X?}");
        }
        // A counter-attack is a blow (bit 1 of the active side).
        let active = u8::from(!enemy) | 2;
        let got = rig.absorb(DRINKER, enemy, 1000, KI_MOVE, true, start, &[(ACTIVE_SIDE, active)]);
        assert_eq!(got, (TOOK_DAMAGE, 700, start), "enemy {enemy}, a counter-attack");
        // A unit that absorbs without the key keeps its BP.
        let got = rig.absorb(ANDROID, enemy, 1000, KI_MOVE, true, start, &[]);
        assert_eq!(got, (DRAINED, 1000, start), "enemy {enemy}, no percent");
    }
    // Without the wide BP the gain stops at the record's 24 bits and does not turn the block on; with it, at 40.
    for (block, bp, after) in [
        (false, 13_000_000, 15_600_000),
        (false, 14_000_000, NARROW),
        (false, NARROW, NARROW),
        (true, 13_981_013, NARROW),
        (true, 14_000_000, 16_800_000),
        (true, 50_000_000, 60_000_000),
        (true, WIDE - 5, WIDE),
        (true, WIDE, WIDE),
    ] {
        for enemy in [true, false] {
            let got = rig.absorb(DRINKER, enemy, 500, KI_MOVE, block, bp, &[]);
            assert_eq!(got.2, after, "{bp}, enemy {enemy}, the block {block}");
            assert_eq!(rig.wide(), block, "the block as it was");
        }
    }
}

fn absorbed_hits(rig: &mut Rig) {
    // (HP, maximum, damage, HP after, HP gained)
    for (hp, maximum, damage, after, gained) in [
        (1000, 1000, 300, 1000, 0),
        (990, 1000, 500, 1000, 10),
        (100, 1000, 300, 400, 300),
        (1, 65535, 0xFF_FFFF, 65535, 65534),
        (65535, 65535, 0xFF_FFFF, 65535, 0),
        (60_000, 65535, 70_000, 65535, 5535),
        // A damage whose low word alone would be 5: the whole 24 bits count.
        (10, 60_000, 0x01_0005, 60_000, 59_990),
    ] {
        for command in [KI_MOVE, PACK_KI_MOVE] {
            let got = rig.hit(ANDROID, hp, maximum, command, damage, &[]);
            assert_eq!(got, (DRAINED, after, gained), "{hp}/{maximum}, {damage}, move {command}");
        }
    }
}

fn hits_that_still_hurt(rig: &mut Rig) {
    // The plain blow, a pack's attack without a KI cost and the Kaioken's blow hurt an android.
    for command in [BLOW, PACK_BLOW, KAIOKEN] {
        let got = rig.hit(ANDROID, 1000, 1000, command, 300, &[]);
        assert_eq!(got, (TOOK_DAMAGE, 700, 300), "move {command} on the android");
    }
    // A counter-attack is a blow, whatever move its fighter has chosen. The enemy acts and the party's android strikes
    // back: bit 1 of the active side.
    let got = rig.hit(ANDROID, 1000, 1000, KI_MOVE, 300, &[(ACTIVE_SIDE, 2)]);
    assert_eq!(got, (TOOK_DAMAGE, 700, 300), "a counter-attack");
    // A ki attack on a unit without the rule is the original's.
    let got = rig.hit(PLAIN, 1000, 1000, KI_MOVE, 300, &[]);
    assert_eq!(got, (TOOK_DAMAGE, 700, 300), "no rule");
    // A dodge, and a target the story protects (`$1700`), neither lose nor gain HP.
    let got = rig.hit(ANDROID, 500, 1000, KI_MOVE, 300, &[(HIT_FLAG, 0)]);
    assert_eq!((got.1, got.2), (500, 300), "a dodge");
    let got = rig.hit(ANDROID, 500, 1000, KI_MOVE, 300, &[(PROTECTION, 2)]);
    assert_eq!((got.1, got.2), (500, 300), "a protected side");
}

/// The message's start (`05:93A9`, to its jump to the message engine): the android drains the attacker, so its name
/// comes first; any other message keeps the game's order.
fn the_message(rig: &mut Rig) {
    for (target, command, message, drained) in [
        (ANDROID, KI_MOVE, DRAINED, true),
        (ANDROID, KI_MOVE, TOOK_DAMAGE, false),
        (PLAIN, KI_MOVE, DRAINED, false),
        (ANDROID, BLOW, DRAINED, false),
    ] {
        rig.reset();
        rig.record(SIDE_A, 0, 500, 500, 100, command);
        rig.record(SIDE_B, target, 400, 1000, 40, BLOW);
        rig.write(DAMAGE, &5535_u32.to_le_bytes()[..3]);
        rig.write(NUMBER, &[0xFF; 8]);
        rig.run(0x05_93A9, 0, message, false, 0x05_9484);
        assert_eq!(rig.word(MESSAGE), message);
        let names = (rig.byte(NAMES), rig.byte(NAMES + 2));
        let want = if drained { (target, 0) } else { (0, target) };
        assert_eq!(names, want, "unit {target}, move {command}, message {message}");
        if drained {
            // The digits' tiles are `$80` to `$89`, ended by `$FF`.
            assert_eq!(rig.bytes(NUMBER, 5), [0x85, 0x85, 0x83, 0x85, 0xFF]);
        }
    }
}

/// The payment of a move (`05:9CB9` to `05:9D4A`), for an enemy and for a party member.
fn the_ki_payment(rig: &mut Rig) {
    for enemy in [true, false] {
        for (unit, endless) in [(ANDROID, true), (PLAIN, false)] {
            rig.reset();
            let (side, records, active) =
                if enemy { (SIDE_B, ENEMIES, 1) } else { (SIDE_A, PARTY, 0) };
            rig.record(side, unit, 500, 500, 40, KI_MOVE);
            rig.record(records, unit, 500, 500, 40, KI_MOVE);
            rig.write(ACTIVE_SIDE, &[active]);
            for turn in 1..=20_u16 {
                rig.run(0x05_9CB9, 0, 0, false, 0x05_9D4A);
                let want = if endless { 40 } else { 40_u16.saturating_sub(8 * turn) };
                assert_eq!(rig.word(side + 5), want, "unit {unit}, enemy {enemy}, move {turn}");
            }
        }
    }
}

/// The choice of the second move of the list (the ki move, KI 8) by a fighter with `ki`: the slot the game takes.
fn choose(rig: &mut Rig, enemy: bool, unit: u8, ki: u16) -> u8 {
    rig.reset();
    let (records, entry) = if enemy { (ENEMIES, 0x03_8EC8) } else { (PARTY, 0x03_8E7B) };
    rig.record(records, unit, 500, 500, ki, BLOW);
    // The turn counter (`+13`): the second move of a new unit's list.
    rig.write(records + 0x13, &[1]);
    rig.call(0x03_8752, unit, 0);
    rig.call(entry, 0, 0);
    rig.byte(MOVE_SLOT)
}

/// A fighter takes a move only when its KI pays it (`03:8EA5`, `03:8EF2`); endless KI pays any.
fn the_choice_of_a_move(rig: &mut Rig) {
    for enemy in [true, false] {
        let rich = choose(rig, enemy, PLAIN, 100);
        let poor = choose(rig, enemy, PLAIN, 0);
        assert_ne!(rich, poor, "enemy {enemy}: without KI the plain unit takes another move");
        assert_eq!(choose(rig, enemy, ANDROID, 0), rich, "enemy {enemy}: endless KI pays");
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn smart_auto_takes_the_strongest_technique_the_ki_pays() {
    let rom = rom();
    let mut rig = Rig::new(&rom);
    // Goku (unit 0): the list's slots 1, 2 and 5 are his damaging techniques, the last by far the strongest.
    let mut pick = |on: u8, ki: u16, turn: u8| {
        rig.reset();
        rig.write(BLOCK, &[0; BLOCK_LEN]);
        rig.write(BLOCK + MARKER as u32, &MARKER_BYTES);
        rig.write(BLOCK + SMART_AUTO as u32, &[on]);
        rig.record(PARTY, 0, 500, 500, ki, BLOW);
        rig.write(PARTY + 0x13, &[turn]);
        rig.call(0x03_8752, 0, 0);
        rig.call(0x03_8E7B, 0, 0);
        assert_eq!(rig.byte(PARTY + 0x12), rig.byte(MOVE_SLOT), "the record has the slot");
        rig.byte(MOVE_SLOT)
    };
    let off: Vec<u8> = (0..4).map(|turn| pick(0, 999, turn)).collect();
    assert!(off.iter().any(|&slot| slot != off[0]), "off, the original's rotation: {off:?}");
    for turn in 0..4 {
        assert_eq!(pick(1, 999, turn), 5, "on, always the strongest");
    }
    // The techniques cost 2, 4 and 8.
    assert_eq!((pick(1, 8, 0), pick(1, 7, 0), pick(1, 3, 0)), (5, 2, 1));
    assert_eq!(pick(1, 0, 0), 0, "no KI, the plain attack");
}
