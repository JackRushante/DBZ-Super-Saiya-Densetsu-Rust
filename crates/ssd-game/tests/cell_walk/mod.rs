//! The walker of the "Perfect Cell" real-game tests: the chapter booted into its start, walked, talked to and fought
//! with a player's input.

#![allow(dead_code)]

pub mod fights;

use crate::{look, nav};
use fights::{Driver, Fighter, Hit, Outcome, Row};
use ssd_catalogue::Game;
use ssd_game::mods::chapter::{CHAPTER_END_TAG, CHAPTER_ROAM_TAG, chapter_end_events};
use ssd_game::mods::state;
use ssd_menus::mods_state::{ModState, ModsSidecar};
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio, Stopped,
    Stops,
};
use std::path::PathBuf;

pub const GAME_MODE: usize = 0x24;
pub const GAME_OVER: u8 = 0x0D;
pub const BATTLE: u8 = 0x02;
pub const MAP_ID: u32 = 0x7E_01A0;
pub const LEADER: u32 = 0x7E_01A2;
pub const SCENE_STATE: u32 = 0x7E_1648;
pub const SCENE_ID: u32 = 0x7E_01D8;
pub const PARTY: u32 = 0x7E_0B00;
pub const PARTY_ORDER: u32 = 0x7E_0190;
pub const PARTY_COUNT: u32 = 0x7E_01BB;
/// The bag: its entries (one each, the object first), their number, and the money; the shop machine's step and mode.
pub const ITEM_LIST: u32 = 0x7E_0100;
pub const ITEM_COUNT: u32 = 0x7E_01B2;
pub const ZENI: u32 = 0x7E_01B4;
/// The state word of each entry of the bag, which moves with its entry.
pub const ITEM_EXTRA: u32 = 0x7E_2BA0;
pub const SHOP_MODE: u32 = 0x7E_07AF;
pub const SHOP_STEP: u32 = 0x7E_07B0;
pub const FIELD_STATE: u32 = 0x7E_0025;
pub const ENEMIES: u32 = 0x7E_0E00;
/// The story battle in progress (`mods::story_battle`): its marker, and the rounds gone by.
pub const STORY: u32 = 0x7F_F980;
pub const STORY_ROUNDS: u32 = STORY + 7;
/// The chapter's extended flags.
pub const FLAGX: u32 = state::FLAGS;

/// The characters of the chapter's party: Gohan, Krillin, Piccolo, Tien, Yamcha, Goku and Vegeta by their ids.
pub const GOKU: u8 = 0;
pub const YAMCHA: u8 = 5;
pub const VEGETA: u8 = 7;
pub const TRUNKS: u8 = 9;
pub const SUPER_SAIYAN_VEGETA: u8 = 75;
pub const VEGETA_UNIT: u8 = 80;

pub fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// The play: the machine on the image of the chapter's session, with its save in the cartridge.
pub struct Play {
    pub machine: Machine,
    pub states: Option<PathBuf>,
    /// What the play measured, printed at the end.
    pub notes: Vec<String>,
    /// The random battles met on the way: the fight and the map's zone they came from.
    pub random: Vec<Fought>,
    /// The ids of the stills seen at full strength.
    pub stills: Vec<u8>,
    /// The share (percent) the next battle's first enemy is brought down to as it starts.
    pub weaken: Option<u32>,
    /// The end of the chapter, once reported: its end save, the party's levels and its order at that frame.
    pub end: Option<(Option<ssd_game::mods::chapter::EndSave>, Vec<u8>, Vec<u8>)>,
    /// The mod state of the start's sidecar.
    pub mod_state: ModState,
    /// The captured frames and their checks (`SSD_FRAMES`, [`look`]).
    pub look: Option<look::Look>,
    /// The ways over the pack's maps.
    pub nav: nav::Nav,
    /// Where the Classic picture is written every [`CLASSIC_EVERY`] frames and when asked (`SSD_CLASSIC`).
    pub classic: Option<PathBuf>,
    /// Who plays the battles (`SSD_PLAY_DRIVER`), and what each story fight was ([`fights::print_table`]).
    pub driver: Driver,
    pub table: Vec<Row>,
    /// Which run of the game's random numbers a fight played again takes ([`Play::load_before`]).
    pub run: u32,
    /// The machine's state as each story fight began (before its battle starts), to play it again.
    pub fight_states: Vec<(String, Vec<u8>)>,
    /// What the frame just run met: the rounds that ended and the actions that reached the hit step.
    marks: Vec<Mark>,
    /// The units of the pack that absorb ki attacks (`absorbs_ki`).
    pub absorbers: Vec<u8>,
}

/// A stop of the frame just run.
#[derive(Debug, Clone, Copy)]
enum Mark {
    Round,
    Hit(Hit),
}

/// The battle's messages of a drain and of a fighter who cannot move.
const DRAIN_MESSAGE: u16 = 84;
const STUN_MESSAGE: u16 = 85;
/// Frames between two Classic pictures.
const CLASSIC_EVERY: u64 = 600;

