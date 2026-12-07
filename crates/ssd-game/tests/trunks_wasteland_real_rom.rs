//! "The Boy from the Future", the wasteland (64) and its cave (89) on the real game, headless: a save in the state a save
//! of pack 0.9 leaves after the intro walks on to the landing, Bulma's plane lands and she is talked to, the capsules are
//! taken, the cave is entered and left, and a Save made in the cave is Continued there. With `SSD_FRAMES=<dir>` the frames
//! are captured and checked (`tests/look`).
//!
//! Needs the game's ROM and the pack's art:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test trunks_wasteland_real_rom -- --ignored --nocapture`.

mod look;

use ssd_catalogue::Game;
use ssd_game::mods::state;
use ssd_menus::mods_state::{ModState, ModsSidecar};
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

const GAME_MODE: usize = 0x24;
const BATTLE: u8 = 0x02;
const GAME_OVER: u8 = 0x0D;
const MAP_ID: usize = 0x1A0;
const LEADER: usize = 0x1A2;
const SCENE_STATE: usize = 0x1648;
const SCENE_ID: usize = 0x1D8;
/// The frame the mod state is put in (the title is gone by), and the frame the field is up.
const STATE_AT: u32 = 700;
const BOOTED: u32 = 1500;
const WASTELAND: u8 = 64;
const CAVE: u8 = 89;

struct Pack {
    rom: Vec<u8>,
    dir: PathBuf,
    image: Vec<u8>,
}

#[derive(Clone)]
struct Saved {
    sram: Vec<u8>,
    state: ModState,
}

impl Pack {
    fn open() -> Self {
        let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
        let rom = ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap().bytes;
        assert_eq!(ssd_rom::crc32(&rom), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
        let packs = [ssd_mod::Pack::open(&dir).expect("the pack opens")];
        let image = ssd_mod::build(&rom, &packs, Some("trunks")).expect("built").bytes;
        Self { rom, dir, image }
    }

    /// The chapter's fresh save with the party put on `map` at `leader`.
    fn fresh(&self, map: u8, leader: (u16, u16)) -> Saved {
        let packs = [ssd_mod::Pack::open(&self.dir).unwrap()];
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let mut chapter = chapters.iter().find(|c| c.id == "trunks").unwrap().clone();
        chapter.map = map;
        (chapter.leader.x, chapter.leader.y) = leader;
        (chapter.follower.x, chapter.follower.y) = (leader.0 - 128, leader.1.saturating_sub(120));
        let objects = ssd_mod::pack_objects(&packs, Some("trunks")).unwrap();
        let game = Game::from_rom(&self.rom)
            .unwrap()
            .with_image(&self.image)
            .with_objects(objects.iter().map(|o| (o.row.id, o.row.attributes)));
        let made = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap();
        let sram = made.save.as_bytes().to_vec();
        let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
        let sum = u16::from_le_bytes([sram[at], sram[at + 1]]);
        // A chapter with nothing to keep outside the cartridge has no state of its own.
        let state = made
            .sidecar()
            .and_then(|bytes| ModsSidecar::from_bytes(&bytes).unwrap().entry_for(0, sum).cloned())
            .unwrap_or_default();
        Saved { sram, state }
    }

    /// Power on with the cartridge, the chapter's state put back; `flags` replaces the story's flags when given.
    fn load(&self, name: &str, saved: &Saved, flags: Option<&[usize]>) -> Run {
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), saved.sram.clone());
        let mut machine = Machine::with_image(
            self.image.clone(),
            ssd_rom::crc32(&self.rom),
            Box::new(saves),
            DEFAULT_WRAM_SEED,
        )
        .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        ssd_game::cheats::install(&mut table);
        machine.set_hook_table(Some(table));
        let packs = [ssd_mod::Pack::open(&self.dir).unwrap()];
        let built = ssd_mod::build(&self.rom, &packs, Some("trunks")).unwrap();
        let look = look::Look::from_env(name, &self.rom, &built, &self.dir);
        machine.set_line_log(look.is_some());
        let maps = look::checks::Maps::new(&self.rom, &packs[0]);
        let mut run = Run { machine, look, maps };
        run.wait(STATE_AT);
        for event in state::apply_events(&saved.state) {
            if let HostEvent::Wram { address, bytes } = event {
                run.machine.write_wram(address, &bytes).unwrap();
            }
        }
        if let Some(on) = flags {
            let mut bytes = [0_u8; 256];
            for &flag in on {
                bytes[flag / 8] |= 1 << (flag % 8);
            }
            run.machine.write_wram(state::FLAGS_MARKER_AT, b"SSDf").unwrap();
            run.machine.write_wram(state::FLAGS, &bytes).unwrap();
        }
        run.wait(BOOTED - STATE_AT);
        run
    }
}

struct Run {
    machine: Machine,
    look: Option<look::Look>,
    maps: look::checks::Maps,
}

