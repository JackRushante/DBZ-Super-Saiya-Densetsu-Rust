//! The forms of the packs (`docs/mods/forms.md`) against the real game, headless: slice 2's Super Vegeta and Ultra Trunks
//! of "Perfect Cell" (`examples/story-trunks`), in battles the chapter's start scene is replaced with.
//!
//! With `SSD_FRAMES=<dir>` (the Enhanced picture, `look`) and `SSD_CLASSIC=<dir>` (the Classic one),
//! `trunks_cards_in_pictures` writes the pictures of Trunks' two cards.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test forms_real_rom -- --ignored --nocapture`.

mod look;

use ssd_game::mods::state;
use ssd_menus::mods_state::{ModState, ModsSidecar};
use ssd_mod::chapter::Source;
use ssd_mod::{Pack, build};
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use std::path::PathBuf;

const GAME_MODE: usize = 0x24;
const BATTLE: u8 = 0x02;
const PHASE: u32 = 0x7E_00AB;
const SCENE_STATE: u32 = 0x7E_1648;
const PARTY: u32 = 0x7E_0B00;
const PARTY_COUNT: u32 = 0x7E_01BB;
const ENEMIES: u32 = 0x7E_0E00;

const VEGETA: u8 = 7;
const TRUNKS: u8 = 9;
const VEGETA_UNIT: u8 = 80;
const SUPER_SAIYAN_VEGETA: u8 = 75;
const TRUNKS_UNIT: u8 = 105;
const SUPER_VEGETA: u8 = 132;
const ULTRA_TRUNKS: u8 = 133;
/// The extended flag the test scenes set when their battle is won.
const WON: usize = 130;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// The story pack with the start scene of "Perfect Cell" replaced by `body` (its first lines fuse Piccolo and bring in
/// Vegeta, as the chapter's own scenes will), and each `(from, to)` of the tables of the chapter.
fn pack(body: &str, edits: &[(&str, &str)]) -> Pack {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
    let mut pack = Pack::open(&dir).expect("the pack opens");
    let script = format!(
        "scene intro:\n    flagx.set 100\n    unit.fuse 2, 121\n    join 7\n{body}    end\nwon:\n    flagx.set {WON}\n    end\n"
    );
    let file = "scenes/082-cell-intro.scene";
    assert!(pack.files.insert(file.to_owned(), script.into_bytes()).is_some());
    let tables = pack.files.get_mut("cell-tables.toml").expect("the chapter's tables");
    let mut text = String::from_utf8(tables.clone()).unwrap();
    for (from, to) in edits {
        assert_eq!(text.matches(from).count(), 1, "{from}");
        text = text.replace(from, to);
    }
    *tables = text.into_bytes();
    pack
}

/// A fighter's record in the battle: unit, HP, KI, maximum KI, whole BP, round mark.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fighter {
    unit: u8,
    hp: u16,
    ki: u16,
    max_ki: u16,
    bp: u64,
    mark: u8,
}

/// "Perfect Cell" from a fresh start, with its start scene's battle.
struct Play {
    machine: Machine,
    mod_state: Option<ModState>,
}

impl Play {
    fn start(rom: &[u8], pack: Pack) -> Self {
        Self::start_in(rom, pack, "cell")
    }

    /// The chapter `chapter` of the pack from a fresh start, with its start scene's battle.
    fn start_in(rom: &[u8], pack: Pack, chapter: &str) -> Self {
        let chapters = pack.chapters(&pack.manifest.chapters[0]).unwrap().unwrap();
        let cell = chapters.into_iter().find(|c| c.id == chapter).unwrap();
        let packs = [pack];
        let image = build(rom, &packs, Some(chapter)).unwrap().bytes;
        let objects = ssd_mod::pack_objects(&packs, Some(chapter)).unwrap();
        let game = ssd_catalogue::Game::from_rom(rom)
            .unwrap()
            .with_image(&image)
            .with_objects(objects.iter().map(|object| (object.row.id, object.row.attributes)));
        let synthesized = ssd_mod::chapter::synthesize(&game, &cell, &Source::Fresh).unwrap();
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
        let mut play = Self { machine, mod_state };
        play.load();
        play
    }

