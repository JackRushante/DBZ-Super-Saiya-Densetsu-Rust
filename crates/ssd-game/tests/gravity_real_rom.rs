//! The gravity capsule of a pack (`docs/mods/gravity.md`) against the real game: a pack map with a machine, a scene with the
//! `gravity` command, and two gravities. The leader talks to the machine, the selector shows the numbers in the original's
//! window and moves with the pad, the chosen trial's enemies are made for the party's level plus the row's offset with the
//! row's HP, a won trial pays the EXP of its row and takes the won label, and a lost one takes the lost label with no Game
//! Over and the party on its feet. A spaceship's selector (the original's handler) never runs with no trial.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test gravity_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_mod::chapter::Source;
use ssd_oracle::{DEFAULT_WRAM_SEED, HookTable, Joypad, Machine, MemorySaveStore, NullAudio};

const MAP_ID: u32 = 0x7E_01A0;
const LEADER_X: u32 = 0x7E_01A2;
const LEADER_Y: u32 = 0x7E_01A4;
const FACING: u32 = 0x7E_0D59;
const GAME_MODE: u32 = 0x7E_0024;
const SCENE_ID: u32 = 0x7E_01D8;
const SCENE_STATE: u32 = 0x7E_1648;
const MESSAGE_STATE: u32 = 0x7E_071B;
const GROUP: u32 = 0x7E_0EA3;
const PARTY: u32 = 0x7E_0B00;
const ENEMIES: u32 = 0x7E_0E00;
const FLAGX: u32 = 0x7F_FD00;
const TILES: u32 = 0x7E_3000 + 0x06DA;
const GAME_OVER: u8 = 0x0D;
/// The scene of the machine, the units of the trial and the groups of the two gravities.
const SCENE: u8 = 82;
const TRAINER: u8 = 105;
const WEAK_GROUP: u8 = 112;
const STRONG_GROUP: u8 = 113;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// A 2 x 2 pack map with the machine (object record 9) at (352, 248) and the start at (256, 248).
const MAP: &str = r#"{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 2, "tilewidth": 256, "tileheight": 256,
  "properties": [ { "name": "music_like", "type": "int", "value": 5 },
    { "name": "palette_like", "type": "int", "value": 5 } ],
  "tilesets": [ { "firstgid": 1, "name": "blocks", "tilecount": 120 } ],
  "layers": [ { "type": "tilelayer", "name": "blocks", "width": 2, "height": 2, "data": [2, 2, 2, 2] },
    { "type": "objectgroup", "name": "objects", "objects": [ { "x": 352, "y": 248, "properties": [
      { "name": "object", "type": "int", "value": 9 }, { "name": "message", "type": "int", "value": 400 } ] } ] },
    { "type": "objectgroup", "name": "zones", "objects": [] },
    { "type": "objectgroup", "name": "start", "objects": [ { "name": "start", "x": 256, "y": 248 } ] } ] }"#;

/// Two gravities: 10x, made for ten levels under the party with next to no HP, and 1000x, fifty levels over it with a
/// thousand times the HP and ten times the EXP.
const TRIGGERS: &str = "[[machine]]\nmap = 64\nobject = 0\nscene = 82\n\n\
    [[gravity]]\nlabel = 10\ngroup = 112\nlevel = -10\nhp = 1\nexp = 200\n\n\
    [[gravity]]\nlabel = 1000\ngroup = 113\nlevel = 50\nhp = 1000\nexp = 1000\n";

const SCENE_TEXT: &str = "scene trial:\n    gravity won, lost\nwon:\n    flagx.set 1\n    end\nlost:\n    flagx.set 2\n    end\n";

fn tables() -> String {
    format!(
        "[[unit]]\nid = {TRAINER}\nname = \"Trainer\"\nclass = 1\nlevel = 20\nhp = 1000\nbp = 100000\nki = 40\n\
         defence = 30\ntie = 7\nexp = 100\nsprite_like = 4\n\
         [[unit.command]]\nid = 0\nattr = 16\nfactor = 4\n\
         [[group]]\nid = {WEAK_GROUP}\nunits = [{TRAINER}]\n\
         [[group]]\nid = {STRONG_GROUP}\nunits = [{TRAINER}]\n"
    )
}

struct Run {
    machine: Machine,
}

