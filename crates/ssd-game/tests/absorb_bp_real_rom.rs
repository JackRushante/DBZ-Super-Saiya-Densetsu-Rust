//! The battle power an absorbed ki move gives (`[[unit]]` `absorb_bp_percent`, `docs/mods/tables.md`) against the real game,
//! played: a test chapter whose party has a fighter who absorbs, one whose only move is a ki move and one with blows, and
//! enemies of the same kinds. The gain is read in the fighters' records, move by move, and the party's own battle power
//! after each way out of a battle. (The hit itself, case by case, is in `androids_real_rom`.)
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test absorb_bp_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_game::cheats;
use ssd_game::mods::state;
use ssd_menus::cheats::{Cheats, Multiplier, Setting};
use ssd_menus::mods_state::ModsSidecar;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use std::fmt::Write as _;

const GAME_MODE: u32 = 0x7E_0024;
const SCENE_STATE: u32 = 0x7E_1648;
const SCENE_ID: u32 = 0x7E_01D8;
const FLAGS: u32 = 0x7E_0170;
const PARTY: u32 = 0x7E_0B00;
const PARTY_COUNT: u32 = 0x7E_01BB;
const ENEMIES: u32 = 0x7E_0E00;
const SIDE_A: u32 = 0x7E_1400;
const SIDE_B: u32 = 0x7E_1440;
/// `$14E4`: the battle message under way; the one of an absorbed move.
const MESSAGE: u32 = 0x7E_14E4;
const DRAINED: u16 = 84;
const ROSTER: u32 = 0x7E_2800;
/// The menu screen, the entry its cursor is on; the battle's command window and its Run.
const MENU_SCREEN: u32 = 0x7E_0D5F;
const MENU_CURSOR: u32 = 0x7E_0D62;
const COMMANDS: u8 = 17;
const RUN: u8 = 2;
/// `$14C2`: bit 0 when the enemy acts.
const ACTIVE_SIDE: u32 = 0x7E_14C2;
const GROUP: u32 = 0x7E_0EA3;
/// The result of a battle: `$81` when the party is down, and when it has run.
const RESULT: u32 = 0x7E_15FA;
const RAN: u8 = 0x81;
const WON_FLAG: u8 = 40;
const LOST_FLAG: u8 = 41;
const TO_THE_MAP: u32 = 600;

/// The party, all of the cast: one who absorbs, one whose only move is a ki move, and one with only a blow.
const DRINKER: u8 = 9;
const THROWER: u8 = 10;
const PUNCHER: u8 = 8;
/// The units: the three of the cast, then the enemies: one whose only move is a ki move, one with only a blow, one who
/// absorbs, and one who absorbs and has a next form, with that form.
const DRINKER_UNIT: u8 = 105;
const THROWER_UNIT: u8 = 106;
const PUNCHER_UNIT: u8 = 110;
const CASTER: u8 = 107;
const BRUTE: u8 = 108;
const SPONGE: u8 = 109;
const PUPA: u8 = 111;
const MOTH: u8 = 112;
const PERCENT: u64 = 20;
/// The largest BP of a record alone, and the largest of the wide battle power.
const NARROW: u64 = 0xFF_FFFF;
const WIDE: u64 = (1 << 40) - 1;
/// More than a blow takes.
const ENEMY_HP: u16 = 60_000;
/// The pack's ki move.
const KI_MOVE: u8 = 69;

/// Zarbon's group, and the one of his next form, a battle of its own.
const ZARBON_GROUP: u8 = 56;
const CHANGED_GROUP: u8 = 57;
/// The groups and the scenes: the enemies, then the scene that fights them.
const GROUPS: [(u8, &[u8]); 5] =
    [(120, &[CASTER]), (121, &[CASTER, BRUTE]), (122, &[SPONGE]), (123, &[BRUTE]), (124, &[PUPA])];
const WIN: u8 = 82;
const BOTH: u8 = 83;
const UNTIL: u8 = 84;
const HOLD: u8 = 85;
const INTERLUDE: u8 = 86;
const SPONGES: u8 = 87;
const BLOWS: u8 = 88;
const FREE: u8 = 89;
const ZARBON: u8 = 90;
const END_IT: u8 = 91;
const FORMS: u8 = 92;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

fn unit(id: u8, name: &str, hp: u16, rules: &str, command: u8) -> String {
    format!(
        "[[unit]]\nid = {id}\nname = \"{name}\"\nclass = 1\nlevel = 20\nhp = {hp}\nbp = 250000\nki = 50\n\
         defence = 30\ntie = 7\nexp = 0\nsprite_like = 4\n{rules}\n\
         [[unit.command]]\nid = {command}\nattr = 16\nfactor = 4\n\n"
    )
}

