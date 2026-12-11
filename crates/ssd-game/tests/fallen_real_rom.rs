//! A party member who falls in a battle of a chapter (`docs/mods/scenes.md`, "A member who falls"), played against the
//! real game: a party of three, one of whom is left 1 HP until an enemy's blow fells him while the others go on.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test fallen_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_game::mods::chapter::{CHAPTER_ROAM_TAG, EndSave, chapter_end_events, end_save};
use ssd_game::mods::state;
use ssd_menus::mods_state::{ModState, ModsSidecar};
use ssd_mod::chapter::{Chapter, Source, Synthesized};
use ssd_mod::{Pack, build};
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use std::path::PathBuf;

const GAME_MODE: u32 = 0x7E_0024;
const SCENE_STATE: u32 = 0x7E_1648;
const PARTY: u32 = 0x7E_0B00;
const ENEMIES: u32 = 0x7E_0E00;
const ORDER: u32 = 0x7E_0190;
const ROSTER: u32 = 0x7E_2800;
const PARTY_COUNT: u32 = 0x7E_01BB;
const FLAGX: u32 = 0x7F_FD00;
const GAME_OVER: u8 = 0x0D;
/// The party of every play, and the one who is to fall.
const THREE: [u8; 3] = [1, 2, 0];
const VICTIM: u8 = 2;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// The chapter `id` with a party of three, its first scene (`file`) replaced by `script`.
fn start(rom: &[u8], id: &str, file: &str, script: &str) -> Play {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
    let mut pack = Pack::open(&dir).expect("the pack opens");
    assert!(pack.files.insert(file.to_owned(), script.as_bytes().to_vec()).is_some(), "{file}");
    let chapters = pack.chapters(&pack.manifest.chapters[0]).unwrap().unwrap();
    let mut chapter: Chapter = chapters.into_iter().find(|c| c.id == id).unwrap();
    chapter.party.retain(|member| THREE.contains(&member.character));
    assert_eq!(chapter.party.len(), 3);
    let mut play = Play::start(rom, pack, &chapter, &Source::Fresh).0;
    play.load();
    // The map comes up, and with it the first scene.
    for _ in 0..600 {
        play.step(Joypad::default());
    }
    play
}

