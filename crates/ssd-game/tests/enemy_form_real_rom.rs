//! An enemy's next form (`[[unit]]` `next_form`, `docs/mods/tables.md`) against the real game, played: a test chapter's
//! scene starts a story battle against a pack unit with a next form, and the party fights it with A pressed now and then,
//! as a player on Auto would. The change is the game's own record builder and EXP award, called from the hit step and the
//! attack's end; the test reads what the game shows and pays.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test enemy_form_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    Ctx, DEFAULT_WRAM_SEED, HookAction, HookEntry, HookMode, HookTable, Joypad, Machine,
    MemorySaveStore, NullAudio, ReturnKind,
};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicU8, Ordering};

const GAME_MODE: usize = 0x24;
const BATTLE: u8 = 0x02;
const GAME_OVER: u8 = 0x0D;
const SCENE_STATE: u32 = 0x7E_1648;
const SCENE_ID: u32 = 0x7E_01D8;
const FLAGS: u32 = 0x7E_0170;
const PARTY: u32 = 0x7E_0B00;
const ENEMY: u32 = 0x7E_0E00;
const MESSAGE_TABLE: u32 = 0x7E_0733;
const MESSAGE_STRING: u32 = 0x7E_0723;
/// Where the battle's window is given a string made by the mods (the wrap's scratch).
const SCRATCH: u32 = 0x7F_F700;
/// The rounds a story battle has gone through (`story_battle`'s state).
const ROUNDS: u32 = 0x7F_F987;
/// The won and the lost label of the scenes.
const WON_FLAG: u8 = 40;
const LOST_FLAG: u8 = 41;
const TO_THE_MAP: u32 = 600;

/// The units: (id, name, level, HP, EXP, sprite, the keys of its next form).
const UNITS: [(u8, &str, u8, u16, u32, u8, &str); 14] = [
    (105, "Brute", 20, 600, 100, 4, "next_form = 106\nform_at = 50\nform_line = 400\n"),
    (106, "Beast", 20, 800, 200, 53, ""),
    (107, "Larva", 20, 400, 10, 4, "next_form = 108\nform_at = 50\n"),
    (108, "Pupa", 20, 400, 20, 30, "next_form = 109\nform_at = 50\n"),
    (109, "Imago", 20, 300, 40, 53, ""),
    (110, "Giant", 25, 1500, 300, 30, "next_form = 111\nform_at = 50\n"),
    (111, "Small", 15, 300, 5, 4, ""),
    (112, "Shifter", 20, 3000, 10, 4, "next_form = 113\nform_at = 90\n"),
    (113, "Shifted", 20, 1000, 10, 53, ""),
    (114, "Fragile", 20, 120, 10, 4, "next_form = 113\nform_at = 50\n"),
    (115, "Tough", 20, 3000, 10, 4, "next_form = 118\nform_at = 90\n"),
    (116, "Leaper", 20, 600, 10, 4, "next_form = 106\nform_skippable = true\n"),
    (117, "Called", 20, 3000, 10, 4, ""),
    (118, "Wall", 20, 30000, 10, 53, ""),
];

/// The scenes: (id, the group's unit, the objective before the battle).
const SCENES: [(u8, u8, &str); 7] = [
    (82, 105, ""),
    (83, 107, ""),
    (84, 110, ""),
    (85, 112, "    battle.until 50\n"),
    (86, 114, "    battle.until 60\n"),
    (87, 115, "    battle.hold 3\n"),
    (88, 117, ""),
];

