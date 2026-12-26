//! Who leaves the party on Namek, in the real game: the scenes in which Nail, Dende and Emi, Tsumuri and Maima leave are
//! played to their message, and its text is read from the tile map. The original's text says "and Emi" whoever leaves and
//! calls Nail Chiaotzu; a Remastered run (its cheat block is in work RAM) names the guests who leave (`ssd_game::mods`,
//! module `wrap`).
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test farewell_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};

const MAP_ID: u32 = 0x7E_01A0;
const FLAGS: u32 = 0x7E_0170;
const SCENE_ID: u32 = 0x7E_01D8;
const SCENE_STATE: u32 = 0x7E_1648;
const MESSAGE_STATE: u32 = 0x7E_071B;
const MESSAGE_TEXT_BASE: u32 = 0x7E_0721;
const MESSAGE_STRING: u32 = 0x7E_0723;
const MESSAGE_TABLE: u32 = 0x7E_0733;
const TILE_MAP: u32 = 0x7E_3000;
const NAMES: u32 = 0x7E_1640;
const PARTY: u32 = 0x7E_0B00;
/// The archipelago of Namek, the narration's table and its string for the guests who leave.
const NAMEK: u8 = 11;
const NARRATION: u8 = 3;
const FAREWELL: u16 = 0x67;
/// The scenes: Tsumuri and Maima leave, Dende and Emi stay with the Guru.
const VILLAGERS: u8 = 0x1C;
const GURU: u8 = 0x2D;

/// The party of the report: Gohan, Tien, Krillin, Yamcha, Chiaotzu and Nail.
const CHAPTER: &str = "[[chapter]]\nid = \"namek\"\nname = \"Namek\"\nmap = 11\nleader = [768, 424]\n\
    follower = [640, 304]\nflags = [1, 3, 4, 5, 6, 8, 24]\n\
    party = [{ character = 1 }, { character = 4 }, { character = 3 }, { character = 5 }, { character = 6 }, { character = 8 }]\n";

struct Run {
    machine: Machine,
}

impl Run {
    /// The party on the field of Namek, in a Remastered run or in one with the hooks alone.
    fn start(remastered: bool) -> Self {
        let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
        let rom = ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap().bytes;
        let manifest = format!(
            "[pack]\nid = \"test.farewell\"\nname = \"Farewell\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
             [[chapters]]\nfile = \"chapters.toml\"\n",
            ssd_rom::crc32(&rom)
        );
        let dir = std::env::temp_dir()
            .join(format!("ssd-farewell-pack-{}-{remastered}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pack.toml"), manifest).unwrap();
        std::fs::write(dir.join("chapters.toml"), CHAPTER).unwrap();
        let pack = ssd_mod::Pack::open(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let packs = [pack.unwrap()];
        let image = ssd_mod::build(&rom, &packs, Some("namek")).unwrap().bytes;
        let chapter = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap().remove(0);
        let game = Game::from_rom(&rom).unwrap().with_image(&image);
        let save = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap().save;
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), save.as_bytes().to_vec());
        let crc = ssd_rom::crc32(&rom);
        let mut machine =
            Machine::with_image(image, crc, Box::new(saves), DEFAULT_WRAM_SEED).unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        machine.set_hook_table(Some(table));
        let mut run = Self { machine };
        run.wait(1200);
        assert_eq!((run.byte(MAP_ID), run.byte(SCENE_STATE)), (NAMEK, 0), "on the field");
        if remastered {
            for event in ssd_game::cheats::block_events(&ssd_menus::cheats::Cheats::neutral()) {
                let HostEvent::Wram { address, bytes } = event else { panic!("a WRAM event") };
                run.put(address, &bytes);
            }
        }
        run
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

    fn set_flag(&mut self, flag: u32) {
        let at = FLAGS + flag / 8;
        self.put(at, &[self.byte(at) | 1 << (flag % 8)]);
    }