/// What a play has besides the test pack's fights.
#[derive(Clone, Copy, Default)]
struct Setup {
    /// `enemy_scaling`.
    scaled: bool,
    /// The chapter's `wide_bp`.
    wide: bool,
    /// Everyone's BP so near 24 bits that the first absorbed move passes them.
    strong: bool,
}

/// The files of the test pack.
fn files(rom: &[u8], setup: Setup) -> Vec<(String, String)> {
    let mut manifest = format!(
        "[pack]\nid = \"test.absorb\"\nname = \"Absorb\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
         [[tables]]\nfile = \"tables.toml\"\n\n[[chapters]]\nfile = \"chapters.toml\"\n\n",
        ssd_rom::crc32(rom)
    );
    if setup.scaled {
        manifest.push_str("[[feature]]\nname = \"enemy_scaling\"\ndifficulty = \"hard\"\n\n");
    }
    let absorbs = format!("absorbs_ki = true\nabsorb_bp_percent = {PERCENT}\n");
    let endless = "endless_ki = true\n";
    let mut tables = format!(
        "[[attack]]\nid = {KI_MOVE}\nname = \"Beam\"\nki = 1\nanimation_like = 0\n\n{}{}{}{}{}{}{}{}",
        unit(DRINKER_UNIT, "Drinker", 900, &absorbs, 0),
        unit(THROWER_UNIT, "Thrower", 900, endless, KI_MOVE),
        unit(PUNCHER_UNIT, "Puncher", 900, "", 0),
        unit(CASTER, "Caster", ENEMY_HP, endless, KI_MOVE),
        unit(BRUTE, "Brute", ENEMY_HP, "", 0),
        unit(SPONGE, "Sponge", ENEMY_HP, &absorbs, 0),
        unit(PUPA, "Pupa", ENEMY_HP, &format!("{absorbs}next_form = {MOTH}\nform_at = 50\n"), 0),
        unit(MOTH, "Moth", ENEMY_HP, "", 0),
    );
    if setup.strong {
        tables = tables.replace("bp = 250000\n", "bp = 14000000\n");
    }
    for (group, units) in GROUPS {
        write!(tables, "[[group]]\nid = {group}\nunits = {units:?}\n\n").unwrap();
    }
    let story = |before: &str, group: u8| {
        format!(
            "scene fight:\n{before}    battle.lose {group}, $00, won, lost\nwon:\n    setflag {WON_FLAG}\n    end\n\
             lost:\n    setflag {LOST_FLAG}\n    end\n"
        )
    };
    let plain = |command: &str| {
        format!(
            "scene fight:\n    {command}, $00, won\n    end\nwon:\n    setflag {WON_FLAG}\n    end\n"
        )
    };
    let mut files = Vec::new();
    for (scene, script) in [
        (WIN, plain("battle 120")),
        (BOTH, story("", 121)),
        (UNTIL, story("    battle.until 50\n", 120)),
        (HOLD, story("    battle.hold 12\n", 120)),
        (INTERLUDE, story(&format!("    battle.interlude {END_IT}, round, 12, 0\n"), 120)),
        (SPONGES, story("", 122)),
        (BLOWS, story("", 123)),
        (FREE, plain("battle 120")),
        (ZARBON, plain(&format!("battle {ZARBON_GROUP}"))),
        (FORMS, story("", 124)),
        (END_IT, "scene over:\n    battle.end won\n    end\n".to_owned()),
    ] {
        write!(manifest, "[[scene]]\nid = {scene}\nfile = \"{scene}.scene\"\n\n").unwrap();
        files.push((format!("{scene}.scene"), script));
    }
    let mut chapters =
        "[[chapter]]\nid = \"absorb\"\nname = \"Absorb\"\nmap = 5\nleader = [1024, 768]\n\
         follower = [896, 648]\nwide_bp = WIDE\nparty = [{ character = 9, level = 20 }, \
         { character = 10, level = 20 }, { character = 8, level = 20 }]\n\n"
            .replace("WIDE", if setup.wide { "true" } else { "false" });
    let growth = if setup.strong { 70_000 } else { 1_000 };
    for (slot, unit) in [(DRINKER, DRINKER_UNIT), (THROWER, THROWER_UNIT), (PUNCHER, PUNCHER_UNIT)]
    {
        write!(
            chapters,
            "[[chapter.cast]]\nslot = {slot}\nname = \"Slot {slot}\"\nface = 9\nunit = {unit}\ncap = 48\n\
             [chapter.cast.curve]\nhp = {{ a = 500, b = 20, c = 1 }}\nki = {{ a = 40, b = 0, c = 1 }}\n\
             bp = {{ a = 0, b = {growth}, c = 1 }}\nexp = {{ a = -10, b = 10, c = 1 }}\ntie = 7\n\n"
        )
        .unwrap();
    }
    files.extend([
        ("pack.toml".to_owned(), manifest),
        ("tables.toml".to_owned(), tables),
        ("chapters.toml".to_owned(), chapters),
    ]);
    files
}

