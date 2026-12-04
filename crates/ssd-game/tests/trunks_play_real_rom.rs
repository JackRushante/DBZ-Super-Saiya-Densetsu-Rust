//! The automated play of "The Boy from the Future" (`examples/story-trunks`, chapter `trunks`) against the real game,
//! headless: a new start, the intro, the vanguard, the landing (Trunks against Mecha Frieza, then the party against King
//! Cold), Goku's return and his test, the warning and `chapter.end`. The party walks by routes found on the map's walk,
//! every battle is fought with the input a player gives, and with `SSD_FRAMES=<dir>` the frames are captured and checked
//! (`tests/look`).
//!
//! Needs the game's ROM and the pack's art (`tools/mods/story-art.py`):
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test trunks_play_real_rom -- --ignored --nocapture`.

mod look;

use ssd_catalogue::Game;
use ssd_game::mods::chapter::{CHAPTER_END_TAG, chapter_end_events};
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
const TITLE: u8 = 0x87;
const MAP_ID: usize = 0x1A0;
const LEADER: usize = 0x1A2;
const SCENE_STATE: usize = 0x1648;
const SCENE_ID: usize = 0x1D8;
const BATTLE_PHASE: usize = 0xAB;
/// The hit points of the first enemy of a battle (its record at $7E0E00, the word at +3).
const TESTER_HP: u32 = 0x7E_0E03;
const MAP: u8 = 64;

struct Play {
    machine: Machine,
    maps: look::checks::Maps,
    look: Option<look::Look>,
    ended: bool,
}

impl Play {
    fn start() -> Self {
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
        let chapter = chapters.iter().find(|c| c.id == "trunks").expect("the chapter");
        let objects = ssd_mod::pack_objects(&packs, Some("trunks")).unwrap();
        let game = Game::from_rom(&rom)
            .unwrap()
            .with_image(&image)
            .with_objects(objects.iter().map(|object| (object.row.id, object.row.attributes)));
        let synthesized = ssd_mod::chapter::synthesize(&game, chapter, &Source::Fresh).unwrap();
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
        let mut play = Self { machine, maps, look, ended: false };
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
        for event in chapter_end_events(self.machine.wram()) {
            match event {
                HostEvent::Wram { address, bytes } => {
                    self.machine.write_wram(address, &bytes).unwrap();
                }
                HostEvent::App { tag, .. } if tag == CHAPTER_END_TAG => self.ended = true,
                HostEvent::App { .. } => {}
            }
        }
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
            let route = self
                .route(rect)
                .unwrap_or_else(|| panic!("{what}: no way from {:?} to {rect:?}", self.leader()));
            'route: for (x, y) in route {
                for _ in 0..90 {
                    if done(self) {
                        return;
                    }
                    if self.in_battle() {
                        self.fight("random");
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

    /// The places (8 pixels apart) of a shortest route from the leader into `rect`.
    fn route(&self, rect: (u16, u16, u16, u16)) -> Option<Vec<(u16, u16)>> {
        let stands = |(i, j): (u16, u16)| {
            (1..1024).contains(&i)
                && (1..1024).contains(&j)
                && self.maps.leader_blocked(MAP, (i * 8, j * 8)).is_none()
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

    /// Plays the battle that begins within 3 000 frames to its end. `card`: each time the game waits for the choice, the
    /// first card of the hand and the last move of its list are taken (the card that transforms, in Goku's test).
    fn fight(&mut self, name: &str) {
        self.fight_with(name, false);
    }

    fn fight_with(&mut self, name: &str, card: bool) {
        assert!(self.mash_until(3_000, Play::in_battle), "{name}: the battle starts");
        let (mut frames, mut since) = (0_u32, None::<u32>);
        while self.in_battle() && frames < 250_000 {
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
        }
        assert!(self.mode() != GAME_OVER, "{name}: the battle is won");
        println!("{name}: {frames} frames");
    }
}

/// The chapter from a new start to its end.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_trunks_chapter_from_a_new_start_to_its_end() {
    let mut play = Play::start();
    assert_eq!((play.byte(MAP_ID), play.mode()), (MAP, 0), "the chapter's start");
    // Scene 82, the intro.
    assert!(play.mash_until(8_000, |p| p.flag(1)), "the intro is over");
    play.settle();
    // Scene 83, the vanguard in the pass.
    play.walk_into("the vanguard", (720, 288, 64, 48), |p| {
        p.byte(SCENE_STATE) != 0 && p.byte(SCENE_ID) == 83
    });
    play.fight("vanguard");
    assert!(play.mash_until(6_000, |p| p.flag(2)), "the pass is open");
    play.settle();
    // Scenes 84 and 85: the landing, Goku's return and test.
    play.walk_into("the landing", (368, 208, 48, 48), |p| {
        p.byte(SCENE_STATE) != 0 && p.byte(SCENE_ID) == 84
    });
    play.fight("trunks-mecha-frieza");
    assert!(play.mash_until(6_000, |p| p.flag(5)), "Mecha Frieza is beaten");
    play.fight("king-cold");
    assert!(play.mash_until(6_000, |p| p.flag(3)), "King Cold is beaten");
    assert!(play.mash_until(14_000, Play::in_battle), "Goku's test starts");
    play.fight_with("goku-test", true);
    assert!(play.mash_until(6_000, |p| p.flag(4)), "the test is won");
    // Scene 86, the warning, and the end.
    assert!(
        play.mash_until(14_000, |p| p.ended && p.mode() == TITLE),
        "the chapter ends and the title comes back (mode {:#04x})",
        play.mode()
    );
    play.wait(120);
    if let Some(look) = play.look.as_ref() {
        look.finish();
    }
}
