//! "Perfect Cell" (`examples/story-trunks`, chapter `cell`) against the real game, headless: the whole of slice 1 from a
//! new start to its end, and the starts from saved games.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test cell_play_real_rom -- --ignored --nocapture`.
//! `SSD_FRAMES=<dir>` writes the Enhanced frames ([`look`]), `SSD_CLASSIC=<dir>` the Classic ones, `SSD_PLAY_STATES=<dir>`
//! the machine's states at the events.

mod cell_walk;
mod look;
mod nav;

use ssd_catalogue::Game;
use ssd_game::mods::chapter::{CHAPTER_ROAM_TAG, EndSave, chapter_end_events, end_save};
use ssd_game::mods::state;
use ssd_menus::mods_state::{ModState, ModsSidecar};
use ssd_mod::chapter::{Chapter, Source, Synthesized, Tables};
use ssd_mod::{Pack, build};
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use ssd_save::{Record, SaveFile, Slot};
use std::path::PathBuf;

use cell_walk as walk;

const MAP_ID: u32 = 0x7E_01A0;
const SCENE_STATE: u32 = 0x7E_1648;
const PARTY: u32 = 0x7E_0B00;
const PARTY_ORDER: u32 = 0x7E_0190;
const PARTY_COUNT: u32 = 0x7E_01BB;

const GOKU: u8 = 0;
const GOHAN: u8 = 1;
const PICCOLO: u8 = 2;
const VEGETA: u8 = 7;
const SIXTEEN: u8 = 8;
const TRUNKS: u8 = 9;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

fn pack() -> Pack {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
    Pack::open(&dir).expect("the pack opens")
}

fn chapter(pack: &Pack, id: &str) -> Chapter {
    let chapters = pack.chapters(&pack.manifest.chapters[0]).unwrap().unwrap();
    chapters.into_iter().find(|c| c.id == id).expect("the chapter")
}

/// The pack with the script of the scene `file` replaced.
fn with_scene(file: &str, script: &str) -> Pack {
    let mut pack = pack();
    assert!(pack.files.insert(file.to_owned(), script.as_bytes().to_vec()).is_some(), "{file}");
    pack
}

/// A member of the live party.
#[derive(Debug, Clone, Copy)]
struct Member {
    level: u8,
    unit: u8,
    bp: u64,
}

/// A chapter's session, booted into its start.
struct Play {
    machine: Machine,
    end: Option<EndSave>,
    mod_state: Option<ModState>,
}

impl Play {
    fn start(rom: &[u8], pack: Pack, chapter: &Chapter, source: &Source) -> (Self, Synthesized) {
        let packs = [pack];
        let image = build(rom, &packs, Some(&chapter.id)).unwrap().bytes;
        let objects = ssd_mod::pack_objects(&packs, Some(&chapter.id)).unwrap();
        let game = game(rom, &image, &objects);
        let synthesized = ssd_mod::chapter::synthesize(&game, chapter, source).unwrap();
        let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
        let bytes = synthesized.save.as_bytes();
        let checksum = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let mod_state = synthesized.sidecar().and_then(|sidecar| {
            ModsSidecar::from_bytes(&sidecar).unwrap().entry_for(0, checksum).cloned()
        });
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), bytes.to_vec());
        let mut machine =
            Machine::with_image(image, ssd_rom::crc32(rom), Box::new(saves), DEFAULT_WRAM_SEED)
                .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        ssd_game::cheats::install(&mut table);
        machine.set_hook_table(Some(table));
        (Self { machine, end: None, mod_state }, synthesized)
    }

    fn step(&mut self, pad: Joypad) {
        self.machine.run_frame(pad, &mut NullAudio).unwrap();
        for event in chapter_end_events(self.machine.wram()) {
            match event {
                HostEvent::Wram { address, bytes } => {
                    self.machine.write_wram(address, &bytes).unwrap();
                }
                HostEvent::App { tag, .. } if tag == CHAPTER_ROAM_TAG && self.end.is_none() => {
                    self.end = end_save(self.machine.wram());
                }
                HostEvent::App { .. } => {}
            }
        }
    }

    /// The load, with what the menu driver does when the save is bound, then A now and then until the chapter's end is
    /// reported and its scene is over. The driver binds on the frame the work RAM becomes the save's copy, long before
    /// the map is shown: so the state is in place when the start scene runs (its first commands may need the wide-BP
    /// block: `unit.fuse`, `join`).
    fn play_to_end(&mut self) {
        let mut bound = false;
        for _ in 0..600 {
            self.step(Joypad::default());
            if !bound && self.byte(PARTY_COUNT) != 0 && self.byte(PARTY) >= 0xC0 {
                bound = true;
                assert_eq!(self.byte(SCENE_STATE), 0, "the save is bound before any scene");
                if let Some(mod_state) = &self.mod_state {
                    for event in state::apply_events(mod_state) {
                        if let HostEvent::Wram { address, bytes } = event {
                            self.machine.write_wram(address, &bytes).unwrap();
                        }
                    }
                }
            }
        }
        assert!(bound, "the save was loaded");
        for frame in 0..8_000 {
            let pad = Joypad { a: frame % 40 < 4, ..Joypad::default() };
            if self.end.is_some() && self.byte(SCENE_STATE) == 0 {
                // No more presses: the party stands on the field.
                for _ in 0..60 {
                    self.step(Joypad::default());
                }
                return;
            }
            self.step(pad);
        }
        panic!("no end: map {}, scene {}", self.byte(MAP_ID), self.byte(SCENE_STATE));
    }

    fn byte(&self, address: u32) -> u8 {
        self.machine.wram()[(address - 0x7E_0000) as usize]
    }

    fn order(&self) -> Vec<u8> {
        (0..u32::from(self.byte(PARTY_COUNT))).map(|k| self.byte(PARTY_ORDER + k)).collect()
    }

    fn member(&self, character: u8) -> Member {
        let slot = (0..u32::from(self.byte(PARTY_COUNT)))
            .find(|&slot| self.byte(PARTY + 0x20 * slot + 0x1C) == character)
            .unwrap_or_else(|| panic!("character {character} is not in the party"));
        let at = PARTY + 0x20 * slot;
        let low = u32::from_le_bytes([self.byte(at + 7), self.byte(at + 8), self.byte(at + 9), 0]);
        let high_at = state::BLOCK + state::PARTY_HIGH as u32 + 2 * slot;
        let high = u16::from_le_bytes([self.byte(high_at), self.byte(high_at + 1)]);
        Member {
            level: self.byte(at + 2),
            unit: self.byte(at + 1),
            bp: u64::from(low) | u64::from(high) << 24,
        }
    }
}