/// A frame of a play as it was made: the buttons, and the bytes written before it.
type Frame = (Joypad, Vec<(u32, Vec<u8>)>);

/// The test chapter on its map, and the recording of what was done since.
struct Play {
    machine: Machine,
    pokes: Vec<(u32, Vec<u8>)>,
    recording: Vec<Frame>,
}

impl Play {
    fn start(setup: Setup) -> Self {
        let rom = rom();
        let dir = std::env::temp_dir().join(format!(
            "ssd-absorb-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in files(&rom, setup) {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let pack = ssd_mod::Pack::open(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let packs = [pack.unwrap()];
        let options =
            ssd_mod::CheckOptions { chapter: Some("absorb".to_owned()), ..Default::default() };
        ssd_mod::check_set(&rom, &packs, options).expect("accepted");
        let image = ssd_mod::build(&rom, &packs, Some("absorb")).unwrap().bytes;
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let game = Game::from_rom(&rom).unwrap().with_image(&image);
        let start = ssd_mod::chapter::synthesize(&game, &chapters[0], &Source::Fresh).unwrap();
        let bytes = start.save.as_bytes();
        let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
        let checksum = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let mut mod_state = start.sidecar().and_then(|sidecar| {
            ModsSidecar::from_bytes(&sidecar).unwrap().entry_for(0, checksum).cloned()
        });
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), bytes.to_vec());
        let mut machine =
            Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
                .unwrap();
        let mut hooks = HookTable::new();
        ssd_game::mods::install(&mut hooks);
        cheats::install(&mut hooks);
        machine.set_hook_table(Some(hooks));
        let mut play = Self { machine, pokes: Vec::new(), recording: Vec::new() };
        for _ in 0..TO_THE_MAP {
            play.step(Joypad::default());
            // The save is loaded: its mod state goes with it, as the menu driver does (the wide battle power is in it).
            if play.byte(PARTY_COUNT) != 0
                && play.byte(PARTY) >= 0xC0
                && let Some(mod_state) = mod_state.take()
            {
                for event in state::apply_events(&mod_state) {
                    if let HostEvent::Wram { address, bytes } = event {
                        play.write(address, &bytes);
                    }
                }
            }
        }
        assert!(mod_state.is_none(), "the save's mod state is bound");
        assert_eq!(play.byte(GAME_MODE), 0, "the chapter's map");
        play
    }

    fn step(&mut self, pad: Joypad) {
        self.machine.run_frame(pad, &mut NullAudio).unwrap();
        self.recording.push((pad, std::mem::take(&mut self.pokes)));
    }

    /// Plays `recording` from its first frame on this machine, which has made the same first [`TO_THE_MAP`].
    fn replay(&mut self, recording: &[Frame]) {
        for (pad, pokes) in &recording[self.recording.len()..] {
            for (address, bytes) in pokes {
                self.write(*address, bytes);
            }
            self.step(*pad);
        }
    }

    fn write(&mut self, address: u32, bytes: &[u8]) {
        self.machine.write_wram(address, bytes).unwrap();
        self.pokes.push((address, bytes.to_vec()));
    }

    fn byte(&self, address: u32) -> u8 {
        self.machine.wram()[(address - 0x7E_0000) as usize]
    }

    fn word(&self, address: u32) -> u16 {
        u16::from_le_bytes([self.byte(address), self.byte(address + 1)])
    }

    /// The 24 bits at `address`: a BP without its high part.
    fn low(&self, address: u32) -> u64 {
        u64::from(self.word(address)) | u64::from(self.byte(address + 2)) << 16
    }

    /// Whether the mod state block, which holds the high parts of the wide battle power, is live.
    fn wide(&self) -> bool {
        (0..4).all(|k| self.byte(state::MARKER_AT + k) == state::MARKER[k as usize])
    }

