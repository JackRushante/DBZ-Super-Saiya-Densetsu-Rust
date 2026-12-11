//! The ladders of trials (`docs/mods/trials.md`) against the real game, headless: "Perfect Cell" with its first scene
//! replaced by a test scene that runs trials of the Room's ladder and fought with the pad. A lost trial takes the lost
//! label with the party rested and no Game Over; a won one gives its levels through the game's own level-up, to those who
//! fought and are under their cap, and sets its flag; the thin air takes its KI when a round is over.
//!
//! The test changes the conditions of a fight (the party's HP in the one to be lost, the phantom's HP in the one to be
//! won); the fight, its end and what follows are the game's.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test trials_real_rom -- --ignored --nocapture`.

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
const GROUP: u32 = 0x7E_0EA3;
const PARTY: u32 = 0x7E_0B00;
const ENEMIES: u32 = 0x7E_0E00;
const ROSTER: u32 = 0x7E_2800;
const PARTY_COUNT: u32 = 0x7E_01BB;
const FLAGX: u32 = 0x7F_FD00;
const GAME_OVER: u8 = 0x0D;

const GOKU: u8 = 0;
const GOHAN: u8 = 1;
const VEGETA: u8 = 7;
const TRUNKS: u8 = 9;
/// The KI the test's ladder takes each round: no move of the party costs as much.
const AIR: u16 = 7;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// The story pack with the first scene of "Perfect Cell" replaced by `script`, its ladder as it ships.
fn shipped(script: &str) -> Pack {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
    let mut pack = Pack::open(&dir).expect("the pack opens");
    let file = "scenes/082-cell-intro.scene";
    assert!(pack.files.insert(file.to_owned(), script.as_bytes().to_vec()).is_some(), "{file}");
    pack
}

/// The story pack with the first scene of "Perfect Cell" replaced by `script` and the Room's ladder by a test's: one
/// trial against the first phantom that pays no EXP, so its levels are exactly the ladder's.
fn pack(script: &str) -> Pack {
    let mut pack = shipped(script);
    let ladder = format!(
        "[[ladder]]\nid = 1\nki_per_round = {AIR}\n[[ladder.trial]]\ngroup = 180\nlevel = 0\nhp = 2000\n\
         exp = 0\nlevels = 3\nflag = 225\n"
    );
    let file = "triggers-cell-room.toml";
    assert!(pack.files.insert(file.to_owned(), ladder.into_bytes()).is_some(), "{file}");
    pack
}

/// "Perfect Cell" started afresh, with `levels` as (character, level) over the chapter's own.
fn start(rom: &[u8], script: &str, levels: &[(u8, u8)]) -> Play {
    boot(rom, pack(script), levels)
}

fn boot(rom: &[u8], pack: Pack, levels: &[(u8, u8)]) -> Play {
    let chapters = pack.chapters(&pack.manifest.chapters[0]).unwrap().unwrap();
    let mut cell: Chapter = chapters.into_iter().find(|c| c.id == "cell").unwrap();
    for member in &mut cell.party {
        if let Some(&(_, level)) = levels.iter().find(|&&(id, _)| id == member.character) {
            member.level = Some(level);
        }
    }
    let mut play = Play::start(rom, pack, &cell, &Source::Fresh).0;
    play.load();
    play
}

/// What a party record holds of a fighter's growth, and what he has left.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Member {
    level: u8,
    hp: u16,
    ki: u16,
    max_hp: u16,
    max_ki: u16,
    bp: u64,
    row_byte: u8,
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

    /// The party's records in use: during a battle the party's count leaves the fallen out.
    fn slots(&self) -> u32 {
        (0..9).take_while(|slot| self.byte(PARTY + 0x20 * slot) & 0xC0 != 0).count() as u32
    }

    fn record(&self, character: u8) -> u32 {
        (0..self.slots())
            .map(|slot| PARTY + 0x20 * slot)
            .find(|&at| self.byte(at + 0x1C) == character)
            .unwrap_or_else(|| panic!("character {character} is not in the party"))
    }

    fn member(&self, character: u8) -> Member {
        let at = self.record(character);
        let slot = (at - PARTY) / 0x20;
        let low = u32::from_le_bytes([self.byte(at + 7), self.byte(at + 8), self.byte(at + 9), 0]);
        let high = self.word(state::BLOCK + state::PARTY_HIGH as u32 + 2 * slot);
        Member {
            level: self.byte(at + 2),
            hp: self.word(at + 3),
            ki: self.word(at + 5),
            max_hp: self.word(at + 0x0A),
            max_ki: self.word(at + 0x0C),
            bp: u64::from(low) | u64::from(high) << 24,
            row_byte: self.byte(at + 0x0E),
        }
    }

    fn level(&self, character: u8) -> u16 {
        let byte = self.byte(self.record(character) + 2);
        state::level_in(self.machine.wram(), character, byte)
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

    /// Leaves a standing phantom 1 HP (its record is built over several frames, so this is asked on every one).
    fn weaken(&mut self) {
        if self.in_battle() && self.byte(ENEMIES) & 0x40 != 0 && self.word(ENEMIES + 3) > 1 {
            self.put(ENEMIES + 3, &1_u16.to_le_bytes());
        }
    }

    /// Waits for the trial's battle with its phantom built.
    fn enter_trial(&mut self) {
        self.press_until("the trial's battle", |play| {
            play.in_battle() && play.byte(GROUP) == 180 && play.byte(ENEMIES) & 0x40 != 0
        });
    }
}