impl Run {
    fn start() -> Self {
        let rom = rom();
        let manifest = format!(
            "[pack]\nid = \"test.gravity\"\nname = \"Gravity\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
             [[map]]\nid = 64\nfile = \"map.tmj\"\n\n[[tables]]\nfile = \"tables.toml\"\n\n\
             [[triggers]]\nfile = \"triggers.toml\"\n\n[[messages]]\nfile = \"messages.toml\"\n\n\
             [[chapters]]\nfile = \"chapters.toml\"\n\n[[scene]]\nid = {SCENE}\nfile = \"trial.scene\"\n",
            ssd_rom::crc32(&rom)
        );
        let chapter = "[[chapter]]\nid = \"gravity\"\nname = \"Gravity\"\nmap = 64\nleader = [256, 248]\n\
                       follower = [128, 128]\nparty = [{ character = 0 }]\n";
        let messages =
            "[[message]]\nid = 400\nwindow = \"narration\"\npages = [[\"A machine.\"]]\n";
        let dir = std::env::temp_dir().join(format!("ssd-gravity-pack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in [
            ("pack.toml", manifest),
            ("map.tmj", MAP.to_owned()),
            ("tables.toml", tables()),
            ("triggers.toml", TRIGGERS.to_owned()),
            ("messages.toml", messages.to_owned()),
            ("chapters.toml", chapter.to_owned()),
            ("trial.scene", SCENE_TEXT.to_owned()),
        ] {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let pack = ssd_mod::Pack::open(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let packs = [pack.unwrap()];
        let options =
            ssd_mod::CheckOptions { chapter: Some("gravity".to_owned()), ..Default::default() };
        ssd_mod::check_set(&rom, &packs, options).expect("accepted");
        let image = ssd_mod::build(&rom, &packs, Some("gravity")).unwrap().bytes;
        let chapter = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap().remove(0);
        let game = Game::from_rom(&rom).unwrap().with_image(&image);
        let synthesized = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap();
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), synthesized.save.as_bytes().to_vec());
        let mut machine =
            Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
                .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        machine.set_hook_table(Some(table));
        Self { machine }
    }

    fn step(&mut self, pad: Joypad) {
        self.machine.run_frame(pad, &mut NullAudio).unwrap();
    }

    fn wait(&mut self, frames: u32) {
        for _ in 0..frames {
            self.step(Joypad::default());
        }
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

    fn tiles(&self) -> Vec<u8> {
        (0..4).map(|cell| self.byte(TILES + 2 * cell)).collect()
    }

    /// Presses `pad` for one frame, then lets go for five.
    fn press(&mut self, pad: Joypad) {
        self.step(pad);
        self.wait(5);
    }

    fn flag(&self, flag: u32) -> bool {
        self.byte(FLAGX + flag / 8) & (1 << (flag % 8)) != 0
    }

    /// The first enemy's record that is in use: its level, its HP and its maximum HP.
    fn enemy(&self) -> (u8, u16, u16) {
        let at = (0..5)
            .map(|slot| ENEMIES + 0x20 * slot)
            .find(|&at| self.byte(at) & 0xC0 != 0)
            .expect("an enemy");
        (self.byte(at + 2), self.word(at + 3), self.word(at + 0x0A))
    }

    /// Waits for the battle's enemies to be built (at most 900 frames).
    fn wait_for_enemies(&mut self) {
        for _ in 0..900 {
            if (0..5).any(|slot| self.byte(ENEMIES + 0x20 * slot) & 0xC0 != 0) {
                return;
            }
            self.wait(1);
        }
        panic!("no enemy is built (mode {:#04x})", self.byte(GAME_MODE));
    }

    fn in_battle(&self) -> bool {
        matches!(self.byte(GAME_MODE) & 0x7F, 0x02 | 0x04 | 0x0C)
    }

    /// Talks to the machine: the leader beside it, facing it, A pressed, until the scene starts.
    fn talk(&mut self) {
        for x in (300..=344_u16).step_by(4) {
            self.put(LEADER_X, &x.to_le_bytes());
            self.put(LEADER_Y, &248_u16.to_le_bytes());
            self.put(FACING, &[3]);
            for _ in 0..3 {
                self.press(Joypad { a: true, ..Joypad::default() });
                if self.byte(SCENE_STATE) != 0 && self.byte(SCENE_ID) == SCENE {
                    return;
                }
            }
        }
        panic!("the machine does not start its scene (message {:#04x})", self.byte(MESSAGE_STATE));
    }

    /// Presses A now and then until the fight is over and the field is steady.
    fn fight_and_settle(&mut self) {
        assert!(self.in_battle(), "a battle is on (mode {:#04x})", self.byte(GAME_MODE));
        let mut steady = 0;
        for frame in 0..60_000_u32 {
            let quiet = !self.in_battle() && self.byte(SCENE_STATE) == 0;
            steady = if quiet { steady + 1 } else { 0 };
            if steady >= 120 || self.byte(GAME_MODE) == GAME_OVER {
                return;
            }
            self.step(Joypad { a: frame % 32 < 4 && !quiet, ..Joypad::default() });
        }
        panic!("the fight does not end (mode {:#04x})", self.byte(GAME_MODE));
    }

    fn party_level(&self) -> u8 {
        self.byte(PARTY + 2)
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_machine_offers_the_gravities_and_a_won_trial_pays_its_row_and_a_lost_one_is_no_game_over() {
    // A win: the first row, 10x.
    let mut run = Run::start();
    run.wait(1200);
    assert_eq!(run.byte(MAP_ID), 64);
    run.talk();
    // The selector's message is up, with the original's window, and draws the first number: 10.
    for _ in 0..400 {
        if run.byte(MESSAGE_STATE) & 0x80 != 0 && run.tiles() == [0x01, 0x01, 0x81, 0x80] {
            break;
        }
        run.wait(1);
    }
    // (the string draws the number before its last words and the handler that reads the pad)
    run.wait(90);
    assert_eq!(run.tiles(), [0x01, 0x01, 0x81, 0x80], "the first gravity, 10x, right-aligned");
    // Down: 1000x, four digits; up again: 10x; down and up wrap round the two rows.
    run.press(Joypad { down: true, ..Joypad::default() });
    assert_eq!(run.tiles(), [0x81, 0x80, 0x80, 0x80], "1000x fills the four cells");
    run.press(Joypad { down: true, ..Joypad::default() });
    assert_eq!(run.tiles(), [0x01, 0x01, 0x81, 0x80], "down from the last row wraps to the first");
    run.press(Joypad { up: true, ..Joypad::default() });
    assert_eq!(run.tiles(), [0x81, 0x80, 0x80, 0x80], "up from the first row wraps to the last");
    run.press(Joypad { up: true, ..Joypad::default() });
    // A on 10x.
    let level = run.party_level();
    run.press(Joypad { a: true, ..Joypad::default() });
    for _ in 0..600 {
        if run.in_battle() && run.byte(GROUP) == WEAK_GROUP {
            break;
        }
        run.step(Joypad { a: true, ..Joypad::default() });
        run.wait(3);
    }
    assert!(run.in_battle(), "the trial's battle starts");
    assert_eq!(run.byte(GROUP), WEAK_GROUP);
    run.wait_for_enemies();
    let (enemy_level, hp, maximum) = run.enemy();
    assert_eq!(u16::from(enemy_level), u16::from(level.saturating_sub(10).max(1)));
    assert_eq!(hp, maximum);
    assert!(maximum < 30, "the HP pool is 1 percent of the level's: {maximum}");
    let exp_before = u32::from(run.word(PARTY + 0x0F)) | u32::from(run.byte(PARTY + 0x11)) << 16;
    run.fight_and_settle();
    assert_ne!(run.byte(GAME_MODE), GAME_OVER, "a won trial is no Game Over");
    assert!(run.flag(1) && !run.flag(2), "the won label");
    let exp_after = u32::from(run.word(PARTY + 0x0F)) | u32::from(run.byte(PARTY + 0x11)) << 16;
    assert!(exp_after > exp_before, "the trial paid EXP: {exp_before} -> {exp_after}");

    // A loss: 1000x.
    let mut run = Run::start();
    run.wait(1200);
    run.talk();
    for _ in 0..400 {
        if run.byte(MESSAGE_STATE) & 0x80 != 0 && run.tiles() == [0x01, 0x01, 0x81, 0x80] {
            break;
        }
        run.wait(1);
    }
    run.wait(90);
    run.press(Joypad { down: true, ..Joypad::default() });
    run.press(Joypad { a: true, ..Joypad::default() });
    for _ in 0..600 {
        if run.in_battle() && run.byte(GROUP) == STRONG_GROUP {
            break;
        }
        run.step(Joypad { a: true, ..Joypad::default() });
        run.wait(3);
    }
    assert!(run.in_battle(), "the 1000x trial starts");
    run.wait_for_enemies();
    let (enemy_level, _, maximum) = run.enemy();
    assert!(
        u16::from(enemy_level) > u16::from(run.party_level()) + 20,
        "the strong trial is made for levels over the party's: {enemy_level}"
    );
    assert!(maximum > 1000, "the HP pool grows with the level and the percent: {maximum}");
    run.fight_and_settle();
    assert_ne!(run.byte(GAME_MODE), GAME_OVER, "a lost trial is no Game Over");
    assert!(run.flag(2) && !run.flag(1), "the lost label");
    let hp = run.word(PARTY + 3);
    assert!(hp > 0, "the party is on its feet after a lost trial");
}
