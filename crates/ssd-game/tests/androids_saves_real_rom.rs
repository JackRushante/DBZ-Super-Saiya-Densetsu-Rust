//! "The Androids" (`examples/story-trunks`) on the real game, what the play of the chapter does not do: a battle lost
//! (Game Over, the chapter's save again, the fight there again, once), Save and Continue inside the extension's maps
//! with the game's own Save, and saves of pack 0.8 that go on with this pack.
//!
//! Needs the game's ROM and the pack's art. The 0.8 saves also need `SSD_PACK08`, the folder of the 0.8 pack
//! (`examples/story-trunks` as it was at that version, with its art); without it that test says so and passes.
//! With `SSD_FRAMES=<dir>` a picture of the field after each Continue is written (`look`).
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test androids_saves_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_game::mods::state;
use ssd_menus::mods_state::{ModState, ModsSidecar};
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

mod look;

const GAME_MODE: usize = 0x24;
const BATTLE: u8 = 0x02;
const GAME_OVER: u8 = 0x0D;
const MAP_ID: usize = 0x01A0;
const LEADER: usize = 0x01A2;
const SCENE_ID: usize = 0x01D8;
const SCENE_STATE: usize = 0x1648;
const PARTY: u32 = 0x7E_0B00;
const PARTY_COUNT: usize = 0x01BB;
const ENEMIES: u32 = 0x7E_0E00;
const GROUP: usize = 0x0EA3;
const FLEE: usize = 0x0EA2;
/// The frame the mod state is put in (the title is gone by), and the frame the field is up.
const STATE_AT: u32 = 700;
const BOOTED: u32 = 1500;
/// The power-ons so far.
static LOADS: AtomicU32 = AtomicU32::new(0);

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let rom = ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

fn this_pack() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks")
}

/// The image of a pack folder's "androids" session.
struct Pack {
    rom: Vec<u8>,
    dir: PathBuf,
    image: Vec<u8>,
}

/// What a cartridge and its sidecar hold.
#[derive(Clone)]
struct Saved {
    sram: Vec<u8>,
    state: ModState,
}

fn flags(machine: &mut Machine, on: &[usize]) {
    let mut bytes = [0_u8; 256];
    for &flag in on {
        bytes[flag / 8] |= 1 << (flag % 8);
    }
    machine.write_wram(state::FLAGS_MARKER_AT, b"SSDf").unwrap();
    machine.write_wram(state::FLAGS, &bytes).unwrap();
}

impl Pack {
    fn open(dir: &Path) -> Self {
        let rom = rom();
        let packs = [ssd_mod::Pack::open(dir).expect("the pack opens")];
        let image = ssd_mod::build(&rom, &packs, Some("androids")).expect("built").bytes;
        Self { rom, dir: dir.to_owned(), image }
    }

    /// The chapter's fresh save with the party put on `map` at `leader`.
    fn fresh(&self, map: u8, leader: (u16, u16)) -> Saved {
        let packs = [ssd_mod::Pack::open(&self.dir).unwrap()];
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let mut chapter = chapters.iter().find(|c| c.id == "androids").unwrap().clone();
        chapter.map = map;
        (chapter.leader.x, chapter.leader.y) = leader;
        (chapter.follower.x, chapter.follower.y) = (leader.0 - 128, leader.1.saturating_sub(120));
        let objects = ssd_mod::pack_objects(&packs, Some("androids")).unwrap();
        let game = Game::from_rom(&self.rom)
            .unwrap()
            .with_image(&self.image)
            .with_objects(objects.iter().map(|o| (o.row.id, o.row.attributes)));
        let made = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap();
        let sram = made.save.as_bytes().to_vec();
        let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
        let sum = u16::from_le_bytes([sram[at], sram[at + 1]]);
        let state = ModsSidecar::from_bytes(&made.sidecar().unwrap())
            .unwrap()
            .entry_for(0, sum)
            .unwrap()
            .clone();
        Saved { sram, state }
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
        // The story fix that lets a button leave the Game Over screen (`cheats::GAME_OVER_LOOP`), as the game ships.
        ssd_game::cheats::install(&mut table);
        machine.set_hook_table(Some(table));
        // Each power-on has a folder of its own for its pictures.
        let load = LOADS.fetch_add(1, Ordering::Relaxed);
        let look = look::Look::from_env(
            &format!("androids-saves-{load:02}"),
            &self.rom,
            &ssd_mod::build(
                &self.rom,
                &[ssd_mod::Pack::open(&self.dir).unwrap()],
                Some("androids"),
            )
            .unwrap(),
            &self.dir,
        );
        machine.set_line_log(look.is_some());
        let mut run = Run { machine, look, flags: story.map(<[usize]>::to_vec) };
        run.restart(saved);
        run
    }
}

