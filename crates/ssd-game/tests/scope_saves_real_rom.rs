//! Saves of "The Boy from the Future" and "The Androids" (`examples/story-trunks`) made inside a house, on a shop's map, on
//! a floor of the lab, in the ship after a gravity trial, in the cave, on the real game with the game's own Save: what a
//! player's device holds (the cartridge's SRAM and the `ssd.mods` sidecar). They load, the way out leads back to the place
//! the party came in from and does not send it in again, and the shop and the gravity room still open.
//!
//! The reference saves live outside the repository, in the folder `SSD_SCOPE_SAVES` (`<name>.sav`, the SRAM, and
//! `<name>.mods`, the sidecar). `make_the_reference_saves` writes them (it was run on the code of 0.6.8, before chapters
//! could scope their scenes, maps and triggers); `the_reference_saves_go_on` loads them with the code of now. Without
//! `SSD_SCOPE_SAVES` both say so and pass.
//!
//! Needs the pack's art (`tools/mods/story-art.py`), in the repository's pack or in the folder `SSD_STORY_PACK`.
//! `SSD_ROM_PATH=... SSD_SCOPE_SAVES=<dir> cargo test -p ssd-game --release --test scope_saves_real_rom -- --ignored
//! --nocapture --test-threads 1`.

use ssd_catalogue::Game;
use ssd_game::mods::state;
use ssd_menus::mods_state::{ModState, ModsSidecar};
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use std::path::{Path, PathBuf};

const GAME_MODE: usize = 0x24;
const BATTLE: u8 = 0x02;
const MAP_ID: usize = 0x01A0;
const LEADER: usize = 0x01A2;
const SCENE_ID: usize = 0x01D8;
const SCENE_STATE: usize = 0x1648;
const SHOP_MODE: usize = 0x07AF;
const FIELD_STATE: usize = 0x0025;
const ENEMIES: u32 = 0x7E_0E00;
/// The frame the mod state is put in (the title is gone by), and the frame the field is up.
const STATE_AT: u32 = 700;
const BOOTED: u32 = 1500;

/// A save to make: its name, the chapter, the map and place the party starts on, the story's flags, the place inside the
/// door it goes in by, the map behind the door, and what is done there before the Save.
struct Place {
    name: &'static str,
    chapter: &'static str,
    map: u8,
    start: (u16, u16),
    story: &'static [usize],
    door: (u16, u16),
    inside: u8,
    kind: Kind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A house: the way out is the mat, a `back` door.
    House,
    /// A shop on its own map, with a `back` mat; its keeper stands at this column, behind the counter.
    Shop(u16),
    /// The ship's gravity room: a trial is won before the Save, and the mat is a `back` door.
    Gravity,
    /// A plain door both ways (the lab, the cave): the way back is the door at this place.
    Plain((u16, u16)),
}

const ANDROIDS_WAIT: &[usize] = &[20];
const ANDROIDS_LAB: &[usize] = &[20, 21, 22, 23, 24, 25, 26, 27, 46];
const ANDROIDS_VILLAGE: &[usize] = &[20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34];

const PLACES: [Place; 7] = [
    Place {
        name: "androids-house",
        chapter: "androids",
        map: 65,
        start: (684, 452),
        story: ANDROIDS_WAIT,
        door: (104, 560),
        inside: 122,
        kind: Kind::House,
    },
    Place {
        name: "androids-shop",
        chapter: "androids",
        map: 65,
        start: (684, 452),
        story: ANDROIDS_WAIT,
        door: (528, 240),
        inside: 120,
        kind: Kind::Shop(232),
    },
    Place {
        name: "androids-village-shop",
        chapter: "androids",
        map: 79,
        start: (240, 300),
        story: ANDROIDS_VILLAGE,
        door: (244, 244),
        inside: 124,
        kind: Kind::Shop(264),
    },
    Place {
        name: "androids-gravity",
        chapter: "androids",
        map: 65,
        start: (684, 452),
        story: ANDROIDS_WAIT,
        door: (544, 412),
        inside: 121,
        kind: Kind::Gravity,
    },
    Place {
        name: "androids-lab",
        chapter: "androids",
        map: 68,
        start: (200, 296),
        story: ANDROIDS_LAB,
        door: (648, 300),
        inside: 77,
        kind: Kind::Plain((16, 264)),
    },
    Place {
        name: "trunks-cave",
        chapter: "trunks",
        map: 64,
        start: (552, 472),
        story: &[65, 66],
        door: (556, 440),
        inside: 89,
        kind: Kind::Plain((16, 264)),
    },
    Place {
        name: "trunks-shop",
        chapter: "trunks",
        map: 86,
        start: (192, 320),
        story: &[65],
        door: (190, 280),
        inside: 87,
        kind: Kind::Shop(264),
    },
];

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let rom = ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// The story pack's folder with its art: `SSD_STORY_PACK`, else the repository's.
fn this_pack() -> PathBuf {
    std::env::var_os("SSD_STORY_PACK").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks"),
        PathBuf::from,
    )
}

