//! Battle drops and the weighted object (`docs/mods/tables.md`) against the real game: the drop pick `05:B131`, the state that
//! gives a drop (`05:8F4D`), a member's EXP award (`05:8FC6`) and the pick of the next fighter (`05:B20E`), run in the game's own
//! code on a pack with two robots (one drops an object, one does not), a part and a weighted cape.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test drops_real_rom -- --ignored --nocapture`.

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
const ITEM_LIST: u32 = 0x7E_0100;
const ITEM_COUNT: u32 = 0x7E_01B2;
const GROUP: u32 = 0x7E_0EA3;
const DROPS: u32 = 0x7E_14F6;
const AWARD: u32 = 0x7E_14F3;
const SEED_A: u32 = 0x7E_002F;
const SEED_B: u32 = 0x7E_0031;
const NAMES: u32 = 0x7E_1640;

/// The robots: one that always drops the part, one that drops it one time in four, one that drops nothing; and the original
/// Saibaman (unit 4), whose row the pack replaces to give it a drop.
const SURE: u8 = 115;
const RARE: u8 = 116;
const BARE: u8 = 117;
const SAIBAMAN: u8 = 4;
const PART: u8 = 44;
const CAPE: u8 = 45;
/// The character who wears the cape.
const WEARER: u8 = 3;
/// The groups: a lone sure robot, a rare and a bare one, three sure robots, and the Saibaman's original group 3.
const G_SURE: u8 = 120;
const G_MIXED: u8 = 121;
const G_THREE: u8 = 122;
const G_SAIBAMAN: u8 = 3;
/// A lone bare robot whose group always leaves one object of the loot pool.
const G_LOOT: u8 = 123;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap().bytes
}

fn picture() -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 128, 128);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&[255, 0, 0, 255].repeat(128 * 128)).unwrap();
    out
}

fn tables() -> String {
    let mut text = String::new();
    for (id, drop) in [
        (SURE, "drop = 44\n"),
        (RARE, "drop = 44\ndrop_chance = 25\n"),
        (BARE, ""),
        (SAIBAMAN, "drop = 44\n"),
    ] {
        write!(
            text,
            "[[unit]]\nid = {id}\nname = \"Robot\"\nclass = 1\nlevel = 60\nhp = 100\nbp = 100000\nki = 40\n\
             defence = 30\ntie = 7\nexp = 10\nsprite_like = 4\n{drop}\
             [[unit.command]]\nid = 0\nattr = 16\nfactor = 4\n"
        )
        .unwrap();
    }
    for (id, units) in [(G_SURE, "[115]"), (G_MIXED, "[116, 117]"), (G_THREE, "[115, 115, 115]")] {
        write!(text, "[[group]]\nid = {id}\nunits = {units}\n").unwrap();
    }
    write!(text, "[[group]]\nid = {G_LOOT}\nunits = [117]\nloot = 100\n").unwrap();
    for (id, name, attributes, weight) in [
        (PART, "Parts", "0x00", ""),
        (CAPE, "Cape", "0x24", "exp_bonus = 50\nslow = 40\nwearer = 3\n"),
    ] {
        write!(
            text,
            "[[object]]\nid = {id}\nname = \"{name}\"\nattributes = {attributes}\nprice = 9\nhelp = [\"Test.\"]\n\
             portrait = \"object.png\"\neffect_like = 32\n{weight}"
        )
        .unwrap();
    }
    text
}

/// The image of the pack of [`tables`].
fn image(rom: &[u8]) -> Vec<u8> {
    image_with(rom, "")
}

