//! The figures a pack uses as townspeople against the real game: object records 16, 17 and 18 on a pack map with
//! `sprites_like = 9` behave as record 11 does (`mods::contact`). Each is drawn, blocks the way, and Talk (A, then A on the
//! menu) shows the message of its record; walking into it starts no scene, and no battle, flag or item comes of it.
//! Record 19 keeps the original's scene on a touch.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test townspeople_real_rom -- --ignored --nocapture`.

use ssd_game::scripts::parse_timeline;
use ssd_oracle::{DEFAULT_WRAM_SEED, HookTable, Machine, MemorySaveStore, NullAudio};

const GAME_MODE: usize = 0x0024;
const STORY_FLAGS: std::ops::Range<usize> = 0x0170..0x0190;
const BAG: std::ops::Range<usize> = 0x0100..0x0170;
const MAP_ID: usize = 0x01A0;
const LEADER_X: usize = 0x01A2;
const ITEMS_AND_ZENI: std::ops::Range<usize> = 0x01B2..0x01B8;
const SCENE_ID: usize = 0x01D8;
const MESSAGE_STATE: usize = 0x071B;
const MESSAGE_NUMBER: usize = 0x072C;
const SLOTS: usize = 0x1180;
const SCENE_STATE: usize = 0x1648;

/// The leader's and the object's x; both stand at y 248.
const LEADER: u16 = 256;
const OBJECT: u16 = 304;
const MESSAGE: u16 = 468;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// A 2 x 2 pack map with `sprites_like = 9` and, if given, one object of `record` to the right of the leader.
fn pack_map(record: Option<u8>) -> String {
    let object = record.map_or_else(String::new, |record| {
        format!(
            r#"{{ "x": {OBJECT}, "y": 248, "properties": [ {{ "name": "object", "type": "int", "value": {record} }},
      {{ "name": "message", "type": "int", "value": {MESSAGE} }} ] }}"#
        )
    });
    r#"{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 2, "tilewidth": 256, "tileheight": 256,
  "properties": [ { "name": "music_like", "type": "int", "value": 5 },
    { "name": "palette_like", "type": "int", "value": 5 }, { "name": "sprites_like", "type": "int", "value": 9 } ],
  "tilesets": [ { "firstgid": 1, "name": "blocks", "tilecount": 120 } ],
  "layers": [ { "type": "tilelayer", "name": "blocks", "width": 2, "height": 2, "data": [2, 2, 2, 2] },
    { "type": "objectgroup", "name": "objects", "objects": [OBJECT] },
    { "type": "objectgroup", "name": "zones", "objects": [] },
    { "type": "objectgroup", "name": "start", "objects": [ { "name": "start", "x": 256, "y": 248 } ] } ] }"#
        .replace("OBJECT", &object)
}

fn run(machine: &mut Machine, timeline: &str) {
    for joypad in parse_timeline(timeline).unwrap() {
        machine.run_frame(joypad, &mut NullAudio).unwrap();
    }
}