fn game(rom: &[u8], image: &[u8], objects: &[ssd_mod::PackObject]) -> Game {
    Game::from_rom(rom)
        .unwrap()
        .with_image(image)
        .with_objects(objects.iter().map(|object| (object.row.id, object.row.attributes)))
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_chapter_from_a_new_start_to_the_end_of_slice_1() {
    let mut play = walk::Play::start(None);
    walk::begin(&mut play);
    assert_eq!(play.map(), 91);
    assert_eq!(play.member(0).0, GOHAN);

    walk::slice_1(&mut play);
    // The first part ends in the passage to Kame House (the second part is `cell_play2_real_rom.rs`).
    assert!(play.mash_until(30_000, |p| p.map() == 105 && p.flagx(104)), "the first part goes on");
    for id in [41, 42, 43, 44, 45, 46, 47, 48] {
        assert!(play.stills.contains(&id), "still {id}");
    }
    assert!(play.order().contains(&VEGETA), "{:?}", play.order());
    let randoms = std::mem::take(&mut play.random);
    play.note(format!("{} random battles", randoms.len()));
    assert!(randoms.iter().all(|fought| !fought.game_over));
    if let Some(look) = &play.look {
        look.finish();
    }
}

/// The end save of "The Androids" with its party at level 80: that chapter's own start, Vegeta and Trunks joined and
/// Piccolo fused by a stand-in for its first scene.
fn androids_end_save(rom: &[u8]) -> (EndSave, Vec<(u8, u64)>) {
    let script = "scene stand_in:\n    flagx.set 20\n    join 7\n    join 9\n    unit.fuse 2, 121\n    \
                  chapter.complete\n    end\n";
    let pack = with_scene("scenes/088-city-wait.scene", script);
    let mut androids = chapter(&pack, "androids");
    androids.level_floor = 80;
    for member in &mut androids.party {
        member.level = Some(80);
    }
    let (mut play, _) = Play::start(rom, pack, &androids, &Source::Fresh);
    play.play_to_end();
    let bp = play.order().into_iter().map(|id| (id, play.member(id).bp)).collect();
    (play.end.take().expect("an end save"), bp)
}

/// "Perfect Cell" started from `source`, its scene followed by the joins of Vegeta and Android 16.
fn from(rom: &[u8], source: &Source) -> Play {
    let script = "scene intro:\n    flagx.set 100\n    unit.fuse 2, 121\n    join 7\n    join 8\n    \
                  chapter.complete\n    end\n";
    let pack = with_scene("scenes/082-cell-intro.scene", script);
    let cell = chapter(&pack, "cell");
    let (mut play, synthesized) = Play::start(rom, pack, &cell, source);
    assert!(synthesized.high.is_some(), "wide BP");
    play.play_to_end();
    play
}

/// A battery save of the main story: `levels` as (character, level), all of them in the party.
fn main_save(rom: &[u8], levels: &[(u8, u16)]) -> Vec<u8> {
    let packs = [pack()];
    let image = build(rom, &packs, None).unwrap().bytes;
    let game = game(rom, &image, &[]);
    let mut slot = Slot::empty();
    for (index, &(character, level)) in levels.iter().enumerate() {
        let grown = game.record(character, level, index as u8 + 1).unwrap();
        slot.set_record(character, &grown.record).unwrap();
    }
    let party: Vec<u8> = levels.iter().map(|&(character, _)| character).collect();
    slot.set_party(&party).unwrap();
    let mut save = SaveFile::blank();
    save.set_slot(0, &slot).unwrap();
    save.as_bytes().to_vec()
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_cell_chapter_takes_its_levels_from_the_androids_end_save() {
    let rom = rom();
    let (end, bp) = androids_end_save(&rom);
    let saved = SaveFile::from_bytes(&end.sram).unwrap().slot(0).unwrap();
    let vegeta_saved = saved.record(VEGETA).unwrap().level();
    let source = Source::Chapter { sram: end.sram.clone(), mods: end.mods.clone(), bag: None };
    let play = from(&rom, &source);
    assert_eq!(play.order(), [1, 2, 3, 4, 5, 0, 9, VEGETA, SIXTEEN], "Goku from the start");
    for character in [GOHAN, PICCOLO, 3, 4, 5, GOKU, TRUNKS] {
        assert_eq!(play.member(character).level, 80, "character {character}");
    }
    assert_eq!(play.member(PICCOLO).unit, 121, "still one with Kami");
    // Vegeta of the roster: the save's level, or three under the party's highest.
    assert_eq!(play.member(VEGETA).level, vegeta_saved.max(77));
    // The whole BP is carried, the part past 24 bits too: Piccolo's (the fusion made again changes nothing), Goku's,
    // Vegeta's and Trunks'.
    for character in [PICCOLO, GOKU, VEGETA, TRUNKS] {
        let saved = bp.iter().find(|&&(id, _)| id == character).unwrap().1;
        assert!(saved > 0xFF_FFFF, "character {character} has a wide BP to carry: {bp:?}");
    }
    for &(character, saved) in &bp {
        assert_eq!(play.member(character).bp, saved, "character {character}");
    }
    // Android 16 is a fighter of his own.
    assert_eq!(play.member(SIXTEEN).unit, 125);
    assert_eq!(play.member(SIXTEEN).level, 80);
    let pack = pack();
    let cast = chapter(&pack, "cell").cast;
    assert_eq!(cast.iter().find(|c| c.slot == SIXTEEN).unwrap().name, "Android 16");

    // The same save with no record of Vegeta: he still joins, three levels under the party's highest.
    let mut file = SaveFile::from_bytes(&end.sram).unwrap();
    let mut slot = file.slot(0).unwrap();
    let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
    let sum = |file: &SaveFile| u16::from_le_bytes([file.as_bytes()[at], file.as_bytes()[at + 1]]);
    let old = sum(&file);
    slot.set_record(VEGETA, &Record::blank()).unwrap();
    let party: Vec<u8> = slot.party().into_iter().filter(|&id| id != VEGETA).collect();
    slot.set_party(&party).unwrap();
    file.set_slot(0, &slot).unwrap();
    let mut mods = ModsSidecar::from_bytes(end.mods.as_deref().unwrap()).unwrap();
    let kept = mods.entry_for(0, old).unwrap().clone();
    mods.store(0, sum(&file), kept);
    let sram = file.as_bytes().to_vec();
    let play = from(&rom, &Source::Chapter { sram, mods: Some(mods.to_bytes()), bag: None });
    assert_eq!(play.member(GOHAN).level, 80);
    assert_eq!(play.member(VEGETA).level, 77, "join_below");

    // A main-story save, under the floor: everyone comes at 72, with a record of Vegeta or without one.
    let with_vegeta = [(GOHAN, 40), (PICCOLO, 40), (GOKU, 40), (VEGETA, 30)];
    for levels in [&with_vegeta[..], &with_vegeta[..3]] {
        let sram = main_save(&rom, levels);
        let play = from(&rom, &Source::Save { sram, mods: None, bag: None, slot: 0 });
        for character in [GOHAN, PICCOLO, GOKU, TRUNKS, VEGETA] {
            assert_eq!(play.member(character).level, 72, "{character}: {levels:?}");
        }
        assert_eq!(play.member(PICCOLO).unit, 121);
    }
}

/// Android 16's curve against Piccolo's table, level by level: more HP and BP, less KI.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn android_16_is_above_piccolo_in_hp_and_bp_and_below_him_in_ki() {
    let rom = rom();
    let packs = [pack()];
    let image = build(&rom, &packs, Some("cell")).unwrap().bytes;
    let game = game(&rom, &image, &[]);
    let cast = chapter(&packs[0], "cell").cast;
    let sixteen = cast.iter().find(|c| c.slot == SIXTEEN).unwrap();
    let whole =
        |g: &ssd_mod::chapter::Grown| u64::from(g.record.bp()) | u64::from(g.wide.bp_high) << 24;
    for level in 1..=100_u8 {
        let piccolo = game.record(PICCOLO, u16::from(level), 1).unwrap();
        let own = sixteen.record(u16::from(level), 1).unwrap();
        let (hp, ki) = (own.record.max_hp(), own.record.max_ki());
        assert!(hp > piccolo.record.max_hp(), "level {level}: HP {hp}");
        assert!(ki < piccolo.record.max_ki(), "level {level}: KI {ki}");
        let (bp, his) = (whole(&own), whole(&piccolo));
        assert!(bp > his, "level {level}: BP {bp} against {his}");
    }
}