struct Run {
    machine: Machine,
    look: Option<look::Look>,
    flags: Option<Vec<usize>>,
}

impl Run {
    /// From a power-on or the boot after a Game Over to the field of the cartridge's save.
    fn restart(&mut self, saved: &Saved) {
        self.wait(STATE_AT);
        for event in state::apply_events(&saved.state) {
            if let HostEvent::Wram { address, bytes } = event {
                self.machine.write_wram(address, &bytes).unwrap();
            }
        }
        if let Some(on) = &self.flags {
            flags(&mut self.machine, on);
        }
        self.wait(BOOTED - STATE_AT);
    }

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

    fn flagx(&self, flag: usize) -> bool {
        let at = (state::FLAGS - 0x7E_0000) as usize + flag / 8;
        self.byte(at) & (1 << (flag % 8)) != 0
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

    /// A pressed now and then until `done`; whether it came.
    fn mash(&mut self, frames: u32, done: impl Fn(&Self) -> bool) -> bool {
        for frame in 0..frames {
            if done(self) {
                return true;
            }
            self.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        }
        false
    }

    /// The game's own Save, from the field to the first slot: the command menu, Menu, Save, Yes, the slot.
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

    /// The battle that begins now is lost: the party has 1 HP and nothing to hit with, the enemies much of both.
    fn lose(&mut self) {
        assert!(self.mash(3_000, |r| r.mode() == BATTLE), "a battle starts");
        let group = self.byte(GROUP);
        // No enemy runs away (bit 5, as the scripts set it before their story fights): this battle is to be lost.
        let flee = self.byte(FLEE) | 0x20;
        self.machine.write_wram(0x7E_0000 + FLEE as u32, &[flee]).unwrap();
        self.wait(240);
        for slot in 0..u32::from(self.byte(PARTY_COUNT)) {
            self.machine.write_wram(PARTY + 0x20 * slot + 3, &1_u16.to_le_bytes()).unwrap();
            self.machine.write_wram(PARTY + 0x20 * slot + 7, &[1, 0, 0]).unwrap();
            if state::block_live(self.machine.wram()) {
                let high = state::BLOCK + state::PARTY_HIGH as u32 + 2 * slot;
                self.machine.write_wram(high, &[0, 0]).unwrap();
            }
        }
        for slot in 0..5 {
            let at = ENEMIES + 0x20 * slot;
            if self.byte((at - 0x7E_0000) as usize) & 0xC0 != 0 {
                self.machine.write_wram(at + 3, &60_000_u16.to_le_bytes()).unwrap();
            }
        }
        let lost = self.mash(30_000, |r| r.mode() == GAME_OVER);
        assert!(
            lost,
            "group {group}: the Game Over (mode {:#04x}, phase {}, member {:?}, enemy {:?})",
            self.mode(),
            self.byte(0xAB),
            &self.machine.wram()[0xB00..0xB0C],
            &self.machine.wram()[0xE00..0xE0C],
        );
    }
}

/// A Game Over's way back: the screen is left with A and the chapter's save comes up again, as a Continue.
fn after_game_over(run: &mut Run, saved: &Saved) {
    assert!(run.mash(3_000, |r| r.mode() != GAME_OVER), "the Game Over screen is left");
    run.restart(saved);
    assert_eq!(run.mode(), 0, "the field again");
    for slot in 0..u32::from(run.byte(PARTY_COUNT)) {
        let at = (PARTY - 0x7E_0000) as usize + 0x20 * slot as usize + 3;
        let hp = u16::from_le_bytes([run.byte(at), run.byte(at + 1)]);
        assert!(hp > 1, "member {slot} as the save keeps them: {hp} HP");
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_lost_battle_is_a_game_over_and_the_save_goes_on() {
    let pack = Pack::open(&this_pack());
    // A random battle on the countryside (the story up to Goku's recovery).
    let saved = pack.fresh(71, (136, 488));
    let story: Vec<usize> = (20..=34).chain(40..=40).collect();
    let mut run = pack.load(&saved, Some(&story));
    assert_eq!(run.map(), 71);
    let mut walked = 0;
    while run.mode() != BATTLE {
        let pad = match walked / 40 % 2 {
            0 => Joypad { right: true, ..Joypad::default() },
            _ => Joypad { left: true, ..Joypad::default() },
        };
        run.step(pad);
        walked += 1;
        assert!(walked < 40_000, "a random battle on the countryside, at {:?}", run.leader());
    }
    run.lose();
    after_game_over(&mut run, &saved);
    assert_eq!(run.map(), 71);

    // The Proto Android in the tank room of Gero's second floor.
    let saved = pack.fresh(78, (504, 380));
    let story: Vec<usize> = (20..=27).chain([44, 46]).collect();
    let mut run = pack.load(&saved, Some(&story));
    for pass in 0..2 {
        assert_eq!(run.map(), 78, "pass {pass}");
        assert!(!run.flagx(45), "pass {pass}: not beaten");
        run.put((504, 448));
        run.wait(30);
        assert_eq!((run.byte(SCENE_ID), run.byte(SCENE_STATE) & 0x80), (129, 0x80), "pass {pass}");
        run.lose();
        assert_eq!(run.byte(GROUP), 155);
        after_game_over(&mut run, &saved);
        assert_eq!((run.map(), run.leader()), (78, (504, 380)), "pass {pass}: where it was saved");
        assert_eq!(run.byte(SCENE_STATE), 0, "pass {pass}: no scene left over");
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn save_and_continue_on_the_new_maps_77_and_82() {
    let pack = Pack::open(&this_pack());
    // (map, place, the story's flags)
    let places: [(u8, (u16, u16), Vec<usize>); 2] = [
        (77, (200, 264), (20..=27).chain([46]).collect()),
        (82, (256, 296), (20..=32).chain([41, 53]).collect()),
    ];
    for (map, at, story) in places {
        let mut run = pack.load(&pack.fresh(map, at), Some(&story));
        assert_eq!((run.map(), run.mode()), (map, 0));
        // A step, so that the save is not the cartridge's own place.
        for _ in 0..24 {
            run.step(Joypad { right: true, ..Joypad::default() });
        }
        run.wait(30);
        let (here, order) = (run.leader(), run.byte(PARTY_COUNT));
        assert_ne!(here, at, "map {map}: the party walks");
        let saved = run.save();
        let mut again = pack.load(&saved, None);
        assert_eq!((again.map(), again.leader()), (map, here), "map {map}: where it was");
        assert_eq!(again.byte(PARTY_COUNT), order);
        for &flag in &story {
            assert!(again.flagx(flag), "map {map}: flag {flag}");
        }
        // The picture of the map, for the look.
        for _ in 0..150 {
            again.step(Joypad { left: true, ..Joypad::default() });
        }
        again.wait(60);
        assert_eq!(again.map(), map);
        // The way out of 82 still works without a way in having been taken in this run.
        if map == 82 {
            again.put((256, 368));
            again.wait(300);
            assert_eq!((again.map(), again.leader()), (81, (384, 264)), "out of Kame House");
        }
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH) and SSD_PACK08"]
fn saves_of_pack_0_8_go_on() {
    let Some(old) = std::env::var_os("SSD_PACK08") else {
        println!("SSD_PACK08 is not set: no 0.8 saves to try");
        return;
    };
    let old = Pack::open(Path::new(&old));
    let new = Pack::open(&this_pack());

    // A save made by the 0.8 game at a place, with the story's flags of the time.
    let make = |map: u8, at: (u16, u16), story: Vec<usize>| {
        let mut run = old.load(&old.fresh(map, at), Some(&story));
        assert_eq!((run.map(), run.mode(), run.byte(SCENE_STATE)), (map, 0, 0), "0.8, map {map}");
        (run.save(), story)
    };
    // Loads it with this pack: the party is where it was, on open ground, with its flags.
    let load = |(saved, story): &(Saved, Vec<usize>), map: u8, at: (u16, u16)| {
        let run = new.load(saved, None);
        assert_eq!(run.map(), map);
        assert_eq!(run.leader(), at, "map {map}: where 0.8 saved");
        for &flag in story {
            assert!(run.flagx(flag), "map {map}: flag {flag}");
        }
        run
    };
    let door = |run: &mut Run, on: (u16, u16), to: u8| {
        run.put(on);
        assert!(run.mash(1_500, |r| r.map() == to), "to map {to}, on {}", run.map());
        run.wait(200);
    };

    // In the cave: on to the new first floor of the lab, whose scene starts.
    let save = make(68, (200, 296), (20..=27).collect());
    let mut run = load(&save, 68, (200, 296));
    door(&mut run, (648, 300), 77);
    assert!(run.mash(600, |r| r.byte(SCENE_ID) == 108 && r.byte(SCENE_STATE) != 0), "scene 108");
    assert!(run.mash(2_000, |r| r.flagx(46) && r.byte(SCENE_STATE) == 0), "the hangar's scene");

    // With the heart medicine: Goku's house now sends the party to Kame House.
    let save = make(71, (136, 488), (20..=32).collect());
    let mut run = load(&save, 71, (136, 488));
    door(&mut run, (392, 128), 73);
    assert!(run.mash(4_000, |r| r.flagx(41) && r.map() == 81), "Kame House, on map {}", run.map());
    assert!(run.mash(4_000, |r| r.flagx(53) && r.byte(SCENE_STATE) == 0), "the welcome");

    // In the old town after its trail was seen: the east edge leads to Karin's tower.
    let save = make(72, (552, 360), (20..=34).collect());
    let mut run = load(&save, 72, (552, 360));
    door(&mut run, (752, 352), 83);
    assert_eq!(run.map(), 83);

    // The chapter finished in 0.8: Bulma's call, and the woods.
    let save = make(72, (552, 360), (20..=40).collect());
    let mut run = new.load(&save.0, None);
    assert_eq!(run.map(), 72);
    assert!(run.mash(6_000, |r| r.map() == 85 && r.byte(SCENE_STATE) == 0), "to the woods");
    assert!(!run.flagx(50), "the end is still to be played");
}

/// Vegeta starts the fight with Android 19 as the Super Saiyan (unit 75, the form's BP), and has his own unit and BP
/// again after it.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn vegeta_starts_the_fight_with_19_as_a_super_saiyan() {
    let pack = Pack::open(&this_pack());
    let story: Vec<usize> = (20..=22).collect();
    let mut run = pack.load(&pack.fresh(66, (696, 336)), Some(&story));
    // Vegeta's unit and whole BP, wherever he is in the party.
    let vegeta = |run: &Run| {
        let w = run.machine.wram();
        let slot = (0..usize::from(w[PARTY_COUNT]))
            .find(|slot| w[0xB1C + 0x20 * slot] == 7)
            .expect("Vegeta is in the party");
        let at = 0xB00 + 0x20 * slot;
        let high = (state::BLOCK - 0x7E_0000) as usize + state::PARTY_HIGH + 2 * slot;
        let low = u32::from_le_bytes([w[at + 7], w[at + 8], w[at + 9], 0]);
        let high = u16::from_le_bytes([w[high], w[high + 1]]);
        (w[at + 1], u64::from(low) | u64::from(high) << 24)
    };
    assert!(run.mash(8_000, |r| r.mode() == BATTLE), "Vegeta's fight starts");
    run.wait(240);
    let (unit, boosted) = vegeta(&run);
    assert_eq!(unit, 75, "Super Saiyan Vegeta from the start");
    // The enemy falls to the next blow, so that the fight is short.
    run.machine.write_wram(ENEMIES + 3, &1_u16.to_le_bytes()).unwrap();
    assert!(run.mash(30_000, |r| r.flagx(24)), "the fight is won");
    let (unit, after) = vegeta(&run);
    assert_eq!(unit, 80, "himself again");
    println!("Vegeta's BP: {boosted} in the fight, {after} after it");
    // 200 percent in the fight; the win may add to the BP he had.
    assert!(after < boosted && after >= boosted * 100 / 200, "{boosted} -> {after}");
}