/// The game on a chapter that starts on the map, loaded.
fn play(record: Option<u8>) -> Machine {
    let rom = rom();
    let manifest = format!(
        "[pack]\nid = \"test.townspeople\"\nname = \"Townspeople\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
         [[map]]\nid = 64\nfile = \"map.tmj\"\n\n[[chapters]]\nfile = \"chapters.toml\"\n",
        ssd_rom::crc32(&rom)
    );
    let chapter = format!(
        "[[chapter]]\nid = \"town\"\nname = \"Town\"\nmap = 64\nleader = [{LEADER}, 248]\n\
         follower = [128, 128]\nparty = [{{ character = 0 }}]\n"
    );
    let dir = std::env::temp_dir().join(format!(
        "ssd-townspeople-pack-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("pack.toml"), manifest).unwrap();
    std::fs::write(dir.join("map.tmj"), pack_map(record)).unwrap();
    std::fs::write(dir.join("chapters.toml"), chapter).unwrap();
    let pack = ssd_mod::Pack::open(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    let packs = [pack.unwrap()];
    let options = ssd_mod::CheckOptions { chapter: Some("town".to_owned()), ..Default::default() };
    ssd_mod::check_set(&rom, &packs, options).expect("accepted");
    let image = ssd_mod::build(&rom, &packs, Some("town")).unwrap().bytes;
    let chapter = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap().remove(0);
    let game = ssd_catalogue::Game::from_rom(&rom).unwrap().with_image(&image);
    let synthesized =
        ssd_mod::chapter::synthesize(&game, &chapter, &ssd_mod::chapter::Source::Fresh).unwrap();
    let mut saves = MemorySaveStore::default();
    saves.0.insert("sav".to_owned(), synthesized.save.as_bytes().to_vec());
    let mut machine =
        Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
            .unwrap();
    let mut table = HookTable::new();
    ssd_game::mods::install(&mut table);
    machine.set_hook_table(Some(table));
    run(&mut machine, "1200 -\n");
    assert_eq!(machine.wram()[MAP_ID], 64);
    machine
}

fn word(machine: &Machine, at: usize) -> u16 {
    u16::from_le_bytes([machine.wram()[at], machine.wram()[at + 1]])
}

/// What walking into a person and talking to them must not change: the game's mode, the map, the scene, the story flags,
/// the bag and the money.
fn state(machine: &Machine) -> Vec<u8> {
    let wram = machine.wram();
    let mut state = vec![wram[GAME_MODE] & 0x7F, wram[MAP_ID], wram[SCENE_ID], wram[SCENE_STATE]];
    state.extend_from_slice(&wram[STORY_FLAGS]);
    state.extend_from_slice(&wram[BAG]);
    state.extend_from_slice(&wram[ITEMS_AND_ZENI]);
    state
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn records_16_17_and_18_are_people_who_talk_as_record_11_is() {
    let mut empty = play(None);
    let bare = empty.frame().pixels.to_vec();
    let width = empty.frame().size.width as usize;
    run(
        &mut empty,
        "90 right
30 -
",
    );
    assert!(word(&empty, LEADER_X) > OBJECT + 16, "the way is free: {}", word(&empty, LEADER_X));

    for record in [11, 16, 17, 18] {
        let mut machine = play(Some(record));
        // Drawn: the slot is in use, and the picture differs from the empty map's right of the leader, who is in the
        // middle of the screen.
        assert_eq!(machine.wram()[SLOTS] & 0x80, 0x80, "record {record}: slot in use");
        assert_eq!(machine.wram()[SLOTS + 1], record + 0x30);
        let drawn = machine
            .frame()
            .pixels
            .iter()
            .zip(&bare)
            .enumerate()
            .filter(|(at, (a, b))| a != b && at % width > width * 5 / 8)
            .count();
        assert!(drawn > 50, "record {record}: drawn ({drawn} pixels differ)");

        // It blocks the way, and walking into it starts nothing.
        let before = state(&machine);
        run(
            &mut machine,
            "90 right
30 -
",
        );
        let x = word(&machine, LEADER_X);
        assert_eq!(state(&machine), before, "record {record}: nothing on a touch");
        assert!(x > LEADER && x < OBJECT, "record {record}: blocks the way, the leader is at {x}");

        // The first A opens the command menu, the second chooses Talk: the message starts.
        assert_eq!(machine.wram()[MESSAGE_STATE] & 0x80, 0);
        run(
            &mut machine,
            "4 a
56 -
4 a
",
        );
        assert_eq!(machine.wram()[MESSAGE_STATE] & 0x80, 0x80, "record {record}: a message starts");
        assert_eq!(word(&machine, MESSAGE_NUMBER), MESSAGE, "record {record}: its message");
        // The message is read to its end; the field is as before.
        run(
            &mut machine,
            "repeat 40
4 a
26 -
end
60 -
4 b
60 -
",
        );
        assert_eq!(state(&machine), before, "record {record}: no other effect");
        println!(
            "record {record}: drawn ({drawn} pixels), stops the leader at {x}, speaks {MESSAGE}"
        );
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn record_19_on_a_pack_map_still_starts_its_scene_on_a_touch() {
    let mut machine = play(Some(19));
    run(
        &mut machine,
        "90 right
30 -
",
    );
    assert_eq!(machine.wram()[SCENE_ID], 0x17);
}