fn saves_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("SSD_SCOPE_SAVES").map(PathBuf::from);
    if dir.is_none() {
        println!("SSD_SCOPE_SAVES is not set: no reference saves");
    }
    dir
}

/// What a cartridge and its sidecar hold.
#[derive(Clone)]
struct Saved {
    sram: Vec<u8>,
    state: ModState,
}

impl Saved {
    fn checksum(&self) -> u16 {
        let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
        u16::from_le_bytes([self.sram[at], self.sram[at + 1]])
    }

    fn write(&self, dir: &Path, name: &str) {
        std::fs::create_dir_all(dir).unwrap();
        std::fs::write(dir.join(format!("{name}.sav")), &self.sram).unwrap();
        let mut sidecar = ModsSidecar::empty();
        sidecar.store(0, self.checksum(), self.state.clone());
        std::fs::write(dir.join(format!("{name}.mods")), sidecar.to_bytes()).unwrap();
    }

    fn read(dir: &Path, name: &str) -> Self {
        let sram = std::fs::read(dir.join(format!("{name}.sav")))
            .unwrap_or_else(|error| panic!("{name}.sav: {error}"));
        let mut saved = Self { sram, state: ModState::default() };
        let sidecar =
            ModsSidecar::from_bytes(&std::fs::read(dir.join(format!("{name}.mods"))).unwrap())
                .unwrap();
        if let Some(state) = sidecar.entry_for(0, saved.checksum()) {
            saved.state = state.clone();
        }
        saved
    }
}

/// The image of the pack's session of a chapter.
struct Session {
    rom: Vec<u8>,
    chapter: &'static str,
    image: Vec<u8>,
}

impl Session {
    fn open(rom: &[u8], chapter: &'static str) -> Self {
        let pack = ssd_mod::Pack::open(&this_pack()).expect("the pack opens");
        let image = ssd_mod::build(rom, &[pack], Some(chapter)).expect("built").bytes;
        Self { rom: rom.to_vec(), chapter, image }
    }

    /// The chapter's fresh save with the party put on `map` at `leader`.
    fn fresh(&self, map: u8, leader: (u16, u16)) -> Saved {
        let packs = [ssd_mod::Pack::open(&this_pack()).unwrap()];
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let mut chapter = chapters.iter().find(|c| c.id == self.chapter).unwrap().clone();
        chapter.map = map;
        (chapter.leader.x, chapter.leader.y) = leader;
        (chapter.follower.x, chapter.follower.y) =
            (leader.0.saturating_sub(128), leader.1.saturating_sub(120));
        let objects = ssd_mod::pack_objects(&packs, Some(self.chapter)).unwrap();
        let game = Game::from_rom(&self.rom)
            .unwrap()
            .with_image(&self.image)
            .with_objects(objects.iter().map(|o| (o.row.id, o.row.attributes)));
        let made = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap();
        let mut saved = Saved { sram: made.save.as_bytes().to_vec(), state: ModState::default() };
        if let Some(bytes) = made.sidecar() {
            let sidecar = ModsSidecar::from_bytes(&bytes).unwrap();
            if let Some(state) = sidecar.entry_for(0, saved.checksum()) {
                saved.state = state.clone();
            }
        }
        saved
    }

