//! The automated play of "The Androids" (`examples/story-trunks`, chapter `androids`) against the real game, headless: a new
//! start, the wait in the city, the attack, Goku's fight with Android 19 (the hold of four rounds with the heart virus),
//! Vegeta's arrival and reveal, his fight (won), Goku taken home; the second slice: the mountains with their random
//! battles, the chase of Gero (an objective fight), Trunks' arrival, the cave and the lab (the awakening, the blast), the
//! two story losses on the mountain road (Eighteen against Vegeta, the party against Seventeen and Sixteen) and Yajirobe's
//! senzu; the third slice: the countryside (a Senzu bean in the grass, its random battles, a purchase in the shop, Goku's
//! recovery in his house), the old town (the trail, the weighted cape), a trial in the ship's gravity room, Piccolo's fusion with
//! Kami at the Lookout, his fight with Seventeen and the news of Cell, then `chapter.end`, with the end save and the title; and
//! the random battles of the wasteland. Every battle is fought by the game with the input a player gives (A pressed now and
//! then); what the play checks is read from the work RAM.
//!
//! Needs the game's ROM and the pack's art (`tools/mods/story-art.py`):
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test androids_play_real_rom -- --ignored --nocapture`.
//!
//! With `SSD_PLAY_STATES=<dir>` the play writes the machine's state at its key moments (`<name>.state`), to be drawn in the
//! HD view with `xtask shots --state-in` (README, "Developer commands", `chapter-play`).

mod look;
mod nav;

use ssd_catalogue::Game;
use ssd_game::mods::chapter::{CHAPTER_ROAM_TAG, chapter_end_events};
use ssd_game::mods::state;
use ssd_menus::mods_state::{ModState, ModsSidecar};
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use ssd_save::SaveFile;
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
/// The bag: its entries (one each, the object first), their number, and the money; the shop machine's step and mode.
const ITEM_LIST: u32 = 0x7E_0100;
const ITEM_COUNT: u32 = 0x7E_01B2;
const ZENI: u32 = 0x7E_01B4;
/// The state word of each entry of the bag, which moves with its entry.
const ITEM_EXTRA: u32 = 0x7E_2BA0;
const SHOP_MODE: u32 = 0x7E_07AF;
const SHOP_STEP: u32 = 0x7E_07B0;
const FIELD_STATE: u32 = 0x7E_0025;
const ENEMIES: u32 = 0x7E_0E00;
/// The story battle in progress (`mods::story_battle`): its marker, and the rounds gone by.
const STORY: u32 = 0x7F_F980;
const STORY_ROUNDS: u32 = STORY + 7;
/// The chapter's extended flags.
const FLAGX: u32 = state::FLAGS;

/// The characters of the chapter's party: Gohan, Krillin, Piccolo, Tien, Yamcha, Goku and Vegeta by their ids.
const GOKU: u8 = 0;
const YAMCHA: u8 = 5;
const VEGETA: u8 = 7;
const TRUNKS: u8 = 9;
const SUPER_SAIYAN_VEGETA: u8 = 75;
const VEGETA_UNIT: u8 = 80;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// The play: the machine on the image of the chapter's session, with its save in the cartridge.
struct Play {
    machine: Machine,
    states: Option<PathBuf>,
    /// What the play measured, printed at the end.
    notes: Vec<String>,
    /// The random battles met on the way: the fight and the map's zone they came from.
    random: Vec<Fought>,
    /// The ids of the stills seen at full strength.
    stills: Vec<u8>,
    /// The end of the chapter, once reported: its end save, the party's levels and its order at that frame.
    end: Option<(Option<ssd_game::mods::chapter::EndSave>, Vec<u8>, Vec<u8>)>,
    /// The mod state of the start's sidecar.
    mod_state: ModState,
    /// The captured frames and their checks (`SSD_FRAMES`, [`look`]).
    look: Option<look::Look>,
    /// The ways over the pack's maps.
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
    /// A Super Saiyan's transformation (`mods::super_saiyan`), when one was shown: its first frame, and the enemies' HP
    /// together at its first and last.
    transformed: Option<(u32, u32, u32)>,
    game_over: bool,
}

impl Play {
    fn start() -> Self {
        let rom = rom();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
        let pack = ssd_mod::Pack::open(&dir).expect("the pack opens");
        let packs = [pack];
        let options =
            ssd_mod::CheckOptions { chapter: Some("androids".to_owned()), ..Default::default() };
        if let Err(errors) = ssd_mod::check_set(&rom, &packs, options) {
            panic!("the pack is refused (its art: tools/mods/story-art.py): {errors:?}");
        }
        let built = ssd_mod::build(&rom, &packs, Some("androids")).unwrap();
        let look = look::Look::from_env("androids", &rom, &built, &dir);
        let image = built.bytes;
        let nav = nav::Nav::new(&rom, &packs[0], Some("androids"));
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let chapter = chapters.iter().find(|c| c.id == "androids").expect("the chapter");
        let objects = ssd_mod::pack_objects(&packs, Some("androids")).unwrap();
        let game = Game::from_rom(&rom)
            .unwrap()
            .with_image(&image)
            .with_objects(objects.iter().map(|object| (object.row.id, object.row.attributes)));
        let synthesized = ssd_mod::chapter::synthesize(&game, chapter, &Source::Fresh).unwrap();
        let sidecar =
            synthesized.sidecar().expect("a fresh start of the chapter has a sidecar (wide BP)");
        let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
        let bytes = synthesized.save.as_bytes();
        let checksum = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let mod_state = ModsSidecar::from_bytes(&sidecar)
            .expect("the sidecar reads")
            .entry_for(0, checksum)
            .expect("the slot's entry")
            .clone();
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), synthesized.save.as_bytes().to_vec());
        let mut machine =
            Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
                .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        ssd_game::cheats::install(&mut table);
        machine.set_hook_table(Some(table));
        machine.set_line_log(look.is_some());
        let states = std::env::var_os("SSD_PLAY_STATES").map(PathBuf::from);
        if let Some(dir) = &states {
            std::fs::create_dir_all(dir).unwrap();
        }
        Self {
            machine,
            states,
            notes: Vec::new(),
            random: Vec::new(),
            stills: Vec::new(),
            end: None,
            mod_state,
            look,
            nav,
        }
    }

    /// What the menu driver does when the save is bound: the sidecar's state goes into the work RAM, so that the wide-BP
    /// block is live.
    fn bind_sidecar(&mut self) {
        let events = ssd_game::mods::state::apply_events(&self.mod_state);
        for event in events {
            if let HostEvent::Wram { address, bytes } = event {
                self.machine.write_wram(address, &bytes).unwrap();
            }
        }
    }

    fn step(&mut self, pad: Joypad) {
        self.machine.run_frame(pad, &mut NullAudio).unwrap();
        if let Some(look) = self.look.as_mut() {
            look.after_frame(&self.machine);
        }
        look::film(&self.machine);
        // The stills of the scene, each seen at full strength once: a state for the HD pictures.
        let bytes = self.bytes(ssd_mod::still::STATE, ssd_mod::still::STATE_LEN);
        let shown = <[u8; ssd_mod::still::STATE_LEN]>::try_from(bytes)
            .ok()
            .and_then(|bytes| ssd_mod::still::State::from_bytes(&bytes));
        if let Some(shown) = shown
            && shown.level >= ssd_mod::still::FADE_FRAMES
            && !self.stills.contains(&shown.id)
        {
            self.stills.push(shown.id);
            self.snap(&format!("still-{}", shown.id));
        }
        // What the menu driver does with the end of a chapter: the end save is made from this frame's work RAM.
        for event in chapter_end_events(self.machine.wram()) {
            match event {
                HostEvent::Wram { address, bytes } => {
                    self.machine.write_wram(address, &bytes).unwrap();
                }
                HostEvent::App { tag, .. } if tag == CHAPTER_ROAM_TAG && self.end.is_none() => {
                    let party = (levels(self), self.order());
                    self.end = Some((
                        ssd_game::mods::chapter::end_save(self.machine.wram()),
                        party.0,
                        party.1,
                    ));
                }
                HostEvent::App { .. } => {}
            }
        }
    }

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

    /// The money of the party.
    fn zeni(&self) -> u16 {
        self.word(ZENI)
    }

    /// How many of `object` the bag holds: the game's item list has one entry for each object, two bytes each.
    fn item_count(&self, object: u8) -> usize {
        (0..u32::from(self.byte(ITEM_COUNT)))
            .filter(|&k| self.byte(ITEM_LIST + 2 * k) == object)
            .count()
    }

    /// The player sells what the battles left (the play never opens a menu to do it): the bag keeps the chapter's own
    /// objects (a Senzu bean, a Medkit, an Armor, the remote, the cape). A full bag (24) refuses a purchase and a gift.
    fn sell_loot(&mut self, at: &str) {
        let count = u32::from(self.byte(ITEM_COUNT));
        let kept: Vec<[[u8; 2]; 2]> = (0..count)
            .map(|k| {
                [ITEM_LIST, ITEM_EXTRA].map(|list| {
                    let b = self.bytes(list + 2 * k, 2);
                    [b[0], b[1]]
                })
            })
            .filter(|entry| [40, 41, 42, 44, 46].contains(&entry[0][0]))
            .collect();
        self.note(format!("{at}: the bag held {count} of 24, {} after selling", kept.len()));
        for k in 0..24_u32 {
            let entry = kept.get(k as usize).copied().unwrap_or_default();
            for (list, bytes) in [ITEM_LIST, ITEM_EXTRA].into_iter().zip(entry) {
                self.machine.write_wram(list + 2 * k, &bytes).unwrap();
            }
        }
        self.machine.write_wram(ITEM_COUNT, &[kept.len() as u8]).unwrap();
    }

    /// A press of A held for 4 frames, then `after` frames of nothing.
    fn press_a(&mut self, after: u32) {
        for _ in 0..4 {
            self.step(Joypad { a: true, ..Joypad::default() });
        }
        self.wait(after);
    }

    /// A press of B, the same way.
    fn press_b(&mut self, after: u32) {
        for _ in 0..4 {
            self.step(Joypad { b: true, ..Joypad::default() });
        }
        self.wait(after);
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

    /// The record of the party's `slot`: (character, level, unit, HP, KI, max HP, BP low 24 bits).
    fn member(&self, slot: u32) -> (u8, u8, u8, u16, u16, u16, u32) {
        let at = PARTY + 0x20 * slot;
        let b = self.bytes(at, 0x20);
        let bp = u32::from_le_bytes([b[7], b[8], b[9], 0]);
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

    fn record_of(&self, character: u8) -> Option<(u8, u8, u8, u16, u16, u16, u32)> {
        (0..u32::from(self.byte(PARTY_COUNT)))
            .map(|slot| self.member(slot))
            .find(|m| m.0 == character)
    }

    fn snap(&self, name: &str) {
        if let Some(dir) = &self.states {
            // The file name carries the machine's frame, the frame `xtask shots --state-in` runs on from.
            let frame = self.machine.frame_count();
            std::fs::write(dir.join(format!("{name}@{frame}.state")), self.machine.save_state())
                .unwrap();
        }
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

    /// Walks with `pad` until `done`, at most `frames` frames, fighting the random battles on the way (the walk goes on
    /// after each); whether `done` came.
    fn walk_until(&mut self, pad: Joypad, frames: u32, done: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..frames {
            if done(self) {
                return true;
            }
            if self.in_battle() {
                let fought = self.fight(&format!("random-{}", self.random.len()));
                self.settle();
                self.random.push(fought);
                continue;
            }
            self.step(pad);
        }
        done(self)
    }

    /// Walks a route of straight legs, each `(direction, coordinate)`: `'r'` east until x reaches the coordinate, `'l'` west
    /// until x is under it, `'d'` south until y reaches it, `'u'` north until y is under it. The routes are planned on the
    /// maps' walk (the cells with a free cell of room all round), and the random battles on the way are fought.
    fn walk_route(&mut self, what: &str, legs: &[(char, u16)]) {
        for (k, &(direction, at)) in legs.iter().enumerate() {
            let pad = match direction {
                'r' => right(),
                'l' => left(),
                'd' => down(),
                _ => up(),
            };
            let reached = self.walk_until(pad, 3_000, |p| {
                let (x, y) = p.leader();
                match direction {
                    'r' => x >= at,
                    'l' => x <= at,
                    'd' => y >= at,
                    _ => y <= at,
                }
            });
            assert!(
                reached,
                "{what}: leg {k} ('{direction}' to {at}) stopped at {:?} (map {})",
                self.leader(),
                self.map()
            );
        }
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

    /// Walks to the door in `goal` and through it to `map`.
    fn door(&mut self, what: &str, goal: nav::Rect, map: u8) {
        let from = self.map();
        let last = self.go(what, goal);
        if self.map() == from {
            self.hold_until(last, 200, |p| p.map() != from);
        }
        for pad in [up(), right(), down(), left()] {
            if self.map() != from {
                break;
            }
            self.hold_until(pad, 60, |p| p.map() != from);
        }
        assert!(
            self.mash_until(900, |p| p.map() == map),
            "{what}: to map {map}, still on {} at {:?} (scene {} {})",
            self.map(),
            self.leader(),
            self.byte(SCENE_ID),
            self.byte(SCENE_STATE)
        );
        self.wait(90);
    }

    /// Walks into `goal` until the scene `scene` starts.
    fn meet(&mut self, what: &str, goal: nav::Rect, scene: u8) {
        let last = self.go(what, goal);
        let started = |p: &Play| p.byte(SCENE_STATE) != 0 && p.byte(SCENE_ID) == scene;
        self.hold_until(last, 60, started);
        assert!(
            self.hold_until(Joypad::default(), 600, started),
            "{what}: scene {scene} starts, leader {:?} on map {} (scene {} {})",
            self.leader(),
            self.map(),
            self.byte(SCENE_ID),
            self.byte(SCENE_STATE)
        );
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

    /// Stands under the person at `(x, y)`, turns up to them and talks (A for the command menu, A for Talk); their words
    /// are pressed through. No scene may start.
    fn talk(&mut self, what: &str, (x, y): (u16, u16), below: u16) {
        self.go(what, [x - 4, y + below - 4, 12, 12]);
        self.hold_until(up(), 40, |_| false);
        self.wait(10);
        let map = self.map();
        self.press_a(60);
        self.press_a(200);
        self.snap(&format!("talk-{what}"));
        let mut scene = false;
        for _ in 0..6 {
            scene |= self.byte(SCENE_STATE) != 0;
            self.press_a(60);
        }
        for _ in 0..4 {
            self.press_b(40);
        }
        self.settle();
        assert!(!scene, "{what}: talking starts a scene (id {})", self.byte(SCENE_ID));
        assert_eq!(self.map(), map, "{what}: talking stays on the map");
    }

    /// At a shop's counter, under the keeper at `x`: Buy, the first row (a Medkit at 30), and out of the menu.
    fn buy_a_medkit(&mut self, what: &str, x: u16) {
        self.go(what, [x - 4, 236, 8, 8]);
        self.hold_until(up(), 200, |_| false);
        self.wait(10);
        self.sell_loot(what);
        let (zeni, medkits, map) = (self.zeni(), self.item_count(41), self.map());
        self.press_a(60);
        self.press_a(250);
        self.press_a(200);
        assert_eq!(self.byte(SHOP_STEP), 7, "{what}: the Buy list is open");
        self.press_a(250);
        assert_eq!(self.zeni(), zeni - 30, "{what}: a Medkit costs 30");
        assert_eq!(self.item_count(41), medkits + 1, "{what}: the Medkit is in the bag");
        self.note(format!("{what}: bought a Medkit, zeni {zeni} -> {}", self.zeni()));
        for _ in 0..8 {
            if self.byte(SHOP_MODE) == 0 && self.byte(FIELD_STATE) == 0 && self.map() == map {
                break;
            }
            self.press_b(100);
        }
        assert_eq!(self.byte(SHOP_MODE), 0, "{what}: the shop is closed");
        self.settle();
    }

    /// The random battles met since the last call, all won and none too long.
    fn randoms(&mut self, place: &str) {
        for (k, fought) in std::mem::take(&mut self.random).iter().enumerate() {
            assert!(!fought.game_over, "{place} battle {k}: a won battle");
            report(self, &format!("{place} battle {k}"), fought);
            assert!(fought.frames < 20_000, "{place} battle {k}: {} frames", fought.frames);
        }
    }

    /// A fixed fight that the scene running starts: won, and told.
    fn fixed(&mut self, what: &str, group: u8, flag: usize) {
        let fought = self.fight(what);
        report(self, what, &fought);
        assert!(!fought.game_over, "{what}: won");
        assert_eq!(fought.group, group, "{what}");
        self.through(what, 12_000, |p| p.flagx(flag));
        self.note(format!("{what}: levels {:?}, zeni {}", levels(self), self.zeni()));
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
            let high = if state::block_live(self.machine.wram()) {
                u64::from(self.word(state::BLOCK + (state::PARTY_HIGH as u32 + 2 * slot)))
            } else {
                0
            };
            fought.party_bp.push(u64::from(self.member(slot).6) | high << 24);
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
        self.snap(&format!("{name}-start"));
        let mut a_frame = 0_u32;
        let mut last_phase = 0_u8;
        let mut last_message = 0_u16;
        let mut soon: Option<(u32, String)> = None;
        while self.in_battle() && fought.frames < 45_000 {
            if self.bytes(STORY, 4) == *b"SSDl" {
                fought.rounds = self.byte(STORY_ROUNDS);
            }
            for slot in 0..u32::from(self.byte(PARTY_COUNT)) {
                let (id, _, unit, ..) = self.member(slot);
                if !fought.units.contains(&(id, unit)) {
                    fought.units.push((id, unit));
                    if unit == SUPER_SAIYAN_VEGETA {
                        soon = Some((200, format!("{name}-super-saiyan")));
                    }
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
            if std::env::var_os("SSD_PLAY_EVERY").is_some()
                && fought.frames % 40 == 0
                && fought.frames < 1_400
            {
                self.snap(&format!("{name}-e{:05}", fought.frames));
            }
            if matches!(fought.frames, 600 | 3_000 | 12_000) {
                self.snap(&format!("{name}-f{}", fought.frames));
            }
            let message = self.word(0x7E_14E4);
            if message == 84 && last_message != 84 {
                fought.drained += 1;
                if fought.drained == 1 {
                    soon = Some((90, format!("{name}-absorbing")));
                }
            }
            last_message = message;
            if let Some((left, label)) = soon.take() {
                if left == 0 {
                    self.snap(&label);
                } else {
                    soon = Some((left - 1, label));
                }
            }
            let phase = self.byte(0x7E_00AB);
            if phase == 19 && last_phase != 19 {
                fought.menus += 1;
            }
            last_phase = phase;
            let member = self.member(0);
            fought.low_hp = if fought.frames == 0 { member.3 } else { fought.low_hp.min(member.3) };
            fought.enemy_hp_end =
                live.iter().map(|&slot| u32::from(self.word(ENEMIES + 0x20 * slot + 3))).sum();
            // The turn that transforms is the original's transformation: its mark in the mod state block.
            if self.byte(state::BLOCK + state::SSJ_TURNING as u32) == b'J' {
                let hp = fought.enemy_hp_end;
                if fought.transformed.is_none() {
                    soon = Some((300, format!("{name}-transforming")));
                }
                let (at, before, _) = fought.transformed.unwrap_or((fought.frames, hp, hp));
                fought.transformed = Some((at, before, hp));
            }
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

/// The player of the Super Saiyan card: the battle's first 100 frames press A (the message), then each time the game waits for
/// the player's choice (phase 19) the player picks the first card of the hand and, in the list that opens, the last move,
/// which is the card's; any other time A is pressed now and then. A tap is 4 frames, 40 apart.
struct CardPlayer {
    /// Frames since the macro began, while it runs.
    step: Option<u32>,
    /// The macros begun: the turns the player took.
    turns: u32,
    /// The taps of the macro: A (attack), A (the hand), A (the first card), five Downs, A (the move), A (the target).
    taps: Vec<(u32, bool)>,
}

impl CardPlayer {
    fn new(downs: u32) -> Self {
        let mut taps = vec![(0, false), (40, false), (80, false)];
        taps.extend((0..downs).map(|k| (120 + 40 * k, true)));
        let end = 120 + 40 * downs;
        taps.extend([(end, false), (end + 40, false)]);
        Self { step: None, turns: 0, taps }
    }

    fn pad(&mut self, frame: u32, phase: u8) -> Joypad {
        if frame < 118 {
            return Joypad { a: frame % 32 < 4, ..Joypad::default() };
        }
        if self.step.is_none() && phase == 19 {
            self.step = Some(0);
            self.turns += 1;
        }
        let Some(at) = self.step else {
            return Joypad { a: frame % 32 < 4, ..Joypad::default() };
        };
        self.step = Some(at + 1);
        // Only the macro's first A is pressed while the game is in phase 19 only; the macro runs to its end.
        let last = self.taps.last().map_or(0, |t| t.0 + 4);
        if at >= last + 60 {
            self.step = None;
        }
        let mut pad = Joypad::default();
        for &(when, is_down) in &self.taps {
            if at >= when && at < when + 4 {
                pad.down = is_down;
                pad.a = !is_down;
            }
        }
        pad
    }
}

fn down() -> Joypad {
    Joypad { down: true, ..Joypad::default() }
}

fn right() -> Joypad {
    Joypad { right: true, ..Joypad::default() }
}

fn up() -> Joypad {
    Joypad { up: true, ..Joypad::default() }
}

fn left() -> Joypad {
    Joypad { left: true, ..Joypad::default() }
}

/// Levels of the party's members, by slot.
fn levels(play: &Play) -> Vec<u8> {
    (0..u32::from(play.byte(PARTY_COUNT))).map(|slot| play.member(slot).1).collect()
}

fn report(play: &mut Play, what: &str, fought: &Fought) {
    play.note(format!(
        "{what}: group {}, {} frames, {} rounds, {} turns of choice, drained {}, party {:?} (BP {:?}), lowest HP {}, enemies (HP, BP) {:?}",
        fought.group, fought.frames, fought.rounds, fought.menus, fought.drained, fought.levels,
        fought.party_bp, fought.low_hp, fought.enemies
    ));
}

/// Where the first person of the pack's map `id` stands.
fn person(id: u8) -> (u16, u16) {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
    let pack = ssd_mod::Pack::open(&dir).unwrap();
    let entry = pack.manifest.map.iter().find(|entry| entry.id == id).unwrap();
    let object = &pack.map(entry).unwrap().unwrap().objects[0];
    (object.x, object.y)
}

/// The chapter from a new start to its end.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_chapter_from_a_new_start_to_its_end() {
    let mut play = Play::start();
    let (roshi, chichi, bulma) = (person(81), person(82), person(85));
    play.wait(600);
    play.bind_sidecar();
    assert!(state::block_live(play.machine.wram()), "the wide-BP block is live");
    assert_eq!(
        (play.map(), play.leader(), play.mode()),
        (65, (536, 312), 0),
        "the chapter's start"
    );
    assert_eq!(play.order(), [1, 2, 3, 4, YAMCHA, GOKU], "the party of the start");
    assert_eq!(levels(&play), [60; 6], "a fresh start gives level 60");
    assert!(!play.flagx(20), "nothing has happened");

    // Scene 88, the wait.
    assert!(play.mash_until(6_000, |p| p.flagx(20)), "the wait is over");
    assert!(play.mash_until(2_000, |p| p.byte(SCENE_STATE) == 0 && p.mode() == 0));

    // The ship's gravity room (map 121), on the plaza's south side, once the wait is over: the operator's scene, a trial of 10 times.
    // The ship's dome stands in the way (the designer's plan, `tools/mods/layouts/city-65.json`): east to the lawn's edge, up a
    // row, east to the avenue, down to the street below the dome (under the doors' front cells, which end at y 448), west to its
    // door, then up into it.
    for (what, pad, frames, reach) in [
        ("east", right(), 600, (|p: &Play| p.leader().0 >= 596) as fn(&Play) -> bool),
        ("up a row", up(), 300, |p| p.leader().1 <= 296),
        ("east to the avenue", right(), 900, |p| p.leader().0 >= 680),
        ("down to the street", down(), 900, |p| p.leader().1 >= 448),
        ("west under the dome", left(), 900, |p| p.leader().0 <= 544),
    ] {
        assert!(play.walk_until(pad, frames, reach), "{what}, at {:?}", play.leader());
    }
    assert!(
        play.walk_until(up(), 600, |p| p.map() == 121),
        "the ship's door, at {:?} (map {})",
        play.leader(),
        play.map()
    );
    play.settle();
    // The operator stands one column west of the mat: step over, then up against him.
    assert!(play.walk_until(left(), 60, |p| p.leader().0 <= 250), "beside, at {:?}", play.leader());
    play.hold_until(up(), 200, |_| false);
    let before = levels(&play);
    // A opens the command menu and A again chooses Talk, which the operator answers with its scene.
    let mut started = false;
    for press in 0..6 {
        play.press_a(100);
        println!(
            "  gravity room press {press}: mode {:#04x}, scene {} {}, message {}, map {}",
            play.mode(),
            play.byte(SCENE_ID),
            play.byte(SCENE_STATE),
            play.byte(0x7E_071B),
            play.map()
        );
        if play.byte(SCENE_STATE) != 0 && play.byte(SCENE_ID) == 241 {
            started = true;
            break;
        }
    }
    assert!(
        started,
        "the operator starts its scene (leader {:?}, mode {:#04x}, scene {} {}, message {})",
        play.leader(),
        play.mode(),
        play.byte(SCENE_ID),
        play.byte(SCENE_STATE),
        play.byte(0x7E_071B)
    );
    // The selector offers 10 times first: A takes it, and the trial is a story battle.
    play.wait(120);
    assert!(play.mash_until(2_000, Play::in_battle), "the trial starts");
    let fought = play.fight("gravity-10");
    report(&mut play, "gravity trial 10x", &fought);
    assert!(!fought.game_over, "a trial is no Game Over");
    assert_eq!(fought.group, 131, "the 10 times trial's group");
    play.settle();
    play.note(format!("the gravity room: levels {before:?} -> {:?}", levels(&play)));
    assert!(play.hold_until(down(), 600, |p| p.map() == 65), "out of the ship");
    play.settle();

    // Scene 89, the attack: from the ship's door down to the street, east under the blocks to the square's column, then up into
    // the square on the avenue's east side (the designer's plan, `tools/mods/layouts/city-65.json`).
    assert!(
        play.walk_until(down(), 300, |p| p.leader().1 >= 496),
        "down to the street, at {:?}",
        play.leader()
    );
    assert!(
        play.walk_until(right(), 1_200, |p| p.leader().0 >= 840),
        "east to the square's column, at {:?}",
        play.leader()
    );
    assert!(
        play.hold_until(up(), 600, |p| p.byte(SCENE_STATE) != 0),
        "the attack starts, at {:?}",
        play.leader()
    );
    assert_eq!(play.byte(SCENE_ID), 89);
    assert!(play.mash_until(9_000, |p| p.flagx(21) && p.byte(SCENE_STATE) == 0 && p.mode() == 0));
    assert_eq!(play.stills, [1, 2], "the stills of the attack were shown");
    assert_eq!(play.map(), 66, "the ruined city");
    assert_eq!(play.order(), [1, 2, 3, 4, GOKU], "Yamcha is gone");

    // The way east of the ruined city is by its streets (the designer's plan, `tools/mods/layouts/ruins-66.json`): the party
    // arrives at the dirt road's end in the west and walks east along the main street to Tower Street's corner.
    assert!(
        play.walk_until(right(), 600, |p| p.leader().0 >= 248),
        "east along the main street, stopped at {:?}",
        play.leader()
    );

    // The random battles of the west zone (from the tenth column on): walk to and fro until four have been fought. A battle
    // may end in under a hundred frames: the game rolls a chance that the enemies run, from the two sides' average BP
    // (`01:F890`, the flag `$80` of `$0EA2`), and a party of level 60 meets weak groups.
    for round in 0..40 {
        if play.random.len() >= 4 {
            break;
        }
        let (pad, stop): (Joypad, fn(&Play) -> bool) = if round % 2 == 0 {
            (right(), |p| p.leader().0 >= 248)
        } else {
            (left(), |p| p.leader().0 <= 160)
        };
        play.walk_until(pad, 2_000, stop);
    }
    assert!(play.random.len() >= 4, "the zone gives random battles");
    let randoms = std::mem::take(&mut play.random);
    for (k, fought) in randoms.iter().enumerate() {
        assert!(!fought.game_over, "random battle {k}: a won battle");
        report(&mut play, &format!("random battle {k}"), fought);
    }
    assert_eq!(play.order(), [1, 2, 3, 4, GOKU], "the party after the random battles");

    // North up Tower Street, east along the top lane and down the street on the arena's side: the leader walks into Goku's
    // fight (scene 90) at the arena's north edge.
    play.walk_route(
        "the way to the arena",
        &[('r', 248), ('u', 136), ('r', 552), ('d', 280), ('r', 744), ('u', 264), ('r', 840)],
    );
    assert!(
        play.walk_until(down(), 3_000, |p| p.byte(SCENE_STATE) != 0 && p.byte(SCENE_ID) == 90),
        "Goku's fight starts, the leader stopped at {:?}",
        play.leader()
    );
    let goku_ki = play.record_of(GOKU).unwrap().5;
    assert!(play.mash_until(2_000, Play::in_battle));
    let fought = play.fight("goku-19");
    report(&mut play, "Goku against 19", &fought);
    assert!(!fought.game_over, "the story loss is no Game Over");
    assert_eq!(fought.rounds, 4, "four rounds are held");
    assert_eq!(fought.levels.len(), 1, "Goku fights alone");
    assert!(
        fought.units.iter().all(|&(id, unit)| id == GOKU && unit == 0),
        "Goku stays Goku: {:?}",
        fought.units
    );
    assert_eq!(fought.group, 123);

    // Scenes 91 and 92: Vegeta arrives, joins and fights alone.
    assert!(play.mash_until(6_000, |p| p.flagx(22)), "Goku's fight is over");
    assert!(play.mash_until(6_000, |p| p.flagx(23)), "Vegeta has arrived");
    assert!(play.stills.contains(&3), "the reveal's still was shown");
    assert!([11].iter().all(|id| play.stills.contains(id)), "the collapse was shown");
    assert!(play.mash_until(2_000, Play::in_battle), "Vegeta's fight starts");
    // He starts it as the Super Saiyan (`saiyan.next`), so there is no card to play: A is pressed now and then.
    let fought =
        play.fight_with("vegeta-19", |frame, _| Joypad { a: frame % 32 < 4, ..Joypad::default() });
    report(&mut play, "Vegeta against 19", &fought);
    play.note(format!("Vegeta against 19: Goku's ki before the fight {goku_ki}"));
    assert!(!fought.game_over, "Vegeta wins");
    assert_eq!(fought.levels.len(), 1, "Vegeta fights alone");
    assert_eq!(fought.units, [(VEGETA, SUPER_SAIYAN_VEGETA)], "Super Saiyan from the first frame");
    assert_eq!(fought.enemy_hp_end, 0, "Android 19 is beaten");
    assert!(play.mash_until(4_000, |p| p.flagx(24)), "the win is told");
    assert!(play.order().contains(&VEGETA), "Vegeta joined: {:?}", play.order());
    assert_eq!(play.record_of(VEGETA).map(|m| m.2), Some(VEGETA_UNIT), "Vegeta is himself again");

    // Scene 93, Goku is taken home, and scene 96 takes the party to the mountains.
    assert!(
        play.mash_until(12_000, |p| p.flagx(25)
            && p.map() == 67
            && p.byte(SCENE_STATE) == 0
            && p.mode() == 0),
        "the hunt begins in the mountains (map {}, mode {:#04x})",
        play.map(),
        play.mode()
    );
    assert!(play.stills.contains(&4), "Goku's still was shown");
    assert!(
        [12, 13].iter().all(|id| play.stills.contains(id)),
        "the Big Bang and Gero's flight were shown"
    );
    assert_eq!(play.order(), [1, 2, 3, 4, VEGETA], "Goku has left");
    play.note(format!("the mountains: leader at {:?}, levels {:?}", play.leader(), levels(&play)));

    // The mountains (the designer's plan, `tools/mods/layouts/mountains-67.json`): the path from the south-west corner east along the
    // south, up the east side, west along the middle and up the bridge's pass to the north corridor. A few random battles are
    // fought on purpose first (the slice's levels, and the balance of the lab's robots), along the south stretch.
    play.walk_route("the mountains, the start", &[('u', 664)]);
    let mut extra = 0;
    while play.random.len() < 4 && extra < 200 {
        extra += 1;
        let (pad, stop): (Joypad, fn(&Play) -> bool) = if extra % 2 == 1 {
            (right(), |p| p.leader().0 >= 340)
        } else {
            (left(), |p| p.leader().0 <= 150)
        };
        play.walk_until(pad, 2_000, stop);
    }
    let randoms = std::mem::take(&mut play.random);
    assert!(randoms.len() >= 4, "the mountains give random battles");
    for (k, fought) in randoms.iter().enumerate() {
        assert!(!fought.game_over, "mountain battle {k}: a won battle");
        report(&mut play, &format!("mountain battle {k}"), fought);
    }
    play.walk_route("the mountains, the south", &[('r', 344), ('u', 632), ('r', 488)]);
    play.walk_route(
        "the mountains, the north",
        &[('u', 600), ('r', 632), ('u', 440), ('l', 312), ('u', 184)],
    );
    // The north corridor, where the random battles are those of the lab's zone.
    assert!(
        play.walk_until(left(), 2_000, |p| p.byte(SCENE_STATE) != 0 && p.byte(SCENE_ID) == 97),
        "Gero's chase starts at {:?} (map {})",
        play.leader(),
        play.map()
    );
    let randoms = std::mem::take(&mut play.random);
    for (k, fought) in randoms.iter().enumerate() {
        assert!(!fought.game_over, "lab battle {k}: a won battle");
        report(&mut play, &format!("lab battle {k}"), fought);
    }

    // Scene 97: Gero runs at 45 percent of his HP, and Trunks drops in.
    let fought = play.fight("gero");
    report(&mut play, "the chase of Gero", &fought);
    assert!(!fought.game_over, "the chase is won");
    assert_eq!(fought.group, 124);
    // The length follows the game's random bytes: each hit Gero absorbs adds some thousand frames (9 300 to 20 200 seen).
    assert!(fought.frames < 24_000, "the chase is under 24 000 frames: {}", fought.frames);
    assert!(fought.enemy_hp_end > 0, "Gero is not beaten, he runs");
    assert!(play.mash_until(6_000, |p| p.flagx(27) && p.byte(SCENE_STATE) == 0 && p.mode() == 0));
    assert!(play.flagx(26));
    assert_eq!(play.order(), [1, 2, 3, 4, VEGETA, TRUNKS], "Trunks joined");
    let trunks = play.record_of(TRUNKS).expect("Trunks has a record");
    assert_eq!(trunks.2, 105, "Trunks' unit");
    assert!(trunks.1 >= 60, "Trunks' level {}", trunks.1);

    // The cave: from the corridor down to the cave mouth, then east along the cave to the lab's door.
    play.walk_route("to the cave's mouth", &[('d', 200), ('l', 152)]);
    assert!(
        play.walk_until(up(), 1_000, |p| p.map() == 68),
        "the cave's mouth (map {})",
        play.map()
    );
    play.settle();
    assert_eq!(play.map(), 68);
    play.randoms("mountain road to the cave");
    // Down Gero's lab: the cave, the robot hangar (108; the workshop's cabinet), research (128, the Proto Android), the
    // awakening.
    play.door("the lab's door", [640, 288, 16, 32], 77);
    play.through("the hangar wakes", 6_000, |p| p.flagx(46));
    let medkits = play.item_count(41);
    play.meet("the cabinet", [128, 368, 16, 32], 146);
    play.through("the cabinet", 3_000, |p| p.flagx(54));
    assert_eq!(play.item_count(41), medkits + 1, "a Medkit in the cabinet");
    play.door("down to research", [720, 208, 32, 32], 78);
    play.randoms("hangar");
    play.meet("the computer", [432, 128, 128, 192], 128);
    play.through("the computer", 12_000, |p| p.flagx(44));
    assert!(play.stills.contains(&21), "the computer's still was shown");
    play.meet("the side room", [480, 320, 48, 48], 138);
    play.through("the warning", 3_000, |_| true);
    let (senzu, armor) = (play.item_count(40), play.item_count(42));
    play.meet("the Proto Android", [448, 416, 112, 64], 129);
    let fought = play.fight("proto-android");
    report(&mut play, "the Proto Android", &fought);
    assert!(!fought.game_over, "the boss is beaten");
    assert_eq!(fought.group, 155);
    assert!(fought.frames < 36_000, "the boss is under 36 000 frames: {}", fought.frames);
    play.through("the locker", 9_000, |p| p.flagx(45));
    assert_eq!((play.item_count(40), play.item_count(42)), (senzu + 1, armor + 1), "the locker");
    play.door("on to the awakening", [720, 208, 32, 32], 69);
    play.randoms("research");

    // Scenes 98 and 99: the awakening, Gero's death, the remote, the lab blown up; the mountain road.
    assert!(play.mash_until(9_000, |p| p.flagx(28)), "the androids wake");
    assert!(play.stills.contains(&5), "the pods' still was shown");
    assert!([14].iter().all(|id| play.stills.contains(id)), "Gero at the switch was shown");
    assert!(
        play.mash_until(9_000, |p| p.flagx(29) && p.map() == 70),
        "the lab is blown up and the road is reached (map {})",
        play.map()
    );
    assert!(play.stills.contains(&6), "the blast's still was shown");

    // Scene 100: Eighteen against Vegeta, a story loss (the card is played as in the fight with Nineteen).
    assert!(play.mash_until(6_000, Play::in_battle), "Eighteen's fight starts");
    let mut player = CardPlayer::new(5);
    let fought = play.fight_with("eighteen", |frame, phase| player.pad(frame, phase));
    report(&mut play, "Eighteen against Vegeta", &fought);
    assert!(!fought.game_over, "the story loss is no Game Over");
    assert_eq!(fought.group, 125);
    assert_eq!(fought.levels.len(), 1, "Vegeta fights alone");
    play.note(format!(
        "Eighteen against Vegeta: {} turns taken by the player; {}",
        player.turns,
        if fought.enemy_hp_end == 0 {
            "WON (the other way of the story)"
        } else {
            "lost, as the story has it"
        }
    ));
    assert!(play.mash_until(6_000, |p| p.flagx(30)), "Vegeta's arm is broken");
    assert_eq!(play.record_of(VEGETA).map(|m| m.2), Some(VEGETA_UNIT), "Vegeta is himself again");

    // Scene 101: Seventeen and Sixteen against the party but for Vegeta, a story loss.
    assert!(play.mash_until(6_000, Play::in_battle), "Seventeen's fight starts");
    let fought = play.fight("seventeen-sixteen");
    report(&mut play, "the party against 17 and 16", &fought);
    assert!(!fought.game_over, "the story loss is no Game Over");
    assert_eq!(fought.group, 126);
    assert_eq!(fought.levels.len(), 5, "the party but for Vegeta fights");
    play.note(format!(
        "the party against 17 and 16: {}",
        if fought.enemy_hp_end == 0 {
            "WON (the other way of the story)"
        } else {
            "lost, as the story has it"
        }
    ));
    assert!(play.mash_until(6_000, |p| p.flagx(31)), "the party has lost");

    // Scene 102: Krillin is spared, Yajirobe comes and the party goes on to the countryside (scene 103).
    assert!(
        play.mash_until(14_000, |p| p.flagx(32)
            && p.map() == 71
            && p.byte(SCENE_STATE) == 0
            && p.mode() == 0),
        "the countryside is reached (map {}, mode {:#04x})",
        play.map(),
        play.mode()
    );
    assert!(play.stills.contains(&7), "Krillin's still was shown");
    assert!(
        [15, 16, 17].iter().all(|id| play.stills.contains(id)),
        "the broken arm, the road and the leaving were shown"
    );
    assert_eq!(play.order(), [1, 2, 3, 4, VEGETA, TRUNKS], "the party on the farm road");
    // The scene gives the medicine when the bag has room, and Trunks carries it when the bag is full (`item.room`, scene 103):
    // the battles' loot (robot parts) can fill the 24 places before the arrival, and either way scene 114 takes it.
    let held = play.item_count(43);
    let full = play.byte(ITEM_COUNT) == 24;
    assert!(
        held == 1 || (held == 0 && full),
        "Trunks gave the heart medicine, or carries it for a full bag: {held} in a bag of {}",
        play.byte(ITEM_COUNT)
    );
    play.note(format!(
        "the medicine: {}",
        if held == 1 { "in the bag" } else { "with Trunks (the bag is full)" }
    ));
    play.note(format!(
        "the countryside: leader at {:?}, levels {:?}, zeni {}",
        play.leader(),
        levels(&play),
        play.zeni()
    ));

    // The countryside (the designer's plan, `tools/mods/layouts/countryside-71.json`): round the fenced glade in the south-west to the
    // Senzu bean in the grass (scene 112), then east along the south of the map, with the random battles of its zone, to the shop's
    // door under the farm buildings of the south.
    // The loot of the battles so far can fill the bag, and a full bag leaves the bean in the grass for later (`item.room`).
    play.sell_loot("the countryside");
    let senzu = play.item_count(40);
    play.walk_route("to the bean", &[('d', 536), ('r', 360), ('d', 600)]);
    assert!(
        play.walk_until(left(), 1_000, |p| p.byte(SCENE_STATE) != 0 && p.byte(SCENE_ID) == 112),
        "the bean's scene starts at {:?} (map {})",
        play.leader(),
        play.map()
    );
    assert!(play.mash_until(2_000, |p| p.byte(SCENE_STATE) == 0 && p.mode() == 0));
    assert_eq!(play.item_count(40), senzu + 1, "a Senzu bean was found");
    play.walk_route("to the south row", &[('d', 600), ('r', 200), ('d', 632)]);
    for round in 0..200 {
        if play.random.len() >= 3 {
            break;
        }
        let (pad, stop): (Joypad, fn(&Play) -> bool) = if round % 2 == 0 {
            (right(), |p| p.leader().0 >= 500)
        } else {
            (left(), |p| p.leader().0 <= 210)
        };
        play.walk_until(pad, 2_000, stop);
    }
    let randoms = std::mem::take(&mut play.random);
    assert!(randoms.len() >= 3, "the countryside gives random battles");
    for (k, fought) in randoms.iter().enumerate() {
        assert!(!fought.game_over, "countryside battle {k}: a won battle");
        assert!(
            (1..=5).contains(&fought.enemies.len()),
            "countryside battle {k}: one to five enemies"
        );
        report(&mut play, &format!("countryside battle {k}"), fought);
    }
    assert!(
        play.walk_until(right(), 2_000, |p| p.leader().0 >= 520),
        "east along the south row, at {:?}",
        play.leader()
    );
    play.walk_route("to the shop", &[('u', 456), ('l', 472)]);
    assert!(
        play.walk_until(up(), 1_000, |p| p.map() == 74),
        "the shop's door, at {:?} (map {})",
        play.leader(),
        play.map()
    );
    play.settle();

    // The shop: walk up to the keeper, talk, BUY, the first row (a Medkit at the shop's price).
    // The keeper stands behind the counter (x 264, y 188): the party walks to its column and up against the counter.
    assert!(
        play.walk_until(right(), 600, |p| p.leader().0 >= 262),
        "to the keeper's column, at {:?}",
        play.leader()
    );
    assert!(
        play.walk_until(up(), 600, |p| p.leader().1 <= 240),
        "up to the counter, at {:?}",
        play.leader()
    );
    play.hold_until(up(), 200, |_| false);
    play.wait(10);
    play.sell_loot("the countryside's shop");
    let (zeni, medkits) = (play.zeni(), play.item_count(41));
    play.press_a(60);
    play.press_a(250);
    play.press_a(200);
    assert_eq!(play.byte(SHOP_STEP), 7, "the Buy list is open");
    play.press_a(250);
    assert_eq!(play.zeni(), zeni - 30, "a Medkit costs the shop's 30");
    assert_eq!(play.item_count(41), medkits + 1, "the Medkit is in the bag");
    play.note(format!("the shop: bought a Medkit, zeni {} -> {}", zeni, play.zeni()));
    for _ in 0..8 {
        if play.byte(SHOP_MODE) == 0 && play.byte(FIELD_STATE) == 0 && play.map() == 74 {
            break;
        }
        play.press_b(100);
    }
    assert_eq!(play.byte(SHOP_MODE), 0, "the shop is closed");
    // The way out: south, the mat in the same column.
    play.settle();
    assert!(
        play.hold_until(down(), 1_500, |p| p.map() == 71),
        "out of the shop, map {}, leader {:?}, mode {:#04x}, scene {}",
        play.map(),
        play.leader(),
        play.mode(),
        play.byte(SCENE_STATE)
    );
    play.settle();

    // Before Goku is up: the road east is locked (142) and the path south has a word (145).
    play.meet("the road east", [1000, 184, 24, 48], 142);
    play.through("not east yet", 3_000, |p| p.map() == 71);
    play.meet("the path south", [896, 736, 32, 32], 145);
    play.through("not south yet", 3_000, |p| p.map() == 71);
    play.randoms("countryside");

    // Goku's house: scene 114 takes the medicine and the party flies to Kame House (115).
    play.go("to Goku's house", [384, 112, 16, 48]);
    play.hold_until(up(), 200, |p| p.map() == 73);
    play.through("to Kame House", 20_000, |p| p.flagx(53) && p.map() == 81);
    play.randoms("to Goku's house");
    assert!(play.flagx(41), "Goku is at Kame House");
    assert_eq!(play.item_count(43), 0, "the medicine is used up");
    assert!(play.stills.contains(&22), "Kame House's still was shown");
    assert!(!play.order().contains(&GOKU), "Goku sleeps: {:?}", play.order());
    play.talk("roshi", (roshi.0, roshi.1), 16);
    play.door("into Kame House", [368, 208, 32, 32], 82);
    play.talk("chichi", (chichi.0, chichi.1), 16);
    play.door("out of Kame House", [240, 352, 32, 32], 81);

    // The jetty to the farm village (116), its shop, the looters (117).
    play.meet("the jetty", [368, 464, 32, 32], 120);
    play.through("the farm village", 12_000, |p| p.map() == 79 && p.flagx(47));
    play.door("the village's shop", [232, 224, 24, 40], 124);
    play.buy_a_medkit("the village's shop", 264);
    play.door("out of the village's shop", [240, 352, 32, 32], 79);
    play.meet("the looters", [624, 352, 32, 64], 117);
    play.fixed("farm-looters", 156, 42);
    play.door("to the market town", [752, 352, 16, 64], 80);
    play.randoms("farm village");

    // The market town (118), its shop, the robot (119) and Chi-Chi's call (121): Goku recovers (104).
    play.through("the market town", 9_000, |p| p.flagx(48));
    assert!(play.stills.contains(&23), "the pickup's still was shown");
    play.door("the town's shop", [112, 256, 16, 25], 125);
    play.buy_a_medkit("the town's shop", 232);
    play.door("out of the town's shop", [240, 352, 32, 32], 80);
    play.meet("the robot", [592, 384, 32, 80], 119);
    play.fixed("town-robot", 157, 43);
    play.meet("Chi-Chi calls", [736, 384, 32, 80], 121);
    play.through("Goku has recovered", 20_000, |p| p.flagx(33) && p.map() == 82);
    play.randoms("market town");
    assert!(play.order().contains(&GOKU), "Goku is back: {:?}", play.order());
    assert!(play.stills.contains(&18), "Goku waking was shown");
    play.door("out of Kame House", [240, 352, 32, 32], 81);

    // The jetty leads to the old town now: the first look (105), the cape (111), the shop, the looters (122).
    play.meet("the jetty, Goku up", [368, 464, 32, 32], 120);
    play.through("the old town", 12_000, |p| p.map() == 72 && p.flagx(34));
    assert!(play.stills.contains(&8), "the old street's still was shown");
    play.meet("the cape's corner", [64, 128, 48, 48], 111);
    play.through("the cape", 3_000, |p| p.flagx(39));
    assert_eq!(play.item_count(46), 1, "the weighted cape was found");
    play.door("the old town's shop", [128, 256, 26, 40], 126);
    play.buy_a_medkit("the old town's shop", 248);
    play.door("out of the old town's shop", [240, 352, 32, 32], 72);
    play.door("the dome house", [100, 464, 24, 40], 75);
    play.door("out of the house", [240, 352, 32, 32], 72);
    play.meet("the old town's looters", [384, 288, 32, 112], 122);
    play.fixed("old-town-looters", 158, 51);

    // The east edge: Karin's Tower (123, 124), three Senzu beans (125), the Lookout and Piccolo's fusion (106).
    play.meet("the east edge", [736, 320, 32, 80], 123);
    play.through("the tower's foot", 6_000, |p| p.map() == 83);
    play.randoms("old town");
    play.sell_loot("the tower's foot");
    let senzu = play.item_count(40);
    play.meet("the tower", [416, 128, 32, 48], 124);
    play.through("Piccolo has fused", 30_000, |p| p.flagx(35) && p.map() == 72);
    assert!(play.flagx(49), "Karin gave the beans");
    assert_eq!(play.item_count(40), senzu + 3, "three Senzu beans");
    for still in [24, 19, 9] {
        assert!(play.stills.contains(&still), "still {still} was shown: {:?}", play.stills);
    }
    let piccolo = play.record_of(2).expect("Piccolo");
    assert_eq!(piccolo.2, 121, "Piccolo is the fused unit");
    play.note(format!(
        "Piccolo with Kami: level {}, HP {}/{}, BP {}",
        piccolo.1, piccolo.3, piccolo.5, piccolo.6
    ));
    play.snap("fused");

    // Seventeen waits in the south-east: Piccolo alone, held five rounds or brought to 40 percent.
    play.meet("Seventeen", [560, 480, 96, 80], 107);
    let fought = play.fight("seventeen");
    report(&mut play, "Piccolo against 17", &fought);
    assert!(!fought.game_over, "the fight with 17 is no Game Over");
    assert_eq!(fought.group, 130);
    assert_eq!(fought.levels.len(), 1, "Piccolo fights alone");

    // Bulma's call (126), the woods, the time machine (127) and the end of the chapter.
    play.through("Bulma calls", 20_000, |p| p.flagx(36) && p.map() == 85);
    assert!(play.end.is_none(), "the chapter goes on after the fight");
    play.talk("bulma", (bulma.0, bulma.1), 16);
    play.meet("the time machine", [560, 240, 96, 40], 127);
    play.through("the end", 30_000, |p| p.end.is_some());
    play.randoms("woods");
    assert!(play.flagx(50), "the machine is found");
    for still in [25, 10, 20] {
        assert!(play.stills.contains(&still), "still {still} was shown: {:?}", play.stills);
    }
    assert_eq!(play.map(), 85, "the party stays in the woods");
    let end = play.end.take();
    let (save, party_levels, order) = end.expect("the chapter's end is reported");
    assert_eq!(order, [1, 2, 3, 4, VEGETA, TRUNKS, GOKU], "the party at the end");
    assert!(party_levels.iter().all(|&level| level <= 82), "the end's levels: {party_levels:?}");
    let save = save.expect("an end save");
    let file = SaveFile::from_bytes(&save.sram).unwrap();
    let slot = file.slot(0).unwrap();
    for member in &order {
        assert!(
            slot.record(*member).unwrap().level() >= 60,
            "the end save keeps the levels of {member}"
        );
    }
    play.note(format!("end: party levels {party_levels:?}, saved party {:?}", slot.party()));
    play.door("out of the woods", [0, 224, 24, 80], 72);
    if let Some(look) = play.look.as_ref() {
        look.finish();
    }
}