/// The group of one unit: past the original's scripted story fights (110 and 111 among them).
fn group_of(unit: u8) -> u8 {
    unit + 15
}

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// The files of the test pack: a chapter on map 5 with Goku, Gohan and Piccolo, the units and a group of one of each, a
/// scene for each story battle, and the line of Brute's change.
fn files(rom: &[u8]) -> Vec<(String, String)> {
    let mut manifest = format!(
        "[pack]\nid = \"test.forms\"\nname = \"Forms\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
         [[tables]]\nfile = \"tables.toml\"\n\n[[chapters]]\nfile = \"chapters.toml\"\n\n\
         [[messages]]\nfile = \"messages.toml\"\n\n",
        ssd_rom::crc32(rom)
    );
    let mut tables = String::new();
    for (id, name, level, hp, exp, sprite, form) in UNITS {
        write!(
            tables,
            "[[unit]]\nid = {id}\nname = \"{name}\"\nclass = 1\nlevel = {level}\nhp = {hp}\nbp = 2000\nki = 50\n\
             defence = 30\ntie = 7\nexp = {exp}\nsprite_like = {sprite}\n{form}\n\
             [[unit.command]]\nid = 0\nattr = 16\nfactor = 1\n\n[[group]]\nid = {group}\nunits = [{id}]\n\n",
            group = group_of(id)
        )
        .unwrap();
    }
    let mut files = Vec::new();
    for (scene, unit, objective) in SCENES {
        write!(manifest, "[[scene]]\nid = {scene}\nfile = \"{scene}.scene\"\n").unwrap();
        let group = group_of(unit);
        let script = format!(
            "scene fight:\n{objective}    battle.lose {group}, $00, won, lost\nwon:\n    setflag {WON_FLAG}\n    end\n\
             lost:\n    setflag {LOST_FLAG}\n    end\n"
        );
        files.push((format!("{scene}.scene"), script));
    }
    let chapters = "[[chapter]]\nid = \"forms\"\nname = \"Forms\"\nmap = 5\nleader = [1024, 768]\n\
                    follower = [896, 648]\nparty = [{ character = 0, level = 22 }, \
                    { character = 1, level = 20 }, { character = 2, level = 21 }]\n";
    let messages = "[[message]]\nid = 400\nwindow = \"dialogue\"\npages = [[\"\\\"Not yet! You have\", \"seen nothing!\\\"\"]]\n";
    files.extend([
        ("pack.toml".to_owned(), manifest),
        ("tables.toml".to_owned(), tables),
        ("chapters.toml".to_owned(), chapters.to_owned()),
        ("messages.toml".to_owned(), messages.to_owned()),
    ]);
    files
}

/// What a fight showed: the units slot 0 held, in order, with the HP and the maximum each had on its first frame; the texts
/// of the battle's window; the label taken; the EXP the party's first member gained; the rounds of the story battle.
#[derive(Debug, Default)]
struct Fight {
    units: Vec<(u8, u16, u16)>,
    texts: Vec<String>,
    won: bool,
    exp: u32,
    rounds: u8,
    last: (u8, u16, u16),
}

struct Run {
    machine: Machine,
    image: Vec<u8>,
}