    /// The characters of the party.
    fn party(&self) -> Vec<u8> {
        let records = (0..9).map(|slot| PARTY + 0x20 * slot);
        records.filter(|&at| self.byte(at) >= 0xC0).map(|at| self.byte(at + 0x1C)).collect()
    }

    /// Goes on, with A now and then, until the message of the guests who leave has written its page and waits, and reads
    /// its two lines from the tile map.
    fn farewell(&mut self) -> String {
        for frame in 0..6000_u32 {
            let up = self.byte(MESSAGE_STATE) & 0x80 != 0
                && self.byte(MESSAGE_TABLE) == NARRATION
                && self.word(MESSAGE_STRING) == FAREWELL;
            if up && matches!(self.byte(MESSAGE_STATE) & 0x0F, 2 | 3 | 6) {
                return self.lines();
            }
            self.step(Joypad { a: !up && frame % 24 < 4, ..Joypad::default() });
        }
        panic!("the message does not come (scene {:#04x})", self.byte(SCENE_ID));
    }

    fn lines(&self) -> String {
        let base = TILE_MAP + u32::from(self.word(MESSAGE_TEXT_BASE));
        let line = |row: u32| {
            let tiles: Vec<u8> =
                (0..20).map(|cell| self.byte(base + 0x80 * row + 2 * cell)).collect();
            ssd_catalogue::engine::tile_text(&tiles).trim().to_owned()
        };
        format!("{}/{}", line(0), line(1))
    }

    /// Starts `scene` as the game does, with the units `names` in the two name slots.
    fn scene(&mut self, scene: u8, names: [u8; 2]) {
        self.put(NAMES, &[names[0], 0x80, names[1], 0x80]);
        self.put(SCENE_ID, &[scene]);
        self.put(SCENE_STATE, &[0x80]);
    }
}

/// Nail leaves on the map as soon as flag 2 (the Guru's scene) is set, by the map's own rule.
fn nail(remastered: bool) -> String {
    let mut run = Run::start(remastered);
    assert_eq!(run.party(), [1, 4, 3, 5, 6, 8]);
    run.set_flag(2);
    let text = run.farewell();
    run.wait(60);
    for frame in 0..240 {
        run.step(Joypad { a: frame % 24 < 4, ..Joypad::default() });
    }
    assert_eq!(run.party(), [1, 4, 3, 5, 6], "Nail has left, Chiaotzu has not");
    text
}

fn guru(remastered: bool) -> String {
    let mut run = Run::start(remastered);
    run.scene(GURU, [0, 0]);
    run.farewell()
}

/// Tsumuri (flag `$19`) and Maima (`$1A`), or one of them: the slot of the other holds the unit with a space for a name.
fn villagers(remastered: bool, there: [bool; 2]) -> String {
    let mut run = Run::start(remastered);
    run.set_flag(0);
    for (there, flag) in there.into_iter().zip([0x19, 0x1A]) {
        if there {
            run.set_flag(flag);
        }
    }
    let unit = |there, unit| if there { unit } else { 0x52 };
    run.scene(VILLAGERS, [unit(there[0], 0x23), unit(there[1], 0x24)]);
    run.farewell()
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn the_message_of_the_guests_who_leave_names_them() {
    // The original's text
    assert_eq!(nail(false), "Chiaotzu and Emi/leave the group.");
    assert_eq!(guru(false), "Dende and Emi/leave the group.");
    assert_eq!(villagers(false, [true, false]), "Tsumuri and Emi/leave the group.");
    assert_eq!(villagers(false, [false, true]), "and Emi/leave the group.");
    assert_eq!(villagers(false, [true, true]), "Tsumuri and Emi/leave the group.");
    // Remastered
    assert_eq!(nail(true), "Nail/leaves the group.");
    assert_eq!(guru(true), "Dende and Emi/leave the group.");
    assert_eq!(villagers(true, [true, false]), "Tsumuri/leaves the group.");
    assert_eq!(villagers(true, [false, true]), "Maima/leaves the group.");
    assert_eq!(villagers(true, [true, true]), "Tsumuri and Maima/leave the group.");
}