fn cell(rom: &[u8], script: &str) -> Play {
    start(rom, "cell", "scenes/082-cell-intro.scene", script)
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

    /// The load, with what the menu driver does when the save is bound.
    fn load(&mut self) {
        for _ in 0..600 {
            self.step(Joypad::default());
            if self.byte(PARTY_COUNT) != 0 && self.byte(PARTY) >= 0xC0 {
                assert_eq!(self.byte(SCENE_STATE), 0, "the save is bound before any scene");
                if let Some(mod_state) = &self.mod_state {
                    for event in state::apply_events(mod_state) {
                        if let HostEvent::Wram { address, bytes } = event {
                            self.machine.write_wram(address, &bytes).unwrap();
                        }
                    }
                }
                return;
            }
        }
        panic!("the save is not loaded");
    }

    fn byte(&self, address: u32) -> u8 {
        self.machine.wram()[(address - 0x7E_0000) as usize]
    }

    fn word(&self, address: u32) -> u16 {
        u16::from_le_bytes([self.byte(address), self.byte(address + 1)])
    }

    fn put(&mut self, address: u32, bytes: &[u8]) {
        self.machine.write_wram(address, bytes).unwrap();
    }

    fn flag(&self, flag: u32) -> bool {
        // Before the first flag is set the bytes are the power-on fill.
        let marker: Vec<u8> = (0..4).map(|k| self.byte(state::FLAGS_MARKER_AT + k)).collect();
        marker == state::FLAGS_MARKER && self.byte(FLAGX + flag / 8) & (1 << (flag % 8)) != 0
    }

    fn in_battle(&self) -> bool {
        matches!(self.byte(GAME_MODE) & 0x7F, 0x02 | 0x04 | 0x0C)
    }

    /// Presses A now and then until `done`.
    fn press_until(&mut self, what: &str, mut each: impl FnMut(&mut Self) -> bool) {
        for frame in 0..60_000_u32 {
            if each(self) {
                return;
            }
            assert_ne!(self.byte(GAME_MODE), GAME_OVER, "a Game Over while waiting for {what}");
            self.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        }
        panic!("never {what} (mode {:#04x})", self.byte(GAME_MODE));
    }

    /// The characters of the party's records that the party's count covers.
    fn party(&self) -> Vec<u8> {
        (0..u32::from(self.byte(PARTY_COUNT))).map(|s| self.byte(PARTY + 0x20 * s + 0x1C)).collect()
    }

    fn order(&self) -> Vec<u8> {
        (0..9).map(|k| self.byte(ORDER + k)).take_while(|&id| id != 0xFF).collect()
    }

    /// The flags and HP of the record of `character` in the party, if he is in it.
    fn state_of(&self, character: u8) -> Option<(u8, u16)> {
        (0..9)
            .map(|s| PARTY + 0x20 * s)
            .find(|&at| self.byte(at) != 0 && self.byte(at + 0x1C) == character)
            .map(|at| (self.byte(at), self.word(at + 3)))
    }

    fn show(&self, what: &str) {
        let roster = ROSTER + 32 * u32::from(VICTIM);
        println!(
            "{what}: count {} party {:?} order {:?} victim {:?}; roster flags {:#04x} HP {} level {}",
            self.byte(PARTY_COUNT),
            self.party(),
            self.order(),
            self.state_of(VICTIM),
            self.byte(roster),
            self.word(roster + 3),
            self.byte(roster + 2),
        );
    }

    /// All three in their places, standing with full HP and KI.
    fn rested(&self) {
        assert_eq!((self.party(), self.order()), (THREE.to_vec(), THREE.to_vec()));
        for slot in 0..3 {
            let at = PARTY + 0x20 * slot;
            assert_eq!(self.byte(at) & 0xC0, 0xC0);
            assert_eq!(
                (self.word(at + 3), self.word(at + 5)),
                (self.word(at + 0x0A), self.word(at + 0x0C)),
                "slot {slot}"
            );
        }
    }

    /// The victim is out of the party, his roster record with no HP.
    fn gone(&self) {
        assert_eq!(self.party(), [1, 0]);
        assert_eq!(self.word(ROSTER + 32 * u32::from(VICTIM) + 3), 0);
    }

    /// Keeps the enemies up and the victim at 1 HP.
    fn hold_the_fight(&mut self) {
        if !self.in_battle() {
            return;
        }
        for slot in 0..5 {
            let enemy = ENEMIES + 0x20 * slot;
            let maximum = self.word(enemy + 0x0A);
            if self.byte(enemy) & 0x40 != 0 && self.word(enemy + 3) < maximum {
                self.put(enemy + 3, &maximum.to_le_bytes());
            }
        }
        for slot in 0..9 {
            let at = PARTY + 0x20 * slot;
            if self.byte(at) & 0x40 != 0 && self.byte(at + 0x1C) == VICTIM && self.word(at + 3) > 1
            {
                self.put(at + 3, &1_u16.to_le_bytes());
            }
        }
    }

    /// Leaves every standing enemy 1 HP.
    fn weaken(&mut self) {
        if !self.in_battle() {
            return;
        }
        for slot in 0..5 {
            let enemy = ENEMIES + 0x20 * slot;
            if self.byte(enemy) & 0x40 != 0 && self.word(enemy + 3) > 1 {
                self.put(enemy + 3, &1_u16.to_le_bytes());
            }
        }
    }

    /// Fights until an enemy's blow has felled the victim.
    fn fell(&mut self) {
        self.press_until("the victim's fall", |play| {
            play.hold_the_fight();
            assert!(!(play.flag(202) || play.flag(203)), "the fight ended with the victim up");
            play.in_battle()
                && (0..5).any(|slot| play.byte(ENEMIES + 0x20 * slot) & 0x40 != 0)
                && play.state_of(VICTIM).is_none_or(|(flags, _)| flags & 0x40 == 0)
        });
    }
}
fn game(rom: &[u8], image: &[u8], objects: &[ssd_mod::PackObject]) -> Game {
    Game::from_rom(rom)
        .unwrap()
        .with_image(image)
        .with_objects(objects.iter().map(|object| (object.row.id, object.row.attributes)))
}

/// Leaves every standing fighter 1 HP, so that the enemies end the fight.
fn doom(play: &mut Play) {
    for slot in 0..9 {
        let at = PARTY + 0x20 * slot;
        if play.in_battle() && play.byte(at) & 0x40 != 0 && play.word(at + 3) > 1 {
            play.put(at + 3, &1_u16.to_le_bytes());
        }
    }
}

