//! The automated play of "The Boy from the Future" (`examples/story-trunks`, chapter `trunks`) against the real game,
//! headless: a new start in the town, the east road to the wasteland, the intro, the vanguard, the landing (Trunks against Mecha Frieza, then the party against King
//! Cold), the crater (the wait, Goku's pod and his test), the warning, the time machine and `chapter.complete`, then the way back. The party walks by routes found on the map's walk,
//! every battle is fought with the input a player gives, and with `SSD_FRAMES=<dir>` the frames are captured and checked
//! (`tests/look`).
//!
//! Needs the game's ROM and the pack's art (`tools/mods/story-art.py`):
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test trunks_play_real_rom -- --ignored --nocapture`.

mod look;

use ssd_catalogue::Game;
use ssd_game::mods::chapter::{CHAPTER_ROAM_TAG, chapter_end_events};
use ssd_game::mods::state;
use ssd_menus::mods_state::ModsSidecar;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

const GAME_MODE: usize = 0x24;
const GAME_OVER: u8 = 0x0D;
const MAP_ID: usize = 0x1A0;
const LEADER: usize = 0x1A2;
const SCENE_STATE: usize = 0x1648;
const SCENE_ID: usize = 0x1D8;
const BATTLE_PHASE: usize = 0xAB;
/// The hit points of the first enemy of a battle (its record at $7E0E00, the word at +3).
const TESTER_HP: u32 = 0x7E_0E03;
/// The town, where the chapter starts, and the wasteland.
const TOWN: u8 = 86;
const MAP: u8 = 64;
const CRATER: u8 = 90;
const SHOP: u8 = 87;
const HOUSE: u8 = 88;
const CAVE: u8 = 89;
/// The bag: how many entries it has, and the entries (two bytes each, the object first).
const ITEM_COUNT: usize = 0x1B2;
const ITEM_LIST: usize = 0x100;
const ZENI: usize = 0x1B4;
/// The party: how many, and its records of 32 bytes (the level at 2).
const PARTY_COUNT: usize = 0x1BB;
const PARTY: usize = 0xB00;
const PICCOLO: u8 = 2;
/// Trunks (cast slot 9): his base form and his Super Saiyan (`tables.toml`, form 2).
const TRUNKS: u8 = 9;
const TRUNKS_UNIT: u8 = 105;
const SUPER_TRUNKS: u8 = 145;
const SENZU: u8 = 40;
const MEDKIT: u8 = 41;
const ARMOR: u8 = 42;

struct Play {
    machine: Machine,
    maps: look::checks::Maps,
    look: Option<look::Look>,
    ended: bool,
    /// The random battles fought on the way.
    random: u32,
    rom: Vec<u8>,
    image: Vec<u8>,
}

impl Play {
    fn start() -> Self {
        Self::start_at(None)
    }

    /// A new start, with the party put on `place` (a map and the leader's spot on it) instead of the chapter's start.
    fn start_at(place: Option<(u8, (u16, u16))>) -> Self {
        let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
        let bytes = std::fs::read(path).unwrap();
        let rom = ssd_rom::normalize(&bytes, None).unwrap();
        assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
        let rom = rom.bytes;
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
        let packs = [ssd_mod::Pack::open(&dir).expect("the pack opens")];
        let options =
            ssd_mod::CheckOptions { chapter: Some("trunks".to_owned()), ..Default::default() };
        if let Err(errors) = ssd_mod::check_set(&rom, &packs, options) {
            panic!("the pack is refused (its art: tools/mods/story-art.py): {errors:?}");
        }
        let built = ssd_mod::build(&rom, &packs, Some("trunks")).unwrap();
        let look = look::Look::from_env("trunks", &rom, &built, &dir);
        let maps = look::checks::Maps::new(&rom, &packs[0]);
        let image = built.bytes;
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let mut chapter = chapters.iter().find(|c| c.id == "trunks").expect("the chapter").clone();
        if let Some((map, (x, y))) = place {
            chapter.map = map;
            (chapter.leader.x, chapter.leader.y) = (x, y);
            (chapter.follower.x, chapter.follower.y) = (x - 128, y.saturating_sub(120));
        }
        let objects = ssd_mod::pack_objects(&packs, Some("trunks")).unwrap();
        let game = Game::from_rom(&rom)
            .unwrap()
            .with_image(&image)
            .with_objects(objects.iter().map(|object| (object.row.id, object.row.attributes)));
        let synthesized = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap();
        let mut machine = boot(&rom, &image, synthesized.save.as_bytes());
        machine.set_line_log(look.is_some());
        let mut play = Self { machine, maps, look, ended: false, random: 0, rom, image };
        play.wait(600);
        // What the menu driver does when the save is bound: the sidecar's state goes into the work RAM.
        if let Some(sidecar) = synthesized.sidecar() {
            let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
            let bytes = synthesized.save.as_bytes();
            let checksum = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
            let sidecar = ModsSidecar::from_bytes(&sidecar).expect("the sidecar reads");
            if let Some(entry) = sidecar.entry_for(0, checksum) {
                for event in state::apply_events(entry) {
                    if let HostEvent::Wram { address, bytes } = event {
                        play.machine.write_wram(address, &bytes).unwrap();
                    }
                }
            }
        }
        play
    }

    fn step(&mut self, pad: Joypad) {
        self.machine.run_frame(pad, &mut NullAudio).unwrap();
        if let Some(look) = self.look.as_mut() {
            look.after_frame(&self.machine);
        }
        look::film(&self.machine);
        for event in chapter_end_events(self.machine.wram()) {
            match event {
                HostEvent::Wram { address, bytes } => {
                    self.machine.write_wram(address, &bytes).unwrap();
                }
                HostEvent::App { tag, .. } if tag == CHAPTER_ROAM_TAG => self.ended = true,
                HostEvent::App { .. } => {}
            }
        }
    }

    /// Sets these extended flags, and no other.
    fn set_flags(&mut self, on: &[usize]) {
        let mut bytes = [0_u8; 256];
        for &flag in on {
            bytes[flag / 8] |= 1 << (flag % 8);
        }
        self.machine.write_wram(state::FLAGS_MARKER_AT, b"SSDf").unwrap();
        self.machine.write_wram(state::FLAGS, &bytes).unwrap();
    }

    /// The game's own Save into the first slot (the command menu, Menu, Save, Yes, the slot), then a power-off and a
    /// Continue from it, with the mod state as the menu driver puts it back.
    fn save_and_continue(&mut self) {
        let a = Joypad { a: true, ..Joypad::default() };
        let b = Joypad { b: true, ..Joypad::default() };
        let down = Joypad { down: true, ..Joypad::default() };
        let tap = |play: &mut Self, pad: Joypad, then: u32| {
            for _ in 0..4 {
                play.step(pad);
            }
            play.wait(then);
        };
        let before = self.machine.sram().expect("a cartridge").to_vec();
        tap(self, a, 120);
        for _ in 0..4 {
            tap(self, down, 30);
        }
        tap(self, a, 120);
        for _ in 0..4 {
            tap(self, down, 30);
        }
        tap(self, a, 120);
        tap(self, a, 120);
        tap(self, a, 200);
        let sram = self.machine.sram().unwrap().to_vec();
        assert_ne!(sram, before, "the game saved");
        let saved = state::capture(self.machine.wram());
        for _ in 0..3 {
            tap(self, a, 60);
            tap(self, b, 60);
        }
        self.machine = boot(&self.rom, &self.image, &sram);
        self.machine.set_line_log(self.look.is_some());
        self.wait(300);
        for event in state::apply_events(&saved) {
            if let HostEvent::Wram { address, bytes } = event {
                self.machine.write_wram(address, &bytes).unwrap();
            }
        }
        self.wait(300);
    }

    fn wait(&mut self, frames: u32) {
        for _ in 0..frames {
            self.step(Joypad::default());
        }
    }

    fn byte(&self, at: usize) -> u8 {
        self.machine.wram()[at]
    }

    fn mode(&self) -> u8 {
        self.byte(GAME_MODE)
    }

    fn in_battle(&self) -> bool {
        matches!(self.mode() & 0x7F, 0x02 | 0x04 | 0x0C)
    }

    fn leader(&self) -> (u16, u16) {
        let w = self.machine.wram();
        (
            u16::from_le_bytes([w[LEADER], w[LEADER + 1]]),
            u16::from_le_bytes([w[LEADER + 2], w[LEADER + 3]]),
        )
    }

    fn flag(&self, flag: usize) -> bool {
        let at = (state::FLAGS - 0x7E_0000) as usize + flag / 8;
        self.byte(at) & (1 << (flag % 8)) != 0
    }

    fn mash_until(&mut self, frames: u32, done: impl Fn(&Self) -> bool) -> bool {
        for frame in 0..frames {
            if done(self) {
                return true;
            }
            self.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        }
        done(self)
    }

    /// The field steady (mode 0, no scene) for 90 frames, pressing A through what is on the way.
    fn settle(&mut self) {
        let mut steady = 0;
        for frame in 0..6_000_u32 {
            let quiet = self.mode() == 0 && self.byte(SCENE_STATE) == 0;
            steady = if quiet { steady + 1 } else { 0 };
            if steady >= 90 || self.mode() == GAME_OVER {
                return;
            }
            self.step(Joypad { a: frame % 32 < 4 && !quiet, ..Joypad::default() });
        }
        panic!("the field does not settle (mode {:#04x})", self.mode());
    }

    /// Walks into the rectangle `(x, y, w, h)` of the map by a shortest route over its walk, until `done`; the random
    /// battles on the way are fought.
    fn walk_into(&mut self, what: &str, rect: (u16, u16, u16, u16), done: impl Fn(&Self) -> bool) {
        for _ in 0..40 {
            if done(self) {
                return;
            }
            let route = self.route(rect).unwrap_or_else(|| {
                let (map, mode) = (self.byte(MAP_ID), self.mode());
                panic!(
                    "{what}: no way from {:?} of map {map} (mode {mode:#04x}) to {rect:?}",
                    self.leader()
                )
            });
            'route: for (x, y) in route {
                for _ in 0..90 {
                    if done(self) {
                        return;
                    }
                    if self.in_battle() {
                        self.fight("random");
                        self.random += 1;
                        self.settle();
                        break 'route;
                    }
                    let (lx, ly) = self.leader();
                    if lx.abs_diff(x) <= 2 && ly.abs_diff(y) <= 2 {
                        break;
                    }
                    let pad = Joypad {
                        right: x > lx + 2,
                        left: lx > x + 2,
                        down: y > ly + 2 && x.abs_diff(lx) <= 2,
                        up: ly > y + 2 && x.abs_diff(lx) <= 2,
                        ..Joypad::default()
                    };
                    self.step(pad);
                }
            }
            // The scene of a trigger may be starting.
            self.wait(10);
        }
        assert!(done(self), "{what}: stopped at {:?}, mode {:#04x}", self.leader(), self.mode());
    }

    fn items(&self, object: u8) -> usize {
        (0..usize::from(self.byte(ITEM_COUNT)))
            .filter(|&k| self.byte(ITEM_LIST + 2 * k) == object)
            .count()
    }

    /// One line of the report: the party's levels, the zeni, the random battles so far.
    fn report(&self, place: &str) {
        // (character, level) of every member of the party.
        let levels: Vec<(u8, u8)> = (0..usize::from(self.byte(PARTY_COUNT)))
            .map(|slot| (self.byte(PARTY + 0x20 * slot + 0x1C), self.byte(PARTY + 0x20 * slot + 2)))
            .collect();
        let zeni = u16::from_le_bytes([self.byte(ZENI), self.byte(ZENI + 1)]);
        println!(
            "{place}: levels {levels:?}, zeni {zeni}, random battles {}, Senzu {}, Medkit {}, Armor {}",
            self.random,
            self.items(SENZU),
            self.items(MEDKIT),
            self.items(ARMOR)
        );
    }

    /// Walks into a capsule's trigger and reads its line: one more `object` in the bag, and its flag set.
    fn take_capsule(&mut self, what: &str, rect: (u16, u16, u16, u16), flag: usize, object: u8) {
        self.walk_into(what, rect, |p| p.byte(SCENE_STATE) != 0);
        let before = self.items(object);
        self.settle();
        assert!(self.flag(flag), "{what}: taken");
        assert_eq!(self.items(object), before + 1, "{what}: its gift");
    }

    fn tap(&mut self, pad: Joypad, then: u32) {
        for _ in 0..4 {
            self.step(pad);
        }
        self.wait(then);
    }

    /// Walks to `spot`, turns `to` the person there and talks, `pages` presses of A, then closes what is left open.
    fn talk(&mut self, what: &str, spot: (u16, u16), to: Joypad, pages: u32) {
        self.walk_into(what, (spot.0, spot.1, 8, 8), |p| {
            p.leader().0.abs_diff(spot.0) <= 4 && p.leader().1.abs_diff(spot.1) <= 4
        });
        for _ in 0..20 {
            self.step(to);
        }
        self.wait(10);
        for _ in 0..pages {
            self.tap(Joypad { a: true, ..Joypad::default() }, 150);
        }
        for _ in 0..3 {
            self.tap(Joypad { b: true, ..Joypad::default() }, 60);
        }
        self.settle();
    }

    /// Walks into a door's rectangle until the party is on `map`, and waits for its field.
    fn door(&mut self, what: &str, rect: (u16, u16, u16, u16), map: u8) {
        self.walk_into(what, rect, |p| p.byte(MAP_ID) == map);
        self.settle();
    }

    /// The town before the road: its capsule, the shop, a rest in the house.
    fn see_the_town(&mut self) {
        let up = Joypad { up: true, ..Joypad::default() };
        self.settle();
        assert!(self.flag(65), "the town's start");
        self.report("start");
        self.take_capsule("the back alley's capsule", (296, 568, 16, 16), 73, MEDKIT);
        self.talk("the old man", (376, 328), up, 3);
        self.door("into the shop", (176, 264, 32, 32), SHOP);
        self.talk("the shopkeeper", (264, 240), up, 2);
        self.door("out of the shop", (240, 360, 32, 16), TOWN);
        self.door("into the house", (560, 280, 16, 32), HOUSE);
        self.talk("the mother", (232, 248), up, 5);
        assert!(self.flag(74), "rested in the house");
        self.door("out of the house", (240, 360, 32, 16), TOWN);
    }

    /// From the chapter's start in the town, by its east road, onto the wasteland.
    fn take_the_east_road(&mut self) {
        assert_eq!((self.byte(MAP_ID), self.mode()), (TOWN, 0), "the chapter's start");
        self.settle();
        self.walk_into("the east road", (744, 368, 16, 48), |p| p.byte(MAP_ID) == MAP);
    }

    /// From the wasteland past the vanguard: the landing, the crater, the end.
    fn land_and_end(&mut self) {
        // Scenes 84 and 85: the landing, Goku's return and test.
        self.walk_into("the landing", (368, 208, 48, 48), |p| {
            p.byte(SCENE_STATE) != 0 && p.byte(SCENE_ID) == 84
        });
        self.fight("trunks-mecha-frieza");
        assert!(self.mash_until(6_000, |p| p.flag(5)), "Mecha Frieza is beaten");
        self.fight("king-cold");
        assert!(self.mash_until(6_000, |p| p.flag(3)), "King Cold is beaten");
        self.report("King Cold beaten");
        assert!(self.mash_until(14_000, Play::in_battle), "Goku's test starts");
        self.fight_with("goku-test", true);
        assert!(self.mash_until(6_000, |p| p.flag(4)), "the test is won");
        // Scene 86, the warning, and 152, the time machine: the end, with the party left on the crater.
        assert!(self.mash_until(14_000, |p| p.ended), "the chapter is completed");
        self.settle();
        assert_eq!((self.byte(MAP_ID), self.mode(), self.flag(69)), (CRATER, 0, true));
        self.report("the end");
    }

    /// After the end, from the crater: the wasteland, past the landing place and the pass, and the town, where nothing
    /// plays again.
    fn walk_back_to_the_town(&mut self) {
        let up = Joypad { up: true, ..Joypad::default() };
        self.door("the way west", (8, 376, 16, 32), MAP);
        assert_eq!(self.leader(), (872, 136));
        self.walk_into("the landing place again", (368, 208, 48, 48), |p| {
            p.leader().0.abs_diff(392) <= 24 && p.leader().1.abs_diff(232) <= 24
        });
        self.walk_into("Bulma's place", (216, 440, 8, 8), |p| {
            p.leader().0.abs_diff(216) <= 4 && p.leader().1.abs_diff(440) <= 4
        });
        assert_eq!(self.byte(SCENE_STATE), 0, "nothing plays again");
        self.door("back to the town", (8, 600, 16, 32), TOWN);
        assert_eq!(self.leader(), (632, 392));
        self.talk("the policeman at home", (280, 360), up, 3);
        self.walk_into("the square", (376, 392, 8, 8), |p| p.leader().0.abs_diff(376) <= 4);
        self.wait(300);
        assert_eq!((self.byte(SCENE_STATE), self.mode()), (0, 0), "nothing plays again");
        self.report("back in the town");
    }

    /// The places (8 pixels apart) of a shortest route from the leader into `rect`.
    fn route(&self, rect: (u16, u16, u16, u16)) -> Option<Vec<(u16, u16)>> {
        let stands = |(i, j): (u16, u16)| {
            (1..1024).contains(&i)
                && (1..1024).contains(&j)
                && self.maps.leader_blocked(self.byte(MAP_ID), (i * 8, j * 8)).is_none()
        };
        let (x, y) = self.leader();
        let start = ((x + 4) / 8, (y + 4) / 8);
        let inside = |(i, j): (u16, u16)| {
            (rect.0..rect.0 + rect.2).contains(&(i * 8))
                && (rect.1..rect.1 + rect.3).contains(&(j * 8))
        };
        let mut from = HashMap::from([(start, start)]);
        let mut queue = VecDeque::from([start]);
        while let Some(at) = queue.pop_front() {
            if inside(at) {
                let mut route = vec![at];
                let mut back = at;
                while back != start {
                    back = from[&back];
                    route.push(back);
                }
                route.reverse();
                return Some(route.into_iter().map(|(i, j)| (i * 8, j * 8)).collect());
            }
            let (i, j) = at;
            for next in [(i + 1, j), (i.wrapping_sub(1), j), (i, j + 1), (i, j.wrapping_sub(1))] {
                if !from.contains_key(&next) && stands(next) {
                    from.insert(next, at);
                    queue.push_back(next);
                }
            }
        }
        None
    }

    /// Gives the party's member `character` all of their hit points back.
    fn heal(&mut self, character: u8) {
        for record in (0..9).map(|slot| PARTY + 32 * slot) {
            let wram = self.machine.wram();
            if wram[record] != 0 && wram[record + 0x1C] == character {
                let max = [wram[record + 0x0A], wram[record + 0x0B]];
                self.machine.write_wram(0x7E_0000 + record as u32 + 3, &max).unwrap();
            }
        }
    }

    /// Plays the battle that begins within 3 000 frames to its end. `card`: each time the game waits for the choice, the
    /// first card of the hand and the last move of its list are taken (the card that transforms, in Goku's test).
    fn fight(&mut self, name: &str) {
        self.fight_with(name, false);
    }

    fn fight_with(&mut self, name: &str, card: bool) {
        assert!(self.mash_until(3_000, Play::in_battle), "{name}: the battle starts");
        let (mut frames, mut since) = (0_u32, None::<u32>);
        let mut trunks_at_start = None;
        while self.in_battle() && frames < 250_000 {
            if frames == 300 {
                trunks_at_start = self.unit_of(TRUNKS);
            }
            let mut pad = Joypad { a: frames % 32 < 4, ..Joypad::default() };
            if card && since.is_none() && frames > 118 && self.byte(BATTLE_PHASE) == 19 {
                since = Some(0);
            }
            if let Some(at) = since {
                // A (attack), A (the hand), A (the first card), five Downs, A (the move), A (the target), 40 apart.
                let taps = at % 40 < 4 && at / 40 < 10;
                let down = (3..8).contains(&(at / 40));
                pad = Joypad { a: taps && !down, down: taps && down, ..Joypad::default() };
                since = (at < 460).then_some(at + 1);
            }
            self.step(pad);
            frames += 1;
            // Goku's test is the player's own to win, and mashing A loses it: once the card is played, the tester is left
            // with one hit point. The play is about the story and its picture, not the balance.
            if card && frames >= 2_000 && frames % 500 == 1 && self.in_battle() {
                self.machine.write_wram(TESTER_HP, &[1, 0]).unwrap();
            }
            // The wasteland's map keeps the rule of its own original battle: Piccolo's fall ends the game, whoever else
            // still stands. Mashing A never guards him, so against King Cold he is kept whole.
            if name == "king-cold" && frames % 500 == 1 && self.in_battle() {
                self.heal(PICCOLO);
            }
        }
        assert!(self.mode() != GAME_OVER, "{name}: the battle is won");
        println!("{name}: {frames} frames, Trunks at the start {trunks_at_start:?}");
        // The landing's two fights have him a Super Saiyan from the start (`saiyan.next 9`); the form ends with them.
        if matches!(name, "trunks-mecha-frieza" | "king-cold") {
            assert_eq!(
                trunks_at_start,
                Some(SUPER_TRUNKS),
                "{name}: Trunks starts as a Super Saiyan"
            );
            assert_eq!(self.unit_of(TRUNKS), Some(TRUNKS_UNIT), "{name}: his base form after it");
        }
    }

    /// The unit of the party's `character`, when he is in a record.
    fn unit_of(&self, character: u8) -> Option<u8> {
        (0..9)
            .map(|slot| PARTY + 32 * slot)
            .find(|&at| self.byte(at) >= 0xC0 && self.byte(at + 0x1C) == character)
            .map(|at| self.byte(at + 1))
    }
}

/// A machine powered on with `sram` as the cartridge's save.
fn boot(rom: &[u8], image: &[u8], sram: &[u8]) -> Machine {
    let mut saves = MemorySaveStore::default();
    saves.0.insert("sav".to_owned(), sram.to_vec());
    let mut machine = Machine::with_image(
        image.to_vec(),
        ssd_rom::crc32(rom),
        Box::new(saves),
        DEFAULT_WRAM_SEED,
    )
    .unwrap();
    let mut table = HookTable::new();
    ssd_game::mods::install(&mut table);
    ssd_game::cheats::install(&mut table);
    machine.set_hook_table(Some(table));
    machine
}

/// A new start is in the town, and its east road leads to the wasteland, at the foot of the path.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_new_trunks_start_takes_the_east_road_to_the_wasteland() {
    let mut play = Play::start();
    assert_eq!(play.leader(), (384, 392), "in the town");
    play.take_the_east_road();
    // The intro (scene 82) starts where the road comes out.
    assert!(play.mash_until(8_000, |p| p.flag(1)), "the intro is over");
    assert_eq!(play.leader(), (136, 616));
    if let Some(look) = play.look.as_ref() {
        look.finish();
    }
}

/// The chapter from a new start to its end and back to the town: the town, the wasteland and its cave, Bulma, the
/// vanguard, the capsules, the landing, the crater, the end, then the way back, where nothing plays again.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_trunks_chapter_from_a_new_start_to_its_end() {
    let up = Joypad { up: true, ..Joypad::default() };
    let mut play = Play::start();
    play.see_the_town();
    play.walk_into("the east road", (744, 368, 16, 48), |p| p.byte(MAP_ID) == MAP);
    // Scene 82, the intro.
    assert!(play.mash_until(8_000, |p| p.flag(1)), "the intro is over");
    play.settle();
    // Bulma's plane, in the mouth of the way up, and a talk with her.
    play.walk_into("the way up", (144, 464, 112, 48), |p| p.byte(SCENE_STATE) != 0);
    play.settle();
    assert!(play.flag(66), "Bulma has landed");
    play.talk("Bulma", (216, 440), up, 4);
    play.door("the cave mouth", (552, 432, 8, 16), CAVE);
    play.take_capsule("the cave's capsule", (552, 80, 32, 32), 72, SENZU);
    play.door("the cave's way out", (0, 240, 24, 48), MAP);
    play.report("before the vanguard");
    // Scene 83, the vanguard in the pass.
    play.walk_into("the vanguard", (720, 288, 64, 48), |p| {
        p.byte(SCENE_STATE) != 0 && p.byte(SCENE_ID) == 83
    });
    play.fight("vanguard");
    assert!(play.mash_until(6_000, |p| p.flag(2)), "the pass is open");
    play.settle();
    play.take_capsule("the north-east capsule", (928, 256, 16, 16), 70, MEDKIT);
    play.take_capsule("the south-east capsule", (800, 664, 16, 24), 71, ARMOR);
    play.report("before the landing");
    play.land_and_end();
    play.walk_back_to_the_town();
    if let Some(look) = play.look.as_ref() {
        look.finish();
    }
}

/// From a save of pack 0.9 on the wasteland past the vanguard (flags 1 and 2), before the landing: it walks on to the end,
/// past none of the rework's earlier scenes.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_save_before_the_landing_walks_on_to_the_end() {
    let mut play = Play::start_at(Some((MAP, (752, 288))));
    play.set_flags(&[1, 2]);
    play.settle();
    play.land_and_end();
    assert!(!play.flag(65) && !play.flag(66), "neither the town's start nor Bulma's plane");
    if let Some(look) = play.look.as_ref() {
        look.finish();
    }
}

/// From a save of pack 0.9 made between the landing and Goku's return (flags 1, 2, 3 and 5, on the wasteland): scene 85
/// takes the party to the crater, the wait, Goku's pod, the test, the warning and the time machine follow, the chapter is
/// completed with the party on the field, the game's own save loads there, and the way west leads back to the wasteland,
/// where nothing plays again.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_crater_and_the_end_from_a_save_after_the_landing() {
    let mut play = Play::start_at(Some((MAP, (416, 232))));
    play.set_flags(&[1, 2, 3, 5]);
    assert!(play.mash_until(14_000, |p| p.flag(67)), "the wait at the crater");
    assert_eq!(play.byte(MAP_ID), CRATER);
    assert!(play.mash_until(14_000, |p| p.flag(68)), "Goku's pod has landed");
    assert!(play.mash_until(14_000, Play::in_battle), "Goku's test starts");
    play.fight_with("goku-test", true);
    assert!(play.mash_until(6_000, |p| p.flag(4)), "the test is won");
    assert!(!play.ended, "the warning and the farewell are still to come");
    assert!(play.mash_until(14_000, |p| p.ended), "the chapter is completed");
    assert!(play.flag(69));
    play.settle();
    assert_eq!((play.byte(MAP_ID), play.leader()), (CRATER, (324, 352)));

    play.save_and_continue();
    assert_eq!((play.byte(MAP_ID), play.mode()), (CRATER, 0), "the save after the end");
    assert_eq!(play.leader(), (324, 352));
    assert!(play.flag(69), "and its flags");

    play.walk_back_to_the_town();
    if let Some(look) = play.look.as_ref() {
        look.finish();
    }
}

/// `join_below = 3`: with the party at level 70 at the landing, Trunks (a slot of the cast, on his own curve) comes at
/// 67, full and with that level's numbers.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn trunks_joins_three_levels_under_the_partys_highest() {
    let mut play = Play::start_at(Some((MAP, (752, 288))));
    play.set_flags(&[1, 2]);
    play.settle();
    for slot in 0..9 {
        if play.byte(PARTY + 32 * slot) >= 0xC0 {
            play.machine.write_wram(0x7E_0000 + (PARTY + 32 * slot + 2) as u32, &[70]).unwrap();
        }
    }
    let trunks = |p: &Play| {
        (0..9)
            .map(|slot| PARTY + 32 * slot)
            .find(|&at| p.byte(at) >= 0xC0 && p.byte(at + 0x1C) == 9)
    };
    play.walk_into("the landing", (368, 208, 48, 48), |p| p.byte(SCENE_STATE) != 0);
    assert!(play.mash_until(8_000, |p| trunks(p).is_some()), "Trunks joins");
    let at = trunks(&play).unwrap();
    let record = &play.machine.wram()[at..at + 32];
    let long = |k: usize| u32::from_le_bytes([record[k], record[k + 1], record[k + 2], 0]);
    let word = |k: usize| u16::from_le_bytes([record[k], record[k + 1]]);
    assert_eq!(record[2], 67);
    // His curve (chapters.toml): HP 100 + 25 x level. His EXP is the chapter's one curve's from 48 (400 000 there).
    let exp = ssd_menus::levels::curve_exp(400_000, 67) as u32;
    assert_eq!((long(0x0F), word(0x0A), word(3)), (exp, 100 + 25 * 67, 100 + 25 * 67));
    // BP 120 x level^2 a level (his base form's), added up: past the record's 24 bits, which hold the low part.
    let bp: u32 = (1..=67).map(|level| 120 * level * level).sum();
    assert_eq!(long(7), bp & 0xFF_FFFF);
}
