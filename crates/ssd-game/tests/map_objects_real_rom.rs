//! The objects of a pack map shown by extended flags (`shown_if`, `hidden_if`) against the real game: a chapter whose
//! start sets a flag is loaded with the menu driver, which puts the save's flags back as the app does, and the map must
//! already show its objects by them. A scene then changes the flag and loads the map again.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test map_objects_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_game::menu::driver::Driver;
use ssd_menus::Labels;
use ssd_menus::mods_state::ModsSidecar;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};

const MAP_ID: usize = 0x01A0;
/// The object slots: sixteen of seven bytes. A slot is in use when bit 7 of its first byte is set; its second byte is
/// the object record plus `$30`.
const SLOTS: usize = 0x1180;
const SCENE_ID: u32 = 0x7E_01D8;
const SCENE_STATE: u32 = 0x7E_1648;
/// No input: the chapter's session goes past the title into its save.
const TO_THE_MAP: u32 = 1200;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// A 2 x 2 pack map with three objects: record 11 hidden by flag 3, record 5 shown by it, record 9 always there.
fn pack_map() -> String {
    let object = |record: u8, x: u16, flag: &str| {
        format!(
            r#"{{ "x": {x}, "y": 248, "properties": [ {flag}
      {{ "name": "object", "type": "int", "value": {record} }}, {{ "name": "message", "type": "int", "value": 0 }} ] }}"#
        )
    };
    let objects = [
        object(11, 304, r#"{ "name": "hidden_if", "type": "int", "value": 3 },"#),
        object(5, 336, r#"{ "name": "shown_if", "type": "int", "value": 3 },"#),
        object(9, 368, ""),
    ]
    .join(", ");
    r#"{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 2, "tilewidth": 256, "tileheight": 256,
  "properties": [ { "name": "music_like", "type": "int", "value": 5 },
    { "name": "palette_like", "type": "int", "value": 5 } ],
  "tilesets": [ { "firstgid": 1, "name": "blocks", "tilecount": 120 } ],
  "layers": [ { "type": "tilelayer", "name": "blocks", "width": 2, "height": 2, "data": [2, 2, 2, 2] },
    { "type": "objectgroup", "name": "objects", "objects": [OBJECTS] },
    { "type": "objectgroup", "name": "zones", "objects": [] },
    { "type": "objectgroup", "name": "start", "objects": [ { "name": "start", "x": 256, "y": 248 } ] } ] }"#
        .replace("OBJECTS", &objects)
}

/// A run of the test chapter as the app drives it: the menu driver reads work RAM and its writes go in.
struct Run {
    machine: Machine,
    driver: Driver,
}

impl Run {
    fn start() -> Self {
        let rom = rom();
        let manifest = format!(
            "[pack]\nid = \"test.objects\"\nname = \"Objects\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
             [[map]]\nid = 64\nfile = \"map.tmj\"\n\n[[chapters]]\nfile = \"chapters.toml\"\n\n\
             [[scene]]\nid = 82\nfile = \"clear.scene\"\n",
            ssd_rom::crc32(&rom)
        );
        let chapter = "[[chapter]]\nid = \"objects\"\nname = \"Objects\"\nmap = 64\nleader = [256, 248]\n\
                       follower = [128, 128]\nparty = [{ character = 0 }]\nflagx = [3]\n";
        let scene = "scene clear:\n    flagx.clear 3\n    zero $01a1\n    gomap $80, 64, 128, 128\n    end\n";
        let dir = std::env::temp_dir().join(format!("ssd-objects-pack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pack.toml"), manifest).unwrap();
        std::fs::write(dir.join("map.tmj"), pack_map()).unwrap();
        std::fs::write(dir.join("chapters.toml"), chapter).unwrap();
        std::fs::write(dir.join("clear.scene"), scene).unwrap();
        let pack = ssd_mod::Pack::open(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let packs = [pack.unwrap()];
        let options =
            ssd_mod::CheckOptions { chapter: Some("objects".to_owned()), ..Default::default() };
        ssd_mod::check_set(&rom, &packs, options).expect("accepted");
        let image = ssd_mod::build(&rom, &packs, Some("objects")).unwrap().bytes;
        let chapter = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap().remove(0);
        let game = Game::from_rom(&rom).unwrap().with_image(&image);
        let synthesized = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap();
        let sidecar = synthesized.sidecar().expect("the chapter sets a flag");
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), synthesized.save.as_bytes().to_vec());
        let mut machine =
            Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
                .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        machine.set_hook_table(Some(table));
        let driver =
            Driver::new(Labels::default()).with_mods(ModsSidecar::from_bytes(&sidecar).unwrap());
        Self { machine, driver }
    }

    fn wait(&mut self, frames: u32) {
        for _ in 0..frames {
            let sram = self.machine.sram().map(<[u8]>::to_vec);
            let frame = self.driver.frame(self.machine.wram(), sram.as_deref(), Joypad::default());
            for event in &frame.events {
                if let HostEvent::Wram { address, bytes } = event {
                    self.machine.write_wram(*address, bytes).unwrap();
                }
            }
            self.machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
    }

    /// The object record in each of the first three slots, `None` for a slot not in use.
    fn shown(&self) -> [Option<u8>; 3] {
        std::array::from_fn(|index| {
            let slot = &self.machine.wram()[SLOTS + 7 * index..SLOTS + 7 * (index + 1)];
            (slot[0] & 0x80 != 0).then(|| slot[1] - 0x30)
        })
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_pack_map_shows_its_objects_by_the_saves_flags_and_by_a_scenes_after_a_reload() {
    let mut run = Run::start();
    run.wait(TO_THE_MAP);
    assert_eq!(run.machine.wram()[MAP_ID], 64);
    assert_eq!(run.shown(), [None, Some(5), Some(9)], "flag 3 is set in the chapter's start");
    run.machine.write_wram(SCENE_ID, &[82]).unwrap();
    run.machine.write_wram(SCENE_STATE, &[0x80]).unwrap();
    run.wait(600);
    assert_eq!(run.machine.wram()[MAP_ID], 64);
    assert_eq!(
        run.shown(),
        [Some(11), None, Some(9)],
        "the scene cleared flag 3 and loaded the map"
    );
}