    /// The part of the block at `offset`, over the 24 bits at `low`.
    fn whole(&self, low: u32, offset: usize) -> u64 {
        let high = if self.wide() { self.word(state::BLOCK + offset as u32) } else { 0 };
        self.low(low) | u64::from(high) << 24
    }

    /// The BP of a party, enemy or side record.
    fn bp(&self, record: u32) -> u64 {
        self.whole(record + 7, state::record_high(record).expect("a record"))
    }

    fn set_bp(&mut self, record: u32, bp: u64) {
        let bytes = bp.to_le_bytes();
        self.write(record + 7, &bytes[..3]);
        if self.wide() {
            let offset = state::record_high(record).expect("a record");
            self.write(state::BLOCK + offset as u32, &bytes[3..5]);
        }
    }

    /// The BP of `character` in the roster.
    fn roster_bp(&self, character: u8) -> u64 {
        let record = ROSTER + 0x20 * u32::from(character);
        self.whole(record + 7, state::snapshot_high(character).expect("a character"))
    }

    fn flag(&self, flag: u8) -> bool {
        self.byte(FLAGS + u32::from(flag / 8)) & (1 << (flag % 8)) != 0
    }

    fn mode(&self) -> u8 {
        self.byte(GAME_MODE) & 0x7F
    }

    fn in_battle(&self) -> bool {
        matches!(self.mode(), 0x02 | 0x04 | 0x0C)
    }

    /// The record of the party's `character`, standing or fallen, if he is in the party.
    fn member(&self, character: u8) -> Option<u32> {
        (0..9)
            .map(|slot| PARTY + 0x20 * slot)
            .find(|&at| self.byte(at) & 0xC0 != 0 && self.byte(at + 0x1C) == character)
    }

    fn own_bp(&self, character: u8) -> u64 {
        self.bp(self.member(character).expect("in the party"))
    }

    fn enemy(&self, unit: u8) -> Option<u32> {
        (0..5)
            .map(|slot| ENEMIES + 0x20 * slot)
            .find(|&at| self.byte(at) & 0x40 != 0 && self.byte(at + 1) == unit)
    }

    fn set_hp(&mut self, record: u32, hp: u16) {
        self.write(record + 3, &hp.to_le_bytes());
    }

    /// Everyone still standing has full HP, so that the fight goes on.
    fn hold(&mut self) {
        let party = (0..9).map(|slot| PARTY + 0x20 * slot);
        let enemies = (0..5).map(|slot| ENEMIES + 0x20 * slot);
        for record in party.chain(enemies) {
            let maximum = self.word(record + 0x0A);
            if self.byte(record) & 0x40 != 0 && self.word(record + 3) < maximum {
                self.set_hp(record, maximum);
            }
        }
    }

    /// Starts scene `id`, as the game's own triggers start one, and goes on to its battle.
    fn fight(&mut self, id: u8) {
        let mut on_the_map = 0;
        for frame in 0..6_000_u32 {
            if on_the_map == 120 {
                break;
            }
            on_the_map = if self.byte(GAME_MODE) == 0 { on_the_map + 1 } else { 0 };
            self.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        }
        assert_eq!(on_the_map, 120, "on the map");
        for flag in [WON_FLAG, LOST_FLAG] {
            let at = FLAGS + u32::from(flag / 8);
            let byte = self.byte(at) & !(1 << (flag % 8));
            self.write(at, &[byte]);
        }
        self.write(ENEMIES, &[0; 0xA0]);
        self.write(SCENE_ID, &[id]);
        self.write(SCENE_STATE, &[0x80]);
        self.press("the battle", |play| {
            play.in_battle() && (0..5).any(|slot| play.byte(ENEMIES + 0x20 * slot) & 0x40 != 0)
        });
        // The records are built and the battle's picture comes up.
        for _ in 0..60 {
            self.step(Joypad::default());
        }
    }

    /// A pressed now and then, as a player on Auto, until `done`, which is asked before each frame.
    fn press(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        for frame in 0..60_000_u32 {
            if done(self) {
                return;
            }
            self.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        }
        panic!("never {what}: mode {:#04x}, group {}", self.byte(GAME_MODE), self.byte(GROUP));
    }