fn game(rom: &[u8], image: &[u8], objects: &[ssd_mod::PackObject]) -> Game {
    Game::from_rom(rom)
        .unwrap()
        .with_image(image)
        .with_objects(objects.iter().map(|object| (object.row.id, object.row.attributes)))
}

const TWICE: &str = "scene intro:\n    flagx.set 100\n    trial 1, 1, odd, lost\nlost:\n    flagx.set 201\n    \
                     trial 1, 1, won, odd\nwon:\n    flagx.set 202\n    end\nodd:\n    flagx.set 203\n    end\n";

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_trial_lost_is_tried_again_and_won_gives_its_levels() {
    let rom = rom();
    let mut play = start(&rom, TWICE, &[(GOKU, 100)]);
    play.enter_trial();
    let party: Vec<u8> = (0..play.slots()).map(|s| play.byte(PARTY + 0x20 * s + 0x1C)).collect();
    assert!(!party.contains(&VEGETA), "Vegeta waits in the roster");
    let before: Vec<(u8, Member, u16)> =
        party.iter().map(|&id| (id, play.member(id), play.level(id))).collect();
    let roster = |play: &Play| {
        (0..32).map(|k| play.byte(ROSTER + 32 * u32::from(VEGETA) + k)).collect::<Vec<u8>>()
    };
    let vegeta = roster(&play);

    // The first try. Each round's end takes the air's KI from all who stand; once a round has ended, everyone is left
    // 1 HP (before it, a phantom's move on all would end the fight inside its first round).
    let mut hurt = false;
    let mut last: Vec<u16> = (0..play.slots()).map(|s| play.word(PARTY + 0x20 * s + 5)).collect();
    let mut rounds = 0_u32;
    play.press_until("the lost label", |play| {
        let now: Vec<u16> = (0..play.slots()).map(|s| play.word(PARTY + 0x20 * s + 5)).collect();
        let standing: Vec<usize> =
            (0..now.len()).filter(|&s| play.byte(PARTY + 0x20 * s as u32) & 0xC0 == 0xC0).collect();
        if standing.len() > 1 && standing.iter().all(|&s| last[s].checked_sub(now[s]) == Some(AIR))
        {
            rounds += 1;
        }
        last = now;
        if rounds >= 1 && !hurt {
            hurt = true;
            for slot in 0..play.slots() {
                if play.byte(PARTY + 0x20 * slot) & 0xC0 == 0xC0 {
                    play.put(PARTY + 0x20 * slot + 3, &1_u16.to_le_bytes());
                }
            }
        }
        play.flag(201)
    });
    assert!(rounds >= 1, "the air took {AIR} KI from all who stood in {rounds} rounds");
    assert!(!play.flag(202) && !play.flag(203) && !play.flag(225), "lost: no flag of the trial");
    let order = |play: &Play| {
        (0..u32::from(play.byte(PARTY_COUNT))).map(|s| play.byte(PARTY + 0x20 * s + 0x1C)).collect()
    };
    let back: Vec<u8> = order(&play);
    assert_eq!(back, party, "everyone is back in his place, those who fell early too");
    for &(id, was, level) in &before {
        let now = play.member(id);
        assert_eq!(
            (play.level(id), now.bp, now.max_hp, now.max_ki),
            (level, was.bp, was.max_hp, was.max_ki)
        );
        assert_eq!((now.hp, now.ki), (now.max_hp, now.max_ki), "character {id} is rested");
    }

    // The second try: the phantom at 1 HP. One of the party has fallen: he fought, so he is trained too.
    play.enter_trial();
    play.weaken();
    let fallen = play.record(GOHAN);
    play.put(fallen + 3, &0_u16.to_le_bytes());
    play.put(fallen, &[0x80]);
    play.press_until("the won label", |play| {
        play.weaken();
        play.flag(202) || play.flag(203)
    });
    assert!(play.flag(202), "the won label");
    assert!(play.flag(225), "the trial's flag");
    assert_eq!(order(&play), party, "everyone is back after the win");
    for &(id, was, level) in &before {
        let now = play.member(id);
        println!(
            "character {id}: level {level} -> {}, BP {} -> {}",
            play.level(id),
            was.bp,
            now.bp
        );
        // Trunks too, who starts at the party's highest: no one in a chapter stops at 100.
        assert_eq!(play.level(id), level + 3, "character {id}");
        assert!(now.bp > was.bp, "character {id}: BP {} -> {}", was.bp, now.bp);
        assert!(now.max_ki > was.max_ki, "character {id}: KI");
        assert!(now.max_hp >= was.max_hp, "character {id}: HP");
        assert!(now.hp > 0, "character {id} stands");
    }
    assert!(play.level(GOKU) > 99, "past the record's byte");
    assert_eq!(roster(&play), vegeta, "one who did not fight gains nothing");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_cast_fighter_is_trained_up_to_his_cap_on_his_own_rows() {
    let rom = rom();
    let script = "scene intro:\n    flagx.set 100\n    trial 1, 1, won, lost\nwon:\n    flagx.set 202\n    end\n\
                  lost:\n    flagx.set 203\n    end\n";
    // Trunks with a cap of 100 in place of the pack's 999.
    let mut capped = pack(script);
    let chapters = String::from_utf8(capped.files["chapters.toml"].clone()).unwrap();
    assert!(chapters.contains("cap = 999"));
    let chapters = chapters.replace("cap = 999", "cap = 100").into_bytes();
    capped.files.insert("chapters.toml".to_owned(), chapters);
    let mut play = boot(&rom, capped, &[(GOKU, 98)]);
    play.enter_trial();
    let was = play.member(TRUNKS);
    let others = play.level(GOKU);
    play.press_until("the won label", |play| {
        play.weaken();
        play.flag(202) || play.flag(203)
    });
    assert!(play.flag(202));
    let now = play.member(TRUNKS);
    assert_eq!(play.level(TRUNKS), 100, "two of the three: his cap");
    assert!(
        now.bp > was.bp && now.max_ki > was.max_ki && now.max_hp > was.max_hp,
        "{was:?} {now:?}"
    );
    assert_eq!(play.level(GOKU), others + 3);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_rooms_four_phantoms_are_fought_in_turn() {
    let rom = rom();
    let script = "scene intro:
    flagx.set 100
    trial 1, 1, two, lost
two:
    trial 1, 2, three, lost
                  three:
    trial 1, 3, four, lost
four:
    trial 1, 4, won, lost
won:
    flagx.set 202
                      end
lost:
    flagx.set 203
    end
";
    let mut play = boot(&rom, shipped(script), &[]);
    let before = play.level(GOKU);
    let mut groups = Vec::new();
    play.press_until("the end of the ladder", |play| {
        play.weaken();
        if play.in_battle() && groups.last() != Some(&play.byte(GROUP)) {
            groups.push(play.byte(GROUP));
        }
        play.flag(202) || play.flag(203)
    });
    assert!(play.flag(202), "all four won");
    assert_eq!(groups, [180, 181, 182, 183]);
    assert!((225..229).all(|flag| play.flag(flag)));
    assert!(play.level(GOKU) >= before + 10, "{before} -> {}", play.level(GOKU));
    println!("Goku: {before} -> {}", play.level(GOKU));
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn an_interlude_of_a_trial_ends_it_lost_and_won_as_the_fight_would() {
    const SCRIPT: &str = "scene intro:\n    flagx.set 100\n    battle.interlude 250, round, 1, 0\n    \
                          trial 1, 1, odd, lost\nlost:\n    flagx.set 201\n    battle.interlude 251, round, 1, 0\n    \
                          trial 1, 1, won, odd\nwon:\n    flagx.set 202\n    end\nodd:\n    flagx.set 203\n    end\n";
    let rom = rom();
    let mut pack = pack(SCRIPT);
    for (id, flag, end) in [(250, 210, "lost"), (251, 211, "won")] {
        let file = format!("scenes/{id}.scene");
        pack.manifest.scene.push(ssd_mod::SceneEntry {
            id,
            file: file.clone(),
            chapters: vec!["cell".to_owned()],
        });
        let text = format!("scene inside:\n    flagx.set {flag}\n    battle.end {end}\n    end\n");
        assert!(pack.files.insert(file, text.into_bytes()).is_none());
    }
    let mut play = boot(&rom, pack, &[]);
    let fighters = [GOKU, GOHAN];
    let level = play.level(GOKU);
    play.enter_trial();
    play.press_until("the first trial's end", |play| play.flag(201) || play.flag(203));
    assert!(play.flag(210) && play.flag(201) && !play.flag(203), "ended lost by its interlude");
    assert!(!play.flag(225));
    assert_eq!(play.level(GOKU), level, "no levels");
    for character in fighters {
        let member = play.member(character);
        assert_eq!((member.hp, member.ki), (member.max_hp, member.max_ki), "rested: {member:?}");
    }
    play.press_until("the second trial's end", |play| play.flag(202) || play.flag(203));
    assert!(play.flag(211) && play.flag(202) && !play.flag(203), "ended won by its interlude");
    assert!(play.flag(225), "the trial's flag");
    assert_eq!(play.level(GOKU), level + 3, "the ladder's levels");
}