/// What a battle looked like from the outside.
#[derive(Debug, Default)]
pub struct Fought {
    pub frames: u32,
    pub rounds: u8,
    pub group: u8,
    /// The times the game waited for the player's choice (a turn of the party's fighters each).
    pub menus: u32,
    /// The times the battle message "drained" (84) came up: the absorbing android at work.
    pub drained: u32,
    /// The lowest HP the party's first fighter had, and the enemies' HP at the end.
    pub low_hp: u16,
    pub enemy_hp_end: u32,
    /// The party's levels, and the enemies' (maximum HP, BP) at the battle's first frame.
    pub levels: Vec<u8>,
    /// The party's whole BP at that frame, by slot.
    pub party_bp: Vec<u64>,
    pub enemies: Vec<(u16, u64)>,
    /// The units the party's records had, at any frame, by character.
    pub units: Vec<(u8, u8)>,
    /// A Super Saiyan's transformation (`mods::super_saiyan`), when one was shown: its first frame, and the enemies' HP
    /// together at its first and last.
    pub transformed: Option<(u32, u32, u32)>,
    pub game_over: bool,
}

/// What a play changes in the chapter's start: [`Play::start_with`].
#[derive(Default)]
pub struct Setup<'a> {
    /// The script of the opening scene (82), in place of the chapter's.
    pub opening: Option<&'a str>,
    /// The first part's last scene (87) stays as the pack has it, in place of an empty one.
    pub keep_passage: bool,
    /// The level the party starts at, in place of the chapter's.
    pub level: Option<u8>,
    /// A change of the pack before it is built (a test's own scene, a unit's single move).
    pub edit: Option<&'a dyn Fn(&mut ssd_mod::Pack)>,
}

impl Play {
    pub fn start(opening: Option<&str>) -> Self {
        Self::start_with(Setup { opening, ..Setup::default() })
    }

