//! A fighter who falls while he is transformed (`super_saiyan_card`, the forms of the packs) against the real game, in the
//! battles of the released chapters (`examples/story-trunks`), scenes and tables as they are: whichever way he falls, he
//! has his own unit and his own battle power afterwards, in the party, in the roster and in the save.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test fallen_forms_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_game::mods::chapter::end_save;
use ssd_game::mods::state;
use ssd_menus::mods_state::{ModsSidecar, SNAPSHOT_HIGH_AT};
use ssd_mod::chapter::Source;
use ssd_mod::{Pack, build};
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use std::path::PathBuf;

const GAME_MODE: u32 = 0x7E_0024;
const SCENE_STATE: u32 = 0x7E_1648;
const SCENE_ID: u32 = 0x7E_01D8;
const PARTY: u32 = 0x7E_0B00;
/// The party's characters, in order.
const ORDER: u32 = 0x7E_0190;
const PARTY_COUNT: u32 = 0x7E_01BB;
const ENEMIES: u32 = 0x7E_0E00;
const ROSTER: u32 = 0x7E_2800;
/// `$AB`: the battle's phase; the one at the end of a battle, where the game restores the party's BP.
const PHASE: u32 = 0x7E_00AB;
const END_PHASE: u8 = 0x13;
/// The EXP a battle pays, 24 bits.
const EXP_AWARD: u32 = 0x7E_14F3;
/// The menu screen, the entry its cursor is on; the battle's command window and its Run.
const MENU_SCREEN: u32 = 0x7E_0D5F;
const MENU_CURSOR: u32 = 0x7E_0D62;
const COMMANDS: u8 = 17;
const RUN: u8 = 2;
/// The Kaioken's state (bit 7: on) and its command.
const KAIOKEN_STATE: u32 = 0x7E_0C36;
const KAIOKEN: u8 = 0x33;
const FLAGX: u32 = state::FLAGS;
/// More than a blow takes.
const ENEMY_HP: u16 = 60_000;
/// The rounds gone by in a story battle with a `battle.hold` (`story_battle`).
const ROUNDS: u32 = 0x7F_F987;

const GOKU: u8 = 0;
const VEGETA: u8 = 7;
const TRUNKS: u8 = 9;
/// Goku with the Kaioken learned and with the Kaioken on, and Vegeta as the party has him.
const GOKU_UNIT: u8 = 0x39;
const KAIOKEN_ON: u8 = 0x3A;
const VEGETA_UNIT: u8 = 80;
const SUPER_SAIYAN_GOKU: u8 = 0x3B;
const SUPER_SAIYAN_VEGETA: u8 = 75;
const SUPER_VEGETA: u8 = 132;
const ULTRA_TRUNKS: u8 = 133;
const SUPER_TRUNKS: u8 = 145;
/// "Perfect Cell"'s Cell of Android 16's fight, and his `next_form`.
const SIXTEENS_CELL: u8 = 143;
const SECOND_CELL: u8 = 138;

/// Scenes of "The Androids": Goku alone against Nineteen and Vegeta alone against Eighteen, both the story's losses, the
/// party with Trunks against Seventeen and Sixteen, another; an ordinary battle of the whole party.
const GOKU_ALONE: u8 = 90;
const VEGETA_ARRIVES: u8 = 91;
const VEGETA_ALONE: u8 = 100;
const WITH_TRUNKS: u8 = 101;
const LOOTERS: u8 = 117;
/// Trunks alone against Vegeta in "Perfect Cell", which the story may lose.
const SPARRING: u8 = 150;
/// The last scene of "Perfect Cell": Vegeta alone, then Trunks alone, both the story's losses, and the chapter's end.
const COAST: u8 = 230;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// What a fighter is in a record: his unit, level and whole BP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Himself {
    unit: u8,
    level: u8,
    bp: u64,
}

struct Play {
    machine: Machine,
    /// The place of Goku's card at the end of his list (unit 0): after the original's moves.
    goku_place: u8,
}