    /// The load, binding the save's mod state on the frame the work RAM becomes the save's copy (as the menu driver does),
    /// then A now and then until the scene's battle begins.
    fn load(&mut self) {
        let mut bound = false;
        for _ in 0..600 {
            self.step(Joypad::default());
            if !bound && self.byte(PARTY_COUNT) != 0 && self.byte(PARTY) >= 0xC0 {
                bound = true;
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
        for frame in 0..6_000 {
            if self.in_battle() {
                // The battle's first picture.
                for _ in 0..240 {
                    self.step(Joypad::default());
                }
                // Enemies that stand a few rounds.
                for slot in self.enemies() {
                    self.machine
                        .write_wram(ENEMIES + 0x20 * slot + 3, &3_000_u16.to_le_bytes())
                        .unwrap();
                }
                return;
            }
            self.step(Joypad { a: frame % 40 < 4, ..Joypad::default() });
        }
        panic!("no battle: scene {}", self.byte(SCENE_STATE));
    }

    fn step(&mut self, pad: Joypad) {
        self.machine.run_frame(pad, &mut NullAudio).unwrap();
    }

    fn byte(&self, address: u32) -> u8 {
        self.machine.wram()[(address - 0x7E_0000) as usize]
    }

    fn word(&self, address: u32) -> u16 {
        u16::from_le_bytes([self.byte(address), self.byte(address + 1)])
    }

    fn in_battle(&self) -> bool {
        // The battle's modes: its start (2), the fight (4) and its end ($0C).
        matches!(self.machine.wram()[GAME_MODE] & 0x7F, BATTLE | 0x04 | 0x0C)
    }

    /// The battle's records, for a trace: per party slot in use (character, unit, command, mark, HP), per enemy (mark, HP).
    fn trace(&self, frame: u32) {
        let party: Vec<_> = (0..9)
            .map(|slot| PARTY + 0x20 * slot)
            .filter(|&at| self.byte(at) >= 0xC0)
            .map(|at| {
                (
                    self.byte(at + 0x1C),
                    self.byte(at + 1),
                    self.byte(at + 0x12),
                    self.byte(at + 0x18),
                    self.word(at + 3),
                )
            })
            .collect();
        let enemies: Vec<_> = self
            .enemies()
            .iter()
            .map(|&slot| ENEMIES + 0x20 * slot)
            .map(|at| (self.byte(at + 0x18), self.word(at + 3)))
            .collect();
        println!(
            "f{frame} phase {} side {} actor {:#x} party {party:?} enemies {enemies:?} side A {:?}",
            self.byte(PHASE),
            self.byte(0x7E_14C2),
            self.word(0x7E_14C3),
            [0x01, 0x05, 0x12, 0x18, 0x1C].map(|k| self.byte(0x7E_1400 + k))
        );
    }

    /// Fails, with what the battle shows, when it is over.
    fn going_on(&self, frame: u32) {
        assert!(
            self.in_battle(),
            "the battle ended at frame {frame}: mode {:#04x}, phase {}, party {:?}, enemies {:?} HP {}, won {}",
            self.machine.wram()[GAME_MODE],
            self.byte(PHASE),
            [VEGETA, TRUNKS].map(|id| self.slot_of(id).map(|_| self.fighter(id))),
            self.enemies(),
            self.enemy_hp(),
            self.flagx(WON)
        );
    }

    fn flagx(&self, flag: usize) -> bool {
        self.byte(state::FLAGS + (flag / 8) as u32) & 1 << (flag % 8) != 0
    }

    /// The party slot of `character` in the records in use.
    fn slot_of(&self, character: u8) -> Option<u32> {
        (0..9).find(|&slot| {
            let at = PARTY + 0x20 * slot;
            self.byte(at) >= 0xC0 && self.byte(at + 0x1C) == character
        })
    }

    fn fighter(&self, character: u8) -> Fighter {
        let slot = self
            .slot_of(character)
            .unwrap_or_else(|| panic!("character {character} is not in a record"));
        let at = PARTY + 0x20 * slot;
        let low = u32::from_le_bytes([self.byte(at + 7), self.byte(at + 8), self.byte(at + 9), 0]);
        let high = self.word(state::BLOCK + state::PARTY_HIGH as u32 + 2 * slot);
        Fighter {
            unit: self.byte(at + 1),
            hp: self.word(at + 3),
            ki: self.word(at + 5),
            max_ki: self.word(at + 0x0C),
            bp: u64::from(low) | u64::from(high) << 24,
            mark: self.byte(at + 0x18),
        }
    }

    /// The enemies in the battle, by slot.
    fn enemies(&self) -> Vec<u32> {
        (0..5).filter(|&slot| self.byte(ENEMIES + 0x20 * slot) & 0xC0 != 0).collect()
    }

    fn enemy_hp(&self) -> u32 {
        self.enemies().iter().map(|&slot| u32::from(self.word(ENEMIES + 0x20 * slot + 3))).sum()
    }

    /// Every enemy falls to the next blow.
    fn weaken(&mut self) {
        for slot in self.enemies() {
            self.machine.write_wram(ENEMIES + 0x20 * slot + 3, &1_u16.to_le_bytes()).unwrap();
        }
    }

    /// A now and then until the battle is won and its scene is over.
    fn finish(&mut self) {
        for frame in 0..30_000 {
            if self.flagx(WON) && !self.in_battle() && self.byte(SCENE_STATE) == 0 {
                for _ in 0..60 {
                    self.step(Joypad::default());
                }
                return;
            }
            if self.in_battle() && frame % 200 == 0 {
                self.weaken();
            }
            self.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        }
        panic!("the battle is not won");
    }
}

/// Vegeta against Android 19 takes the command `card` on his first turn (written into his record once his choice is made:
/// a headless run has no reliable way to the hand and the list), then blows (no KI of their own) until two of them have
/// been paid. The fighter before the turn and at its end, and the KI each blow took.
fn vegeta_turns(play: &mut Play, card: u8, form: u8) -> (Fighter, Fighter, Vec<u16>) {
    let before = play.fighter(VEGETA);
    assert_eq!(before.unit, VEGETA_UNIT, "Vegeta begins as himself");
    let at = PARTY + 0x20 * play.slot_of(VEGETA).unwrap();
    let mut last = before;
    let mut turned = None;
    let mut kis = Vec::new();
    for frame in 0..20_000 {
        let now = play.fighter(VEGETA);
        if std::env::var_os("SSD_FORMS_TRACE").is_some() && now != last {
            play.trace(frame);
        }
        // From his choice to his action (round mark `$80` to `$BF`) the record holds the command: each frame, so that the
        // menu's last write is undone.
        if (0x80..0xC0).contains(&now.mark) {
            // The command and its place in his list: the card is the sixth (`androids-tables.toml` appends it to unit
            // 80's five moves), the blow the first.
            let (command, place) = if turned.is_none() { (card, 5) } else { (0, 0) };
            play.machine.write_wram(at + 0x12, &[command]).unwrap();
            play.machine.write_wram(at + 0x1F, &[place]).unwrap();
        }
        if turned.is_none() && now.unit != VEGETA_UNIT {
            assert_eq!(now.unit, form, "the form Vegeta turns into");
            turned = Some((last, now));
        } else if turned.is_some() && now.ki < last.ki {
            kis.push(last.ki - now.ki);
            if kis.len() == 2 {
                let (from, to) = turned.unwrap();
                return (from, to, kis);
            }
        }
        last = now;
        play.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        play.going_on(frame);
    }
    panic!("no turn and two blows: {turned:?}, KI paid {kis:?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn vegeta_with_the_flag_turns_into_super_vegeta_and_pays_its_ki() {
    let rom = rom();
    let mut play = Play::start(&rom, pack("    flagx.set 220\n    battle.with 7, 123, won\n", &[]));
    let (before, after, paid) = vegeta_turns(&mut play, 110, SUPER_VEGETA);
    println!("Super Vegeta: {before:?} -> {after:?}, KI paid by two blows {paid:?}");
    assert_eq!(after.ki, after.max_ki - 20, "full KI less the form's 20");
    assert_eq!(after.bp, before.bp * 250 / 100, "250 percent of his BP");
    assert_eq!(paid, [20, 20], "a blow costs no KI of its own and the form's 20");
    play.finish();
    let vegeta = play.fighter(VEGETA);
    assert_eq!(vegeta.unit, VEGETA_UNIT, "himself on the map");
    // His own BP: the win may add to it.
    assert!(vegeta.bp >= before.bp && vegeta.bp < after.bp, "{} -> {}", before.bp, vegeta.bp);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn vegeta_without_the_flag_turns_super_saiyan_as_before() {
    let rom = rom();
    let mut play = Play::start(&rom, pack("    battle.with 7, 123, won\n", &[]));
    let (before, after, paid) = vegeta_turns(&mut play, 75, SUPER_SAIYAN_VEGETA);
    println!("Super Saiyan: {before:?} -> {after:?}, KI paid by two blows {paid:?}");
    assert_eq!(after.ki, after.max_ki - 12, "the chapter's `super_saiyan_card`: KI 12");
    assert_eq!(after.bp, before.bp * 200 / 100, "200 percent");
    assert_eq!(paid, [12, 12]);
    play.finish();
    let vegeta = play.fighter(VEGETA);
    assert_eq!(vegeta.unit, VEGETA_UNIT, "himself on the map");
    assert!(vegeta.bp >= before.bp && vegeta.bp < after.bp, "{} -> {}", before.bp, vegeta.bp);
}

/// Super Vegeta gathers the Final Flash (KI 60, here in his form's list) three times: each turn that gathers pays it and
/// the form's 20, each blow nothing, also when the game's dice make it a special attack (which clears the side record's
/// command before the end of the move), and the move after the last blow the form's 20 again. A turn's kind is the move
/// rules' (`+5F` of the mod state block under the mark `+5E`: 1 gathers, 2 strikes), which holds until the next actor is
/// loaded.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn super_vegetas_charged_move_pays_its_ki_and_the_forms_once() {
    let rom = rom();
    let edit = (
        "id = 28
attr = 14
factor = 36",
        "id = 121
attr = 14
factor = 36",
    );
    // The Room's phantom of Frieza, who has no rule of his own (Android 19 would drink the Flash).
    let body = "    flagx.set 220
    battle.with 7, 180, won
";
    let mut play = Play::start(&rom, pack(body, &[edit]));
    let at = PARTY + 0x20 * play.slot_of(VEGETA).unwrap();
    let kind = |play: &Play| match play.byte(state::BLOCK + 0x5E) {
        b'C' => play.byte(state::BLOCK + 0x5F),
        _ => 0,
    };
    // Each cycle: the KI before the turn that gathers, after it and after the blow, and the enemy's HP before and after the
    // blow (the record has the KI of a turn once the next actor is loaded); then the KI the next move took.
    let mut cycles: Vec<(u16, u16, u16, u32, u32)> = Vec::new();
    let (mut turned, mut cycle, mut next) = (false, None, None);
    let (mut last, mut was, mut charged, mut cleared) = (play.fighter(VEGETA), 0, false, false);
    for frame in 0..60_000 {
        let now = play.fighter(VEGETA);
        let is = kind(&play);
        turned |= now.unit == SUPER_VEGETA;
        if is == 1 && was != 1 {
            charged = true;
            cycle = Some((last.ki, 0, 0, 0, 0));
        }
        if was == 1 && is != 1 {
            cycle = cycle.map(|(a, _, c, d, e)| (a, now.ki, c, d, e));
        }
        // The side record's command no longer says the move (a special attack).
        cleared |= is == 2 && play.byte(0x7E_1412) != 121;
        if is == 2 && was != 2 {
            cycle = cycle.map(|(a, b, c, _, e)| (a, b, c, play.enemy_hp(), e));
        }
        if was == 2 && is != 2 {
            let (a, b, _, d, _) = cycle.take().expect("a gathering before the blow");
            cycles.push((a, b, now.ki, d, play.enemy_hp()));
            charged = false;
        }
        was = is;
        if cycles.len() == 3 && now.ki != cycles[2].2 {
            next = Some(cycles[2].2 - now.ki);
            break;
        }
        // The card, then the charged move until it gathers; between it and its blow the record is left as the game has
        // it; after three blows, blows.
        let written = match (turned, cycles.len()) {
            (false, _) => Some((110, 5)),
            (true, 3) => Some((0, 0)),
            (true, _) if !charged => Some((121, 2)),
            (true, _) => None,
        };
        if let Some((command, place)) = written.filter(|_| (0x80..0xC0).contains(&now.mark)) {
            play.machine.write_wram(at + 0x12, &[command]).unwrap();
            play.machine.write_wram(at + 0x1F, &[place]).unwrap();
        }
        last = now;
        play.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        play.going_on(frame);
    }
    println!(
        "cycles {cycles:?} (a special attack cleared the command: {cleared}), next payment {next:?}"
    );
    assert_eq!(cycles.len(), 3, "three gatherings and blows");
    for (before, gathered, struck, hp, hit) in cycles {
        assert_eq!(gathered, before - 60 - 20, "the move's KI and the form's, when he gathers");
        assert_eq!(struck, gathered, "nothing at the blow");
        assert!(hit < hp, "the blow landed");
    }
    assert!(cleared, "a blow was a special attack");
    assert_eq!(next, Some(20), "and the next move costs the form's KI again");
}

/// Who acted in each round, in order: `P` and the character for the party, `E` and the slot for an enemy. A record has
/// acted when its round mark has `$70`; a round begins when a fighter's mark loses it.
fn rounds(play: &mut Play, characters: &[u8], count: usize) -> Vec<Vec<String>> {
    let marks = |play: &Play| -> Vec<(String, bool)> {
        let mut all: Vec<(String, bool)> = characters
            .iter()
            .filter(|&&id| play.fighter(id).hp > 0)
            .map(|&id| (format!("P{id}"), play.fighter(id).mark & 0x70 == 0x70))
            .collect();
        for slot in play.enemies() {
            let at = ENEMIES + 0x20 * slot;
            if play.word(at + 3) > 0 {
                all.push((format!("E{slot}"), play.byte(at + 0x18) & 0x70 == 0x70));
            }
        }
        all
    };
    let mut done: Vec<Vec<String>> = Vec::new();
    let mut round: Vec<String> = Vec::new();
    let mut last = marks(play);
    for frame in 0..40_000 {
        play.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        play.going_on(frame);
        let now = marks(play);
        if std::env::var_os("SSD_FORMS_TRACE").is_some() && now != last {
            play.trace(frame);
        }
        for (name, acted) in &now {
            let was = last.iter().find(|(other, _)| other == name).is_some_and(|(_, acted)| *acted);
            if *acted && !was {
                round.push(name.clone());
            } else if !*acted && was && !round.is_empty() {
                done.push(std::mem::take(&mut round));
                if done.len() == count {
                    return done;
                }
            }
        }
        last = now;
    }
    panic!("not {count} rounds: {done:?}, {round:?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn ultra_trunks_acts_after_everyone_and_his_form_ends_with_the_battle() {
    let rom = rom();
    let body = "    flagx.set 221\n    saiyan.next 9\n    battle.with 9 7, 138, won\n";
    let mut play = Play::start(&rom, pack(body, &[]));
    let trunks = play.fighter(TRUNKS);
    assert_eq!(trunks.unit, ULTRA_TRUNKS, "he starts the battle in the form");
    let order = rounds(&mut play, &[TRUNKS, VEGETA], 3);
    println!("the order of three rounds: {order:?}");
    for round in &order {
        assert!(round.len() >= 2, "others acted: {round:?}");
        assert_eq!(round.last().map(String::as_str), Some("P9"), "Trunks acts last: {round:?}");
    }
    play.finish();
    assert_eq!(play.fighter(TRUNKS).unit, TRUNKS_UNIT, "himself on the map");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn ultra_trunks_at_accuracy_0_never_lands_a_blow() {
    let rom = rom();
    let body = "    flagx.set 221\n    saiyan.next 9\n    battle.with 9, 134, won\n";
    let mut play = Play::start(&rom, pack(body, &[("accuracy = 15", "accuracy = 0")]));
    assert_eq!(play.fighter(TRUNKS).unit, ULTRA_TRUNKS);
    let hp = play.enemy_hp();
    let order = rounds(&mut play, &[TRUNKS], 4);
    println!("four rounds: {order:?}; the enemy's HP {hp} -> {}", play.enemy_hp());
    let blows = order.iter().flatten().filter(|name| *name == "P9").count();
    assert!(blows >= 4, "Trunks acted in every round: {order:?}");
    assert_eq!(play.enemy_hp(), hp, "no blow landed");
}

/// The party's Super Saiyan Trunks (`androids-tables.toml`, form 2).
const SUPER_TRUNKS: u8 = 145;

/// Trunks in his base form, alone against the Room's phantom of Frieza: on his first turn the Super Saiyan's card, on his
/// second the Ultra card of the Super Saiyan's list (written into his record as `vegeta_turns` does), then blows until
/// two have been paid. The fighter before, after each turn, and the KI each blow took.
fn trunks_turns(play: &mut Play) -> (Fighter, Vec<Fighter>, Vec<u16>) {
    let before = play.fighter(TRUNKS);
    assert_eq!(before.unit, TRUNKS_UNIT, "Trunks begins in his base form");
    let at = PARTY + 0x20 * play.slot_of(TRUNKS).unwrap();
    let mut last = before;
    let mut turned: Vec<Fighter> = Vec::new();
    let mut kis = Vec::new();
    for frame in 0..30_000 {
        let now = play.fighter(TRUNKS);
        if std::env::var_os("SSD_FORMS_TRACE").is_some() && now != last {
            play.trace(frame);
        }
        if (0x80..0xC0).contains(&now.mark) {
            // Both cards are the eighth command: each list is unit 105's seven moves with the card at its end.
            let (command, place) = match turned.len() {
                0 => (75, 7),
                1 => (111, 7),
                _ => (0, 0),
            };
            play.machine.write_wram(at + 0x12, &[command]).unwrap();
            play.machine.write_wram(at + 0x1F, &[place]).unwrap();
        }
        if now.unit != last.unit {
            turned.push(now);
        } else if turned.len() == 2 && now.ki < last.ki {
            kis.push(last.ki - now.ki);
            if kis.len() == 2 {
                return (before, turned, kis);
            }
        }
        last = now;
        play.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        play.going_on(frame);
    }
    panic!("no two turns and two blows: {turned:?}, KI paid {kis:?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn trunks_turns_super_saiyan_by_his_card_and_ultra_over_it() {
    let rom = rom();
    let mut play = Play::start(&rom, pack("    flagx.set 221\n    battle.with 9, 134, won\n", &[]));
    let (before, turned, paid) = trunks_turns(&mut play);
    println!("Trunks: {before:?} -> {turned:?}, KI paid by two blows {paid:?}");
    let (ssj, ultra) = (turned[0], turned[1]);
    assert_eq!(ssj.unit, SUPER_TRUNKS, "the Super Saiyan first");
    assert_eq!(ssj.bp, before.bp * 200 / 100, "200 percent");
    assert_eq!(ssj.ki, ssj.max_ki - 12, "full KI less the card's 12");
    assert_eq!(ultra.unit, ULTRA_TRUNKS, "then Ultra, from the Super Saiyan's list");
    assert_eq!(ultra.bp, ssj.bp * 300 / 100, "300 percent of the Super Saiyan's");
    assert_eq!(ultra.ki, ultra.max_ki - 25);
    assert_eq!(
        paid,
        [25, 25],
        "a blow of Ultra Trunks pays Ultra's 25, not the Super Saiyan's too"
    );
    play.finish();
    let trunks = play.fighter(TRUNKS);
    assert_eq!(trunks.unit, TRUNKS_UNIT, "his base form on the map");
    assert!(trunks.bp >= before.bp && trunks.bp < ssj.bp, "{} -> {}", before.bp, trunks.bp);
}

/// The Classic picture of the frame just run, into `SSD_CLASSIC`, when it names a folder.
fn classic(machine: &Machine, name: &str) {
    let Some(dir) = std::env::var_os("SSD_CLASSIC").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let frame = machine.frame();
    let rgba: Vec<u8> = frame.pixels.iter().flat_map(|c| [c.r, c.g, c.b, 255]).collect();
    let (width, height) = (frame.size.width, frame.size.height);
    let png =
        ssd_hd::png::encode_rgba_compressed(width, height, &rgba[..(width * height * 4) as usize]);
    std::fs::write(dir.join(format!("f{:07}-{name}.png", machine.frame_count())), png).unwrap();
}

/// Trunks' two cards played as a player plays them, in pictures: at the round's choice Pick, the first card of the hand
/// (made one that opens the list of moves) and, in the list, the last move (the card), the Super Saiyan's card first and then the Ultra card. Each turn is
/// pictured at the command screen, with the list open on the card, during the transformation and after it.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn trunks_cards_in_pictures() {
    let rom = rom();
    let body = "    flagx.set 221\n    battle.with 9, 134, won\n";
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
    let built = build(&rom, &[pack(body, &[])], Some("cell")).unwrap();
    let mut look = look::Look::from_env("trunks-cards", &rom, &built, &dir);
    let mut play = Play::start(&rom, pack(body, &[]));
    play.machine.set_line_log(look.is_some());
    let shot = |play: &Play, look: &mut Option<look::Look>, name: &str| {
        println!(
            "picture {name} at frame {}: Trunks {:?}",
            play.machine.frame_count(),
            play.fighter(TRUNKS)
        );
        classic(&play.machine, name);
        if let Some(look) = look.as_mut() {
            look.sample(name);
        }
    };
    let turning = |play: &Play| play.byte(state::BLOCK + 0x88) == b'F';
    let (mut macro_at, mut turns, mut was_turning) = (None::<u32>, 0, false);
    let mut was_commands = false;
    let mut seen = Vec::new();
    let mut pending: Vec<(u32, String)> = Vec::new();
    for frame in 0..40_000_u32 {
        let unit = play.fighter(TRUNKS).unit;
        if seen.last() != Some(&unit) {
            seen.push(unit);
            pending.push((90, format!("after-{unit}")));
        }
        // The command window (Atk., Item, Run, Menu) comes up: its top left corner at row 19 of the windows' tile map, and
        // nothing yet at row 23 (Pick and Auto).
        let tile = |row: u32| play.word(0x7E_3000 + 2 * (32 * row + 2));
        let commands = matches!(play.machine.wram()[GAME_MODE] & 0x7F, 0x02 | 0x03)
            && play.byte(0x7E_0061) != 0
            && tile(19) == 0x2832
            && tile(23) != 0x2832;
        if commands && !was_commands && macro_at.is_none() && turns < 2 {
            // The cards of the hand (`$7E:0140`, six bytes a card, the symbol last) are made ones of symbol 5, which open
            // the list of moves (`docs/re/data/battle.md`, "The commands menu").
            for card in 0..5 {
                play.machine.write_wram(0x7E_0145 + 6 * card, &[5]).unwrap();
            }
            macro_at = Some(0);
            turns += 1;
            shot(&play, &mut look, &format!("command-screen-{turns}"));
        }
        was_commands = commands;
        let mut pad = Joypad { a: frame % 32 < 4, ..Joypad::default() };
        if let Some(at) = macro_at {
            // After 60 frames (the hand is dealt): A (attack), A (Pick: the hand), A (the cursor on the hand), A (the first card), four
            // Downs (the list shows five moves, the card last), A (the card), A (the target), 40 frames apart.
            let k = at.saturating_sub(60);
            let tap = at >= 60 && k % 40 < 4 && k / 40 < 10;
            let down = (4..8).contains(&(k / 40));
            pad = Joypad { a: tap && !down, down: tap && down, ..Joypad::default() };
            if at == 60 + 40 * 8 - 8 {
                shot(&play, &mut look, &format!("list-{turns}"));
            }
            macro_at = (at < 60 + 40 * 10 + 60).then_some(at + 1);
        }
        let now = turning(&play);
        if now && !was_turning {
            for wait in [30, 120, 220, 330, 362] {
                pending.push((wait, format!("turn-{turns}-{wait}")));
            }
        }
        was_turning = now;
        play.step(pad);
        if let Some(look) = look.as_mut() {
            look.after_frame(&play.machine);
        }
        for (left, name) in &mut pending {
            if *left == 0 {
                shot(&play, &mut look, name);
            }
            *left = left.wrapping_sub(1);
        }
        pending.retain(|(left, _)| *left != u32::MAX);
        if seen.len() == 3 && pending.is_empty() {
            break;
        }
        play.going_on(frame);
    }
    if let Some(look) = look.as_ref() {
        look.finish();
    }
    println!("units: {seen:?}");
    assert_eq!(seen, [TRUNKS_UNIT, SUPER_TRUNKS, ULTRA_TRUNKS], "both cards played by the menus");
}

const GOKU: u8 = 0;
const KRILLIN: u8 = 3;
const SUPER_SAIYAN_GOKU: u8 = 0x3B;
/// `$14D2`: a bit for each friend of the party who has fallen in the battle, the names the story's cry calls out.
const FALLEN: u32 = 0x7E_14D2;
/// The battle's phase of the transformation.
const TRANSFORMATION: u8 = 0x1A;

/// The place of the card at the end of Goku's command list (unit 0): after the original's moves.
fn goku_card_place(rom: &[u8]) -> u8 {
    let at = |address: u32| ((address >> 16 & 0x7F) * 0x8000 + (address & 0x7FFF)) as usize;
    let list = u16::from_le_bytes([rom[at(0x02_B7D2)], rom[at(0x02_B7D2) + 1]]);
    rom[at(0x02_0000 | u32::from(list))]
}

impl Play {
    /// The party slot of `character`, standing or fallen.
    fn record_of(&self, character: u8) -> u32 {
        let slot = (0..9)
            .find(|&slot| {
                let at = PARTY + 0x20 * slot;
                self.byte(at) & 0x80 != 0 && self.byte(at + 0x1C) == character
            })
            .unwrap_or_else(|| panic!("character {character} is not in a record"));
        PARTY + 0x20 * slot
    }
}

/// The party's `down` fall to the enemy's blows (HP 1; the enemies' HP held until the cards are played), then `fighter`
/// plays `cards` (command and place in his list), one a turn. With `same_round` a card is chosen while the members still
/// stand and played after they fell in that round: they have HP 1 only between the fighter's choice and his action, and
/// the record holds the blow until they fall. The fighter after each card's turn; then the battle is won, and he is
/// himself on the map.
fn cards_with_members_down(
    play: &mut Play,
    fighter: u8,
    cards: &[(u8, u8)],
    down: &[u8],
    same_round: bool,
) -> Vec<Fighter> {
    cards_with_members_down_shown(play, fighter, cards, down, same_round, &mut None)
}

/// [`cards_with_members_down`], with pictures of each card's turn (`SSD_CLASSIC`, and the Enhanced look when `look` is
/// one): during the transformation and after it.
fn cards_with_members_down_shown(
    play: &mut Play,
    fighter: u8,
    cards: &[(u8, u8)],
    down: &[u8],
    same_round: bool,
    look: &mut Option<look::Look>,
) -> Vec<Fighter> {
    let mut pending: Vec<(u32, String)> = Vec::new();
    let shots = |play: &Play, look: &mut Option<look::Look>, pending: &mut Vec<(u32, String)>| {
        for (left, name) in pending.iter_mut() {
            if *left == 0 {
                classic(&play.machine, name);
                if let Some(look) = look.as_mut() {
                    look.sample(name);
                }
            }
            *left = left.wrapping_sub(1);
        }
        pending.retain(|(left, _)| *left != u32::MAX);
    };
    let own = play.fighter(fighter).unit;
    let at = PARTY + 0x20 * play.slot_of(fighter).unwrap();
    let fallen_at: Vec<u32> = down.iter().map(|&id| play.record_of(id)).collect();
    let healthy: Vec<u16> = fallen_at.iter().map(|&record| play.word(record + 3)).collect();
    let weaken = |play: &mut Play, weak: bool| {
        for (&record, &hp) in fallen_at.iter().zip(&healthy) {
            if play.byte(record) & 0x40 != 0 {
                let hp = if weak { 1 } else { hp };
                play.machine.write_wram(record + 3, &hp.to_le_bytes()).unwrap();
            }
        }
    };
    weaken(play, true);
    let mut last = play.fighter(fighter);
    let mut turned: Vec<Fighter> = Vec::new();
    let (mut choosing, mut standing_at_choice, mut transforming) = (false, true, 0);
    for frame in 0..60_000 {
        let fallen = fallen_at.iter().all(|&record| play.byte(record) & 0x40 == 0);
        if turned.len() < cards.len() {
            for slot in play.enemies() {
                play.machine
                    .write_wram(ENEMIES + 0x20 * slot + 3, &3_000_u16.to_le_bytes())
                    .unwrap();
            }
        }
        let now = play.fighter(fighter);
        if std::env::var_os("SSD_FORMS_TRACE").is_some() && now != last {
            play.trace(frame);
        }
        let chooses = (0x80..0xC0).contains(&now.mark);
        if chooses && !choosing {
            standing_at_choice = !fallen;
        }
        choosing = chooses;
        if same_round && !fallen {
            weaken(play, chooses);
        }
        if chooses {
            let ready = fallen && (!same_round || standing_at_choice);
            let (command, place) =
                cards.get(turned.len()).copied().filter(|_| ready).unwrap_or((0, 0));
            play.machine.write_wram(at + 0x12, &[command]).unwrap();
            play.machine.write_wram(at + 0x1F, &[place]).unwrap();
        }
        if now.unit != last.unit {
            assert!(fallen, "a card's turn after the members fell");
            assert_ne!(play.byte(FALLEN), 0, "the fallen are the cry's names");
            turned.push(now);
            pending.push((90, format!("down-after-{}", now.unit)));
            if turned.len() == cards.len() {
                break;
            }
        }
        if play.byte(PHASE) == TRANSFORMATION && transforming == 0 {
            for wait in [30, 120, 220, 330] {
                pending.push((wait, format!("down-turn-{}-{wait}", turned.len() + 1)));
            }
        }
        transforming = if play.byte(PHASE) == TRANSFORMATION { transforming + 1 } else { 0 };
        assert!(
            transforming < 3_000,
            "the card's turn never ends (frame {frame}): fallen {:#04x}, {:?}",
            play.byte(FALLEN),
            play.fighter(fighter)
        );
        last = now;
        play.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        if let Some(look) = look.as_mut() {
            look.after_frame(&play.machine);
        }
        shots(play, look, &mut pending);
        play.going_on(frame);
    }
    while !pending.is_empty() {
        play.step(Joypad::default());
        if let Some(look) = look.as_mut() {
            look.after_frame(&play.machine);
        }
        shots(play, look, &mut pending);
    }
    if let Some(look) = look.as_ref() {
        look.finish();
    }
    assert_eq!(turned.len(), cards.len(), "every card played: {turned:?}");
    play.finish();
    assert_eq!(play.fighter(fighter).unit, own, "himself on the map");
    turned
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn trunks_card_turn_ends_with_a_member_down() {
    let rom = rom();
    let mut play = Play::start(&rom, pack("    battle.with 9 7, 134, won\n", &[]));
    let turned = cards_with_members_down(&mut play, TRUNKS, &[(75, 7)], &[VEGETA], false);
    assert_eq!(turned[0].unit, SUPER_TRUNKS);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn trunks_ultra_card_turn_ends_with_two_members_down() {
    let rom = rom();
    let body = "    flagx.set 221\n    battle.with 9 7 3, 134, won\n";
    let mut play = Play::start(&rom, pack(body, &[]));
    let turned =
        cards_with_members_down(&mut play, TRUNKS, &[(75, 7), (111, 7)], &[VEGETA, KRILLIN], false);
    assert_eq!(turned.iter().map(|f| f.unit).collect::<Vec<_>>(), [SUPER_TRUNKS, ULTRA_TRUNKS]);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn trunks_card_turn_ends_when_a_member_falls_in_the_same_round() {
    let rom = rom();
    let mut play = Play::start(&rom, pack("    battle.with 9 7, 134, won\n", &[]));
    let turned = cards_with_members_down(&mut play, TRUNKS, &[(75, 7)], &[VEGETA], true);
    assert_eq!(turned[0].unit, SUPER_TRUNKS);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn vegeta_super_saiyan_card_turn_ends_with_a_member_down() {
    let rom = rom();
    let mut play = Play::start(&rom, pack("    battle.with 7 3, 134, won\n", &[]));
    let turned = cards_with_members_down(&mut play, VEGETA, &[(75, 5)], &[KRILLIN], false);
    assert_eq!(turned[0].unit, SUPER_SAIYAN_VEGETA);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn super_vegeta_card_turn_ends_with_a_member_down() {
    let rom = rom();
    let body = "    flagx.set 220\n    battle.with 7 3, 134, won\n";
    let mut play = Play::start(&rom, pack(body, &[]));
    let turned = cards_with_members_down(&mut play, VEGETA, &[(110, 5)], &[KRILLIN], false);
    assert_eq!(turned[0].unit, SUPER_VEGETA);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn goku_card_turn_ends_with_a_member_down() {
    let rom = rom();
    let place = goku_card_place(&rom);
    let mut play = Play::start(&rom, pack("    battle.with 0 3, 134, won\n", &[]));
    let turned = cards_with_members_down(&mut play, GOKU, &[(75, place)], &[KRILLIN], false);
    assert_eq!(turned[0].unit, SUPER_SAIYAN_GOKU);
}

/// The story pack with the start scene of "The Androids" (scene 88, on the plaza) replaced by `body`.
fn androids_pack(body: &str) -> Pack {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
    let mut pack = Pack::open(&dir).expect("the pack opens");
    let script = format!("scene intro:\n{body}    end\nwon:\n    flagx.set {WON}\n    end\n");
    let file = "scenes/088-city-wait.scene";
    assert!(pack.files.insert(file.to_owned(), script.into_bytes()).is_some());
    pack
}

/// A released chapter: in "The Androids" Goku and Krillin against Android 19 (the chapter's group 123), Krillin down when
/// Goku takes his card.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn androids_goku_card_turn_ends_with_a_member_down() {
    let rom = rom();
    let place = goku_card_place(&rom);
    let mut play =
        Play::start_in(&rom, androids_pack("    battle.with 0 3, 123, won\n"), "androids");
    let turned = cards_with_members_down(&mut play, GOKU, &[(75, place)], &[KRILLIN], false);
    assert_eq!(turned[0].unit, SUPER_SAIYAN_GOKU);
}

/// Trunks' Super Saiyan card with Vegeta down, in pictures (`SSD_CLASSIC`, `SSD_FRAMES`): the turn and after it.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn trunks_card_with_a_member_down_in_pictures() {
    let rom = rom();
    let body = "    battle.with 9 7, 134, won\n";
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
    let built = build(&rom, &[pack(body, &[])], Some("cell")).unwrap();
    let mut look = look::Look::from_env("trunks-card-down", &rom, &built, &dir);
    let mut play = Play::start(&rom, pack(body, &[]));
    play.machine.set_line_log(look.is_some());
    let turned =
        cards_with_members_down_shown(&mut play, TRUNKS, &[(75, 7)], &[VEGETA], false, &mut look);
    assert_eq!(turned[0].unit, SUPER_TRUNKS);
}

/// Every frame of a stretch of a battle, filmed: the Classic picture, the Enhanced one (`look`'s style, at
/// `SSD_KI_SCALE`, 2 when not given), and a line per frame of the battle's state and of the poses the HD art drew, with the
/// art each was drawn from (`poses.txt`).
struct Film {
    dir: PathBuf,
    draw: ssd_hd::world::WideRun,
    tally: ssd_hd::world::WideRun,
    art: std::sync::Arc<ssd_hd::pack::Pack>,
    scale: u32,
    lines: Vec<String>,
}

impl Film {
    fn new(rom: &[u8], image: &ssd_mod::Image, dir: PathBuf) -> Self {
        let pack_dir =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
        let (draw, art) = look::art_run(rom, image, &pack_dir, false);
        let (tally, _) = look::art_run(rom, image, &pack_dir, true);
        let scale = std::env::var("SSD_KI_SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(2);
        // `SSD_KI_KEYS`: the art of the HD pack made for these pose keys (hexadecimal, comma-separated).
        for key in
            std::env::var("SSD_KI_KEYS").unwrap_or_default().split(',').filter(|k| !k.is_empty())
        {
            let key = u64::from_str_radix(key, 16).unwrap();
            for &at in art.art.objects_with(key) {
                let object = &art.art.objects()[at as usize];
                println!("key {key:016x}: {} {}x{}", object.id, object.width, object.height);
            }
        }
        Self { dir, draw, tally, art, scale, lines: Vec::new() }
    }

    /// The frame the machine has just run: noted, and filmed into `sub` when it is one.
    fn frame(&mut self, play: &Play, sub: Option<&str>) {
        use std::fmt::Write as _;
        let wram = play.machine.wram();
        self.draw.skip(wram);
        self.tally.skip(wram);
        let Some(sub) = sub else {
            self.lines.clear();
            return;
        };
        let dir = self.dir.join(sub);
        for part in ["enh", "classic"] {
            std::fs::create_dir_all(dir.join(part)).unwrap();
        }
        let n = play.machine.frame_count();
        let frame = play.machine.frame();
        let rgba: Vec<u8> = frame.pixels.iter().flat_map(|c| [c.r, c.g, c.b, 255]).collect();
        let (width, height) = (frame.size.width, frame.size.height);
        let png = ssd_hd::png::encode_rgba_compressed(
            width,
            height,
            &rgba[..(width * height * 4) as usize],
        );
        std::fs::write(dir.join("classic").join(format!("f{n:07}.png")), png).unwrap();
        let options = ssd_hd::HdOptions { scale: self.scale, look: ssd_hd::Look::Crisp };
        let log = play.machine.frame_log();
        if let Some(shown) = self.draw.redraw_hd(log, options) {
            let p = &shown.picture;
            let png = ssd_hd::png::encode_rgba_compressed(p.width, p.height, &p.rgba);
            std::fs::write(dir.join("enh").join(format!("f{n:07}.png")), png).unwrap();
        }
        let _ = self.tally.redraw_hd(log, options);
        let tally = self.tally.tally();
        let objects = self.art.art.objects();
        let mut line = format!(
            "f{n} phase {} side {} actor {:#x} A {:?} B {:?}",
            play.byte(PHASE),
            play.byte(0x7E_14C2),
            play.word(0x7E_14C3),
            [0x01, 0x12, 0x18].map(|k| play.byte(0x7E_1400 + k)),
            [0x01, 0x12, 0x18].map(|k| play.byte(0x7E_1440 + k)),
        );
        for pose in tally.uses.iter().filter(|p| !p.shadow && p.visible > 0) {
            let name =
                pose.art.and_then(|i| objects.get(i as usize)).map_or("-", |o| o.id.as_str());
            write!(
                line,
                " | {}{} pal {} key {:016x} at {:?} size {:?} vis {} {:?} {} {}",
                if pose.fighter { "F" } else { "e" },
                if pose.field { "field" } else { "" },
                pose.palette,
                pose.key,
                pose.org,
                pose.size,
                pose.visible,
                pose.source,
                name,
                pose.variant.as_deref().unwrap_or(if pose.matched { "" } else { "NO-ART" }),
            )
            .unwrap();
        }
        self.lines.push(line);
        std::fs::write(dir.join("poses.txt"), self.lines.join("\n")).unwrap();
    }
}

/// The KI moves of a fighter's forms, each played on one turn and filmed from the choice to his next choice, into
/// `SSD_KI_MOVES/<case>/<step>-<command>/` (the case `SSD_KI_CASE`: `vegeta`, `vegeta-ssj`, `super-vegeta`, `trunks`,
/// `trunks-ssj`, `ultra`, `goku`, `goku-ssj`; `SSD_KI_ONLY`, a command, plays that move alone). Against the phantom of
/// Frieza, the Room's first trial.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH) and SSD_KI_MOVES"]
fn ki_moves_in_pictures() {
    let Some(out) = std::env::var_os("SSD_KI_MOVES").map(PathBuf::from) else { return };
    let case = std::env::var("SSD_KI_CASE").unwrap_or_else(|_| "vegeta-ssj".to_owned());
    let only: Option<u8> = std::env::var("SSD_KI_ONLY").ok().and_then(|s| s.parse().ok());
    let rom = rom();
    // The fighter, the flags, the cards before the moves (command, the unit whose list holds it) and the unit whose moves
    // are played.
    let (fighter, flags, cards, unit): (u8, &str, Vec<(u8, u8)>, u8) = match case.as_str() {
        "vegeta" => (VEGETA, "", vec![], VEGETA_UNIT),
        "vegeta-ssj" => (VEGETA, "", vec![(75, VEGETA_UNIT)], SUPER_SAIYAN_VEGETA),
        "super-vegeta" => (VEGETA, "    flagx.set 220\n", vec![(110, VEGETA_UNIT)], SUPER_VEGETA),
        "trunks" => (TRUNKS, "", vec![], TRUNKS_UNIT),
        "trunks-ssj" => (TRUNKS, "", vec![(75, TRUNKS_UNIT)], SUPER_TRUNKS),
        "ultra" => (
            TRUNKS,
            "    flagx.set 221\n",
            vec![(75, TRUNKS_UNIT), (111, SUPER_TRUNKS)],
            ULTRA_TRUNKS,
        ),
        "goku" => (GOKU, "", vec![], 0),
        "goku-ssj" => (GOKU, "", vec![(75, 0)], SUPER_SAIYAN_GOKU),
        other => panic!("no case {other}"),
    };
    let body = format!("{flags}    party.set {fighter}\n    battle.with {fighter}, 180, won\n");
    let built = build(&rom, &[pack(&body, &[])], Some("cell")).unwrap();
    // A unit's list in the image (a pack's list, else the original's), its blank slots (`$FF`) left out: the menu shows
    // the commands after the plain blow, the first of them at the cursor's 0.
    let commands = built.commands();
    let list_of = |unit: u8| -> Vec<[u8; 3]> {
        let list = commands
            .lists
            .iter()
            .find(|(id, _)| *id == u16::from(unit))
            .and_then(|(_, bytes)| ssd_mod::tables::command_list_commands(bytes))
            .or_else(|| ssd_mod::tables::original_command_list(&built.bytes, unit.into()))
            .expect("the unit's command list");
        list.into_iter().filter(|c| c[0] != 0xFF).collect()
    };
    let list = list_of(unit);
    println!("unit {unit}: list {list:?}");
    let card_ids = [75, 110, 111];
    // A form's card takes the place of the list's first card, or goes at its end (`docs/mods/forms.md`).
    let cards: Vec<(u8, u8)> = cards
        .iter()
        .map(|&(card, own)| {
            let own = list_of(own);
            let place = own.iter().position(|c| card_ids.contains(&c[0])).unwrap_or(own.len());
            (card, place as u8)
        })
        .collect();
    let moves: Vec<(u8, u8)> = list
        .iter()
        .enumerate()
        .filter(|(_, c)| c[0] != 0 && !card_ids.contains(&c[0]))
        .filter(|(_, c)| only.is_none_or(|o| o == c[0]))
        .map(|(place, c)| (c[0], place as u8))
        .collect();
    let names = ssd_catalogue::Catalogue::from_rom(&rom).unwrap().attacks;
    for (command, place) in cards.iter().chain(&moves) {
        let name = names.iter().find(|a| a.id == *command).map(|a| a.name.text.clone());
        println!("command {command} at place {place}: {}", name.unwrap_or_default());
    }
    let mut film = Film::new(&rom, &built, out.join(&case));
    let mut play = Play::start(&rom, pack(&body, &[]));
    play.machine.set_line_log(true);
    let at = PARTY + 0x20 * play.slot_of(fighter).unwrap();
    let plan: Vec<(u8, u8)> = cards.iter().copied().chain(moves.iter().copied()).collect();
    let (mut step, mut filming) = (0_usize, None::<String>);
    let (mut hit, mut tries) = (true, 0);
    let (mut was_commands, mut macro_at, mut downs) = (false, None::<u32>, 0_u32);
    let hp = play.word(at + 3);
    let most: u32 =
        std::env::var("SSD_KI_FRAMES").ok().and_then(|s| s.parse().ok()).unwrap_or(1500);
    let mut filmed = 0;
    for frame in 0..400_000_u32 {
        for slot in play.enemies() {
            let record = ENEMIES + 0x20 * slot;
            hit |= filming.is_some() && play.word(record + 3) < 3_000;
            play.machine.write_wram(record + 3, &3_000_u16.to_le_bytes()).unwrap();
            // Marked (`docs/re/data/battle.md`, "A paralysed fighter"): the enemy neither moves nor dodges.
            play.machine.write_wram(record + 0x19, &[0x82]).unwrap();
        }
        // He stands and his KI pays for every move, so a form never ends.
        play.machine.write_wram(at + 3, &hp.to_le_bytes()).unwrap();
        let max_ki = play.word(at + 0x0C);
        play.machine.write_wram(at + 5, &max_ki.to_le_bytes()).unwrap();
        // The command window comes up (as in `trunks_cards_in_pictures`): the round's choice.
        let tile = |row: u32| play.word(0x7E_3000 + 2 * (32 * row + 2));
        let commands = matches!(play.machine.wram()[GAME_MODE] & 0x7F, 0x02 | 0x03)
            && play.byte(0x7E_0061) != 0
            && tile(19) == 0x2832
            && tile(23) != 0x2832;
        if commands && !was_commands && macro_at.is_none() {
            filming = None;
            // A move that missed is played again, up to four times.
            if step > cards.len() && !hit && tries < 4 {
                tries += 1;
            } else {
                step += 1;
                tries = 0;
            }
            hit = false;
            if step > plan.len() {
                break;
            }
            // Every card of the hand opens the list of moves (symbol 5).
            for card in 0..5 {
                play.machine.write_wram(0x7E_0145 + 6 * card, &[5]).unwrap();
            }
            downs = u32::from(plan[step - 1].1) - 1;
            macro_at = Some(0);
        }
        was_commands = commands;
        let mut pad = Joypad { a: frame % 32 < 4, ..Joypad::default() };
        if let Some(at) = macro_at {
            // After 60 frames (the hand is dealt): A (attack), A (Pick), A (the cursor on the hand), A (the first card),
            // a Down for each move above the one played, A (the move), A (the target), 40 frames apart.
            let k = at.saturating_sub(60);
            let taps = 6 + downs;
            let tap = at >= 60 && k % 40 < 4 && k / 40 < taps;
            let down = (4..4 + downs).contains(&(k / 40));
            pad = Joypad { a: tap && !down, down: tap && down, ..Joypad::default() };
            let end = 60 + 40 * taps;
            if at == end {
                let (command, _) = plan[step - 1];
                filming =
                    (step > cards.len()).then(|| format!("{:02}-{command}", step - cards.len()));
                if let Some(sub) = &filming {
                    let _ = std::fs::remove_dir_all(out.join(&case).join(sub));
                }
                println!("frame {frame}: step {step}, command {command}, try {tries}");
            }
            macro_at = (at < end).then_some(at + 1);
        }
        play.step(pad);
        film.frame(&play, filming.as_deref());
        // A stretch is filmed for at most `SSD_KI_FRAMES` frames (1500): the move and what it leads to.
        filmed = if filming.is_some() { filmed + 1 } else { 0 };
        if filmed >= most {
            filming = None;
        }
        play.going_on(frame);
    }
    assert!(step > plan.len(), "every move played: step {step} of {}", plan.len());
}