    /// The fight held until the record `of` gives has gained BP `times` times; the values it had, the first before the
    /// first gain.
    fn gains(&mut self, times: usize, of: impl Fn(&Self) -> u32) -> Vec<u64> {
        let mut seen = vec![self.bp(of(self))];
        self.press("the gains", |play| {
            assert!(play.in_battle(), "the battle ended after {seen:?}");
            play.hold();
            let now = play.bp(of(play));
            if seen.last() != Some(&now) {
                seen.push(now);
            }
            seen.len() > times
        });
        seen
    }

    /// The scene is over: the label it took, back on the map.
    fn over(&mut self, mut each: impl FnMut(&mut Self)) -> bool {
        self.press("the label", |play| {
            if play.in_battle() {
                each(play);
            }
            play.flag(WON_FLAG) || play.flag(LOST_FLAG)
        });
        let won = self.flag(WON_FLAG);
        self.press("the map", |play| play.byte(GAME_MODE) == 0 && play.byte(SCENE_STATE) == 0);
        won
    }
}

/// `bp` after an absorbed move.
fn raised(bp: u64) -> u64 {
    bp + bp * PERCENT / 100
}

/// The BP values of `gains` moves, each `PERCENT` more than the one before.
fn assert_steps(seen: &[u64]) {
    println!("the BP, move by move: {seen:?}");
    for pair in seen.windows(2) {
        assert_eq!(pair[1], raised(pair[0]), "{seen:?}");
    }
}

/// Fights scene `id` until the party's absorber has gained BP: what he had.
fn gained(play: &mut Play, id: u8) -> u64 {
    let own = play.own_bp(DRINKER);
    play.fight(id);
    assert_eq!(play.own_bp(DRINKER), own, "as he came");
    assert_steps(&play.gains(2, |play| play.member(DRINKER).unwrap()));
    assert!(play.own_bp(DRINKER) > own);
    own
}

