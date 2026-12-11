//! The rules of a pack's attacks and the units that regenerate (`docs/mods/tables.md`) against the real game: the hit step
//! (`05:A435`), the battle message's start (`05:93A9`), the turn of a paralysed fighter (`05:85BB`) and the end of a round
//! (`05:855D`, `05:9768`) are run in the game's own code.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test cell_rules_real_rom -- --ignored --nocapture`.

use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, Joypad, Machine, MemorySaveStore, NullAudio, StatusRegister,
    Stopped, Stops,
};

/// Where the hit step's `RTS` lands in these runs (an address of bank 5 that nothing else runs).
const LANDING: u32 = 0x05_8000;
const BOOT_FRAMES: u64 = 400;

const PARTY: u32 = 0x7E_0B00;
const ENEMIES: u32 = 0x7E_0E00;
const SIDE_A: u32 = 0x7E_1400;
const SIDE_B: u32 = 0x7E_1440;
const ACTIVE_SIDE: u32 = 0x7E_14C2;
const STATUS: u32 = 0x7E_14C7;
const HIT_FLAG: u32 = 0x7E_14CC;
const HIT_CLASS: u32 = 0x7E_14CD;
const DAMAGE: u32 = 0x7E_14CF;
const NAMES: u32 = 0x7E_1640;
const NUMBER: u32 = 0x7E_1610;
const FLAG_01D6: u32 = 0x7E_01D6;
const PROTECTION: u32 = 0x7E_1700;

/// A unit that regenerates, and the move that drains and stuns.
const CELL: u8 = 105;
const TAIL: u8 = 69;
/// The battle messages: "took N damage!", "drained N HP from" and "can't move!".
const TOOK_DAMAGE: u16 = 1;
const DRAINED: u16 = 84;
const CANNOT_MOVE: u16 = 85;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    ssd_rom::normalize(&bytes, None).unwrap().bytes
}

fn tables() -> String {
    format!(
        "[[unit]]
id = {CELL}
name = \"Cell\"
class = 1
level = 60
hp = 1000
bp = 100000
ki = 100
         defence = 30
tie = 7
exp = 10
sprite_like = 4
regenerates = 8
         [[unit.command]]
id = {TAIL}
attr = 16
factor = 4
         [[attack]]
id = {TAIL}
name = \"Tail\"
ki = 0
animation_like = 0
         drain_hp = 50
drain_ki = 30
stun = true
"
    )
}