/// Fights on until the victim, already felled, is out of the party (the round is over).
fn dropped(play: &mut Play) {
    play.press_until("the round's end", |play| {
        play.hold_the_fight();
        play.byte(PARTY_COUNT) == 2
    });
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_fallen_are_back_after_a_story_battle_lost_by_its_hold() {
    let rom = rom();
    let script = "scene intro:
    flagx.set 100
    battle.hold 12
    battle.lose 180, 0, odd, lost
                  lost:
    flagx.set 202
    end
odd:
    flagx.set 203
    end
";
    let mut play = cell(&rom, script);
    play.fell();
    dropped(&mut play);
    play.press_until("the hold", |play| {
        play.hold_the_fight();
        play.flag(202) || play.flag(203)
    });
    play.show("b");
    assert!(play.flag(202), "the lost label");
    play.rested();
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_story_battle_won_leaves_the_fallen_out_as_the_game_does() {
    let rom = rom();
    let script = "scene intro:
    flagx.set 100
    battle.until 10
    battle.lose 180, 0, won, odd
                  won:
    flagx.set 202
    end
odd:
    flagx.set 203
    end
";
    let mut play = cell(&rom, script);
    play.fell();
    dropped(&mut play);
    play.press_until("the share", |play| {
        play.weaken();
        play.flag(202) || play.flag(203)
    });
    assert!(play.flag(202));
    play.show("c");
    play.gone();
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_gravity_trial_lost_gives_the_fallen_back_and_one_won_does_not() {
    let rom = rom();
    let script = "scene wait:
    flagx.set 20
    gravity won, lost
won:
    flagx.set 202
    end
                  lost:
    flagx.set 203
    end
";
    for win in [false, true] {
        let mut play = start(&rom, "androids", "scenes/088-city-wait.scene", script);
        // The selector: up from the first gravity is the strongest, whose robots a blow does not fell.
        for _ in 0..600 {
            if play.byte(0x7E_071B) & 0x80 != 0 {
                break;
            }
            play.step(Joypad::default());
        }
        for pad in [Joypad::default(), Joypad { up: true, ..Joypad::default() }, Joypad::default()]
        {
            let frames = if pad.up { 1 } else { 150 };
            for _ in 0..frames {
                play.step(pad);
            }
        }
        play.fell();
        dropped(&mut play);
        play.press_until("the trial's end", |play| {
            if win {
                play.weaken();
            } else {
                play.hold_the_fight();
                doom(play);
            }
            play.flag(202) || play.flag(203)
        });
        assert_eq!(play.flag(202), win);
        play.show(if win { "d won" } else { "d lost" });
        if win {
            assert_eq!(play.state_of(VICTIM), None);
        } else {
            play.rested();
        }
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn an_ordinary_battle_won_loses_the_fallen_for_good() {
    let rom = rom();
    let script = "scene intro:
    flagx.set 100
    battle 180, 0, won
    end
won:
    chapter.complete
    end
";
    let mut play = cell(&rom, script);
    play.fell();
    dropped(&mut play);
    play.press_until("the end save", |play| {
        play.weaken();
        play.end.is_some() && play.byte(SCENE_STATE) == 0
    });
    let end = play.end.take().unwrap();
    let slot = ssd_save::SaveFile::from_bytes(&end.sram).unwrap().slot(0).unwrap();
    let record = slot.record(VICTIM).unwrap();
    assert_eq!((slot.party(), record.hp()), (vec![1, 0], 0), "the save is without him");
    let mut saves = MemorySaveStore::default();
    saves.0.insert("sav".to_owned(), end.sram.clone());
    let pack = {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
        Pack::open(&dir).unwrap()
    };
    let image = build(&rom, &[pack], Some("cell")).unwrap().bytes;
    let mut machine =
        Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
            .unwrap();
    let mut table = HookTable::new();
    ssd_game::mods::install(&mut table);
    machine.set_hook_table(Some(table));
    let mut loaded = Play { machine, end: None, mod_state: None };
    loaded.load();
    for _ in 0..900 {
        loaded.step(Joypad::default());
    }
    loaded.show("a loaded from the save");
    loaded.gone();
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_story_battle_lost_later_does_not_bring_back_one_lost_before_it() {
    let rom = rom();
    let script = "scene intro:
    flagx.set 100
    battle 180, 0, won
    end
won:
    flagx.set 202
                      party.restore
    battle.lose 180, 0, odd, lost
lost:
    flagx.set 203
    end
odd:
    end
";
    let mut play = cell(&rom, script);
    play.fell();
    dropped(&mut play);
    play.press_until("the win", |play| {
        play.weaken();
        play.flag(202)
    });
    play.press_until("the story loss", |play| {
        doom(play);
        play.flag(203)
    });
    play.show("a after a rest and a story loss");
    play.gone();
}