fn is_himself(play: &Play, own: u64) {
    assert_eq!(play.own_bp(DRINKER), own, "his own BP");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn an_enemy_gains_with_each_ki_move_and_nothing_with_a_blow_and_begins_the_next_battle_as_itself() {
    let mut play = Play::start(Setup::default());
    play.fight(SPONGES);
    let first = play.bp(play.enemy(SPONGE).unwrap());
    // The blows and the ki moves of the other land in turn, each on the record of the side that is hit: the HP that
    // falls is a blow's.
    let (mut seen, mut blows) = (vec![first], 0);
    let mut hp = play.word(play.enemy(SPONGE).unwrap() + 3);
    play.press("two absorbed moves and two blows", |play| {
        if play.byte(SIDE_B + 1) != SPONGE {
            return false;
        }
        let (now, bp) = (play.word(SIDE_B + 3), play.bp(SIDE_B));
        if now < hp {
            blows += 1;
            assert_eq!(Some(&bp), seen.last(), "a blow changes no BP");
        }
        if Some(&bp) != seen.last() {
            assert!(now >= hp, "the move that gives BP takes no HP");
            seen.push(bp);
        }
        hp = now;
        for slot in 0..9 {
            let record = PARTY + 0x20 * slot;
            let maximum = play.word(record + 0x0A);
            if play.byte(record) & 0x40 != 0 && play.word(record + 3) < maximum {
                play.set_hp(record, maximum);
            }
        }
        seen.len() > 2 && blows >= 2
    });
    assert_steps(&seen);
    assert!(play.over(|play| {
        // A blow ends it.
        if let Some(at) = play.enemy(SPONGE)
            && play.word(at + 3) > 1
        {
            play.set_hp(at, 1);
        }
        let puncher = play.member(PUNCHER).unwrap();
        let maximum = play.word(puncher + 0x0A);
        play.set_hp(puncher, maximum);
    }));
    play.fight(SPONGES);
    let next = play.bp(play.enemy(SPONGE).unwrap());
    // The game varies an enemy's BP a little from battle to battle (`01:F719`).
    println!("the next battle: {next}, the first: {first}");
    assert!(next.abs_diff(first) < first / 100, "{first} -> {next}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn blows_give_the_partys_absorber_nothing() {
    let mut play = Play::start(Setup::default());
    play.fight(BLOWS);
    let at = play.member(DRINKER).unwrap();
    let (own, mut hits, mut hp) = (play.bp(at), 0, play.word(at + 3));
    play.press("three blows on him", |play| {
        let now = play.word(at + 3);
        hits += u32::from(now < hp);
        assert_eq!(play.bp(at), own);
        play.hold();
        hp = play.word(at + 3);
        hits == 3
    });
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_partys_absorber_is_himself_after_a_win() {
    let mut play = Play::start(Setup::default());
    let own = gained(&mut play, WIN);
    assert!(play.over(|play| {
        if let Some(at) = play.enemy(CASTER)
            && play.word(at + 3) > 1
        {
            play.set_hp(at, 1);
        }
    }));
    is_himself(&play, own);
    // The next battle begins with it, and keeps it.
    assert_eq!(gained(&mut play, WIN), own);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_partys_absorber_is_himself_after_a_loss() {
    let mut play = Play::start(Setup::default());
    let own = gained(&mut play, BOTH);
    // Blows fell the whole party, him among them. (A ki move cannot fell him.)
    assert!(!play.over(|play| {
        for slot in 0..9 {
            let at = PARTY + 0x20 * slot;
            if play.byte(at) & 0x40 != 0 && play.word(at + 3) > 1 {
                play.set_hp(at, 1);
            }
        }
        if let Some(at) = play.enemy(BRUTE) {
            play.set_hp(at, ENEMY_HP);
        }
    }));
    is_himself(&play, own);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_partys_absorber_is_himself_after_the_party_runs() {
    let mut play = Play::start(Setup::default());
    let own = gained(&mut play, FREE);
    ran(&mut play);
    assert_eq!((play.byte(RESULT), play.flag(WON_FLAG)), (RAN, false), "away, not won");
    is_himself(&play, own);
}

/// The party runs from the battle: Run in the command window, as often as it takes.
fn ran(play: &mut Play) {
    let (mut last, mut chosen) = ((0, 0), 0);
    for frame in 0..60_000_u32 {
        if !play.in_battle() {
            return;
        }
        play.hold();
        let menu = (play.byte(MENU_SCREEN), play.byte(MENU_CURSOR));
        last = menu;
        let tap = frame % 16 < 3;
        if menu == (COMMANDS, RUN) && tap {
            chosen = frame;
        }
        // Down to Run and A; then A through its question and the messages.
        let to_run = menu.0 == COMMANDS && menu.1 != RUN && (chosen == 0 || frame > chosen + 300);
        play.step(Joypad { a: tap && !to_run, down: tap && to_run, ..Joypad::default() });
    }
    panic!("never away: menu {last:?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_partys_absorber_is_himself_after_a_battle_the_story_ends() {
    // An objective reached, a number of rounds held out, and a scene inside the battle.
    for (scene, wins) in [(UNTIL, true), (HOLD, false), (INTERLUDE, true)] {
        let mut play = Play::start(Setup::default());
        let own = play.own_bp(DRINKER);
        play.fight(scene);
        let mut most = own;
        let won = play.over(|play| {
            if let Some(at) = play.member(DRINKER) {
                most = most.max(play.bp(at));
            }
            play.hold();
            // The enemy is under half its HP once he has gained.
            if scene == UNTIL
                && most > own
                && let Some(at) = play.enemy(CASTER)
            {
                play.set_hp(at, ENEMY_HP / 2 - 1);
            }
        });
        println!("scene {scene}: {own}, at most {most}, won {won}");
        assert_eq!(won, wins, "scene {scene}");
        assert!(most > own, "scene {scene}: he gained");
        is_himself(&play, own);
    }
}

/// A fighter who falls while the others go on is sent to the roster when the round is over, with his own BP.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_partys_absorber_goes_to_the_roster_as_himself_when_he_falls() {
    let mut play = Play::start(Setup::default());
    let own = gained(&mut play, BOTH);
    let count = (0..9).filter(|slot| play.byte(PARTY + 0x20 * slot) & 0x40 != 0).count();
    play.press("his fall and the round's end", |play| {
        play.hold();
        if let Some(at) = play.member(DRINKER)
            && play.byte(at) & 0x40 != 0
        {
            play.set_hp(at, 1);
        }
        play.member(DRINKER).is_none()
    });
    assert!(play.in_battle(), "the others fight on");
    assert_eq!((0..9).filter(|slot| play.byte(PARTY + 0x20 * slot) & 0x40 != 0).count(), count - 1);
    let roster = ROSTER + 0x20 * u32::from(DRINKER);
    assert_eq!((play.word(roster + 3), play.roster_bp(DRINKER)), (0, own), "no HP, his own BP");
}

/// The fight with Zarbon, the party's absorber with the BP two absorbed moves give, up to the battle with his next form.
/// (Zarbon's own ki moves are few, so the BP is written.)
fn to_the_next_form(play: &mut Play) {
    play.fight(ZARBON);
    let at = play.member(DRINKER).unwrap();
    play.set_bp(at, raised(raised(play.bp(at))));
    play.press("the next form", |play| {
        play.hold();
        for slot in 0..5 {
            let enemy = ENEMIES + 0x20 * slot;
            if play.byte(GROUP) == ZARBON_GROUP && play.byte(enemy) & 0x40 != 0 {
                play.set_hp(enemy, 1);
            }
        }
        play.byte(GROUP) == CHANGED_GROUP && play.mode() == 0x04
    });
}

/// An enemy of the original pays the EXP of the form it leaves before it goes on in the next: the absorber's gain is gone by
/// then, and he keeps the level and the BP it gives him, as a fighter of the same growth without the key does.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_partys_absorber_keeps_the_level_he_gains_before_an_enemys_next_form() {
    let mut play = Play::start(Setup::default());
    let of = |play: &Play, character: u8| {
        let at = play.member(character).unwrap();
        (play.byte(at + 2), play.bp(at))
    };
    let before = of(&play, DRINKER);
    assert_eq!(of(&play, PUNCHER), before, "they grow alike");
    to_the_next_form(&mut play);
    let after = of(&play, DRINKER);
    println!("level and BP: {before:?} -> {after:?}");
    assert!(after.0 > before.0 && after.1 > before.1, "{before:?} -> {after:?}");
    assert_eq!(after, of(&play, PUNCHER));
}

/// The game keeps the snapshot of the first battle through the next form's, and gives it to those who stand at the end. One
/// who gains there and falls has the same. (One without the key who falls there keeps the BP of the level he came with.)
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_partys_absorber_who_falls_to_a_next_form_has_the_bp_of_those_who_stand_at_its_end() {
    let mut play = Play::start(Setup::default());
    to_the_next_form(&mut play);
    let at = play.member(DRINKER).unwrap();
    let gained = raised(play.bp(at));
    play.set_bp(at, gained);
    let hold = |play: &mut Play| {
        for slot in 0..5 {
            let enemy = ENEMIES + 0x20 * slot;
            if play.byte(enemy) & 0x40 != 0 {
                // More HP than a blow takes, and a BP that lets it hit him.
                play.write(enemy + 0x0A, &ENEMY_HP.to_le_bytes());
                play.set_bp(enemy, gained);
            }
        }
        play.hold();
    };
    play.press("his fall and the round's end", |play| {
        hold(play);
        if let Some(at) = play.member(DRINKER)
            && play.byte(at) & 0x40 != 0
        {
            play.set_hp(at, 1);
        }
        play.member(DRINKER).is_none()
    });
    assert!(play.in_battle(), "the others fight on");
    let fallen = play.roster_bp(DRINKER);
    assert!(play.over(|play| {
        for slot in 0..5 {
            let enemy = ENEMIES + 0x20 * slot;
            if play.byte(enemy) & 0x40 != 0 && play.word(enemy + 3) > 1 {
                play.set_hp(enemy, 1);
            }
        }
    }));
    let stands = play.own_bp(PUNCHER);
    println!("gained {gained}, in the roster {fallen}, one who stood {stands}");
    assert_eq!(fallen, stands);
    assert_eq!(play.roster_bp(DRINKER), fallen, "and it stays");
}

/// Without the wide battle power the gain stops at 24 bits and does not turn it on.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_gain_without_the_wide_battle_power_stops_at_24_bits() {
    let mut play = Play::start(Setup { strong: true, ..Setup::default() });
    let own = play.own_bp(DRINKER);
    play.fight(WIN);
    let seen = play.gains(1, |play| play.member(DRINKER).unwrap());
    println!("the BP, move by move: {seen:?}");
    assert!(raised(own) > NARROW);
    assert_eq!(seen, [own, NARROW]);
    absorbs_again(&mut play);
    assert_eq!((play.own_bp(DRINKER), play.wide()), (NARROW, false));
}

/// One more absorbed move on the party's absorber: the game's message of it comes anew.
fn absorbs_again(play: &mut Play) {
    let mut before = true;
    play.press("one more absorbed move", |play| {
        play.hold();
        let shown = play.word(MESSAGE) == DRAINED && play.byte(SIDE_A + 1) == DRINKER_UNIT;
        let anew = shown && !before;
        before = shown;
        anew
    });
    // The records take the move's result when it is over.
    for _ in 0..240 {
        play.step(Joypad::default());
    }
}

/// With it (a chapter with `wide_bp`) the gain passes 24 bits, stops at 40, and is gone after the battle.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_gain_with_the_wide_battle_power_passes_24_bits_and_stops_at_40() {
    let mut play = Play::start(Setup { strong: true, wide: true, ..Setup::default() });
    assert!(play.wide());
    let own = gained(&mut play, WIN);
    let at = play.member(DRINKER).unwrap();
    assert!(own <= NARROW && play.bp(at) > NARROW, "{own} -> {}", play.bp(at));
    // Both near the ceiling, so that the enemy still hits him.
    let near = WIDE / 10 * 9;
    play.set_bp(at, near);
    let enemy = play.enemy(CASTER).unwrap();
    play.set_bp(enemy, near);
    let seen = play.gains(1, |play| play.member(DRINKER).unwrap());
    println!("near the ceiling: {seen:?}");
    assert_eq!(seen, [near, WIDE]);
    absorbs_again(&mut play);
    assert_eq!(play.own_bp(DRINKER), WIDE);
    assert!(play.over(|play| {
        if let Some(at) = play.enemy(CASTER)
            && play.word(at + 3) > 1
        {
            play.set_hp(at, 1);
        }
    }));
    is_himself(&play, own);
}

/// An enemy of a pack whose gain has passed 24 bits leaves nothing of it to its next form.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_next_form_has_no_part_of_the_gain_before_it() {
    let mut play = Play::start(Setup { strong: true, wide: true, ..Setup::default() });
    play.fight(FORMS);
    let seen = play.gains(2, |play| play.enemy(PUPA).unwrap());
    assert_steps(&seen);
    assert!(seen[2] > NARROW);
    play.press("the next form", |play| {
        if let Some(at) = play.enemy(PUPA)
            && play.word(at + 3) > ENEMY_HP / 2
        {
            play.set_hp(at, ENEMY_HP / 2 + 1);
        }
        play.enemy(MOTH).is_some()
    });
    let at = play.enemy(MOTH).unwrap();
    println!("the next form: {}", play.bp(at));
    assert_eq!(play.bp(at), seen[0], "the BP of its own row, the same as the first form's");
    // And after its next turns, which copy the record to the side's and back.
    let mut turns = 0;
    let mut on = false;
    play.press("three turns with it", |play| {
        play.hold();
        let now = play.byte(SIDE_B + 1) == MOTH && play.byte(ACTIVE_SIDE) & 1 != 0;
        turns += u32::from(now && !on);
        on = now;
        assert_eq!(play.bp(play.enemy(MOTH).unwrap()), seen[0]);
        turns == 3
    });
}

/// The enemy's gain is on the BP that `enemy_scaling` and the enemy power cheat made, which act once, when the battle
/// starts.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn an_enemys_gain_comes_after_the_scaling_and_the_enemy_power_cheat() {
    let begins = |scaled: bool, cheat: bool| {
        let mut play = Play::start(Setup { scaled, ..Setup::default() });
        if cheat {
            let twice = Setting::Power.steps().iter().position(|m| *m == Multiplier::new(2, 1));
            let mut cheats = Cheats::neutral();
            cheats.set_index(Setting::Power, twice.unwrap());
            play.write(cheats::BLOCK, &cheats.to_block());
        }
        play.fight(SPONGES);
        play
    };
    let first = |play: &Play| play.bp(play.enemy(SPONGE).unwrap());
    let (plain, scaled) = (first(&begins(false, false)), first(&begins(true, false)));
    let mut play = begins(true, true);
    let both = first(&play);
    println!("the BP at the start: {plain}, scaled {scaled}, with the cheat {both}");
    assert!(scaled > plain);
    assert_eq!(both, 2 * scaled);
    let seen = play.gains(2, |play| play.enemy(SPONGE).unwrap());
    assert_eq!(seen[0], both);
    assert_steps(&seen);
}

/// The same recording played twice gives the same battle, to the last byte of the work RAM.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_recording_plays_the_same() {
    let mut live = Play::start(Setup::default());
    live.fight(SPONGES);
    let seen = live.gains(2, |play| play.enemy(SPONGE).unwrap());
    assert_steps(&seen);
    for _ in 0..2 {
        let mut again = Play::start(Setup::default());
        again.replay(&live.recording);
        assert_eq!(again.recording.len(), live.recording.len());
        assert_eq!(again.bp(again.enemy(SPONGE).unwrap()), seen[2]);
        assert!(again.machine.wram() == live.machine.wram(), "the work RAM");
        assert!(again.machine.frame().pixels == live.machine.frame().pixels, "the picture");
        assert_eq!(again.machine.total_master_cycles(), live.machine.total_master_cycles());
    }
}