impl Play {
    /// The released chapter `chapter` from a fresh start, on its map, with extended `flags`.
    fn start(chapter: &str, flags: &[u16]) -> Self {
        Self::start_with(chapter, flags, &[])
    }

    /// The same, with each `(file, from, to)` of the pack's tables.
    fn start_with(chapter: &str, flags: &[u16], edits: &[(&str, &str, &str)]) -> Self {
        let rom = rom();
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
        let mut pack = Pack::open(&dir).expect("the pack opens");
        for (file, from, to) in edits {
            let bytes = pack.files.get_mut(*file).expect("a file of the pack");
            let text = String::from_utf8(bytes.clone()).unwrap();
            assert_eq!(text.matches(from).count(), 1, "{from}");
            *bytes = text.replace(from, to).into_bytes();
        }
        let packs = [pack];
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let start = chapters.iter().find(|c| c.id == chapter).unwrap();
        let image = build(&rom, &packs, Some(chapter)).unwrap().bytes;
        let objects = ssd_mod::pack_objects(&packs, Some(chapter)).unwrap();
        let game = Game::from_rom(&rom)
            .unwrap()
            .with_image(&image)
            .with_objects(objects.iter().map(|object| (object.row.id, object.row.attributes)));
        let start = ssd_mod::chapter::synthesize(&game, start, &Source::Fresh).unwrap();
        let bytes = start.save.as_bytes();
        let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
        let checksum = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
        let mut mod_state = start.sidecar().and_then(|sidecar| {
            ModsSidecar::from_bytes(&sidecar).unwrap().entry_for(0, checksum).cloned()
        });
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), bytes.to_vec());
        let mut machine =
            Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
                .unwrap();
        let mut hooks = HookTable::new();
        ssd_game::mods::install(&mut hooks);
        ssd_game::cheats::install(&mut hooks);
        machine.set_hook_table(Some(hooks));
        let list = |at: u32| ((at >> 16 & 0x7F) * 0x8000 + (at & 0x7FFF)) as usize;
        let of_goku = u16::from_le_bytes([rom[list(0x02_B7D2)], rom[list(0x02_B7D2) + 1]]);
        let goku_place = rom[list(0x02_0000 | u32::from(of_goku))];
        let mut play = Self { machine, goku_place };
        // The save's mod state goes with it when it is loaded, as the menu driver does.
        play.press("the chapter's start", |play| {
            if play.byte(PARTY_COUNT) != 0
                && play.byte(PARTY) >= 0xC0
                && let Some(mod_state) = mod_state.take()
            {
                for event in state::apply_events(&mod_state) {
                    if let HostEvent::Wram { address, bytes } = event {
                        play.write(address, &bytes);
                    }
                }
            }
            mod_state.is_none()
        });
        play.reach_the_map();
        for &flag in flags {
            let at = FLAGX + u32::from(flag / 8);
            let byte = play.byte(at) | 1 << (flag % 8);
            play.write(at, &[byte]);
        }
        play
    }

    fn step(&mut self, pad: Joypad) {
        self.machine.run_frame(pad, &mut NullAudio).unwrap();
    }

    fn write(&mut self, address: u32, bytes: &[u8]) {
        self.machine.write_wram(address, bytes).unwrap();
    }

    fn byte(&self, address: u32) -> u8 {
        self.machine.wram()[(address - 0x7E_0000) as usize]
    }

    fn word(&self, address: u32) -> u16 {
        u16::from_le_bytes([self.byte(address), self.byte(address + 1)])
    }

    fn in_battle(&self) -> bool {
        matches!(self.byte(GAME_MODE) & 0x7F, 0x02 | 0x04 | 0x0C)
    }

    /// A pressed now and then until `done`, which is asked before each frame.
    fn press(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        for frame in 0..60_000_u32 {
            if done(self) {
                return;
            }
            self.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        }
        panic!("never {what}: mode {:#04x}, scene {}", self.byte(GAME_MODE), self.byte(SCENE_ID));
    }

    /// Two seconds of the map without a scene.
    fn reach_the_map(&mut self) {
        let mut quiet = 0;
        self.press("the map", |play| {
            let map = play.byte(GAME_MODE) == 0 && play.byte(SCENE_STATE) == 0;
            quiet = if map { quiet + 1 } else { 0 };
            quiet == 120
        });
    }

    /// Starts scene `id` as the game's own triggers do, and goes on to its battle.
    fn fight(&mut self, id: u8) {
        self.write(SCENE_ID, &[id]);
        self.write(SCENE_STATE, &[0x80]);
        self.reach_the_battle();
    }

    fn reach_the_battle(&mut self) {
        self.write(ENEMIES, &[0; 0xA0]);
        self.press("the battle", |play| {
            play.in_battle() && (0..5).any(|slot| play.byte(ENEMIES + 0x20 * slot) & 0x40 != 0)
        });
        // The records are built and the battle's picture comes up.
        for _ in 0..60 {
            self.step(Joypad::default());
        }
    }

    /// The party record of `character`, standing or fallen, if he is in the party.
    fn member(&self, character: u8) -> Option<u32> {
        (0..9)
            .map(|slot| PARTY + 0x20 * slot)
            .find(|&at| self.byte(at) & 0xC0 != 0 && self.byte(at + 0x1C) == character)
    }

    /// `character` leads the party (its first five fight): the first record and his change places, the wide parts too.
    fn leads(&mut self, character: u8) {
        let record = self.member(character).expect("in the party");
        let part = |record| state::BLOCK + state::record_high(record).unwrap() as u32;
        for (one, other, len) in [(PARTY, record, 0x20), (part(PARTY), part(record), 2)] {
            let bytes = |play: &Self, at| (0..len).map(|k| play.byte(at + k)).collect::<Vec<_>>();
            let (first, second) = (bytes(self, one), bytes(self, other));
            self.write(one, &second);
            self.write(other, &first);
        }
        for (k, id) in (0..9)
            .filter_map(|slot| {
                let at = PARTY + 0x20 * slot;
                (self.byte(at) != 0).then(|| (slot, self.byte(at + 0x1C)))
            })
            .collect::<Vec<_>>()
        {
            self.write(ORDER + k, &[id]);
        }
    }

    fn high(&self, offset: usize) -> u64 {
        u64::from(self.word(state::BLOCK + offset as u32)) << 24
    }

    /// `character` in his party record, else in the roster (the wide part of whose BP is the snapshot's).
    fn himself(&self, character: u8) -> Himself {
        let (record, high) = self.member(character).map_or_else(
            || {
                let record = ROSTER + 0x20 * u32::from(character);
                (record, state::snapshot_high(character).unwrap())
            },
            |record| (record, state::record_high(record).unwrap()),
        );
        let low = u64::from(self.word(record + 7)) | u64::from(self.byte(record + 9)) << 16;
        Himself {
            unit: self.byte(record + 1),
            level: self.byte(record + 2),
            bp: low | self.high(high),
        }
    }

    /// `character` in the save the game would make now.
    fn saved(&self, character: u8) -> Himself {
        let end = end_save(self.machine.wram()).expect("a save");
        let file = ssd_save::SaveFile::from_bytes(&end.sram).unwrap();
        let slot = file.slot(0).unwrap();
        let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
        let checksum = u16::from_le_bytes([end.sram[at], end.sram[at + 1]]);
        let mods = ModsSidecar::from_bytes(&end.mods.expect("a mod state")).unwrap();
        let high = mods.entry_for(0, checksum).unwrap().high.clone().expect("the wide BP");
        let place = slot.party().iter().position(|&id| id == character);
        let at = place.map_or(SNAPSHOT_HIGH_AT + 2 * usize::from(character), |place| 2 * place);
        let record = slot.record(character).unwrap();
        Himself {
            unit: record.unit_id(),
            level: record.level(),
            bp: u64::from(record.bp()) | u64::from(high[at]) << 24 | u64::from(high[at + 1]) << 32,
        }
    }

    fn set_hp(&mut self, record: u32, hp: u16) {
        self.write(record + 3, &hp.to_le_bytes());
    }

    /// Everyone still standing has full HP, so that the fight goes on; `weak`, when he stands, 1.
    fn hold(&mut self, weak: Option<u8>) {
        let party = (0..9).map(|slot| PARTY + 0x20 * slot);
        let enemies = (0..5).map(|slot| ENEMIES + 0x20 * slot);
        for record in party.chain(enemies) {
            if self.byte(record) & 0x40 == 0 {
                continue;
            }
            let hp = if record >= ENEMIES {
                ENEMY_HP
            } else if weak == Some(self.byte(record + 0x1C)) {
                1
            } else {
                self.word(record + 0x0A)
            };
            if self.word(record + 3) != hp && self.word(record + 3) != 0 {
                self.set_hp(record, hp);
            }
        }
    }

    /// The fighter chooses `command`, at `place` of his list, whenever he may choose.
    fn choose(&mut self, character: u8, command: u8, place: u8) {
        let Some(at) = self.member(character) else { return };
        if (0x80..0xC0).contains(&self.byte(at + 0x18)) {
            self.write(at + 0x12, &[command]);
            self.write(at + 0x1F, &[place]);
        }
    }

    /// `character` plays his `card` (command and place), and has the form `unit`: himself in the form.
    fn turns(&mut self, character: u8, card: (u8, u8), unit: u8) -> Himself {
        self.press("the card's turn", |play| {
            assert!(play.in_battle(), "the battle ended before the card");
            play.hold(None);
            play.choose(character, card.0, card.1);
            play.himself(character).unit == unit
        });
        self.himself(character)
    }

    fn super_saiyan_goku(&mut self) -> Himself {
        let place = self.goku_place;
        self.turns(GOKU, (75, place), SUPER_SAIYAN_GOKU)
    }

    /// The enemies' blows fell `character`; everyone else stands.
    fn falls(&mut self, character: u8) {
        self.press("his fall", |play| {
            assert!(play.in_battle(), "the battle ended with him up");
            play.hold(Some(character));
            play.choose(character, 0, 0);
            play.member(character).is_none_or(|at| play.byte(at) & 0x40 == 0)
        });
    }

    /// The enemies' blows fell `character` in the round `round` of the story battle, which its hold ends: the round is
    /// played until they pick him.
    fn falls_in_round(&mut self, character: u8, round: u8) {
        self.press("the round", |play| {
            play.hold(None);
            play.byte(ROUNDS) == round - 1
        });
        let start = self.machine.save_state();
        for wait in 0..40 {
            self.machine.load_state(&start).unwrap();
            for _ in 0..wait * 7 {
                self.step(Joypad::default());
            }
            self.press("his fall or the battle's end", |play| {
                play.hold(Some(character));
                play.byte(PHASE) == END_PHASE
                    || play.member(character).is_none_or(|at| play.byte(at) & 0x40 == 0)
            });
            if self.byte(PHASE) != END_PHASE {
                return;
            }
        }
        panic!("the enemies never picked him");
    }

    /// The round of his fall is over: the fallen are out of the party.
    fn round_over(&mut self, character: u8) {
        self.press("the round's end", |play| {
            assert!(play.in_battle(), "the others fight on");
            play.hold(None);
            play.member(character).is_none()
        });
    }

    /// The enemies fall.
    fn win(&mut self) {
        self.press("the win", |play| {
            for slot in 0..5 {
                let record = ENEMIES + 0x20 * slot;
                if play.byte(record) & 0x40 != 0 && play.word(record + 3) > 1 {
                    play.set_hp(record, 1);
                }
            }
            !play.in_battle()
        });
    }

    /// The battle ends as the enemies and the story have it.
    fn ends(&mut self) {
        self.press("the battle's end", |play| {
            play.hold(None);
            !play.in_battle()
        });
    }

    /// The party runs: Run in the command window, as often as it takes.
    fn runs(&mut self) {
        let mut chosen = 0;
        for frame in 0..60_000_u32 {
            if !self.in_battle() {
                return;
            }
            self.hold(None);
            let menu = (self.byte(MENU_SCREEN), self.byte(MENU_CURSOR));
            let tap = frame % 16 < 3;
            if menu == (COMMANDS, RUN) && tap {
                chosen = frame;
            }
            // Down to Run and A; then A through its question and the messages.
            let to_run =
                menu.0 == COMMANDS && menu.1 != RUN && (chosen == 0 || frame > chosen + 300);
            self.step(Joypad { a: tap && !to_run, down: tap && to_run, ..Joypad::default() });
        }
        panic!("never away");
    }
}