impl Run {
    fn start(table: impl FnOnce(&mut HookTable)) -> Self {
        let rom = rom();
        let dir = std::env::temp_dir().join(format!(
            "ssd-forms-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in files(&rom) {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let pack = ssd_mod::Pack::open(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let packs = [pack.unwrap()];
        let options =
            ssd_mod::CheckOptions { chapter: Some("forms".to_owned()), ..Default::default() };
        ssd_mod::check_set(&rom, &packs, options).expect("accepted");
        let image = ssd_mod::build(&rom, &packs, Some("forms")).unwrap().bytes;
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let game = Game::from_rom(&rom).unwrap().with_image(&image);
        let save = ssd_mod::chapter::synthesize(&game, &chapters[0], &Source::Fresh).unwrap().save;
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), save.as_bytes().to_vec());
        let mut machine = Machine::with_image(
            image.clone(),
            ssd_rom::crc32(&rom),
            Box::new(saves),
            DEFAULT_WRAM_SEED,
        )
        .unwrap();
        let mut hooks = HookTable::new();
        ssd_game::mods::install(&mut hooks);
        table(&mut hooks);
        machine.set_hook_table(Some(hooks));
        for _ in 0..TO_THE_MAP {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        assert_eq!(machine.wram()[GAME_MODE], 0, "the chapter's map");
        Self { machine, image }
    }

    fn byte(&self, address: u32) -> u8 {
        self.machine.wram()[(address - 0x7E_0000) as usize]
    }

    fn word(&self, address: u32) -> u16 {
        u16::from_le_bytes([self.byte(address), self.byte(address + 1)])
    }

    fn flag(&self, flag: u8) -> bool {
        self.byte(FLAGS + u32::from(flag / 8)) & (1 << (flag % 8)) != 0
    }

    fn exp(&self) -> u32 {
        u32::from_le_bytes([
            self.byte(PARTY + 0x0F),
            self.byte(PARTY + 0x10),
            self.byte(PARTY + 0x11),
            0,
        ])
    }

    /// Slot 0's unit, HP and maximum HP.
    fn enemy(&self) -> (u8, u16, u16) {
        (self.byte(ENEMY + 1), self.word(ENEMY + 3), self.word(ENEMY + 0x0A))
    }

    /// Runs scene `id` (as the game's own triggers start one) until one of its labels is taken, A pressed now and then.
    fn fight(&mut self, id: u8) -> Fight {
        // The scene before is over: two seconds on the map, A pressed through its last pages.
        let mut on_the_map = 0;
        for frame in 0..6000_u32 {
            if on_the_map == 120 {
                break;
            }
            on_the_map = if self.machine.wram()[GAME_MODE] == 0 { on_the_map + 1 } else { 0 };
            let a = frame % 32 < 4;
            self.machine.run_frame(Joypad { a, ..Joypad::default() }, &mut NullAudio).unwrap();
        }
        assert_eq!(on_the_map, 120, "back on the map");
        // The enemy of the battle before is no longer read as standing.
        self.machine.write_wram(ENEMY, &[0]).unwrap();
        self.machine.write_wram(SCENE_ID, &[id]).unwrap();
        self.machine.write_wram(SCENE_STATE, &[0x80]).unwrap();
        // The labels of the fight before.
        for flag in [WON_FLAG, LOST_FLAG] {
            let at = FLAGS + u32::from(flag / 8);
            let byte = self.byte(at) & !(1 << (flag % 8));
            self.machine.write_wram(at, &[byte]).unwrap();
        }
        let exp = self.exp();
        let mut fight = Fight::default();
        let mut in_battle = false;
        for frame in 0..60_000_u32 {
            if self.flag(WON_FLAG) || self.flag(LOST_FLAG) {
                fight.won = self.flag(WON_FLAG);
                fight.exp = self.exp() - exp;
                return fight;
            }
            assert_ne!(self.machine.wram()[GAME_MODE], GAME_OVER, "no Game Over");
            in_battle |= self.machine.wram()[GAME_MODE] & 0x7F == BATTLE;
            if in_battle && self.byte(ENEMY) & 0x40 != 0 {
                let enemy = self.enemy();
                if fight.units.last().is_none_or(|&(unit, ..)| unit != enemy.0) {
                    fight.units.push(enemy);
                }
                fight.last = enemy;
                fight.rounds = self.byte(ROUNDS);
            }
            if let Some(text) = self.text()
                && fight.texts.last() != Some(&text)
            {
                fight.texts.push(text);
            }
            let a = frame % 32 < 4;
            self.machine.run_frame(Joypad { a, ..Joypad::default() }, &mut NullAudio).unwrap();
        }
        panic!("the fight of scene {id} did not end: {fight:?}");
    }

    /// The page of the battle's window, the strings the mods make among them.
    fn text(&self) -> Option<String> {
        let wram = self.machine.wram();
        if self.byte(MESSAGE_TABLE) != 1 {
            return None;
        }
        let made = matches!(self.word(MESSAGE_STRING), 1 | 84);
        let scratch = (SCRATCH - 0x7E_0000) as usize;
        if made {
            let string = &wram[scratch..scratch + 128];
            let text = ssd_catalogue::engine::own_page_text(&self.image, wram, string, false);
            if !text.is_empty() {
                return Some(text);
            }
        }
        ssd_catalogue::engine::page_text(&self.image, wram, None).filter(|text| !text.is_empty())
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn an_enemy_changes_form_at_its_floor_and_the_fight_goes_on_to_its_end() {
    let mut run = Run::start(|_| {});
    let fight = run.fight(82);
    eprintln!("{fight:?}");
    assert!(fight.won, "the won label");
    let [(first, _, _), (second, hp, maximum)] = fight.units[..] else { panic!("{fight:?}") };
    assert_eq!((first, second), (105, 106));
    assert_eq!((hp, maximum), (800, 800), "Beast at its full HP");
    // The change is shown: the line of the pack, then the original's message of a change (the reader of the test leaves
    // the names out; they are the game's own, from the slot's unit).
    let at = |needle: &str| fight.texts.iter().position(|text| text.contains(needle));
    let line = at("Not yet! You have seen nothing!")
        .unwrap_or_else(|| panic!("the line: {:?}", fight.texts));
    let shown = at("is transforming").expect("the transformation");
    assert_eq!(shown, line + 1, "{:?}", fight.texts);
    // The EXP of both forms is paid at the end.
    assert_eq!(fight.exp, 300, "Brute's 100 and Beast's 200");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_chain_of_three_forms_and_a_fall_back_to_a_weaker_unit() {
    let mut run = Run::start(|_| {});
    let chain = run.fight(83);
    assert!(chain.won);
    let units: Vec<u8> = chain.units.iter().map(|&(unit, ..)| unit).collect();
    assert_eq!(units, [107, 108, 109], "{chain:?}");
    assert_eq!((chain.units[1].1, chain.units[2].1), (400, 300), "each at its full HP");
    assert_eq!(chain.exp, 70, "the three forms pay");
    let back = run.fight(84);
    assert!(back.won);
    assert_eq!(back.units.iter().map(|&(unit, ..)| unit).collect::<Vec<_>>(), [110, 111]);
    assert_eq!(back.units[1].1, 300, "the weaker form's full HP, under what the Giant had left");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn until_counts_the_form_that_stands_and_is_tested_before_the_change() {
    let mut run = Run::start(|_| {});
    // The objective is reached by the second form: Shifted at half its HP or under.
    let across = run.fight(85);
    assert!(across.won, "{across:?}");
    let (unit, hp, maximum) = across.last;
    assert_eq!((unit, maximum), (113, 1000), "{across:?}");
    assert!(hp > 0 && hp <= 500, "{across:?}");
    // A hit that reaches both the objective and the floor ends the fight with the first form.
    let before = run.fight(86);
    assert!(before.won, "{before:?}");
    assert_eq!(before.last.0, 114, "{before:?}");
    assert_eq!(before.units.len(), 1);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn hold_counts_the_rounds_through_a_change() {
    let mut run = Run::start(|_| {});
    let held = run.fight(87);
    assert!(!held.won, "{held:?}");
    assert_eq!(held.units.iter().map(|&(unit, ..)| unit).collect::<Vec<_>>(), [115, 118]);
    assert_eq!(held.rounds, 3, "{held:?}");
}

/// `$7F:FB5E`: the mark of the charged moves, the kind of the turn, and the first two entries (`mods::moves`).
const CHARGES: u32 = 0x7F_FB5E;
const CHARGE_ENTRIES: u32 = 0x7F_FBE6;

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_change_of_form_leaves_the_others_their_charged_moves() {
    let mut run = Run::start(|_| {});
    run.machine.write_wram(ENEMY, &[0]).unwrap();
    run.machine.write_wram(SCENE_ID, &[82]).unwrap();
    run.machine.write_wram(SCENE_STATE, &[0x80]).unwrap();
    for frame in 0..60_000_u32 {
        let standing = run.byte(ENEMY) & 0x40 != 0;
        if standing && run.enemy().0 == 106 {
            assert_eq!(run.byte(CHARGES), b'C', "the charges are still there");
            assert_eq!(run.word(CHARGE_ENTRIES), 0x0102, "Piccolo's");
            assert_eq!(run.word(CHARGE_ENTRIES + 2), 0, "the new form has not begun one");
            return;
        }
        if standing && run.enemy().0 == 105 {
            // Piccolo (character 2) and the enemy of slot 0 have a charged move ready (command 1) all the while.
            run.machine.write_wram(CHARGES, b"C\0").unwrap();
            run.machine.write_wram(CHARGE_ENTRIES, &[2, 1, 0x80, 1]).unwrap();
        }
        let a = frame % 32 < 4;
        run.machine.run_frame(Joypad { a, ..Joypad::default() }, &mut NullAudio).unwrap();
    }
    panic!("the enemy did not change");
}

/// The enemy slot and unit of the change the test's hook makes once, at the end of the first round.
static CALLED: AtomicU8 = AtomicU8::new(0);
/// `05:9768`: the routine a round's end calls.
const ROUND_END: u32 = 0x05_9768;

fn round_end(ctx: &mut Ctx<'_>) {
    if CALLED.swap(1, Ordering::SeqCst) == 0 {
        assert!(ssd_game::mods::enemy_form(ctx, 0, 106), "the change");
    }
    ctx.resume_at(ROUND_END);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_routine_that_runs_while_the_battle_waits_changes_an_enemy() {
    let mut run = Run::start(|table| {
        table.insert(HookEntry {
            name: "test_battle_form".to_owned(),
            key: ROUND_END,
            mode: HookMode::Patch,
            action: HookAction::Routine { func: round_end, ret: ReturnKind::Rtl },
            entry_m8: None,
            entry_x8: None,
            flags_mask: 0,
            verify_sample: 1,
            cycles: Some(0),
            bound: None,
            budget_frames: None,
        });
    });
    let fight = run.fight(88);
    assert_eq!(CALLED.load(Ordering::SeqCst), 1);
    assert!(fight.won, "{fight:?}");
    let [(first, ..), (second, hp, maximum)] = fight.units[..] else { panic!("{fight:?}") };
    assert_eq!((first, second, hp, maximum), (117, 106, 800, 800));
    assert_eq!(fight.exp, 210, "Called's 10 and Beast's 200");
}
