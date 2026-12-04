//! Which end of the enemy row is which slot (`docs/re/data/battle.md`, "Which fighter a palette shows"): the original
//! draws the enemies of the slots 3 and 4 (groups of three to five) as BG tiles at the two ends of the row, and nothing in
//! the picture names them. The Enhanced pose variants of a unit tell them apart by the side of the screen, so this test
//! fixes the side: slot 3 is the left end, slot 4 the right one.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test battle_formation_real_rom -- --ignored`.

use ssd_catalogue::Game;
use ssd_mod::chapter::Source;
use ssd_oracle::{DEFAULT_WRAM_SEED, HookTable, Joypad, Machine, MemorySaveStore, NullAudio};
use std::fmt::Write as _;

const ENEMIES: u32 = 0x7E_0E00;
const GAME_MODE: u32 = 0x7E_0024;
const SCENE_ID: u32 = 0x7E_01D8;
const SCENE_STATE: u32 = 0x7E_1648;
/// The scene that fights the group at once, and the group.
const SCENE: u8 = 82;
const GROUP_ID: u8 = 112;
/// Two units with different pictures.
const ONE: u8 = 105;
const OTHER: u8 = 106;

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

/// The picture of a group of three (slots 0, 3 and 4 in that order) on the command screen of the first round.
fn picture(units: [u8; 3]) -> (Vec<[u8; 3]>, usize) {
    let rom = rom();
    let manifest = format!(
        "[pack]\nid = \"test.formation\"\nname = \"Formation\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
         [[map]]\nid = 64\nfile = \"map.tmj\"\n\n[[tables]]\nfile = \"tables.toml\"\n\n\
         [[triggers]]\nfile = \"triggers.toml\"\n\n[[messages]]\nfile = \"messages.toml\"\n\n\
         [[chapters]]\nfile = \"chapters.toml\"\n\n[[scene]]\nid = {SCENE}\nfile = \"fight.scene\"\n",
        ssd_rom::crc32(&rom)
    );
    let mut tables = String::new();
    for (id, like) in [(ONE, 4), (OTHER, 1)] {
        let _ = write!(
            tables,
            "[[unit]]\nid = {id}\nname = \"Dummy\"\nclass = 1\nlevel = 20\nhp = 1000\nbp = 100000\nki = 40\n\
             defence = 30\ntie = 7\nexp = 100\nsprite_like = {like}\n[[unit.command]]\nid = 0\nattr = 16\nfactor = 4\n"
        );
    }
    let _ = write!(
        tables,
        "[[group]]
id = {GROUP_ID}
units = {units:?}
"
    );
    let chapter = "[[chapter]]\nid = \"formation\"\nname = \"Formation\"\nmap = 64\nleader = [256, 248]\n\
                   follower = [128, 128]\nparty = [{ character = 0 }]\n";
    let messages = "[[message]]\nid = 400\nwindow = \"narration\"\npages = [[\"A machine.\"]]\n";
    let triggers = format!(
        "[[machine]]\nmap = 64\nobject = 0\nscene = {SCENE}\n\n[[gravity]]\nlabel = 10\n\
                            group = {GROUP_ID}\nlevel = -10\nhp = 1\nexp = 200\n"
    );
    let dir = std::env::temp_dir().join(format!("ssd-formation-{}-{units:?}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in [
        ("pack.toml", manifest),
        ("map.tmj", MAP.to_owned()),
        ("tables.toml", tables),
        ("triggers.toml", triggers),
        ("messages.toml", messages.to_owned()),
        ("chapters.toml", chapter.to_owned()),
        (
            "fight.scene",
            "scene fight:\n    gravity won, lost\nwon:\n    end\nlost:\n    end\n".to_owned(),
        ),
    ] {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let pack = ssd_mod::Pack::open(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    let packs = [pack.unwrap()];
    let options =
        ssd_mod::CheckOptions { chapter: Some("formation".to_owned()), ..Default::default() };
    ssd_mod::check_set(&rom, &packs, options).expect("accepted");
    let image = ssd_mod::build(&rom, &packs, Some("formation")).unwrap().bytes;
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
    let byte = |machine: &Machine, at: u32| machine.wram()[(at - 0x7E_0000) as usize];
    let step = |machine: &mut Machine, pad: Joypad, frames: u32| {
        for _ in 0..frames {
            machine.run_frame(pad, &mut NullAudio).unwrap();
        }
    };
    let none = Joypad::default();
    let a = Joypad { a: true, ..none };
    step(&mut machine, none, 1200);
    'talk: for x in (300..=344_u16).step_by(4) {
        machine.write_wram(0x7E_01A2, &x.to_le_bytes()).unwrap();
        machine.write_wram(0x7E_01A4, &248_u16.to_le_bytes()).unwrap();
        machine.write_wram(0x7E_0D59, &[3]).unwrap();
        for _ in 0..3 {
            step(&mut machine, a, 1);
            step(&mut machine, none, 5);
            if byte(&machine, SCENE_STATE) != 0 && byte(&machine, SCENE_ID) == SCENE {
                break 'talk;
            }
        }
    }
    // A picks the first gravity; A goes on through the opening to the first command screen.
    let built =
        |machine: &Machine| (0..5).any(|slot| byte(machine, ENEMIES + 0x20 * slot) & 0x40 != 0);
    for _ in 0..600 {
        if built(&machine) {
            break;
        }
        step(&mut machine, a, 1);
        step(&mut machine, none, 15);
    }
    assert!(built(&machine), "the battle starts");
    step(&mut machine, none, 240);
    step(&mut machine, a, 4);
    step(&mut machine, none, 240);
    assert_eq!(byte(&machine, GAME_MODE) & 0x7F, 2, "the formation view");
    let frame = machine.frame();
    let width = frame.size.width as usize;
    (
        frame.pixels[..width * frame.size.height as usize]
            .iter()
            .map(|c| [c.r, c.g, c.b])
            .collect(),
        width,
    )
}

/// How many pixels of the columns `x` differ between two pictures, on the lines of the enemies.
fn differing(
    one: &(Vec<[u8; 3]>, usize),
    other: &(Vec<[u8; 3]>, usize),
    x: std::ops::Range<usize>,
) -> usize {
    let width = one.1;
    (70..150)
        .flat_map(|y| x.clone().map(move |x| y * width + x))
        .filter(|&at| one.0[at] != other.0[at])
        .count()
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_third_slot_is_the_left_end_of_the_row_and_the_fourth_the_right_one() {
    let plain = picture([ONE, ONE, ONE]);
    let (left, right) = (0..plain.1 / 3, plain.1 * 2 / 3..plain.1);
    let third = picture([ONE, OTHER, ONE]);
    assert!(differing(&plain, &third, left.clone()) > 200, "slot 3 changes the left end");
    assert_eq!(differing(&plain, &third, right.clone()), 0, "and not the right one");
    let fourth = picture([ONE, ONE, OTHER]);
    assert!(differing(&plain, &fourth, right) > 200, "slot 4 changes the right end");
    assert_eq!(differing(&plain, &fourth, left), 0, "and not the left one");
}