/// He is `own` where the battle left him, and in the save.
fn is_himself(play: &Play, what: &str, character: u8, own: Himself, form: Himself) {
    let (now, saved) = (play.himself(character), play.saved(character));
    let place = if play.member(character).is_some() { "the party" } else { "the roster" };
    println!(
        "{what}: {own:?}, in the form {form:?}; afterwards in {place} {now:?}, saved {saved:?}"
    );
    assert_eq!(now, own, "{what}: himself in {place}");
    assert_eq!(saved, own, "{what}: himself in the save");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn goku_is_himself_after_he_falls_super_saiyan_in_the_battle_the_story_loses() {
    let mut play = Play::start("androids", &[]);
    let own = play.himself(GOKU);
    play.fight(GOKU_ALONE);
    let form = play.super_saiyan_goku();
    assert_eq!(form.bp, own.bp * 2);
    play.falls(GOKU);
    play.ends();
    is_himself(&play, "Goku against Nineteen", GOKU, own, form);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn vegeta_is_himself_after_he_falls_super_saiyan_in_the_battle_the_story_loses() {
    let mut play = Play::start("androids", &[]);
    // He joins, and beats Nineteen as a Super Saiyan.
    play.fight(VEGETA_ARRIVES);
    assert_eq!(play.himself(VEGETA).unit, SUPER_SAIYAN_VEGETA);
    play.win();
    play.reach_the_map();
    let own = play.himself(VEGETA);
    assert_eq!(own.unit, VEGETA_UNIT);
    play.fight(VEGETA_ALONE);
    let form = play.turns(VEGETA, (75, 5), SUPER_SAIYAN_VEGETA);
    play.falls(VEGETA);
    play.ends();
    is_himself(&play, "Vegeta against Eighteen", VEGETA, own, form);
}

/// A fighter whom `battle.with.lose` takes from the roster goes back there: himself, also when he stands to the end.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn vegeta_goes_back_to_the_roster_as_himself() {
    for falls in [false, true] {
        let mut play = Play::start("androids", &[23]);
        assert_eq!(play.member(VEGETA), None, "in the roster");
        let own = play.himself(VEGETA);
        play.fight(VEGETA_ALONE);
        let form = play.turns(VEGETA, (75, 5), SUPER_SAIYAN_VEGETA);
        if falls {
            play.falls(VEGETA);
        }
        play.ends();
        is_himself(&play, "Vegeta from the roster", VEGETA, own, form);
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn trunks_is_himself_after_he_falls_in_the_last_round_of_the_battle_the_story_loses() {
    let mut play = Play::start("androids", &[]);
    let own = play.himself(TRUNKS);
    play.fight(WITH_TRUNKS);
    let form = play.turns(TRUNKS, (75, 7), SUPER_TRUNKS);
    // The fight is held to three rounds: he falls in the third, whenever an enemy picks him.
    play.falls_in_round(TRUNKS, 3);
    play.ends();
    is_himself(&play, "Trunks against Seventeen and Sixteen", TRUNKS, own, form);
}

/// Goku, first of the party, falls as a Super Saiyan in an ordinary battle, and the round goes on to its end: what he
/// was, and what he was in the form.
fn goku_falls_among_others(play: &mut Play) -> (Himself, Himself) {
    play.leads(GOKU);
    let own = play.himself(GOKU);
    play.fight(LOOTERS);
    let form = play.super_saiyan_goku();
    play.falls(GOKU);
    play.round_over(GOKU);
    (own, form)
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn goku_is_himself_after_he_falls_super_saiyan_and_the_others_win() {
    let mut play = Play::start("androids", &[]);
    let (own, form) = goku_falls_among_others(&mut play);
    play.win();
    is_himself(&play, "Goku, the others win", GOKU, own, form);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn goku_is_himself_after_he_falls_super_saiyan_and_the_others_run() {
    let mut play = Play::start("androids", &[]);
    let (own, form) = goku_falls_among_others(&mut play);
    play.runs();
    is_himself(&play, "Goku, the others run", GOKU, own, form);
}

/// A save state made in such a battle before the fallen turned back: he is in the roster as he fell.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn goku_is_himself_after_a_state_that_holds_him_as_he_fell() {
    let mut play = Play::start("androids", &[]);
    let (own, form) = goku_falls_among_others(&mut play);
    let roster = ROSTER + 0x20 * u32::from(GOKU);
    let bp = form.bp.to_le_bytes();
    play.write(roster + 1, &[form.unit]);
    play.write(roster + 7, &bp[..3]);
    let high = state::snapshot_high(GOKU).unwrap() as u32;
    play.write(state::BLOCK + high, &bp[3..5]);
    assert_eq!(play.himself(GOKU), form);
    let state = play.machine.save_state();
    let mut play = Play::start("androids", &[]);
    play.machine.load_state(&state).unwrap();
    play.win();
    is_himself(&play, "Goku, from a state", GOKU, own, form);
}

/// Goku with the Kaioken learned, alone against Nineteen, has it on: himself before the battle and with it.
fn kaioken(play: &mut Play) -> (Himself, Himself) {
    let record = play.member(GOKU).unwrap();
    play.write(record + 1, &[GOKU_UNIT]);
    let own = play.himself(GOKU);
    play.fight(GOKU_ALONE);
    // What the game's own Auto choice of it writes (`03:8CFC`).
    play.press("the Kaioken", |play| {
        assert!(play.in_battle(), "the battle ended before the Kaioken");
        play.hold(None);
        let record = play.member(GOKU).unwrap();
        if (0x80..0xC0).contains(&play.byte(record + 0x18)) {
            play.write(KAIOKEN_STATE, &[0x80]);
            play.write(record + 1, &[KAIOKEN_ON]);
            play.choose(GOKU, KAIOKEN, 0);
        }
        play.himself(GOKU).bp > own.bp
    });
    (own, play.himself(GOKU))
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn goku_is_himself_after_he_falls_with_the_kaioken_under_the_super_saiyan() {
    let mut play = Play::start("androids", &[]);
    let (own, with) = kaioken(&mut play);
    let form = play.super_saiyan_goku();
    println!("with the Kaioken {with:?}");
    assert!(form.bp > 2 * own.bp, "the Super Saiyan is over the Kaioken");
    play.falls(GOKU);
    play.ends();
    is_himself(&play, "Goku, Kaioken and Super Saiyan", GOKU, own, form);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn goku_is_himself_after_he_falls_with_the_kaioken_alone_in_the_battle_the_story_loses() {
    let mut play = Play::start("androids", &[]);
    let (own, with) = kaioken(&mut play);
    play.falls(GOKU);
    play.ends();
    is_himself(&play, "Goku, the Kaioken", GOKU, own, with);
}

/// Goku falls in the last round of the lost battle, which pays EXP for some levels: he has the same levels and battle
/// power as when he falls without the card.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_level_gained_after_the_fall_counts_from_his_own_battle_power() {
    let paid = |turned: bool| {
        let mut play = Play::start("androids", &[]);
        let own = play.himself(GOKU);
        play.fight(GOKU_ALONE);
        if turned {
            play.super_saiyan_goku();
        }
        play.falls(GOKU);
        play.write(EXP_AWARD, &[0, 0, 2]);
        play.ends();
        (own, play.himself(GOKU))
    };
    let ((own, plain), (_, turned)) = (paid(false), paid(true));
    println!("before {own:?}; paid without the card {plain:?}, with it {turned:?}");
    assert!(plain.level > own.level && plain.bp > own.bp, "levels gained");
    assert_eq!(turned, plain);
}

/// Vegeta alone against the second Cell, who goes on in his next form in the battle.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn vegeta_is_himself_after_he_falls_to_the_next_form_of_an_enemy() {
    let group = |unit: u8| format!("id = 189\nunits = [{unit}]");
    let edit = ("cell-tables.toml", &*group(139), &*group(SIXTEENS_CELL));
    let mut play = Play::start_with("cell", &[220], &[edit]);
    let own = play.himself(VEGETA);
    play.fight(COAST);
    let form = play.himself(VEGETA);
    assert_eq!(form.unit, SUPER_VEGETA);
    let maximum = play.word(ENEMIES + 0x0A);
    play.press("the next form", |play| {
        play.hold(None);
        // Under half of his HP, and more than a blow takes.
        play.set_hp(ENEMIES, maximum / 2 - 1);
        play.byte(ENEMIES + 1) == SECOND_CELL
    });
    assert_eq!(play.himself(VEGETA), form, "still in the form");
    play.falls(VEGETA);
    // The form he beat pays no EXP here, so that no level is gained.
    play.write(EXP_AWARD, &[0; 3]);
    play.ends();
    is_himself(&play, "Vegeta against two forms", VEGETA, own, form);
}

/// Trunks as a unit that gains battle power by absorbing, and turns into one that does not: what he gained before the
/// card goes with the form too.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn trunks_is_himself_after_he_falls_in_a_form_without_the_absorbers_key() {
    let row = "id = 105\nname = \"Trunks\"\n";
    let absorbs = format!("{row}absorbs_ki = true\nabsorb_bp_percent = 20\n");
    let edit = ("androids-tables.toml", row, &*absorbs);
    let mut play = Play::start_with("cell", &[], &[edit]);
    let own = play.himself(TRUNKS);
    play.fight(SPARRING);
    // What an absorbed move gives (`absorb_bp_real_rom`), without waiting for one.
    let gained = own.bp + own.bp / 5;
    let record = play.member(TRUNKS).unwrap();
    let high = state::record_high(record).unwrap() as u32;
    play.write(record + 7, &gained.to_le_bytes()[..3]);
    play.write(state::BLOCK + high, &gained.to_le_bytes()[3..5]);
    let form = play.turns(TRUNKS, (75, 7), SUPER_TRUNKS);
    assert_eq!(form.bp, 2 * gained);
    play.falls(TRUNKS);
    play.write(EXP_AWARD, &[0; 3]);
    play.ends();
    is_himself(&play, "Trunks the absorber", TRUNKS, own, form);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn vegeta_and_trunks_are_themselves_at_the_end_of_perfect_cell() {
    let mut play = Play::start("cell", &[220, 221]);
    let own = [VEGETA, TRUNKS].map(|character| play.himself(character));
    play.fight(COAST);
    let vegeta = play.himself(VEGETA);
    assert_eq!(vegeta.unit, SUPER_VEGETA, "he starts the battle in the form");
    play.falls(VEGETA);
    play.ends();
    println!("Vegeta after his battle: {:?}", play.himself(VEGETA));
    play.reach_the_battle();
    let trunks = play.himself(TRUNKS);
    assert_eq!(trunks.unit, ULTRA_TRUNKS, "he starts the battle in the form");
    play.falls(TRUNKS);
    play.ends();
    play.reach_the_map();
    is_himself(&play, "Vegeta against Cell", VEGETA, own[0], vegeta);
    is_himself(&play, "Trunks against Cell", TRUNKS, own[1], trunks);
}
