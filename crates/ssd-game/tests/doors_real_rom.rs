//! The doors of a pack (`docs/mods/triggers.md`, "Doors") against the real game: an outdoor map with a way in and a locked
//! door, an interior map with a way out. The party enters, comes out at the exact place and facing it left from, a saved state
//! taken inside the house brings the way out back after a reload, and a locked door shows its message.
//!
//! The leader is put on a door by writing its position, as the trigger tests do: the doors read the position, not the keys.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test doors_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_game::menu::driver::Driver;
use ssd_game::mods::state;
use ssd_menus::Labels;
use ssd_menus::mods_state::ModsSidecar;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};

const MAP_ID: usize = 0x01A0;
const LEADER_X: usize = 0x01A2;
const LEADER_Y: usize = 0x01A4;
const FACING: usize = 0x0D59;
const SCENE_STATE: usize = 0x1648;
const MESSAGE_STATE: usize = 0x071B;
const MESSAGE_NUMBER: usize = 0x072C;
/// No input: the chapter's session goes past the title into its save.
const TO_THE_MAP: u32 = 1200;
/// The frames a change of map takes with its fade, with room to spare.
const CHANGE: u32 = 400;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// A 2 x 2 pack map with no object and no zone, the party starting at (256, 248).
fn pack_map() -> String {
    r#"{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 2, "tilewidth": 256, "tileheight": 256,
  "properties": [ { "name": "music_like", "type": "int", "value": 5 },
    { "name": "palette_like", "type": "int", "value": 5 } ],
  "tilesets": [ { "firstgid": 1, "name": "blocks", "tilecount": 120 } ],
  "layers": [ { "type": "tilelayer", "name": "blocks", "width": 2, "height": 2, "data": [2, 2, 2, 2] },
    { "type": "objectgroup", "name": "objects", "objects": [] },
    { "type": "objectgroup", "name": "zones", "objects": [] },
    { "type": "objectgroup", "name": "start", "objects": [ { "name": "start", "x": 256, "y": 248 } ] } ] }"#
        .to_owned()
}

const TRIGGERS: &str = r#"
# The way in from the outdoor map to the house, facing up.
[[door]]
map = 64
rect = [384, 232, 64, 32]
to = 65
x = 256
y = 248
facing = "up"

# A locked door: the pack's message 400 until flag 7 is set.
[[door]]
map = 64
rect = [384, 400, 64, 32]
when = ["flag 7"]
to = 65
x = 256
y = 248
locked_scene = 82

# The way out of the house.
[[door]]
map = 65
rect = [200, 400, 112, 40]
back = true
"#;

/// A run of the test chapter as the app drives it: the menu driver reads work RAM and its writes go in.
struct Run {
    machine: Machine,
    driver: Driver,
}