    pub fn start_with(setup: Setup<'_>) -> Self {
        let opening = setup.opening;
        let rom = rom();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
        let mut pack = ssd_mod::Pack::open(&dir).expect("the pack opens");
        if let Some(script) = opening {
            let file = "scenes/082-cell-intro.scene".to_owned();
            assert!(pack.files.insert(file, script.as_bytes().to_vec()).is_some());
            // A walk of one place goes on after its story: the end of the first part (scene 87) is left out.
            if !setup.keep_passage {
                let file = "scenes/087-cell-slice-end.scene".to_owned();
                assert!(
                    pack.files
                        .insert(
                            file,
                            b"scene none:
    end
"
                            .to_vec()
                        )
                        .is_some()
                );
            }
        }
        if let Some(edit) = setup.edit {
            edit(&mut pack);
        }
        let packs = [pack];
        let options =
            ssd_mod::CheckOptions { chapter: Some("cell".to_owned()), ..Default::default() };
        if let Err(errors) = ssd_mod::check_set(&rom, &packs, options) {
            panic!("the pack is refused (its art: tools/mods/story-art.py): {errors:?}");
        }
        let built = ssd_mod::build(&rom, &packs, Some("cell")).unwrap();
        let absorbers = fights::absorbers(&packs[0]);
        let look = look::Look::from_env("cell", &rom, &built, &dir);
        let image = built.bytes;
        let nav = nav::Nav::new(&rom, &packs[0], Some("cell"));
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let mut chapter = chapters.iter().find(|c| c.id == "cell").expect("the chapter").clone();
        if let Some(level) = setup.level {
            for member in &mut chapter.party {
                member.level = Some(level);
            }
        }
        let chapter = &chapter;
        let objects = ssd_mod::pack_objects(&packs, Some("cell")).unwrap();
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
        machine.set_breakpoint(fights::ROUND_OVER);
        machine.set_breakpoint(fights::HIT_STEP);
        machine.set_breakpoint(fights::MOVE_CHOSEN);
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
            weaken: None,
            end: None,
            classic: std::env::var_os("SSD_CLASSIC").map(|dir| {
                std::fs::create_dir_all(&dir).unwrap();
                PathBuf::from(dir)
            }),
            mod_state,
            look,
            nav,
            driver: Driver::from_env(),
            table: Vec::new(),
            run: 0,
            fight_states: Vec::new(),
            marks: Vec::new(),
            absorbers,
        }
    }

    /// What the menu driver does when the save is bound: the sidecar's state goes into the work RAM, so that the wide-BP
    /// block is live.
    pub fn bind_sidecar(&mut self) {
        let events = ssd_game::mods::state::apply_events(&self.mod_state);
        for event in events {
            if let HostEvent::Wram { address, bytes } = event {
                self.machine.write_wram(address, &bytes).unwrap();
            }
        }
    }

    /// The game's own picture of this frame, when `SSD_CLASSIC` asks for them.
    pub fn picture(&self, name: &str) {
        let Some(dir) = &self.classic else { return };
        let frame = self.machine.frame();
        let rgba: Vec<u8> =
            frame.pixels.iter().flat_map(|color| [color.r, color.g, color.b, 255]).collect();
        let png = ssd_hd::png::encode_rgba_compressed(
            frame.size.width,
            frame.size.height,
            &rgba[..(frame.size.width * frame.size.height * 4) as usize],
        );
        let at = self.machine.frame_count();
        std::fs::write(dir.join(format!("f{at:07}-{name}.png")), png).unwrap();
    }

    pub fn step(&mut self, pad: Joypad) {
        // The breakpoints stop the frame at a round's end and at a hit: what they show is kept for the fight's row.
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        self.marks.clear();
        loop {
            match self.machine.run(&stops, &mut |_| pad, &mut NullAudio, 1).unwrap() {
                Stopped::Breakpoint { key } if key == fights::ROUND_OVER => {
                    self.marks.push(Mark::Round);
                }
                Stopped::Breakpoint { key } if key == fights::MOVE_CHOSEN => self.take_form_card(),
                Stopped::Breakpoint { .. } => {
                    let active = self.byte(fights::ACTIVE_SIDE);
                    let enemy = active & 1 != 0;
                    let side = if enemy { fights::SIDE_B } else { fights::SIDE_A };
                    let damage = self.bytes(fights::DAMAGE, 3);
                    // A counter-attack (bit 1) strikes with the plain blow.
                    let command = if active & 2 != 0 { 0 } else { self.byte(side + 0x12) };
                    self.marks.push(Mark::Hit(Hit {
                        enemy,
                        who: self.byte(side + if enemy { 0x01 } else { 0x1C }),
                        command,
                        landed: self.byte(fights::HIT_FLAG) != 0,
                        damage: u32::from_le_bytes([damage[0], damage[1], damage[2], 0]),
                    }));
                }
                _ => break,
            }
        }
        if self.machine.frame_count().is_multiple_of(CLASSIC_EVERY) {
            self.picture("every");
        }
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
                HostEvent::App { tag, .. }
                    if (tag == CHAPTER_ROAM_TAG || tag == CHAPTER_END_TAG)
                        && self.end.is_none() =>
                {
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

    /// The sensible player's own choice over Auto's: a Vegeta or a Trunks in his base form takes his form's card.
    fn take_form_card(&mut self) {
        if self.driver != Driver::Sensible {
            return;
        }
        let record = PARTY + u32::from(self.machine.cpu_registers().y);
        if !fights::BASE_UNITS.contains(&self.byte(record + 1)) {
            return;
        }
        let at = self.bytes(fights::COMMAND_LIST, 3);
        let list = u32::from_le_bytes([at[0], at[1], at[2], 0]);
        let slots = u32::from(self.machine.peek(list).unwrap_or(0));
        let card = (1..slots).find(|slot| {
            self.machine.peek(list + 1 + slot).is_some_and(|c| fights::FORM_CARDS.contains(&c))
        });
        if let Some(slot) = card {
            let slot = [slot as u8];
            self.machine.write_wram(fights::CHOSEN, &slot).unwrap();
            self.machine.write_wram(record + 0x12, &slot).unwrap();
        }
    }

    pub fn wait(&mut self, frames: u32) {
        for _ in 0..frames {
            self.step(Joypad::default());
        }
    }

    pub fn bytes(&self, address: u32, len: usize) -> Vec<u8> {
        let at = (address - 0x7E_0000) as usize;
        self.machine.wram()[at..at + len].to_vec()
    }

    pub fn byte(&self, address: u32) -> u8 {
        self.bytes(address, 1)[0]
    }

    pub fn word(&self, address: u32) -> u16 {
        let b = self.bytes(address, 2);
        u16::from_le_bytes([b[0], b[1]])
    }

    /// The money of the party.
    pub fn zeni(&self) -> u16 {
        self.word(ZENI)
    }

    /// How many of `object` the bag holds: the game's item list has one entry for each object, two bytes each.
    pub fn item_count(&self, object: u8) -> usize {
        (0..u32::from(self.byte(ITEM_COUNT)))
            .filter(|&k| self.byte(ITEM_LIST + 2 * k) == object)
            .count()
    }

    /// The player sells what the battles left (the play never opens a menu to do it): the bag keeps the chapter's own
    /// objects (a Senzu bean, a Medkit, an Armor, the remote, the cape). A full bag (24) refuses a purchase and a gift.
    pub fn sell_loot(&mut self, at: &str) {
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
    pub fn press_a(&mut self, after: u32) {
        for _ in 0..4 {
            self.step(Joypad { a: true, ..Joypad::default() });
        }
        self.wait(after);
    }

    /// A press of B, the same way.
    pub fn press_b(&mut self, after: u32) {
        for _ in 0..4 {
            self.step(Joypad { b: true, ..Joypad::default() });
        }
        self.wait(after);
    }

    pub fn mode(&self) -> u8 {
        self.machine.wram()[GAME_MODE]
    }

    pub fn in_battle(&self) -> bool {
        // The battle's modes: its start (2), the fight (4) and its end ($0C).
        matches!(self.mode() & 0x7F, BATTLE | 0x04 | 0x0C)
    }

    pub fn map(&self) -> u8 {
        self.byte(MAP_ID)
    }

    pub fn leader(&self) -> (u16, u16) {
        (self.word(LEADER), self.word(LEADER + 2))
    }

    pub fn flagx(&self, flag: usize) -> bool {
        self.bytes(state::FLAGS_MARKER_AT, 4) == state::FLAGS_MARKER
            && self.byte(FLAGX + (flag / 8) as u32) & (1 << (flag % 8)) != 0
    }

    /// The party's order (character ids) and the records.
    pub fn order(&self) -> Vec<u8> {
        let order = self.bytes(PARTY_ORDER, 16);
        let end = order.iter().position(|&id| id == 0xFF).unwrap_or(order.len());
        order[..end].to_vec()
    }

    /// The record of the party's `slot`: (character, level, unit, HP, KI, max HP, the whole BP).
    pub fn member(&self, slot: u32) -> (u8, u8, u8, u16, u16, u16, u64) {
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

    pub fn record_of(&self, character: u8) -> Option<(u8, u8, u8, u16, u16, u16, u64)> {
        (0..u32::from(self.byte(PARTY_COUNT)))
            .map(|slot| self.member(slot))
            .find(|m| m.0 == character)
    }

    /// The party's fighters as the records hold them now.
    pub fn fighters(&self) -> Vec<Fighter> {
        (0..u32::from(self.byte(PARTY_COUNT)))
            .map(|slot| {
                let at = PARTY + 0x20 * slot;
                Fighter {
                    character: self.byte(at + 0x1C),
                    hp: self.word(at + 3),
                    ki: self.word(at + 5),
                    max_hp: self.word(at + 0x0A),
                    max_ki: self.word(at + 0x0C),
                }
            })
            .collect()
    }

    pub fn snap(&self, name: &str) {
        if let Some(dir) = &self.states {
            // The file name carries the machine's frame, the frame `xtask shots --state-in` runs on from.
            let frame = self.machine.frame_count();
            std::fs::write(dir.join(format!("{name}@{frame}.state")), self.machine.save_state())
                .unwrap();
        }
    }

    pub fn note(&mut self, line: String) {
        println!("{line}");
        self.notes.push(line);
    }

    /// Presses A now and then until `done`, at most `frames` frames; whether it came.
    pub fn mash_until(&mut self, frames: u32, done: impl Fn(&Self) -> bool) -> bool {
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
    pub fn hold_until(&mut self, pad: Joypad, frames: u32, done: impl Fn(&Self) -> bool) -> bool {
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
    pub fn walk_until(&mut self, pad: Joypad, frames: u32, done: impl Fn(&Self) -> bool) -> bool {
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
    pub fn walk_route(&mut self, what: &str, legs: &[(char, u16)]) {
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
    pub fn go(&mut self, what: &str, goal: nav::Rect) -> Joypad {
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
    pub fn door(&mut self, what: &str, goal: nav::Rect, map: u8) {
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
    pub fn meet(&mut self, what: &str, goal: nav::Rect, scene: u8) {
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
    pub fn through(&mut self, what: &str, frames: u32, done: impl Fn(&Self) -> bool) {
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
    pub fn talk(&mut self, what: &str, (x, y): (u16, u16), below: u16) {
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

    /// Talks and chooses Buy: A until the list is open (a greeting of two pages takes one press more).
    pub fn open_buy_list(&mut self, what: &str) {
        self.press_a(60);
        for _ in 0..4 {
            self.press_a(250);
            if self.byte(SHOP_STEP) == 7 {
                return;
            }
        }
        panic!("{what}: the Buy list does not open (step {})", self.byte(SHOP_STEP));
    }

    /// At a shop's counter, under the keeper at `x`: Buy, the first row (a Medkit at 30), and out of the menu.
    pub fn buy_a_medkit(&mut self, what: &str, x: u16) {
        self.go(what, [x - 4, 236, 8, 8]);
        self.hold_until(up(), 200, |_| false);
        self.wait(10);
        self.sell_loot(what);
        let (zeni, medkits, map) = (self.zeni(), self.item_count(41), self.map());
        self.open_buy_list(what);
        self.press_a(250);
        assert_eq!(self.zeni(), zeni - 30, "{what}: a Medkit costs 30");
        assert_eq!(self.item_count(41), medkits + 1, "{what}: the Medkit is in the bag");
        self.note(format!("{what}: bought a Medkit, zeni {zeni} -> {}", self.zeni()));
        self.leave_shop(what, map);
    }

    /// B until the shop is closed and the field of `map` is back.
    pub fn leave_shop(&mut self, what: &str, map: u8) {
        for _ in 0..12 {
            if self.byte(SHOP_MODE) == 0 && self.byte(FIELD_STATE) == 0 && self.map() == map {
                break;
            }
            self.press_b(100);
        }
        assert_eq!(self.byte(SHOP_MODE), 0, "{what}: the shop is closed");
        self.settle();
    }

    /// The random battles met since the last call, all won and none too long.
    pub fn randoms(&mut self, place: &str) {
        for (k, fought) in std::mem::take(&mut self.random).iter().enumerate() {
            assert!(!fought.game_over, "{place} battle {k}: a won battle");
            report(self, &format!("{place} battle {k}"), fought);
            assert!(fought.frames < 20_000, "{place} battle {k}: {} frames", fought.frames);
        }
    }

    /// A fixed fight that the scene running starts: won, and told.
    pub fn fixed(&mut self, what: &str, group: u8, flag: usize) {
        let fought = self.fight(what);
        report(self, what, &fought);
        assert!(!fought.game_over, "{what}: won");
        assert_eq!(fought.group, group, "{what}");
        self.through(what, 12_000, |p| p.flagx(flag));
        self.note(format!("{what}: levels {:?}, zeni {}", levels(self), self.zeni()));
    }

    /// Presses A until the field has been steady (mode 0, no scene) for 90 frames: the results, the level-ups and the way
    /// back from a battle.
    pub fn settle(&mut self) {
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

    /// Plays the battle that has begun (or begins within 2 000 frames) to its end, with the play's player
    /// ([`Play::driver`]): what it showed. It ends when the battle's mode is left.
    pub fn fight(&mut self, name: &str) -> Fought {
        self.fight_as(name, self.driver)
    }

    /// [`Play::fight`] with this player.
    pub fn fight_as(&mut self, name: &str, driver: Driver) -> Fought {
        // The Smart Auto option of the Gameplay page, which the sensible player's Auto follows (a neutral cheat block).
        let mut block = ssd_menus::cheats::Cheats::neutral().to_block();
        block[ssd_menus::cheats::SMART_AUTO] = u8::from(driver == Driver::Sensible);
        self.machine.write_wram(ssd_game::cheats::BLOCK, &block).unwrap();
        let mut pad = fights::Pad::new(driver, self.absorbers.clone());
        // `fight_with` reads the player for the frames the fight may take.
        let play_driver = std::mem::replace(&mut self.driver, driver);
        let fought = self.fight_with(name, |frame, wram| {
            pad.pad(frame, |address| wram[(address - 0x7E_0000) as usize])
        });
        self.driver = play_driver;
        if let Some(row) = self.table.last_mut()
            && row.name == name
        {
            row.driver = Some(driver);
        }
        fought
    }

    /// Each story fight of the play again from the state it began at, with `driver`: their rows.
    pub fn fights_again(&mut self, driver: Driver) -> Vec<Row> {
        let states = std::mem::take(&mut self.fight_states);
        let table = std::mem::take(&mut self.table);
        for (name, state) in &states {
            self.load_before(state, self.run);
            let fought = self.fight_as(name, driver);
            report(self, &format!("{name} ({})", driver.name()), &fought);
        }
        let again = std::mem::replace(&mut self.table, table);
        self.fight_states = states;
        again
    }

    /// Loads the state a fight began at, on the play's own image: a state of another build of the same layout (a change
    /// of the tables' numbers) is taken as this one's. `run` above 0 gives the game's two random generators other seeds
    /// and lets some frames pass, so that every draw of the fight is another's.
    pub fn load_before(&mut self, state: &[u8], run: u32) {
        let mut state = state.to_vec();
        // The file's header (`ssd_oracle` state, format 3): magic, format, CRC32 of what follows, the image's CRC32.
        state[16..20].copy_from_slice(&self.machine.image_crc32().to_le_bytes());
        let crc = ssd_rom::crc32(&state[16..]);
        state[12..16].copy_from_slice(&crc.to_le_bytes());
        self.machine.load_state(&state).unwrap();
        if run == 0 {
            return;
        }
        for (seed, step) in [(0x7E_002F_u32, 0x9E37_u16), (0x7E_0031, 0x6A09)] {
            let new = self.word(seed) ^ step.wrapping_mul(run as u16);
            self.machine.write_wram(seed, &new.to_le_bytes()).unwrap();
        }
        self.wait(3 * run);
    }

    /// [`Play::fight`] with the input of the player: the joypad of each frame of the battle's input, from the frame and
    /// the work RAM.
    pub fn fight_with(
        &mut self,
        name: &str,
        mut input: impl FnMut(u32, &[u8]) -> Joypad,
    ) -> Fought {
        let story = !name.starts_with("random-");
        if story {
            self.fight_states.push((name.to_owned(), self.machine.save_state()));
            self.snap(&format!("{name}-before"));
        }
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
        // A fight that ends at a share of the enemy's HP starts just above it: with A alone the party takes some ten
        // minutes to get there against a unit that regenerates.
        if let Some(percent) = self.weaken.take() {
            let full = u32::from(self.word(ENEMIES + 0x0A));
            let hp = (full * percent / 100 + 1) as u16;
            self.machine.write_wram(ENEMIES + 3, &hp.to_le_bytes()).unwrap();
        }
        self.snap(&format!("{name}-start"));
        let mut row = Row { name: name.to_owned(), group: fought.group, ..Row::default() };
        row.party_start = self.fighters();
        let enemy_hp = |p: &Self| -> (u32, u32) {
            live.iter().fold((0, 0), |(hp, max), &slot| {
                let at = ENEMIES + 0x20 * slot;
                (hp + u32::from(p.word(at + 3)), max + u32::from(p.word(at + 0x0A)))
            })
        };
        (row.enemy_start, row.enemy_max) = enemy_hp(self);
        let mut party_now = row.party_start.clone();
        let (mut enemy_now, mut ending, mut dealt_in_round) = (row.enemy_start, false, 0_u32);
        // The end of the battle before this one may still be in `battle_phase` for some frames.
        let mut fighting = false;
        let mut a_frame = 0_u32;
        let menu_trace = std::env::var_os("SSD_PLAY_MENU").is_some();
        let mut menu_seen = Vec::new();
        let mut last_phase = 0_u8;
        let mut last_message = 0_u16;
        let mut soon: Option<(u32, String)> = None;
        // The Classic pictures to take of a stun's and a drain's messages: the frames left, and the name.
        let mut witnesses: Vec<(u32, String)> = Vec::new();
        let longest = fights::longest(self.driver, u32::from(self.byte(PARTY_COUNT)));
        while self.in_battle() && fought.frames < longest {
            if self.bytes(STORY, 4) == *b"SSDl" {
                fought.rounds = self.byte(STORY_ROUNDS);
            }
            for slot in 0..u32::from(self.byte(PARTY_COUNT)) {
                let (id, _, unit, ..) = self.member(slot);
                if !fought.units.contains(&(id, unit)) {
                    if fought.units.iter().any(|u| u.0 == id) {
                        row.turned.push((id, unit));
                    }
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
            if message != last_message && matches!(message, DRAIN_MESSAGE | STUN_MESSAGE) {
                let what = if message == STUN_MESSAGE { "stun" } else { "drain" };
                let enemy = self.byte(0x7E_14C2) & 1;
                let command = self.byte(if enemy == 1 { 0x7E_1452 } else { 0x7E_1412 });
                let shown = witnesses.iter().filter(|w| w.1.contains(what)).count();
                println!(
                    "  {name}: {what} message at frame {}, command {command}",
                    self.machine.frame_count()
                );
                if shown < 4 {
                    for wait in [20, 70, 140] {
                        witnesses.push((wait, format!("{name}-{what}-{command}-{wait}")));
                    }
                }
            }
            for (left, label) in &mut witnesses {
                if *left == 0 {
                    self.picture(label);
                }
                *left = left.wrapping_sub(1);
            }
            witnesses.retain(|w| w.0 != u32::MAX);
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
            let pad = input(a_frame, self.machine.wram());
            if menu_trace {
                let now: Vec<u8> = [
                    0x7E_00AB, 0x7E_00AC, 0x7E_0D5F, 0x7E_0D68, 0x7E_1122, 0x7E_1123, 0x7E_0C39,
                    0x7E_0025,
                ]
                .iter()
                .map(|&address| self.byte(address))
                .collect();
                if now != menu_seen || pad != Joypad::default() && fought.frames % 4 == 0 {
                    println!(
                        "    menu f{} {now:?} pad a{} d{} u{}",
                        fought.frames, pad.a, pad.down, pad.up
                    );
                    menu_seen = now;
                }
            }
            a_frame += 1;
            self.step(pad);
            fought.frames += 1;
            // The row: rounds, actions, the HP that moved, until the battle's end reads its result.
            if ending {
                continue;
            }
            let round = self.marks.iter().any(|m| matches!(m, Mark::Round));
            for mark in std::mem::take(&mut self.marks) {
                match mark {
                    Mark::Round => {
                        row.rounds += 1;
                        row.idle_rounds += u32::from(dealt_in_round == 0);
                        dealt_in_round = 0;
                    }
                    Mark::Hit(hit) => {
                        // `SSD_PLAY_HITS`: each action, with the side records' unit, BP and card (value, symbol).
                        if std::env::var_os("SSD_PLAY_HITS").is_some() {
                            let side = |at: u32| {
                                let b = self.bytes(at, 0x20);
                                (b[1], u32::from_le_bytes([b[7], b[8], b[9], 0]), b[0x14], b[0x16])
                            };
                            println!(
                                "    hit f{} {hit:?} A {:?} B {:?}",
                                fought.frames,
                                side(fights::SIDE_A),
                                side(fights::SIDE_B)
                            );
                        }
                        row.count(hit);
                    }
                }
            }
            let (hp, _) = enemy_hp(self);
            if hp < enemy_now {
                row.dealt += enemy_now - hp;
                dealt_in_round += enemy_now - hp;
            } else if hp > enemy_now {
                let gained = hp - enemy_now;
                if round {
                    row.regenerated += gained;
                } else if gained * 3 > row.enemy_max {
                    row.formed += 1;
                } else {
                    row.drained += gained;
                }
            }
            enemy_now = hp;
            for now in self.fighters() {
                if let Some(was) = party_now.iter_mut().find(|f| f.character == now.character) {
                    row.taken += u32::from(was.hp.saturating_sub(now.hp));
                    *was = now;
                }
            }
            if self.word(fights::MESSAGE) == fights::STUNNED
                && message != fights::STUNNED
                && self.byte(fights::ACTIVE_SIDE) & 1 == 0
            {
                row.stunned += 1;
            }
            fighting |= self.byte(fights::PHASE) != fights::ENDING;
            if fighting && self.byte(fights::PHASE) == fights::ENDING {
                ending = true;
                let party_up = party_now.iter().any(|f| f.hp > 0);
                row.outcome = match self.byte(fights::RESULT) {
                    0x80 if enemy_now == 0 => Outcome::Won,
                    0x80 => Outcome::Until,
                    _ if party_up => Outcome::Held,
                    _ => Outcome::Fell,
                };
            }
        }
        fought.game_over = self.mode() == GAME_OVER;
        if fought.game_over {
            row.outcome = Outcome::GameOver;
        }
        row.frames = fought.frames;
        row.enemy_end = enemy_now;
        row.party_end = party_now;
        if story {
            println!("  row: {}", row.line());
            self.table.push(row);
        }
        // The results and the way back to the field.
        fought
    }
}

/// The player of the Super Saiyan card: the battle's first 100 frames press A (the message), then each time the game waits for
/// the player's choice (phase 19) the player picks the first card of the hand and, in the list that opens, the last move,
/// which is the card's; any other time A is pressed now and then. A tap is 4 frames, 40 apart.
pub struct CardPlayer {
    /// Frames since the macro began, while it runs.
    pub step: Option<u32>,
    /// The macros begun: the turns the player took.
    pub turns: u32,
    /// The taps of the macro: A (attack), A (the hand), A (the first card), five Downs, A (the move), A (the target).
    pub taps: Vec<(u32, bool)>,
}

impl CardPlayer {
    pub fn new(downs: u32) -> Self {
        Self { step: None, turns: 0, taps: Self::macro_of(downs) }
    }

    fn macro_of(downs: u32) -> Vec<(u32, bool)> {
        let mut taps = vec![(0, false), (40, false), (80, false)];
        taps.extend((0..downs).map(|k| (120 + 40 * k, true)));
        let end = 120 + 40 * downs;
        taps.extend([(end, false), (end + 40, false)]);
        taps
    }

    /// The move the next turn picks: `downs` Downs down the card's list.
    pub fn set_downs(&mut self, downs: u32) {
        self.taps = Self::macro_of(downs);
    }

    pub fn pad(&mut self, frame: u32, phase: u8) -> Joypad {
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

pub fn down() -> Joypad {
    Joypad { down: true, ..Joypad::default() }
}

pub fn right() -> Joypad {
    Joypad { right: true, ..Joypad::default() }
}

pub fn up() -> Joypad {
    Joypad { up: true, ..Joypad::default() }
}

pub fn left() -> Joypad {
    Joypad { left: true, ..Joypad::default() }
}

/// Levels of the party's members, by slot.
pub fn levels(play: &Play) -> Vec<u8> {
    (0..u32::from(play.byte(PARTY_COUNT))).map(|slot| play.member(slot).1).collect()
}

pub fn report(play: &mut Play, what: &str, fought: &Fought) {
    play.note(format!(
        "{what}: group {}, {} frames, {} rounds, {} turns of choice, drained {}, party {:?} (BP {:?}), lowest HP {}, enemies (HP, BP) {:?}",
        fought.group, fought.frames, fought.rounds, fought.menus, fought.drained, fought.levels,
        fought.party_bp, fought.low_hp, fought.enemies
    ));
}

/// The save loaded and bound on the frame it is loaded, then the opening scene played and the party on the field.
pub fn begin(play: &mut Play) {
    let mut bound = false;
    for _ in 0..600 {
        play.step(Joypad::default());
        if !bound && play.byte(PARTY_COUNT) != 0 && play.byte(PARTY) >= 0xC0 {
            bound = true;
            play.bind_sidecar();
        }
    }
    assert!(bound, "the save was loaded");
    play.through("the opening", 8_000, |p| p.flagx(100));
}

/// Into the door `door` (of the map the party is on) at each of its cells, into `inside`, and out again by each cell of
/// the way out.
pub fn each_side(play: &mut Play, what: &str, door: nav::Rect, inside: u8) {
    let [x, y, width, height] = door;
    let outside = play.map();
    for column in 0..width / 16 {
        let at = x + 8 + 16 * column;
        play.go(what, [at - 2, y + height + 6, 5, 9]);
        assert!(
            play.hold_until(up(), 300, |p| p.map() == inside),
            "{what}: the cell at x {at} leads in, at {:?} on map {}",
            play.leader(),
            play.map()
        );
        play.wait(90);
        let out = 248 + 16 * (column % 2);
        play.go(what, [out - 2, 332, 5, 9]);
        assert!(
            play.hold_until(down(), 300, |p| p.map() == outside),
            "{what}: the way out at x {out}, at {:?} on map {}",
            play.leader(),
            play.map()
        );
        play.wait(90);
    }
    // The way out puts the party back in the doorway, which opens again once it has left it.
    play.go(what, [x + width / 2 + 8, y + height + 6, 8, 8]);
}

/// A scene started by walking into `goal`, played to its flag.
pub fn scene(play: &mut Play, what: &str, goal: nav::Rect, id: u8, flag: usize) {
    play.meet(what, goal, id);
    play.through(what, 20_000, |p| p.flagx(flag));
}

/// Talks across the counter to what stands behind it at `x`, buys the first object (a Medkit at 30), then tries again
/// with too little money and with a full bag.
pub fn shop(play: &mut Play, what: &str, x: u16) {
    play.buy_a_medkit(what, x);
    for (case, zeni, full) in [("too little money", 10_u16, false), ("a full bag", 500, true)] {
        let kept: Vec<u8> = play.bytes(ITEM_LIST, 48);
        let (count, money) = (play.byte(ITEM_COUNT), play.zeni());
        play.machine.write_wram(ZENI, &zeni.to_le_bytes()).unwrap();
        if full {
            for k in 0..24_u32 {
                play.machine.write_wram(ITEM_LIST + 2 * k, &[40, 0]).unwrap();
            }
            play.machine.write_wram(ITEM_COUNT, &[24]).unwrap();
        }
        play.open_buy_list(what);
        play.press_a(250);
        play.wait(60);
        assert_eq!(play.zeni(), zeni, "{what}: {case} buys nothing");
        play.leave_shop(what, play.map());
        play.machine.write_wram(ITEM_LIST, &kept).unwrap();
        play.machine.write_wram(ITEM_COUNT, &[count]).unwrap();
        play.machine.write_wram(ZENI, &money.to_le_bytes()).unwrap();
    }
}

pub const FIELD: u8 = 0;

/// A scene of a take-off's choice: Down `downs` times from the first row, then A.
pub fn fly(play: &mut Play, what: &str, goal: nav::Rect, scene: u8, downs: u32, map: u8) {
    play.meet(what, goal, scene);
    play.wait(200);
    play.picture(&format!("choice-{what}"));
    for _ in 0..downs {
        for _ in 0..4 {
            play.step(Joypad { down: true, ..Joypad::default() });
        }
        play.wait(20);
    }
    play.press_a(30);
    assert!(
        play.hold_until(Joypad::default(), 2_000, |p| {
            p.map() == map && p.byte(SCENE_STATE) == 0 && p.mode() == FIELD
        }),
        "{what}: to map {map}, not {} (scene {} {})",
        play.map(),
        play.byte(SCENE_ID),
        play.byte(SCENE_STATE)
    );
    play.wait(30);
    play.picture(&format!("landed-{what}"));
    play.note(format!(
        "{what}: scene {scene}, row {}, on map {map} at {:?}",
        downs + 1,
        play.leader()
    ));
}

/// Walks into `goal` until `done`, pressing through the scenes met on the way.
pub fn reach(play: &mut Play, what: &str, goal: nav::Rect, done: impl Fn(&Play) -> bool) {
    for _ in 0..8 {
        play.settle();
        if done(play) {
            return;
        }
        let last = play.go(what, goal);
        for pad in [last, up_pad(), right(), down(), left()] {
            if done(play) || play.byte(SCENE_STATE) != 0 {
                break;
            }
            play.hold_until(pad, 60, |p| done(p) || p.byte(SCENE_STATE) != 0);
        }
    }
    panic!("{what}: map {}, leader {:?}", play.map(), play.leader());
}

pub fn up_pad() -> Joypad {
    up()
}

/// A door that leads to a place of the same map: walks to `before` it and holds `pad` until the party is through.
pub fn hatchway(
    play: &mut Play,
    what: &str,
    before: nav::Rect,
    pad: Joypad,
    through: impl Fn(&Play) -> bool,
) {
    play.settle();
    play.go(what, before);
    assert!(play.hold_until(pad, 300, &through), "{what}: leader {:?}", play.leader());
    play.wait(90);
    play.settle();
}

pub fn door(play: &mut Play, what: &str, goal: nav::Rect, map: u8) {
    reach(play, what, goal, |p| p.map() == map);
    play.wait(90);
    play.settle();
    play.picture(&format!("door-{what}"));
}

pub fn told(play: &mut Play, what: &str, fought: &Fought, group: u8) {
    report(play, what, fought);
    play.note(format!("{what}: enemy HP left {}", fought.enemy_hp_end));
    assert!(!fought.game_over, "{what}: no Game Over");
    assert_eq!(fought.group, group, "{what}");
}

/// Slice 1 of "Perfect Cell" from a new start to the end of the airfield fight: the walk both plays share.
pub fn slice_1(play: &mut Play) {
    // Nobody leaves Gingertown before it is searched.
    play.meet("early take-off", [128, 720, 80, 48], 83);
    play.through("early take-off", 4_000, |p| p.map() == 91);

    scene(play, "the arrival", [160, 544, 16, 8], 100, 120);
    scene(play, "the clothes", [160, 488, 16, 8], 101, 121);
    play.meet("the square", [584, 252, 8, 8], 105);
    let fought = play.fight("piccolo-against-cell");
    told(play, "Piccolo against Cell", &fought, 159);
    play.through("after the Solar Flare", 20_000, |p| p.flagx(101));

    // The choice's last row stays.
    play.meet("stay", [128, 720, 80, 48], 83);
    play.wait(200);
    play.picture("choice-stay");
    for _ in 0..2 {
        for _ in 0..4 {
            play.step(down());
        }
        play.wait(20);
    }
    play.picture("choice-stay-moved");
    play.press_a(30);
    play.through("staying", 2_000, |p| p.map() == 91);
    play.go("off the road", [160, 624, 16, 16]);

    // The lab first: the mountains, the cave, the two floors, the hatch, the computer and the guardian.
    fly(play, "to the lab", [128, 720, 80, 48], 83, 0, 67);
    door(play, "67 to 68", [144, 160, 32, 22], 68);
    door(play, "68 to 77", [640, 288, 16, 32], 77);
    door(play, "77 to 78", [720, 208, 32, 32], 78);
    door(play, "the hatch", [512, 432, 32, 48], 94);
    reach(play, "the computer", [432, 416, 96, 48], |p| p.flagx(171));
    hatchway(play, "the sealed door", [376, 368, 16, 8], up(), |p| p.leader().1 < 240);
    play.wait(90);
    play.meet("the guardian", [240, 144, 288, 24], 142);
    let fought = play.fight("guardian");
    told(play, "the guardian", &fought, 160);
    play.through("the plans", 12_000, |p| p.flagx(102));
    // The way out is the trigger [352, 224, 64, 32] (6669c575 widened it from [352, 240, 64, 16]): stand above it, walk down.
    hatchway(play, "out of the room", [376, 208, 16, 8], down(), |p| p.leader().1 > 330);
    door(play, "up the stair", [16, 608, 32, 48], 78);
    door(play, "78 to 77", [0, 240, 32, 48], 77);
    door(play, "77 to 68", [0, 240, 32, 48], 68);
    door(play, "68 to 67", [0, 272, 32, 48], 67);

    // The canyon: Vegeta.
    fly(play, "lab to canyon", [96, 736, 64, 32], 84, 1, 95);
    play.meet("Vegeta", [144, 288, 112, 32], 150);
    let fought = play.fight("sparring");
    told(play, "the sparring", &fought, 161);
    play.through("Vegeta joins", 12_000, |p| p.flagx(103));
    let vegeta = play.record_of(VEGETA).expect("Vegeta is in the party");
    play.note(format!("Vegeta joins: level {}, BP {}", vegeta.1, vegeta.6));
    assert!(vegeta.6 > 18_000_000, "the whole BP of the chapter's curve: {}", vegeta.6);

    // The ways go both ways, and the airfield town is open now.
    fly(play, "canyon to Gingertown", [176, 736, 128, 32], 85, 0, 91);
    fly(play, "Gingertown to the canyon", [128, 720, 80, 48], 83, 1, 95);
    fly(play, "canyon to the lab", [176, 736, 128, 32], 85, 1, 67);
    fly(play, "lab to Gingertown", [96, 736, 64, 32], 84, 0, 91);
    fly(play, "to the airfield", [128, 720, 80, 48], 83, 2, 96);

    scene(play, "the airfield", [160, 544, 16, 8], 110, 128);
    fly(play, "airfield to the canyon", [128, 720, 80, 48], 86, 2, 95);
    fly(play, "canyon to the airfield", [176, 736, 128, 32], 85, 2, 96);
    play.meet("the runway", [584, 224, 16, 8], 111);
    let fought = play.fight("the-party-against-cell");
    told(play, "the party against Cell", &fought, 159);
}