    /// Power on with the cartridge: the chapter's Continue, with no input, and the sidecar's state as the menu driver
    /// puts it back. `story` replaces the flags when given.
    fn load(&self, saved: &Saved, story: Option<&[usize]>) -> Run {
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
        let mut run = Run { machine };
        run.wait(STATE_AT);
        for event in state::apply_events(&saved.state) {
            if let HostEvent::Wram { address, bytes } = event {
                run.machine.write_wram(address, &bytes).unwrap();
            }
        }
        if let Some(on) = story {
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
}

fn pad(direction: char) -> Joypad {
    match direction {
        'u' => Joypad { up: true, ..Joypad::default() },
        'd' => Joypad { down: true, ..Joypad::default() },
        'l' => Joypad { left: true, ..Joypad::default() },
        'r' => Joypad { right: true, ..Joypad::default() },
        'a' => Joypad { a: true, ..Joypad::default() },
        _ => Joypad { b: true, ..Joypad::default() },
    }
}

impl Run {
    fn step(&mut self, pad: Joypad) {
        self.machine.run_frame(pad, &mut NullAudio).unwrap();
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

    fn scene(&self) -> (u8, u8) {
        (self.byte(SCENE_ID), self.byte(SCENE_STATE))
    }

    fn leader(&self) -> (u16, u16) {
        let w = self.machine.wram();
        (
            u16::from_le_bytes([w[LEADER], w[LEADER + 1]]),
            u16::from_le_bytes([w[LEADER + 2], w[LEADER + 3]]),
        )
    }

    fn free(&self) -> bool {
        self.mode() == 0 && self.byte(SCENE_STATE) == 0 && self.byte(FIELD_STATE) == 0
    }

    fn put(&mut self, (x, y): (u16, u16)) {
        self.machine.write_wram(0x7E_01A2, &x.to_le_bytes()).unwrap();
        self.machine.write_wram(0x7E_01A4, &y.to_le_bytes()).unwrap();
    }

    fn tap(&mut self, pad: Joypad, then: u32) {
        for _ in 0..4 {
            self.step(pad);
        }
        self.wait(then);
    }

    fn hold(&mut self, pad: Joypad, frames: u32) {
        for _ in 0..frames {
            self.step(pad);
        }
    }

    /// A pressed now and then until `done`; whether it came.
    fn mash(&mut self, frames: u32, done: impl Fn(&Self) -> bool) -> bool {
        for frame in 0..frames {
            if done(self) {
                return true;
            }
            self.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        }
        done(self)
    }

    /// No input until `done`; whether it came.
    fn idle(&mut self, frames: u32, done: impl Fn(&Self) -> bool) -> bool {
        for _ in 0..frames {
            if done(self) {
                return true;
            }
            self.step(Joypad::default());
        }
        done(self)
    }

    /// Stands on `at` and waits for the change to `to`.
    fn through(&mut self, at: (u16, u16), to: u8) {
        let from = self.map();
        self.put(at);
        assert!(self.idle(600, |r| r.map() == to), "from map {from} at {at:?} to map {to}");
        assert!(self.idle(600, Run::free), "the field of map {to}");
        self.wait(30);
    }

    /// The game's own Save, from the field to the first slot: the command menu, Menu, Save, Yes, the slot.
    fn save(&mut self) -> Saved {
        let before = self.machine.sram().expect("a cartridge").to_vec();
        self.tap(pad('a'), 120);
        for _ in 0..4 {
            self.tap(pad('d'), 30);
        }
        self.tap(pad('a'), 120);
        for _ in 0..4 {
            self.tap(pad('d'), 30);
        }
        self.tap(pad('a'), 120);
        self.tap(pad('a'), 120);
        self.tap(pad('a'), 200);
        let sram = self.machine.sram().unwrap().to_vec();
        assert_ne!(sram, before, "the game saved (map {}, mode {:#04x})", self.map(), self.mode());
        let state = state::capture(self.machine.wram());
        for _ in 0..3 {
            self.tap(pad('a'), 60);
            self.tap(pad('b'), 60);
        }
        assert!(self.idle(300, Run::free), "the field after the Save");
        Saved { sram, state }
    }

    /// The shop of the map opens when the keeper at column `x` is talked to; then it is closed.
    fn shop_opens(&mut self, what: &str, x: u16) {
        self.put((x, 250));
        self.hold(pad('u'), 120);
        self.wait(10);
        let mut opened = false;
        for _ in 0..4 {
            self.tap(pad('a'), 120);
            if self.byte(SHOP_MODE) != 0 {
                opened = true;
                break;
            }
        }
        assert!(
            opened,
            "{what}: the shop opens (leader {:?}, scene {:?})",
            self.leader(),
            self.scene()
        );
        for _ in 0..10 {
            if self.byte(SHOP_MODE) == 0 && self.free() {
                break;
            }
            self.tap(pad('b'), 100);
        }
        assert_eq!(self.byte(SHOP_MODE), 0, "{what}: the shop is closed");
    }

    /// The operator of the ship's gravity room starts its scene (the selector).
    fn operator_talks(&mut self) -> bool {
        self.put((256, 328));
        self.wait(10);
        for _ in 0..60 {
            if self.leader().0 <= 250 {
                break;
            }
            self.step(pad('l'));
        }
        self.hold(pad('u'), 200);
        for _ in 0..6 {
            self.tap(pad('a'), 100);
            if self.scene() == (241, self.byte(SCENE_STATE)) && self.byte(SCENE_STATE) != 0 {
                return true;
            }
        }
        false
    }

    /// A trial of the gravity room, won: the operator, the first gravity, the enemies at 1 HP.
    fn win_a_trial(&mut self) {
        assert!(self.operator_talks(), "the operator starts scene 241 (scene {:?})", self.scene());
        self.wait(120);
        assert!(self.mash(2_000, |r| r.mode() == BATTLE), "the trial starts");
        self.wait(240);
        for slot in 0..5 {
            let at = ENEMIES + 0x20 * slot;
            if self.byte((at - 0x7E_0000) as usize) & 0xC0 != 0 {
                self.machine.write_wram(at + 3, &1_u16.to_le_bytes()).unwrap();
            }
        }
        assert!(self.mash(30_000, |r| r.map() == 121 && r.free()), "the trial is won");
        self.wait(60);
    }
}

/// Writes the reference saves: each place's way in, a step (or the trial), and the game's Save.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH) and SSD_SCOPE_SAVES"]
fn make_the_reference_saves() {
    let Some(dir) = saves_dir() else { return };
    let rom = rom();
    for place in &PLACES {
        let session = Session::open(&rom, place.chapter);
        let mut run = session.load(&session.fresh(place.map, place.start), Some(place.story));
        assert_eq!((run.map(), run.mode()), (place.map, 0), "{}: the start", place.name);
        assert!(
            run.idle(600, Run::free),
            "{}: a free party at the start (scene {:?}, field {})",
            place.name,
            run.scene(),
            run.byte(FIELD_STATE)
        );
        run.through(place.door, place.inside);
        if place.kind == Kind::Gravity {
            run.win_a_trial();
        } else {
            run.hold(pad('u'), 12);
            run.wait(30);
        }
        assert_eq!(run.map(), place.inside, "{}", place.name);
        let here = run.leader();
        let saved = run.save();
        saved.write(&dir, place.name);
        println!(
            "{}: saved on map {} at {here:?}, door {:?}",
            place.name, place.inside, saved.state.door
        );
    }
}

/// The doors of a session of `chapter` (`None`: of every triggers file of the pack, as when the saves were made).
fn doors(chapter: Option<&str>) -> usize {
    let pack = ssd_mod::Pack::open(&this_pack()).expect("the pack opens");
    pack.manifest
        .triggers
        .iter()
        .filter(|entry| chapter.is_none() || ssd_mod::applies(&entry.chapters, chapter))
        .map(|entry| pack.doors(entry).unwrap().unwrap_or_default().len())
        .sum()
}

/// Loads each reference save with the code of now: the place, the shop or the gravity room, the way out to the place the
/// party came in from, and no way in again. Each session has only its chapter's doors, so they are numbered otherwise
/// than when the saves were made, and the way out still finds the door the party went in by.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH) and SSD_SCOPE_SAVES"]
fn the_reference_saves_go_on() {
    let Some(dir) = saves_dir() else { return };
    let rom = rom();
    for chapter in ["trunks", "androids"] {
        let (all, own) = (doors(None), doors(Some(chapter)));
        assert!(own < all, "{chapter}: {own} doors of the pack's {all}");
        println!("{chapter}: {own} doors of the pack's {all}");
    }
    go_on(&dir, &rom);
}

fn go_on(dir: &Path, rom: &[u8]) {
    for place in &PLACES {
        let session = Session::open(rom, place.chapter);
        let saved = Saved::read(dir, place.name);
        let mut run = session.load(&saved, None);
        assert_eq!(
            (run.map(), run.mode()),
            (place.inside, 0),
            "{}: loads where it was",
            place.name
        );
        assert!(run.idle(600, Run::free), "{}: a free party", place.name);
        for &flag in place.story {
            let at = (state::FLAGS - 0x7E_0000) as usize + flag / 8;
            assert!(run.byte(at) & (1 << (flag % 8)) != 0, "{}: flag {flag}", place.name);
        }
        match place.kind {
            Kind::Shop(x) => run.shop_opens(place.name, x),
            Kind::Gravity => {
                assert!(run.operator_talks(), "{}: the operator's scene", place.name);
                assert!(run.mash(3_000, |r| r.mode() == BATTLE), "{}: a trial starts", place.name);
                println!("{}: the gravity room opens", place.name);
                // The selector is not taken further: the trial's battle is enough.
                let reloaded = session.load(&saved, None);
                run = reloaded;
                assert!(run.idle(600, Run::free));
            }
            Kind::House | Kind::Plain(_) => {}
        }
        let (back, to) = match place.kind {
            Kind::Plain(at) => (at, place.map),
            _ => ((256, 368), place.map),
        };
        run.through(back, to);
        match place.kind {
            Kind::Plain(_) => {}
            _ => assert_eq!(run.leader(), place.door, "{}: back where it went in", place.name),
        }
        let landed = run.leader();
        run.wait(400);
        assert_eq!(run.map(), place.map, "{}: not sent in again from {landed:?}", place.name);
        println!("{}: back on map {} at {landed:?}", place.name, place.map);
    }
}
