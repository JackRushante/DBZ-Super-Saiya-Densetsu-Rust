//! A group's `normal_attacks` (`docs/mods/tables.md`) against the real game: the choice of a fighter's move in the game's own
//! code (`03:8EC8` for an enemy, `03:8E80` for a party member on Auto), turn after turn.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test normal_attacks_real_rom -- --ignored`.

use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, Joypad, Machine, MemorySaveStore, NullAudio, StatusRegister,
    Stopped, Stops,
};
use std::fmt::Write as _;

const CALL: u32 = 0x7F_FE00;
const BACK: u32 = CALL + 4;
const BOOT_FRAMES: u64 = 400;

const PARTY: u32 = 0x7E_0B00;
const ENEMIES: u32 = 0x7E_0E00;
const GROUP: u32 = 0x7E_0EA3;
/// `$0D83`: the command slot chosen.
const SLOT: u32 = 0x7E_0D83;

/// A rank-and-file robot and an ally, each with the plain attack and a special move.
const ROBOT: u8 = 115;
const ALLY: u8 = 105;
/// The robot's random battle, and its story battle.
const G_RANDOM: u8 = 120;
const G_STORY: u8 = 124;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap().bytes
}

fn image(rom: &[u8]) -> Vec<u8> {
    let mut tables = String::new();
    for id in [ROBOT, ALLY] {
        write!(
            tables,
            "[[unit]]\nid = {id}\nname = \"Robot\"\nclass = 1\nlevel = 60\nhp = 100\nbp = 100000\nki = 400\n\
             defence = 30\ntie = 7\nexp = 10\nsprite_like = 4\n\
             [[unit.command]]\nid = 0\nattr = 16\nfactor = 4\n\
             [[unit.command]]\nid = 10\nattr = 14\nfactor = 22\n"
        )
        .unwrap();
    }
    write!(tables, "[[group]]\nid = {G_RANDOM}\nunits = [115, 115]\nnormal_attacks = true\n")
        .unwrap();
    write!(tables, "[[group]]\nid = {G_STORY}\nunits = [115]\n").unwrap();
    let dir = std::env::temp_dir().join(format!("ssd-normal-attacks-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = format!(
        "[pack]\nid = \"test.moves\"\nname = \"Moves\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\
         description = \"A test.\"\n\n[[tables]]\nfile = \"tables.toml\"\n",
        ssd_rom::crc32(rom)
    );
    std::fs::write(dir.join("pack.toml"), manifest).unwrap();
    std::fs::write(dir.join("tables.toml"), tables).unwrap();
    let packs = [ssd_mod::Pack::open(&dir)];
    std::fs::remove_dir_all(&dir).unwrap();
    let packs = packs.map(Result::unwrap);
    ssd_mod::check_set(rom, &packs, ssd_mod::CheckOptions::default())
        .expect("the pack is accepted");
    ssd_mod::build(rom, &packs, None).unwrap().bytes
}

struct Rig {
    machine: Machine,
}

impl Rig {
    fn new(image: Vec<u8>, rom: &[u8]) -> Self {
        let saves = Box::new(MemorySaveStore::default());
        let mut machine =
            Machine::with_image(image, ssd_rom::crc32(rom), saves, DEFAULT_WRAM_SEED).unwrap();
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

    fn byte(&self, address: u32) -> u8 {
        self.machine.wram()[(address - 0x7E_0000) as usize]
    }

    /// A `JSL` to `entry` (M8, X16, Y = 0: the side's first record), staged in the upper work RAM.
    fn call(&mut self, entry: u32) {
        let jsl = [0x22, entry as u8, (entry >> 8) as u8, (entry >> 16) as u8];
        self.write(CALL, &jsl);
        self.run(CALL, BACK);
    }

    /// Runs from `entry` (M8, X16, Y = 0) until the CPU is about to fetch at `stop`.
    fn run(&mut self, entry: u32, stop: u32) {
        let mut registers = self.machine.cpu_registers();
        registers.pbr = (entry >> 16) as u8;
        registers.pc = (entry & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.y = 0;
        registers.p = StatusRegister::from(0x24);
        self.machine.set_cpu_registers(registers);
        self.machine.set_breakpoint(stop);
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        for _ in 0..12 {
            let stopped =
                self.machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
            if matches!(stopped, Stopped::Breakpoint { .. }) {
                self.machine.clear_breakpoint(stop);
                return;
            }
        }
        panic!("${entry:06X} did not reach ${stop:06X}");
    }

    /// The command slots the fighter `unit` of the side at `side` chooses over `turns` turns of a battle of `group`, by
    /// the side's routine `choose`. Its KI pays for any move.
    fn moves(&mut self, group: u8, unit: u8, side: u32, choose: u32, turns: usize) -> Vec<u8> {
        self.write(GROUP, &[group]);
        self.write(side, &[0; 0x20]);
        self.write(side, &[0xC0, unit]);
        self.write(side + 5, &[0xFF, 0x7F]);
        (0..turns)
            .map(|_| {
                self.call(choose);
                self.byte(SLOT)
            })
            .collect()
    }

    fn enemy(&mut self, group: u8, turns: usize) -> Vec<u8> {
        self.moves(group, ROBOT, ENEMIES, 0x03_8EC8, turns)
    }
}

impl Rig {
    /// Whether a robot of a battle of `group` attacks the whole party with its favourite card: the game's own pass over
    /// the enemies' cards (`03:8F5F`), with a card whose symbol is the fighter's class (3).
    fn hits_everyone(&mut self, group: u8) -> bool {
        self.write(GROUP, &[group]);
        self.write(ENEMIES, &[0; 0xA0]);
        self.write(ENEMIES, &[0xC0, ROBOT]);
        self.write(ENEMIES + 0x16, &[3]);
        self.write(ENEMIES + 0x1B, &[3]);
        self.call(0x03_8F5F);
        self.byte(ENEMIES + 0x18) & 0x08 != 0
    }

    /// How many of 100 new cards of a robot of a battle of `group` make its attack hit the whole party: the game's own
    /// draw of an enemy's card (`05:A0C6`, up to its `RTS`).
    fn drawn_cards_that_hit_everyone(&mut self, group: u8) -> usize {
        self.write(GROUP, &[group]);
        self.write(ENEMIES, &[0; 0xA0]);
        self.write(ENEMIES, &[0xC0, ROBOT]);
        self.write(ENEMIES + 0x1B, &[3]);
        (0..100)
            .filter(|_| {
                self.run(0x05_A0C6, 0x05_A135);
                self.byte(ENEMIES + 0x18) & 0x08 != 0
            })
            .count()
    }
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn a_random_battles_enemies_use_the_plain_attack_and_a_story_battles_their_moves() {
    let rom = rom();
    let mut rig = Rig::new(image(&rom), &rom);
    assert_eq!(rig.enemy(G_RANDOM, 6), [0; 6], "the plain attack, every turn");
    assert_eq!(rig.enemy(G_STORY, 6), [0, 1, 0, 1, 0, 1], "the same unit's moves in turn");
    // The favourite card is the original's, for a random battle's enemies too.
    for group in [G_RANDOM, G_STORY] {
        assert!(rig.hits_everyone(group), "group {group}: a favourite card attacks everyone");
        assert!(rig.drawn_cards_that_hit_everyone(group) > 0, "group {group}: so does a new one");
    }
    // A party member on Auto is not the group's enemy: its moves stay.
    assert_eq!(rig.moves(G_RANDOM, ALLY, PARTY, 0x03_8E80, 4), [0, 1, 0, 1]);
}