/// [`image`] with `manifest_more` added to the pack's manifest.
fn image_with(rom: &[u8], manifest_more: &str) -> Vec<u8> {
    let dir = std::env::temp_dir().join(format!(
        "ssd-drops-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = format!(
        "[pack]\nid = \"test.drops\"\nname = \"Drops\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\
         description = \"A test.\"\n\n[[tables]]\nfile = \"tables.toml\"\n{manifest_more}",
        ssd_rom::crc32(rom)
    );
    std::fs::write(dir.join("pack.toml"), manifest).unwrap();
    std::fs::write(dir.join("tables.toml"), tables()).unwrap();
    std::fs::write(dir.join("object.png"), picture()).unwrap();
    let packs = [ssd_mod::Pack::open(&dir)];
    std::fs::remove_dir_all(&dir).unwrap();
    let packs = packs.map(Result::unwrap);
    ssd_mod::check_set(rom, &packs, ssd_mod::CheckOptions::default())
        .expect("the pack is accepted");
    ssd_mod::build(rom, &packs, None).unwrap().bytes
}

struct Rig {
    machine: Machine,
    state: Vec<u8>,
}

impl Rig {
    /// A booted machine on `image`, with the hooks of the mods when `hooks`.
    fn new(image: Vec<u8>, rom: &[u8], hooks: bool) -> Self {
        let saves = Box::new(MemorySaveStore::default());
        let mut machine =
            Machine::with_image(image, ssd_rom::crc32(rom), saves, DEFAULT_WRAM_SEED).unwrap();
        if hooks {
            let mut table = HookTable::new();
            ssd_game::mods::install(&mut table);
            machine.set_hook_table(Some(table));
        }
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
        self.write(ITEM_LIST, &[0; 0x30]);
        self.write(ITEM_COUNT, &[0]);
        self.write(DROPS, &[0xFF; 3]);
        self.write(AWARD, &[0; 3]);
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

    /// Runs from `entry` (M8, X16, as the battle's code has it) with `x` and `y` until the CPU is about to fetch at `stop`;
    /// returns Y then.
    fn run(&mut self, entry: u32, x: u16, y: u16, stop: u32) -> u16 {
        let mut registers = self.machine.cpu_registers();
        registers.pbr = (entry >> 16) as u8;
        registers.pc = (entry & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.x = x;
        registers.y = y;
        registers.p = StatusRegister::from(0x24);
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

    /// A `JSL` to `entry`, staged in the upper work RAM.
    fn call(&mut self, entry: u32) -> u16 {
        let jsl = [0x22, entry as u8, (entry >> 8) as u8, (entry >> 16) as u8];
        self.write(CALL, &jsl);
        self.run(CALL, 0, 0, BACK)
    }

    /// The drop pick of a won battle of `group`, with the random bytes `a` and `b`: the three drops.
    fn drops(&mut self, group: u8, a: u8, b: u8) -> [u8; 3] {
        self.reset();
        self.write(GROUP, &[group]);
        self.write(SEED_A, &[a]);
        self.write(SEED_B, &[b]);
        self.call(0x05_B131);
        self.bytes(DROPS, 3).try_into().unwrap()
    }

    /// A party member's record `slot`: in the battle, its character, its EXP and its tie-break byte.
    fn member(&mut self, slot: u32, character: u8, exp: u32, tie: u8) {
        let mut record = [0_u8; 0x20];
        record[0] = 0xC0;
        record[1] = character;
        record[0x0E] = tie;
        record[0x0F..0x12].copy_from_slice(&exp.to_le_bytes()[..3]);
        record[0x14] = 5;
        record[0x15] = 5;
        record[0x18] = 0x80;
        record[0x1C] = character;
        self.write(PARTY + 0x20 * slot, &record);
    }

    fn exp(&self, slot: u32) -> u32 {
        let b = self.bytes(PARTY + 0x20 * slot + 0x0F, 3);
        u32::from_le_bytes([b[0], b[1], b[2], 0])
    }

    /// The item list holding `ids`, in order.
    fn items(&mut self, ids: &[u8]) {
        let list: Vec<u8> = ids.iter().flat_map(|&id| [id, 0x24]).collect();
        self.write(ITEM_LIST, &list);
        self.write(ITEM_COUNT, &[ids.len() as u8]);
    }

    /// The EXP of member `slot` after the award `award` is added at `05:8FC6`.
    fn paid(&mut self, slot: u32, award: u32) -> u32 {
        self.write(AWARD, &award.to_le_bytes()[..3]);
        self.write(0x7E_14F9, &(0x20 * slot as u16).to_le_bytes());
        self.call(0x05_8FAA);
        self.exp(slot)
    }

    /// The party record `05:B20E` picks to act next, as its offset.
    fn next(&mut self) -> u16 {
        self.call(0x05_B20E)
    }
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn a_units_drop_goes_into_the_games_own_drop_list() {
    let rom = rom();
    let mut rig = Rig::new(image(&rom), &rom, true);
    // A sure drop: the part, once, in the first place; the others stay empty.
    for (a, b) in [(0, 0), (17, 200), (255, 255), (90, 3)] {
        assert_eq!(rig.drops(G_SURE, a, b), [PART, 0xFF, 0xFF], "seeds {a},{b}");
        assert_eq!(
            rig.drops(G_THREE, a, b),
            [PART, PART, PART],
            "three sure robots, the three places"
        );
        // The unit without a drop adds none; the rare one is the pack's, its chance below.
        assert_eq!(rig.drops(G_MIXED, a, b)[1..], [0xFF, 0xFF], "one robot drops at most one part");
    }
    // A chance: one time in four, over the 256 values of a random byte, as the 25 percent says (the byte is part of a roll
    // that is the place's, so a draw is the same for the same seeds).
    let dropped = (0..=255_u8).filter(|&a| rig.drops(G_MIXED, a, 91).contains(&PART)).count();
    assert!((50..=78).contains(&dropped), "a quarter of 256 draws: {dropped}");
    assert_eq!(
        rig.drops(G_MIXED, 40, 91),
        rig.drops(G_MIXED, 40, 91),
        "the same seeds, the same drops"
    );
    // An original group of a replaced original unit goes through the table's pick, then adds the unit's drop.
    let plain = {
        let mut rig = Rig::new(ssd_rom_image(&rom), &rom, true);
        rig.drops(G_SAIBAMAN, 5, 5)
    };
    assert!(plain.iter().all(|&d| d != PART), "the original's table never drops the part");
    assert!(rig.drops(G_SAIBAMAN, 5, 5).contains(&PART), "the replaced Saibaman drops it");
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn a_groups_loot_is_an_object_of_the_pool_never_a_story_one() {
    let rom = rom();
    let mut rig = Rig::new(image(&rom), &rom, true);
    let mut seen = std::collections::BTreeSet::new();
    for a in 0..=255_u8 {
        let [first, second, third] = rig.drops(G_LOOT, a, a.wrapping_mul(7));
        assert_eq!((second, third), (0xFF, 0xFF), "one object a battle");
        // The pack's part is loot; its cape has the story bit (0x24) and never drops.
        let original = first < 40 && ssd_mod::loot::in_pool(first, None);
        assert!(first == PART || original, "object {first}");
        seen.insert(first);
    }
    assert!(seen.len() > 15, "the pool's objects come up: {seen:?}");
    // A gravity trial leaves no loot, as it pays no money: it can be repeated at will. The trial's bytes: `SSDg` and the
    // phase of its fight.
    rig.reset();
    rig.write(0x7F_FBC0, &[b'S', b'S', b'D', b'g', 2]);
    rig.write(GROUP, &[G_LOOT]);
    rig.call(0x05_B131);
    assert_eq!(rig.bytes(DROPS, 3), [0xFF; 3]);
}

/// The image of the original game, which no pack touches.
fn ssd_rom_image(rom: &[u8]) -> Vec<u8> {
    ssd_mod::build(rom, &[], None).unwrap().bytes
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn the_game_gives_a_drop_with_its_message_and_refuses_it_when_the_list_is_full() {
    let rom = rom();
    let mut rig = Rig::new(image(&rom), &rom, true);
    rig.drops(G_SURE, 0, 0);
    // The state that gives the drop (`05:8F4D`), up to the add `1D:8AA2` it calls after the message's start `05:93A9`.
    rig.items(&[0, 1]);
    rig.run(0x05_8F4D, 0, 0, 0x05_8F88);
    assert_eq!(rig.byte(NAMES), PART, "the message names the part");
    assert_eq!(rig.byte(NAMES + 1), 0x40, "an object");
    assert_eq!(rig.bytes(DROPS, 3), [0xFF; 3], "the drop is taken off the list");
    assert_eq!(rig.byte(ITEM_COUNT), 3, "the part is added");
    assert_eq!(rig.bytes(ITEM_LIST + 4, 1), [PART]);
    // A full list (24) gives nothing and the drop stays unclaimed, as for the original's drops.
    rig.drops(G_SURE, 0, 0);
    rig.write(ITEM_COUNT, &[24]);
    rig.run(0x05_8F4D, 0, 0, 0x05_8F64);
    assert_eq!(rig.byte(ITEM_COUNT), 24);
}

/// The state of a won battle that starts the "XP gained" message (`05:8F10`), for the group `group`, with enemies of level
/// `enemy` and class 3 in the group's slots and one party fighter of level `party`; `random` marks the battle as a random
/// encounter. Returns the zeni it paid, from `before`.
fn paid_zeni(rig: &mut Rig, group: u8, enemy: u8, party: u8, random: bool, before: u16) -> u16 {
    const ZENI: u32 = 0x7E_01B4;
    rig.reset();
    rig.write(GROUP, &[group]);
    rig.write(ZENI, &before.to_le_bytes());
    // The cheats' block is neutral without its marker; the kind-of-battle bytes are the scaling's (`SSDe`, pending, kind).
    rig.write(0x7F_FF0C, &[0; 4]);
    rig.write(0x7F_FB50, &[b'S', b'S', b'D', b'e', 0, u8::from(random)]);
    rig.member(0, 0, 0, 5);
    rig.write(PARTY + 2, &[party]);
    for slot in 0..5 {
        let mut record = [0_u8; 0x20];
        record[0x02] = enemy;
        record[0x1B] = 3;
        rig.write(ENEMIES + 0x20 * slot, &record);
    }
    rig.call(0x05_8F10);
    let after = rig.bytes(ZENI, 2);
    u16::from_le_bytes([after[0], after[1]]) - before
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn a_won_battle_pays_by_its_enemy_team_and_says_so() {
    let rom = rom();
    let mut rig =
        Rig::new(image_with(&rom, "\n[[feature]]\nname = \"battle_money\"\non = 1\n"), &rom, true);
    // The chapters' numbers: enemies three levels under the party in a random battle, three over it in any other.
    assert_eq!(paid_zeni(&mut rig, G_SURE, 57, 60, true, 0), 25, "one enemy");
    assert_eq!(paid_zeni(&mut rig, G_THREE, 57, 60, true, 0), 67, "three");
    assert_eq!(paid_zeni(&mut rig, G_SURE, 63, 60, false, 100), 93, "a story battle");
    assert_eq!(paid_zeni(&mut rig, G_THREE, 63, 60, false, 990), 9, "the money stops at 999");
    // The message "N XP gained!" gets a second line with the money, from the game's own string reader (`01:CF3A`).
    paid_zeni(&mut rig, G_SURE, 57, 60, true, 0);
    assert_eq!(
        rig.bytes(0x7E_1620, 3),
        [0x82, 0x85, 0xFF],
        "the digits of 25 in the second number slot"
    );
    rig.write(0x7E_0733, &[1]);
    rig.write(0x7E_0723, &[0x61, 0]);
    rig.write(0x7E_071D, &[0]);
    rig.write(0x7E_071E, &[0]);
    rig.write(0x7E_0721, &[0x10, 0x06]);
    rig.write(0x7E_0731, &[0, 0]);
    rig.call(0x01_CF3A);
    assert_eq!(
        rig.bytes(0x7E_0000, 3),
        [0x84, 0xF7, 0x7F],
        "the engine reads the copy with the money"
    );
    let copy = rig.bytes(0x7F_F784, 40);
    let zeni = ssd_mod::tables::plain_tiles("Zeni!").unwrap();
    assert!(copy.windows(zeni.len()).any(|w| w == zeni), "{copy:02X?}");
    // Without the feature the battle pays nothing.
    let mut plain = Rig::new(image(&rom), &rom, true);
    assert_eq!(paid_zeni(&mut plain, G_SURE, 57, 60, true, 100), 0);
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn a_carried_cape_gives_its_wearer_more_exp_and_slows_the_turn() {
    let rom = rom();
    let mut rig = Rig::new(image(&rom), &rom, true);
    rig.reset();
    rig.member(0, WEARER, 1000, 6);
    rig.member(1, 0, 1000, 5);
    // No cape in the list: the award as the game adds it.
    rig.items(&[0]);
    assert_eq!(rig.paid(0, 400), 1400);
    rig.reset();
    rig.member(0, WEARER, 1000, 6);
    rig.member(1, 0, 1000, 5);
    rig.items(&[0, CAPE]);
    assert_eq!(rig.paid(0, 400), 1600, "the wearer: 50 percent of 400 more");
    assert_eq!(rig.paid(1, 400), 1400, "another member: the award as it is");
    // The turn: equal cards, the wearer's tie-break 6 against 5 wins; the cape lowers it to 3.
    rig.reset();
    rig.member(0, WEARER, 0, 6);
    rig.member(1, 0, 0, 5);
    assert_eq!(rig.next(), 0, "no cape: the higher tie-break");
    rig.items(&[CAPE]);
    assert_eq!(rig.next(), 0x20, "the cape: the other member goes first");
    // The same run on the original image: the pick and the award are the game's.
    let mut plain = Rig::new(ssd_rom_image(&rom), &rom, true);
    plain.reset();
    plain.member(0, WEARER, 1000, 6);
    plain.member(1, 0, 1000, 5);
    plain.items(&[0, CAPE]);
    assert_eq!(plain.next(), 0, "without the pack the id means nothing");
    assert_eq!(plain.paid(0, 400), 1400);
}