impl Run {
    fn start() -> Self {
        let rom = rom();
        let manifest = format!(
            "[pack]\nid = \"test.doors\"\nname = \"Doors\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
             [[map]]\nid = 64\nfile = \"map.tmj\"\n\n[[map]]\nid = 65\nfile = \"map.tmj\"\n\n\
             [[triggers]]\nfile = \"triggers.toml\"\n\n[[messages]]\nfile = \"messages.toml\"\n\n\
             [[chapters]]\nfile = \"chapters.toml\"\n\n[[scene]]\nid = 82\nfile = \"locked.scene\"\n",
            ssd_rom::crc32(&rom)
        );
        let chapter = "[[chapter]]\nid = \"doors\"\nname = \"Doors\"\nmap = 64\nleader = [256, 248]\n\
                       follower = [128, 128]\nparty = [{ character = 0 }]\n";
        let messages =
            "[[message]]\nid = 400\nwindow = \"narration\"\npages = [[\"The door is locked.\"]]\n";
        let scene = "scene locked:\n    text 400\n    end\n";
        let dir = std::env::temp_dir().join(format!("ssd-doors-pack-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in [
            ("pack.toml", manifest),
            ("map.tmj", pack_map()),
            ("triggers.toml", TRIGGERS.to_owned()),
            ("messages.toml", messages.to_owned()),
            ("chapters.toml", chapter.to_owned()),
            ("locked.scene", scene.to_owned()),
        ] {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let pack = ssd_mod::Pack::open(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let packs = [pack.unwrap()];
        let options =
            ssd_mod::CheckOptions { chapter: Some("doors".to_owned()), ..Default::default() };
        ssd_mod::check_set(&rom, &packs, options).expect("accepted");
        let image = ssd_mod::build(&rom, &packs, Some("doors")).unwrap().bytes;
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
        let driver = Driver::new(Labels::default());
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

    fn word(&self, at: usize) -> u16 {
        let wram = self.machine.wram();
        u16::from_le_bytes([wram[at], wram[at + 1]])
    }

    fn map(&self) -> u8 {
        self.machine.wram()[MAP_ID]
    }

    /// The leader's position and facing.
    fn leader(&self) -> (u16, u16, u8) {
        (self.word(LEADER_X), self.word(LEADER_Y), self.machine.wram()[FACING])
    }

    /// Puts the leader at `(x, y)` facing `facing`.
    fn put(&mut self, x: u16, y: u16, facing: u8) {
        self.machine.write_wram(0x7E_0000 + LEADER_X as u32, &x.to_le_bytes()).unwrap();
        self.machine.write_wram(0x7E_0000 + LEADER_Y as u32, &y.to_le_bytes()).unwrap();
        self.machine.write_wram(0x7E_0000 + FACING as u32, &[facing]).unwrap();
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_door_leads_in_and_the_way_out_returns_to_the_exact_place_a_save_inside_keeps_it_and_a_locked_door_speaks()
 {
    let mut run = Run::start();
    run.wait(TO_THE_MAP);
    assert_eq!(run.map(), 64);

    // In by the first door, from a place off the middle of its rectangle, facing right.
    run.put(397, 241, 3);
    run.wait(CHANGE);
    assert_eq!(run.map(), 65, "the way in");
    assert_eq!(run.leader(), (256, 248, 1), "the house's place, the door's facing");

    // A save inside the house: the mod state keeps the return point, and a reload brings it back.
    let mut sidecar = ModsSidecar::empty();
    sidecar.store(0, 0x1234, state::capture(run.machine.wram()));
    let sidecar = ModsSidecar::from_bytes(&sidecar.to_bytes()).unwrap();
    let kept = sidecar.entry_for(0, 0x1234).expect("a return point is saved inside the house");
    assert!(kept.door.is_some());

    // Out by the way out: the exact place and facing.
    run.put(250, 420, 0);
    run.wait(CHANGE);
    assert_eq!(run.map(), 64, "the way out");
    assert_eq!(run.leader(), (397, 241, 3), "the place and facing it came in with");
    run.wait(CHANGE);
    assert_eq!(run.map(), 64, "standing in the door's rectangle does not send the party in again");

    // The reload: a fresh run takes the saved state, and is in the house; the way out goes to the same place.
    let mut loaded = Run::start();
    loaded.wait(TO_THE_MAP);
    for event in state::apply_events(kept) {
        if let HostEvent::Wram { address, bytes } = event {
            loaded.machine.write_wram(address, &bytes).unwrap();
        }
    }
    loaded.machine.write_wram(0x7E_0000 + MAP_ID as u32, &[65]).unwrap();
    loaded.put(250, 420, 0);
    loaded.wait(CHANGE);
    assert_eq!(loaded.map(), 64, "the way out after a reload");
    assert_eq!(loaded.leader(), (397, 241, 3));

    // The locked door: its message, and the map stays.
    run.put(400, 410, 0);
    let mut shown = false;
    for _ in 0..120 {
        run.wait(1);
        let wram = run.machine.wram();
        shown |= wram[SCENE_STATE] & 0x80 != 0
            && wram[MESSAGE_STATE] & 0x80 != 0
            && u16::from_le_bytes([wram[MESSAGE_NUMBER], wram[MESSAGE_NUMBER + 1]]) & 0x3FFF == 400;
    }
    assert!(shown, "the locked door's scene shows message 400");
    assert_eq!(run.map(), 64, "a locked door does not open");
}
