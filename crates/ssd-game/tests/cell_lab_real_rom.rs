//! The walk of Gero's lab, the basement and the canyon of "Perfect Cell" (`examples/story-trunks`, chapter `cell`, maps
//! 67, 68, 69, 77, 78, 94 and 95) against the real game, headless: every door both ways, every scene with its fights, the
//! capsules, and the random battles met on the way. A stand-in start scene puts the party on the map, with what the story
//! did before it.
//!
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test cell_lab_real_rom -- --ignored --nocapture`, with
//! `SSD_FRAMES=<dir>` to capture the frames ([`look`]).

mod look;
mod nav;

use ssd_catalogue::Game;
use ssd_game::mods::chapter::chapter_end_events;
use ssd_game::mods::state;
use ssd_menus::mods_state::{ModState, ModsSidecar};
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use std::fmt::Write as _;
use std::path::PathBuf;

const GAME_MODE: usize = 0x24;
const GAME_OVER: u8 = 0x0D;
const BATTLE: u8 = 0x02;
const MAP_ID: u32 = 0x7E_01A0;
const LEADER: u32 = 0x7E_01A2;
const SCENE_STATE: u32 = 0x7E_1648;
const SCENE_ID: u32 = 0x7E_01D8;
const PARTY: u32 = 0x7E_0B00;
const PARTY_ORDER: u32 = 0x7E_0190;
const PARTY_COUNT: u32 = 0x7E_01BB;
const ITEM_LIST: u32 = 0x7E_0100;
const ITEM_COUNT: u32 = 0x7E_01B2;
const ENEMIES: u32 = 0x7E_0E00;
const STORY: u32 = 0x7F_F980;
const STORY_ROUNDS: u32 = STORY + 7;
const FLAGX: u32 = state::FLAGS;
const VEGETA: u8 = 7;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    ssd_rom::normalize(&bytes, None).unwrap().bytes
}

struct Play {
    /// The folder of this walk under `SSD_FRAMES`.
    name: &'static str,
    machine: Machine,
    random: Vec<Fought>,
    notes: Vec<String>,
    stills: Vec<u8>,
    look: Option<look::Look>,
    nav: nav::Nav,
}

/// What a battle looked like from the outside.
#[derive(Debug, Default)]
struct Fought {
    frames: u32,
    rounds: u8,
    group: u8,
    /// The times the game waited for the player's choice (a turn of the party's fighters each).
    menus: u32,
    /// The times the battle message "drained" (84) came up: the absorbing android at work.
    drained: u32,
    /// The lowest HP the party's first fighter had, and the enemies' HP at the end.
    low_hp: u16,
    enemy_hp_end: u32,
    /// The party's levels, and the enemies' (maximum HP, BP) at the battle's first frame.
    levels: Vec<u8>,
    /// The party's whole BP at that frame, by slot.
    party_bp: Vec<u64>,
    enemies: Vec<(u16, u64)>,
    /// The units the party's records had, at any frame, by character.
    units: Vec<(u8, u8)>,
    game_over: bool,
}

impl Play {
    fn wait(&mut self, frames: u32) {
        for _ in 0..frames {
            self.step(Joypad::default());
        }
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

    /// How many of `object` the bag holds: the game's item list has one entry for each object, two bytes each.
    fn item_count(&self, object: u8) -> usize {
        (0..u32::from(self.byte(ITEM_COUNT)))
            .filter(|&k| self.byte(ITEM_LIST + 2 * k) == object)
            .count()
    }

    fn mode(&self) -> u8 {
        self.machine.wram()[GAME_MODE]
    }

    fn in_battle(&self) -> bool {
        // The battle's modes: its start (2), the fight (4) and its end ($0C).
        matches!(self.mode() & 0x7F, BATTLE | 0x04 | 0x0C)
    }

    fn map(&self) -> u8 {
        self.byte(MAP_ID)
    }

    fn leader(&self) -> (u16, u16) {
        (self.word(LEADER), self.word(LEADER + 2))
    }

    fn flagx(&self, flag: usize) -> bool {
        self.bytes(state::FLAGS_MARKER_AT, 4) == state::FLAGS_MARKER
            && self.byte(FLAGX + (flag / 8) as u32) & (1 << (flag % 8)) != 0
    }

    /// The party's order (character ids) and the records.
    fn order(&self) -> Vec<u8> {
        let order = self.bytes(PARTY_ORDER, 16);
        let end = order.iter().position(|&id| id == 0xFF).unwrap_or(order.len());
        order[..end].to_vec()
    }

    /// The record of the party's `slot`: (character, level, unit, HP, KI, max HP, the whole BP).
    fn member(&self, slot: u32) -> (u8, u8, u8, u16, u16, u16, u64) {
        let at = PARTY + 0x20 * slot;
        let b = self.bytes(at, 0x20);
        // The record holds 24 bits of it; the rest is in the mod state block.
        let high = if state::block_live(self.machine.wram()) {
            let at = state::BLOCK + state::PARTY_HIGH as u32 + 2 * slot;
            let part = self.bytes(at, 2);
            u64::from(u16::from_le_bytes([part[0], part[1]]))
        } else {
            0
        };
        let bp = u64::from(u32::from_le_bytes([b[7], b[8], b[9], 0])) | high << 24;
        (
            b[0x1C],
            b[2],
            b[1],
            u16::from_le_bytes([b[3], b[4]]),
            u16::from_le_bytes([b[5], b[6]]),
            u16::from_le_bytes([b[0x0A], b[0x0B]]),
            bp,
        )
    }

    fn note(&mut self, line: String) {
        println!("{line}");
        self.notes.push(line);
    }

    /// Presses A now and then until `done`, at most `frames` frames; whether it came.
    fn mash_until(&mut self, frames: u32, done: impl Fn(&Self) -> bool) -> bool {
        for frame in 0..frames {
            if done(self) {
                return true;
            }
            let a = frame % 32 < 4;
            self.step(Joypad { a, ..Joypad::default() });
        }
        done(self)
    }

    /// Holds `pad` until `done`, at most `frames` frames.
    fn hold_until(&mut self, pad: Joypad, frames: u32, done: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..frames {
            if done(self) {
                return true;
            }
            self.step(pad);
        }
        done(self)
    }

    /// Walks to `goal` (a rectangle of the leader's pixels) on the map the party is on, by the way [`nav`] finds,
    /// fighting the random battles; it ends there, when the map changes or when a scene starts. The last direction walked.
    fn go(&mut self, what: &str, goal: nav::Rect) -> Joypad {
        use std::cmp::Ordering::{Equal, Greater, Less};
        let map = self.map();
        let mut shut = std::collections::BTreeSet::new();
        let mut last = Joypad::default();
        for _ in 0..80 {
            if self.map() != map || self.byte(SCENE_STATE) != 0 || nav::inside(goal, self.leader())
            {
                return last;
            }
            let from = self.leader();
            let way = self
                .nav
                .way(map, from, goal, &shut)
                .unwrap_or_else(|| panic!("{what}: no way from {from:?} to {goal:?} on map {map}"));
            let step = |a: (u16, u16), b: (u16, u16)| (b.0.cmp(&a.0), b.1.cmp(&a.1));
            let mut k = 1;
            'legs: while k < way.len() {
                let direction = step(way[k - 1], way[k]);
                let mut end = k;
                while end + 1 < way.len() && step(way[end], way[end + 1]) == direction {
                    end += 1;
                }
                let to = way[end];
                last = match direction {
                    (Greater, Equal) => right(),
                    (Less, Equal) => left(),
                    (Equal, Greater) => down(),
                    _ => up(),
                };
                let (mut still, mut frames, mut at) = (0_u32, 0_u32, self.leader());
                loop {
                    if self.map() != map || self.byte(SCENE_STATE) != 0 {
                        return last;
                    }
                    if self.in_battle() {
                        let fought = self.fight(&format!("random-{}", self.random.len()));
                        self.settle();
                        self.random.push(fought);
                        break 'legs;
                    }
                    let (x, y) = self.leader();
                    // A door to another part of the same map has put the party elsewhere.
                    if x.abs_diff(at.0).max(y.abs_diff(at.1)) > 48 {
                        return last;
                    }
                    let arrived = match direction {
                        (Greater, Equal) => x >= to.0,
                        (Less, Equal) => x <= to.0,
                        (Equal, Greater) => y >= to.1,
                        _ => y <= to.1,
                    };
                    if arrived {
                        break;
                    }
                    still = if (x, y) == at && self.mode() == 0 { still + 1 } else { 0 };
                    at = (x, y);
                    frames += 1;
                    // After a battle the field takes no step for some hundred frames: a wall is told by a longer wait.
                    if still > 600 || frames > 2_500 {
                        // The game stops the party short of the next place: shut it and plan again.
                        let ahead = way[k..=end]
                            .iter()
                            .copied()
                            .find(|&(wx, wy)| wx.abs_diff(x) + wy.abs_diff(y) >= nav::STEP)
                            .unwrap_or(to);
                        println!("  {what}: stopped at {:?} going to {to:?}, map {map}", (x, y));
                        shut.insert(ahead);
                        break 'legs;
                    }
                    self.step(last);
                }
                k = end + 1;
            }
        }
        panic!("{what}: the way to {goal:?} on map {map} is blocked, leader {:?}", self.leader());
    }

    /// Presses A through scenes until `done` holds on a quiet field.
    fn through(&mut self, what: &str, frames: u32, done: impl Fn(&Self) -> bool) {
        assert!(
            self.mash_until(frames, |p| done(p) && p.byte(SCENE_STATE) == 0 && p.mode() == 0),
            "{what}: map {}, leader {:?}, mode {:#04x}, scene {} {}",
            self.map(),
            self.leader(),
            self.mode(),
            self.byte(SCENE_ID),
            self.byte(SCENE_STATE)
        );
        self.wait(30);
    }

    /// Presses A until the field has been steady (mode 0, no scene) for 90 frames: the results, the level-ups and the way
    /// back from a battle.
    fn settle(&mut self) {
        let mut steady = 0;
        for frame in 0..4_000_u32 {
            let quiet = self.mode() == 0 && self.byte(SCENE_STATE) == 0;
            steady = if quiet { steady + 1 } else { 0 };
            if steady >= 90 || self.mode() == GAME_OVER {
                return;
            }
            self.step(Joypad { a: frame % 32 < 4 && !quiet, ..Joypad::default() });
        }
        let w = self.machine.wram();
        panic!(
            "the field does not settle (mode {:#04x}, scene {} {}, msg {:?}, ab {:?}, 0x20..30 {:?})",
            self.mode(),
            self.byte(SCENE_ID),
            self.byte(SCENE_STATE),
            &w[0x71B..0x71E],
            &w[0xAB..0xAE],
            &w[0x20..0x30]
        );
    }

    /// Plays the battle that has begun (or begins within 2 000 frames) to its end, pressing A: what it showed. It ends
    /// when the battle's mode is left.
    fn fight(&mut self, name: &str) -> Fought {
        self.fight_with(name, |frame, _| Joypad { a: frame % 32 < 4, ..Joypad::default() })
    }

    /// [`Play::fight`] with the input of the player: the joypad of each frame of the battle's input.
    fn fight_with(&mut self, name: &str, mut input: impl FnMut(u32, u8) -> Joypad) -> Fought {
        assert!(
            self.mash_until(2_000, Play::in_battle),
            "{name}: the battle starts (mode {:#04x})",
            self.mode()
        );
        let mut fought = Fought::default();
        // The battle's first picture, with its enemies.
        for _ in 0..240 {
            self.step(Joypad::default());
        }
        fought.group = self.byte(0x7E_0EA3);
        for slot in 0..u32::from(self.byte(PARTY_COUNT)) {
            fought.levels.push(self.member(slot).1);
            fought.party_bp.push(self.member(slot).6);
        }
        // The enemies of this battle: a slot that an earlier battle left filled (a group that ran away) is not one of them.
        let mut live: Vec<u32> = Vec::new();
        for slot in 0..5 {
            let at = ENEMIES + 0x20 * slot;
            let b = self.bytes(at, 0x20);
            if b[0] & 0xC0 != 0 {
                live.push(slot);
                // The whole BP: the low 24 bits of the record and the high part of the mod state block.
                let high = if state::block_live(self.machine.wram()) {
                    u64::from(self.word(state::BLOCK + (state::ENEMY_HIGH as u32 + 2 * slot)))
                } else {
                    0
                };
                let bp = u64::from(u32::from_le_bytes([b[7], b[8], b[9], 0])) | high << 24;
                fought.enemies.push((u16::from_le_bytes([b[0x0A], b[0x0B]]), bp));
            }
        }
        let mut a_frame = 0_u32;
        let mut last_phase = 0_u8;
        let mut last_message = 0_u16;
        while self.in_battle() && fought.frames < 45_000 {
            if self.bytes(STORY, 4) == *b"SSDl" {
                fought.rounds = self.byte(STORY_ROUNDS);
            }
            for slot in 0..u32::from(self.byte(PARTY_COUNT)) {
                let (id, _, unit, ..) = self.member(slot);
                if !fought.units.contains(&(id, unit)) {
                    fought.units.push((id, unit));
                }
            }
            if self.mode() == GAME_OVER {
                break;
            }
            if fought.frames % 1_000 == 0 && std::env::var_os("SSD_PLAY_TRACE").is_some() {
                let e = self.bytes(ENEMIES, 0x20);
                println!(
                    "    {name} f{} phase {:?} party {:?} enemy hp {} rounds {}",
                    fought.frames,
                    self.bytes(0x7E_00AB, 2),
                    self.member(0),
                    u16::from_le_bytes([e[3], e[4]]),
                    fought.rounds
                );
            }
            let message = self.word(0x7E_14E4);
            if message == 84 && last_message != 84 {
                fought.drained += 1;
                if fought.drained == 1 {
                    println!("  {name}: drained");
                }
            }
            last_message = message;
            let phase = self.byte(0x7E_00AB);
            if phase == 19 && last_phase != 19 {
                fought.menus += 1;
            }
            last_phase = phase;
            let member = self.member(0);
            fought.low_hp = if fought.frames == 0 { member.3 } else { fought.low_hp.min(member.3) };
            fought.enemy_hp_end =
                live.iter().map(|&slot| u32::from(self.word(ENEMIES + 0x20 * slot + 3))).sum();
            let pad = input(a_frame, phase);
            a_frame += 1;
            self.step(pad);
            fought.frames += 1;
        }
        fought.game_over = self.mode() == GAME_OVER;
        // The results and the way back to the field.
        fought
    }
}

impl Play {
    /// The chapter started fresh, with a start scene that sets `flags`, fuses Piccolo and puts the leader at `(x, y)` of
    /// `map`.
    fn start(name: &'static str, flags: &[u16], map: u8, (x, y): (u16, u16)) -> Self {
        let rom = rom();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
        let mut pack = ssd_mod::Pack::open(&dir).expect("the pack opens");
        let mut set = String::new();
        for flag in flags {
            writeln!(set, "    flagx.set {flag}").unwrap();
        }
        let script = format!(
            "scene intro:\n{set}    unit.fuse 2, 121\n    fade $8f\n    wait $10\n    \
             gomap $80, {map}, {}, {}\n    fade $0f\n    end\n",
            x.wrapping_sub(128),
            y.wrapping_sub(120)
        );
        let file = "scenes/082-cell-intro.scene";
        assert!(pack.files.insert(file.to_owned(), script.into_bytes()).is_some());
        let packs = [pack];
        let built = ssd_mod::build(&rom, &packs, Some("cell")).unwrap();
        let look = look::Look::from_env(name, &rom, &built, &dir);
        let nav = nav::Nav::new(&rom, &packs[0], Some("cell"));
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let chapter = chapters.iter().find(|c| c.id == "cell").expect("the chapter");
        let objects = ssd_mod::pack_objects(&packs, Some("cell")).unwrap();
        let game = Game::from_rom(&rom)
            .unwrap()
            .with_image(&built.bytes)
            .with_objects(objects.iter().map(|object| (object.row.id, object.row.attributes)));
        let synthesized = ssd_mod::chapter::synthesize(&game, chapter, &Source::Fresh).unwrap();
        let sidecar = synthesized.sidecar().expect("wide BP");
        let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
        let bytes = synthesized.save.as_bytes();
        let checksum = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let mod_state: ModState =
            ModsSidecar::from_bytes(&sidecar).unwrap().entry_for(0, checksum).unwrap().clone();
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), bytes.to_vec());
        let mut machine = Machine::with_image(
            built.bytes,
            ssd_rom::crc32(&rom),
            Box::new(saves),
            DEFAULT_WRAM_SEED,
        )
        .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        ssd_game::cheats::install(&mut table);
        machine.set_hook_table(Some(table));
        machine.set_line_log(look.is_some());
        let mut play = Self {
            name,
            machine,
            random: Vec::new(),
            notes: Vec::new(),
            stills: Vec::new(),
            look,
            nav,
        };
        let mut bound = false;
        for _ in 0..600 {
            play.step(Joypad::default());
            if !bound && play.byte(PARTY_COUNT) != 0 && play.byte(PARTY) >= 0xC0 {
                bound = true;
                for event in state::apply_events(&mod_state) {
                    if let HostEvent::Wram { address, bytes } = event {
                        play.machine.write_wram(address, &bytes).unwrap();
                    }
                }
            }
        }
        assert!(bound, "the save was loaded");
        assert!(
            play.mash_until(3_000, |p| p.map() == map && p.byte(SCENE_STATE) == 0 && p.mode() == 0),
            "{name}: on map {map}, not {} (scene {})",
            play.map(),
            play.byte(SCENE_STATE)
        );
        play.wait(60);
        play
    }

    fn step(&mut self, pad: Joypad) {
        self.machine.run_frame(pad, &mut NullAudio).unwrap();
        if let Some(look) = self.look.as_mut() {
            look.after_frame(&self.machine);
        }
        let bytes = self.bytes(ssd_mod::still::STATE, ssd_mod::still::STATE_LEN);
        let shown = <[u8; ssd_mod::still::STATE_LEN]>::try_from(bytes)
            .ok()
            .and_then(|bytes| ssd_mod::still::State::from_bytes(&bytes));
        if let Some(shown) = shown
            && shown.level >= ssd_mod::still::FADE_FRAMES
            && !self.stills.contains(&shown.id)
        {
            self.stills.push(shown.id);
        }
        for event in chapter_end_events(self.machine.wram()) {
            if let HostEvent::Wram { address, bytes } = event {
                self.machine.write_wram(address, &bytes).unwrap();
            }
        }
    }

    /// The random battles met so far, told and all won.
    fn randoms(&mut self) {
        for fought in std::mem::take(&mut self.random) {
            assert!(!fought.game_over, "a random battle is lost: {fought:?}");
            self.tell("random", &fought);
        }
    }

    fn tell(&mut self, what: &str, fought: &Fought) {
        self.note(format!(
            "{what}: group {}, {} frames, {} turns of choice, levels {:?}, BP {:?}, lowest HP {}, enemies {:?}",
            fought.group, fought.frames, fought.menus, fought.levels, fought.party_bp, fought.low_hp,
            fought.enemies
        ));
    }

    /// Walks into `goal` until `scene` starts. Another scene met on the way is pressed through first.
    fn meet(&mut self, what: &str, goal: nav::Rect, scene: u8) {
        for _ in 0..4 {
            let last = self.go(what, goal);
            self.hold_until(last, 60, |p| p.byte(SCENE_STATE) != 0);
            if self.hold_until(Joypad::default(), 60, |p| p.byte(SCENE_STATE) != 0) {
                if self.byte(SCENE_ID) == scene {
                    return;
                }
                println!("  {what}: scene {} on the way", self.byte(SCENE_ID));
                self.settle();
            }
        }
        panic!(
            "{what}: scene {scene} does not start, leader {:?} map {}",
            self.leader(),
            self.map()
        );
    }

    /// [`Play::meet`], then through the scene until it has set `flag`.
    fn visit(&mut self, what: &str, goal: nav::Rect, scene: u8, flag: usize) {
        assert!(!self.flagx(flag), "{what}: not seen yet");
        self.meet(what, goal, scene);
        self.through(what, 8_000, |p| p.flagx(flag));
        self.note(format!("{what}: scene {scene}, flag {flag}, at {:?}", self.leader()));
    }

    /// Walks into the door `goal` and comes out at `to` on `map`.
    fn door(&mut self, what: &str, goal: nav::Rect, map: u8, to: (u16, u16)) {
        let there = move |p: &Play| {
            let at = p.leader();
            p.map() == map && at.0.abs_diff(to.0) <= 24 && at.1.abs_diff(to.1) <= 24
        };
        let from = self.map();
        for _ in 0..4 {
            let last = self.go(what, goal);
            self.hold_until(last, 120, |p| there(p) || p.byte(SCENE_STATE) != 0);
            for pad in [up(), right(), down(), left()] {
                if there(self) || self.map() != from || self.byte(SCENE_STATE) != 0 {
                    break;
                }
                self.hold_until(pad, 40, |p| there(p) || p.map() != from);
            }
            if self.byte(SCENE_STATE) != 0 {
                self.settle();
            }
            if self.hold_until(Joypad::default(), 300, there) {
                self.wait(90);
                self.settle();
                return;
            }
        }
        panic!("{what}: to {map} {to:?}, still on {} at {:?}", self.map(), self.leader());
    }

    fn finish(mut self) {
        self.randoms();
        println!("stills seen: {:?}", self.stills);
        // A technique's full-screen flash on an attack's first frame is not the background: the other checks must hold.
        if let Some(look) = &self.look {
            let faults = std::env::var_os("SSD_FRAMES")
                .map(|dir| PathBuf::from(dir).join(self.name).join("checks.txt"))
                .and_then(|file| std::fs::read_to_string(file).ok())
                .unwrap_or_default();
            let flash = |line: &str| line.contains("attack-first-frame: E5 background");
            if !faults.lines().all(flash) {
                look.finish();
            }
        }
    }
}

fn up() -> Joypad {
    Joypad { up: true, ..Joypad::default() }
}

fn left() -> Joypad {
    Joypad { left: true, ..Joypad::default() }
}

fn down() -> Joypad {
    Joypad { down: true, ..Joypad::default() }
}

fn right() -> Joypad {
    Joypad { right: true, ..Joypad::default() }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_labs_route_and_the_basement_are_walked() {
    let mut play = Play::start("c1-t3/lab", &[100, 101], 67, (120, 648));

    play.visit("mountain capsule", [112, 320, 32, 32], 165, 173);
    play.visit("cave mouth", [208, 160, 32, 64], 163, 181);
    play.door("67 to 68", [144, 160, 32, 22], 68, (40, 296));
    play.door("68 to 67", [0, 272, 32, 48], 67, (152, 200));
    play.door("67 to 68 again", [144, 160, 32, 22], 68, (40, 296));
    play.visit("steel door", [592, 320, 64, 32], 162, 180);
    play.door("68 to 77", [640, 288, 16, 32], 77, (40, 264));
    play.door("77 to 68", [0, 240, 32, 48], 68, (632, 344));
    play.door("68 to 77 again", [640, 288, 16, 32], 77, (40, 264));
    play.visit("silent hangar", [96, 224, 32, 80], 161, 179);
    play.visit("floor 1 capsule", [128, 368, 16, 32], 166, 174);
    play.door("77 to 78", [720, 208, 32, 32], 78, (40, 264));
    play.door("78 to 77", [0, 240, 32, 48], 77, (632, 264));
    play.door("77 to 78 again", [720, 208, 32, 32], 78, (40, 264));
    play.door("78 to 69", [720, 208, 32, 32], 69, (136, 216));
    play.visit("empty capsules", [352, 240, 96, 32], 160, 178);
    play.visit("lab capsule", [608, 160, 32, 32], 167, 175);
    play.door("69 to 78", [80, 192, 32, 48], 78, (632, 264));
    play.door("the hatch", [512, 432, 32, 48], 94, (88, 632));
    play.settle();
    assert!(play.flagx(170), "the stair's scene plays on arrival");
    play.door("the stair up", [16, 608, 32, 48], 78, (528, 392));
    play.door("the hatch again", [512, 432, 32, 48], 94, (88, 632));

    // Up and down the entry gallery until the basement's creatures show.
    let met = play.random.len();
    for lap in 0..20 {
        if play.random.len() > met {
            break;
        }
        let goal = if lap % 2 == 0 { [600, 608, 16, 16] } else { [400, 624, 16, 16] };
        play.go("the gallery", goal);
    }
    assert!(play.random.len() > met, "a random battle in the basement");
    // The computer stands on the only way from the stair to the sealed door and to the west rooms.
    play.visit("the computer", [432, 416, 96, 48], 141, 171);
    play.visit("basement capsule", [48, 416, 48, 32], 168, 176);
    play.door("the sealed door", [368, 320, 48, 40], 94, (392, 200));
    play.door("out of the embryo's room", [352, 224, 64, 32], 94, (392, 376));
    play.door("the embryo's room again", [368, 320, 48, 40], 94, (392, 200));
    play.meet("the guardian", [240, 144, 288, 24], 142);
    let fought = play.fight("guardian");
    play.tell("guardian", &fought);
    assert!(!fought.game_over);
    assert_eq!(fought.group, 160);
    play.through("after the guardian", 12_000, |p| p.flagx(102));
    assert!(play.flagx(172));
    assert_eq!(play.item_count(47), 1, "Gero's plans");
    assert_eq!(play.stills, [45, 46, 47]);
    play.door("out again", [352, 224, 64, 32], 94, (392, 376));
    play.visit("east niche capsule", [640, 240, 32, 48], 169, 177);
    play.door("up to the lab", [16, 608, 32, 48], 78, (528, 392));
    play.finish();
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn vegeta_joins_in_the_canyon() {
    let mut play = Play::start("c1-t3/canyon", &[100, 101, 102], 95, (232, 648));
    let before = play.order();
    assert!(!before.contains(&VEGETA));
    play.meet("Vegeta", [144, 288, 112, 32], 150);
    let fought = play.fight("sparring");
    play.tell("sparring", &fought);
    assert_eq!(fought.group, 161);
    assert!(!fought.game_over, "a lost sparring goes on");
    play.through("after the sparring", 12_000, |p| p.flagx(103));
    assert!(play.order().contains(&VEGETA), "{:?}", play.order());
    assert_eq!(play.order().len(), before.len() + 1);
    for slot in 0..u32::from(play.byte(PARTY_COUNT)) {
        let member = play.member(slot);
        play.note(format!("member {member:?}"));
    }
    assert_eq!(play.stills, [48]);
    // The canyon's south mouth, where the flight lands and leaves: the take-off's choice (scene 85) starts there.
    play.go("the south mouth", [176, 736, 128, 32]);
    assert_ne!(play.byte(SCENE_STATE), 0, "the take-off");
    play.finish();
}

/// The creatures in the canyon: a random battle in the south of the field, then a battle forced on the very steps into
/// Vegeta's trigger, which must not break the scene.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_canyon_has_creatures_that_leave_the_scene_alone() {
    /// `encounter_level` and `encounter_timer`: a level of 16 with the timer run out is a battle at the next roll.
    const LEVEL: u32 = 0x7E_0D8A;
    const TIMER: u32 = 0x7E_00AA;
    let mut play = Play::start("c3-t9/canyon", &[100, 101, 102], 95, (232, 648));
    for lap in 0..40 {
        if !play.random.is_empty() {
            break;
        }
        let goal = if lap % 2 == 0 { [264, 640, 16, 16] } else { [168, 640, 16, 16] };
        play.go("the south field", goal);
    }
    assert!(!play.random.is_empty(), "a random battle in the canyon");
    let group = play.random[0].group;
    assert!([166, 167, 168, 169, 170, 171, 172, 174].contains(&group), "group {group}");
    play.randoms();
    play.go("under Vegeta", [192, 336, 8, 8]);
    play.randoms();
    play.settle();
    let state = play.machine.save_state();
    // The roll comes at 0 to 7 frames of the walk, and the trigger's rectangle starts 16 pixels up.
    for timer in [7_u8, 8] {
        play.machine.load_state(&state).unwrap();
        play.machine.write_wram(LEVEL, &[16]).unwrap();
        play.machine.write_wram(TIMER, &[timer]).unwrap();
        play.hold_until(up(), 60, |p| p.byte(SCENE_STATE) != 0 || p.in_battle());
        for _ in 0..120 {
            play.step(up());
        }
        println!(
            "  timer {timer}: leader {:?}, battle {}, scene {} {}",
            play.leader(),
            play.in_battle(),
            play.byte(SCENE_ID),
            play.byte(SCENE_STATE)
        );
        if play.in_battle() {
            let fought = play.fight("forced");
            play.settle();
            assert!(!fought.game_over, "timer {timer}");
            play.hold_until(up(), 120, |p| p.byte(SCENE_STATE) != 0);
        }
        play.meet("Vegeta", [144, 288, 112, 32], 150);
        let fought = play.fight("sparring");
        assert_eq!(fought.group, 161, "timer {timer}");
        play.through("after the sparring", 12_000, |p| p.flagx(103));
        assert!(play.order().contains(&VEGETA), "timer {timer}: {:?}", play.order());
    }
    play.finish();
}

/// The sealed door's line, which the walk from the stair cannot reach before the computer: the party starts before it.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_sealed_door_stays_shut_before_the_computer() {
    let mut play = Play::start("c1-t3/sealed", &[100, 101, 170], 94, (392, 376));
    play.meet("sealed door", [368, 320, 48, 40], 144);
    play.settle();
    assert_eq!(play.map(), 94);
    assert!(play.leader().1 > 300, "still before the door: {:?}", play.leader());
    play.finish();
}
