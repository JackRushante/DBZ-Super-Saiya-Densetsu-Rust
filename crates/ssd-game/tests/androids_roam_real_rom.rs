//! Free roam after "The Androids" (`examples/story-trunks`, `triggers.toml`, "After the end") on the real game: with the
//! story's flags set, the party goes from the old town to the island city and back, to the Lookout and through the cave and
//! the lab's three floors, every way with its way back. The leader is put on each exit, as the door tests do;
//! that the exits can be walked to is `tools/mods/map-verify.py`'s check.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test androids_roam_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use std::path::PathBuf;

const MAP_ID: usize = 0x01A0;
const LEADER: usize = 0x01A2;
/// The frame the mod state of the chapter's start is put in (the title is gone by), and the frame the field is up.
const STATE_AT: u32 = 700;
const BOOTED: u32 = 1500;
/// Frames of a change of map: the fade out, the load and the fade in.
const CHANGE: u32 = 240;

/// `(map, a place on its exit, the map it leads to, where the party arrives)`.
type Way = (u8, (u16, u16), u8, (u16, u16));

/// From the end of the chapter to the island city and back, then the Lookout and the cave and the lab.
const WAYS: &[Way] = &[
    (72, (16, 328), 71, (888, 200)),
    (71, (16, 488), 70, (632, 168)),
    (70, (96, 392), 67, (584, 232)),
    (67, (128, 752), 66, (320, 648)),
    (66, (16, 360), 65, (888, 472)),
    (65, (1000, 470), 66, (136, 360)),
    (66, (256, 648), 67, (136, 648)),
    (67, (152, 176), 68, (40, 296)),
    // Gero's lab, floor by floor down and up again
    (68, (648, 300), 77, (40, 264)),
    (77, (724, 224), 78, (40, 264)),
    (78, (724, 224), 69, (136, 216)),
    (69, (96, 216), 78, (632, 264)),
    (78, (16, 264), 77, (632, 264)),
    (77, (16, 264), 68, (632, 344)),
    (68, (12, 296), 67, (152, 200)),
    (67, (648, 264), 70, (136, 392)),
    (70, (752, 168), 71, (136, 488)),
    (71, (1012, 200), 72, (88, 328)),
    (72, (752, 360), 76, (360, 168)),
    (76, (496, 256), 72, (552, 360)),
];

fn word(machine: &Machine, at: usize) -> u16 {
    u16::from_le_bytes([machine.wram()[at], machine.wram()[at + 1]])
}

fn run(machine: &mut Machine, frames: u32) {
    for _ in 0..frames {
        machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
    }
}

/// The chapter started in the old town with the story done: the flags 20 to 54 and the finds' 120 to 134.
fn finished() -> Machine {
    let rom = ssd_rom::normalize(
        &std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap(),
        None,
    )
    .unwrap()
    .bytes;
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
    let packs = [ssd_mod::Pack::open(&dir).unwrap()];
    let image = ssd_mod::build(&rom, &packs, Some("androids")).unwrap().bytes;
    let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
    let mut chapter = chapters.iter().find(|c| c.id == "androids").unwrap().clone();
    chapter.map = 72;
    (chapter.leader.x, chapter.leader.y) = (552, 360);
    (chapter.follower.x, chapter.follower.y) = (552 - 128, 360 - 120);
    let objects = ssd_mod::pack_objects(&packs, Some("androids")).unwrap();
    let game = Game::from_rom(&rom)
        .unwrap()
        .with_image(&image)
        .with_objects(objects.iter().map(|o| (o.row.id, o.row.attributes)));
    let synthesized = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap();
    let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
    let bytes = synthesized.save.as_bytes();
    let sum = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let side = ssd_menus::mods_state::ModsSidecar::from_bytes(&synthesized.sidecar().unwrap())
        .unwrap()
        .entry_for(0, sum)
        .unwrap()
        .clone();
    let mut saves = MemorySaveStore::default();
    saves.0.insert("sav".to_owned(), bytes.to_vec());
    let mut machine =
        Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
            .unwrap();
    let mut table = HookTable::new();
    ssd_game::mods::install(&mut table);
    machine.set_hook_table(Some(table));
    run(&mut machine, STATE_AT);
    for event in ssd_game::mods::state::apply_events(&side) {
        if let HostEvent::Wram { address, bytes } = event {
            machine.write_wram(address, &bytes).unwrap();
        }
    }
    let mut flags = [0_u8; 256];
    for flag in (20..=54_usize).chain(120..=124).chain(130..=134) {
        flags[flag / 8] |= 1 << (flag % 8);
    }
    machine.write_wram(ssd_game::mods::state::FLAGS_MARKER_AT, b"SSDf").unwrap();
    machine.write_wram(ssd_game::mods::state::FLAGS, &flags).unwrap();
    run(&mut machine, BOOTED - STATE_AT);
    machine
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_finished_chapter_is_walked_to_the_island_city_and_back() {
    let mut machine = finished();
    assert_eq!(machine.wram()[MAP_ID], 72, "the chapter's end is in the old town");
    for &(from, (x, y), to, arrival) in WAYS {
        assert_eq!(machine.wram()[MAP_ID], from, "before the way to {to}");
        machine.write_wram(0x7E_0000 + LEADER as u32, &x.to_le_bytes()).unwrap();
        machine.write_wram(0x7E_0002 + LEADER as u32, &y.to_le_bytes()).unwrap();
        run(&mut machine, CHANGE);
        assert_eq!(machine.wram()[MAP_ID], to, "from map {from} at ({x}, {y})");
        let leader = (word(&machine, LEADER), word(&machine, LEADER + 2));
        println!("map {from} ({x}, {y}) -> map {to} {leader:?}");
        assert_eq!(
            leader, arrival,
            "the arrival from map {from} on map {to}, with no way taken at once"
        );
    }
}