impl Run {
    fn step(&mut self, pad: Joypad) {
        self.machine.run_frame(pad, &mut NullAudio).unwrap();
        if let Some(look) = self.look.as_mut() {
            look.after_frame(&self.machine);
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
        self.byte(GAME_MODE) & 0x7F
    }

    fn map(&self) -> u8 {
        self.byte(MAP_ID)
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

    fn scene(&self) -> Option<u8> {
        (self.byte(SCENE_STATE) != 0).then(|| self.byte(SCENE_ID))
    }

    fn tap(&mut self, pad: Joypad, then: u32) {
        for _ in 0..4 {
            self.step(pad);
        }
        self.wait(then);
    }

    /// The field steady for 90 frames, pressing A through what is on the way (battles included).
    fn settle(&mut self) {
        let mut steady = 0;
        for frame in 0..60_000_u32 {
            let quiet = self.byte(GAME_MODE) == 0 && self.byte(SCENE_STATE) == 0;
            steady = if quiet { steady + 1 } else { 0 };
            assert_ne!(self.mode(), GAME_OVER, "a battle is lost");
            if steady >= 90 {
                return;
            }
            self.step(Joypad { a: frame % 32 < 4 && !quiet, ..Joypad::default() });
        }
        panic!("the field does not settle (mode {:#04x})", self.mode());
    }

    /// The places (8 pixels apart) of a shortest route from the leader into `rect`.
    fn route(&self, rect: (u16, u16, u16, u16)) -> Option<Vec<(u16, u16)>> {
        let stands = |(i, j): (u16, u16)| {
            (1..1024).contains(&i)
                && (1..1024).contains(&j)
                && self.maps.leader_blocked(self.map(), (i * 8, j * 8)).is_none()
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

    /// Walks into the rectangle of the map by a shortest route, until `done`; random battles on the way are fought.
    fn walk(&mut self, what: &str, rect: (u16, u16, u16, u16), done: impl Fn(&Self) -> bool) {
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
                    if self.mode() == BATTLE {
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
            self.wait(10);
        }
        assert!(done(self), "{what}: stopped at {:?}, mode {:#04x}", self.leader(), self.mode());
    }

    /// Walks into the trigger of a capsule and reads its line: its flag is set.
    fn take_capsule(&mut self, what: &str, rect: (u16, u16, u16, u16), flag: usize) {
        self.walk(what, rect, |r| r.scene().is_some());
        self.settle();
        assert!(self.flag(flag), "{what}: taken");
    }

    /// The game's own Save, from the field to the first slot.
    fn save(&mut self) -> Saved {
        let a = Joypad { a: true, ..Joypad::default() };
        let b = Joypad { b: true, ..Joypad::default() };
        let down = Joypad { down: true, ..Joypad::default() };
        let before = self.machine.sram().expect("a cartridge").to_vec();
        self.tap(a, 120);
        for _ in 0..4 {
            self.tap(down, 30);
        }
        self.tap(a, 120);
        for _ in 0..4 {
            self.tap(down, 30);
        }
        self.tap(a, 120);
        self.tap(a, 120);
        self.tap(a, 200);
        let sram = self.machine.sram().unwrap().to_vec();
        assert_ne!(sram, before, "the game saved (map {}, mode {:#04x})", self.map(), self.mode());
        let state = state::capture(self.machine.wram());
        for _ in 0..3 {
            self.tap(a, 60);
            self.tap(b, 60);
        }
        Saved { sram, state }
    }

    fn finish(&self) {
        if let Some(look) = self.look.as_ref() {
            look.finish();
        }
    }
}

/// A save of pack 0.9 after the vanguard (flags 1 and 2) walks to the landing, past no new scene.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_save_past_the_vanguard_walks_on_to_the_landing() {
    let pack = Pack::open();
    let saved = pack.fresh(WASTELAND, (752, 288));
    let mut run = pack.load("trunks-09", &saved, Some(&[1, 2]));
    assert_eq!(run.map(), WASTELAND);
    run.walk("the landing", (368, 208, 48, 48), |r| r.scene() == Some(84));
    // The camp and the ship, seen from where the scene puts the party.
    run.wait(240);
    assert!(!run.flag(66), "no plane in a save past the vanguard");
    run.finish();
}

/// From the intro on: the vanguard's still, Bulma's landing and talk, the capsules, the cave there and back, and a Save
/// made in the cave.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_wasteland_and_the_cave_are_walked_and_saved() {
    let pack = Pack::open();
    let saved = pack.fresh(WASTELAND, (136, 616));
    let mut run = pack.load("trunks-wasteland", &saved, Some(&[1]));
    run.settle();
    // Bulma's plane, in the mouth of the way up from the start.
    run.walk("the way up", (144, 464, 112, 48), |r| r.scene() == Some(149));
    run.settle();
    assert!(run.flag(66), "Bulma has landed");
    // Bulma, talked to from below.
    run.walk("Bulma", (216, 440, 8, 8), |r| r.leader().1 <= 444 && r.leader().0.abs_diff(216) <= 4);
    for _ in 0..20 {
        run.step(Joypad { up: true, ..Joypad::default() });
    }
    // The talk and its three pages: one press opens it, one a page goes on or closes it.
    for _ in 0..4 {
        run.tap(Joypad { a: true, ..Joypad::default() }, 120);
    }
    // And the party's faces round the talk are closed.
    for _ in 0..3 {
        run.tap(Joypad { b: true, ..Joypad::default() }, 60);
    }
    let before = run.leader();
    for _ in 0..30 {
        run.step(Joypad { right: true, ..Joypad::default() });
    }
    assert_ne!(run.leader(), before, "the talk is over (mode {:#04x})", run.mode());
    run.settle();
    // The cave: in by its mouth, the capsule in the far chamber, a Save and Continue, out by the same mouth.
    run.walk("the cave mouth", (552, 432, 8, 16), |r| r.map() == CAVE);
    run.settle();
    assert_eq!(run.leader(), (136, 264));
    run.take_capsule("the cave's capsule", (552, 80, 32, 32), 72);
    // Away from the capsule's place: the harness puts the flags back some frames after the field is up.
    run.walk("the way down", (608, 208, 24, 24), |r| r.leader().1 >= 200);
    run.settle();
    let saved = run.save();
    let at = run.leader();
    run.finish();
    let mut run = pack.load("trunks-cave-continue", &saved, None);
    assert_eq!((run.map(), run.leader()), (CAVE, at), "Continue in the cave");
    assert!(run.flag(72) && run.flag(66));
    run.walk("the cave's way out", (0, 240, 24, 48), |r| r.map() == WASTELAND);
    run.settle();
    assert_eq!(run.leader(), (552, 472));
    // The vanguard's pass opens with the still of the ship.
    run.walk("the vanguard", (720, 288, 64, 48), |r| r.scene() == Some(83));
    run.wait(200);
    run.finish();
    // The north-east's and the south-east's capsules, past the vanguard's place (its flag set).
    let saved = pack.fresh(WASTELAND, (744, 360));
    let mut run = pack.load("trunks-capsules", &saved, Some(&[1, 2]));
    run.take_capsule("the north-east capsule", (928, 256, 16, 16), 70);
    run.take_capsule("the south-east capsule", (800, 664, 16, 24), 71);
    run.finish();
}

/// The cave opens from the front only: walking up into its mouth goes in; walking along the rock, as high as the party can,
/// goes past it either way.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_cave_opens_from_the_front_and_not_to_a_party_walking_past() {
    let pack = Pack::open();
    let up = Joypad { up: true, ..Joypad::default() };
    let left = Joypad { left: true, ..Joypad::default() };
    let right = Joypad { right: true, ..Joypad::default() };
    let hold = |run: &mut Run, pad: Joypad, frames: u32| {
        for _ in 0..frames {
            if run.map() != WASTELAND {
                return;
            }
            run.step(pad);
        }
    };
    let saved = pack.fresh(WASTELAND, (552, 472));
    let mut run = pack.load("trunks-cave-front", &saved, Some(&[1, 66]));
    run.settle();
    hold(&mut run, up, 90);
    assert_eq!(run.map(), CAVE, "from the front, at {:?}", run.leader());
    for (x, along, past) in [(600_u16, left, 520_u16), (520, right, 592)] {
        let saved = pack.fresh(WASTELAND, (x, 472));
        let mut run = pack.load("trunks-cave-past", &saved, Some(&[1, 66]));
        run.settle();
        // Up against the rock, then along it with up still held off.
        hold(&mut run, up, 90);
        let at = run.leader();
        hold(&mut run, along, 120);
        assert_eq!(run.map(), WASTELAND, "from {at:?} the party is not taken in");
        let (now, _) = run.leader();
        assert!(
            if x > past { now <= past } else { now >= past },
            "from {at:?} to {:?}",
            run.leader()
        );
    }
}

/// The mouth is the dark opening of the rock as drawn (x 545 to 570): walking straight up into it from any cell of it, left
/// side, middle or right side, goes in; the cells outside it, on either side, do not.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_cave_opens_from_every_cell_of_the_drawn_mouth() {
    let pack = Pack::open();
    let up = Joypad { up: true, ..Joypad::default() };
    for (x, enters) in [
        (534, false),
        (542, false),
        (550, true),
        (558, true),
        (566, true),
        (570, true),
        (580, false),
    ] {
        let saved = pack.fresh(WASTELAND, (x, 472));
        let mut run = pack.load("trunks-cave-cells", &saved, Some(&[1, 66]));
        run.settle();
        for _ in 0..120 {
            if run.map() != WASTELAND {
                break;
            }
            run.step(up);
        }
        assert_eq!(run.map() == CAVE, enters, "walking up from x {x}, at {:?}", run.leader());
    }
}