/// An image of the pack of [`tables`].
fn image(rom: &[u8]) -> Vec<u8> {
    // Each test builds its own image: the folder is the thread's.
    let unique = format!("ssd-cell-{}-{:?}", std::process::id(), std::thread::current().id());
    let dir = std::env::temp_dir().join(unique);
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = format!(
        "[pack]\nid = \"test.cell\"\nname = \"Cell\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\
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
}

/// Cell (side B) at 400 of 1000 HP strikes the party's fighter (side A, 500 HP, 40 KI) with the tail, for `damage`.
/// Returns the message of the hit step.
fn hit(rig: &mut Rig, damage: u32, dodged: bool) -> u16 {
    rig.reset();
    rig.record(SIDE_A, 0, 500, 500, 40, 0);
    rig.record(SIDE_B, CELL, 400, 1000, 10, TAIL);
    // The maximum KI.
    rig.write(SIDE_B + 0x0C, &100_u16.to_le_bytes());
    rig.write(ACTIVE_SIDE, &[1]);
    rig.write(HIT_FLAG, &[u8::from(!dodged)]);
    rig.write(HIT_CLASS, &[2]);
    rig.write(DAMAGE, &damage.to_le_bytes()[..3]);
    rig.run(0x05_A435, 0, 0, true, LANDING)
}

/// HP and KI of the target, then of the user, then the target's paralysis.
fn state(rig: &Rig) -> (u16, u16, u16, u16, u8) {
    let [a, b] = [SIDE_A, SIDE_B];
    (rig.word(a + 3), rig.word(a + 5), rig.word(b + 3), rig.word(b + 5), rig.byte(a + 0x19))
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn the_drain_the_stun_and_the_regeneration_in_the_games_own_battle_code() {
    let rom = rom();
    let mut rig = Rig::new(&rom);

    assert_eq!(hit(&mut rig, 200, false), DRAINED);
    assert_eq!(state(&rig), (300, 10, 500, 40, 0x81));
    // The message's start names the actor first and has the HP gained as its number.
    rig.write(NUMBER, &[0xFF; 8]);
    rig.run(0x05_93A9, 0, DRAINED, false, 0x05_9484);
    assert_eq!((rig.byte(NAMES), rig.byte(NAMES + 2)), (CELL, 0));
    assert_eq!(rig.bytes(NUMBER, 4), [0x81, 0x80, 0x80, 0xFF]);

    let message = hit(&mut rig, 200, true);
    assert_ne!(message, DRAINED);
    assert_eq!(state(&rig), (500, 40, 400, 10, 0), "a dodge");
    // A knock-out gives only the HP the target had, and keeps its own message.
    let message = hit(&mut rig, 900, false);
    assert_ne!(message, DRAINED);
    assert_ne!(message, TOOK_DAMAGE);
    assert_eq!((rig.word(SIDE_A + 3), rig.word(SIDE_B + 3)), (0, 650));

    the_lost_turn(&mut rig);
    the_end_of_a_round(&mut rig);
}

/// The stunned fighter's turn says it cannot move, once; the round's end clears the mark.
fn the_lost_turn(rig: &mut Rig) {
    hit(rig, 200, false);
    rig.write(ACTIVE_SIDE, &[0]);
    let message = rig.run(0x05_85BB, 0, 0, false, 0x05_85CC);
    assert_eq!((message, rig.byte(SIDE_A + 0x19)), (CANNOT_MOVE, 0x80));
    rig.write(PARTY + 0x19, &[0x80]);
    rig.write(ENEMIES + 0x19, &[0x81]);
    rig.run(0x05_9768, 0, 0, false, 0x05_9796);
    assert_eq!(rig.byte(PARTY + 0x19), 0, "free to act in the next round");
    assert_eq!(rig.byte(ENEMIES + 0x19), 0x81, "stunned after its turn: the next one is lost");
    rig.write(SIDE_A + 0x19, &[0]);
    rig.run(0x05_85BB, 0, 0, false, 0x05_85D3);
}

fn the_end_of_a_round(rig: &mut Rig) {
    rig.reset();
    rig.record(ENEMIES, CELL, 100, 1000, 0, 0);
    rig.record(ENEMIES + 0x20, CELL, 990, 1000, 0, 0);
    rig.record(ENEMIES + 0x40, CELL, 0, 1000, 0, 0);
    rig.record(PARTY, 0, 100, 1000, 0, 0);
    // From two instructions before: the last branch to the jump that ends the round.
    rig.write(0x7E_0C35, &[0]);
    rig.run(0x05_850F, 0, 0, false, 0x05_9768);
    let hp = [ENEMIES, ENEMIES + 0x20, ENEMIES + 0x40, PARTY].map(|at| rig.word(at + 3));
    assert_eq!(hp, [180, 1000, 0, 100]);
}

/// Zarbon's first form, which withdraws at 30 HP (`05:A4F5`).
const ZARBON: u8 = 30;
/// The byte of the mod state block that carries a drain's message from the damage to the message (`mods::cell`).
const ANNOUNCE: u32 = ssd_game::mods::state::BLOCK + 0xF1;

/// The party's fighter (side A, 100 of 500 HP) strikes Zarbon's first form (side B, `hp` of 1000) with the tail, for
/// `damage`, on what the blow before left. Returns the message of the hit step.
fn drain_zarbon(rig: &mut Rig, hp: u16, damage: u32, dodged: bool) -> u16 {
    rig.record(SIDE_A, 0, 100, 500, 40, TAIL);
    rig.record(SIDE_B, ZARBON, hp, 1000, 10, 0);
    rig.write(ACTIVE_SIDE, &[0]);
    rig.write(HIT_FLAG, &[u8::from(!dodged)]);
    rig.write(HIT_CLASS, &[2]);
    rig.write(DAMAGE, &damage.to_le_bytes()[..3]);
    rig.run(0x05_A435, 0, 0, true, LANDING)
}

/// A move that drains, used by the party on an enemy that withdraws at a floor of HP: the hit that leaves it at the floor
/// says the drain's message (the target is alive when the message is chosen; the withdrawal follows, as after the original's
/// "took N damage"), and the drain's flag is spent by that message, so the next blow says its own.
#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn a_drain_on_an_enemy_that_withdraws_at_its_floor_says_the_drain_and_leaves_no_flag() {
    let rom = rom();
    let mut rig = Rig::new(&rom);
    rig.reset();
    assert_eq!(drain_zarbon(&mut rig, 100, 80, false), DRAINED);
    assert_eq!(rig.byte(ANNOUNCE), 0, "the flag is spent");
    assert_eq!(rig.word(SIDE_A + 3), 140, "half of the 80 dealt");
    assert_eq!((rig.word(SIDE_B + 3), rig.byte(SIDE_B)), (30, 0), "withdrawn at its floor");
    assert_eq!(rig.word(DAMAGE), 40, "the message's number is the HP gained");

    // The next blow, dodged: its own message, and the flag still clear.
    let message = drain_zarbon(&mut rig, 500, 80, true);
    assert_ne!(message, DRAINED);
    assert_eq!(rig.byte(ANNOUNCE), 0);
    // A blow that knocks it out from above its floor: the knock-out's message, the HP it had.
    let message = drain_zarbon(&mut rig, 100, 300, false);
    assert_ne!(message, DRAINED);
    assert_eq!((rig.word(SIDE_A + 3), rig.byte(ANNOUNCE)), (150, 0), "half of the 100 it had");
    // A blow that leaves it above its floor: the drain's message, and it stays.
    assert_eq!(drain_zarbon(&mut rig, 500, 80, false), DRAINED);
    assert_eq!((rig.word(SIDE_B + 3), rig.byte(SIDE_B), rig.byte(ANNOUNCE)), (420, 0xC0, 0));
}
