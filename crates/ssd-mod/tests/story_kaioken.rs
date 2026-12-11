//! The chapters of `examples/story-trunks` have no Kaioken: Goku's command lists in each chapter's session.

use ssd_mod::tables::{appended_command_list, command_list_commands, original_command_list};
use ssd_mod::{Family, Pack, applies};
use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
const KAIOKEN: u8 = 51;
/// Goku's unit as he begins, and with the Kaioken learned (a saved game's, and the one a battle gives him back).
const GOKU: [u8; 2] = [0, 57];

/// The ids of unit `unit`'s list in the image of `session`, as the image build makes it.
fn list(rom: &[u8], session: Option<&str>, unit: u8) -> Vec<u8> {
    let pack = Pack::open(Path::new(DIR)).unwrap();
    let slots: Vec<_> = pack
        .manifest
        .tables
        .iter()
        .filter(|entry| applies(&entry.chapters, session))
        .flat_map(|entry| pack.tables(entry).unwrap().unwrap())
        .filter(|slot| slot.id == u16::from(unit))
        .collect();
    assert!(slots.iter().all(|slot| slot.family != Family::CommandList), "unit {unit} is replaced");
    let appends: Vec<_> =
        slots.iter().filter(|slot| slot.family == Family::CommandAppend).collect();
    assert!(appends.len() <= 1, "one list a session for unit {unit}");
    let commands = match appends.first() {
        Some(slot) => command_list_commands(
            &appended_command_list(rom, u16::from(unit), &slot.bytes).unwrap(),
        )
        .unwrap(),
        None => original_command_list(rom, u16::from(unit)).unwrap(),
    };
    commands.iter().map(|command| command[0]).collect()
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn a_chapters_goku_has_no_kaioken_and_the_main_storys_keeps_it() {
    let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
    for chapter in ["trunks", "androids", "cell"] {
        for unit in GOKU {
            let ids = list(&rom, Some(chapter), unit);
            assert!(!ids.contains(&KAIOKEN), "{chapter}, unit {unit}: {ids:?}");
        }
    }
    assert!(list(&rom, None, 57).contains(&KAIOKEN), "the main story's Goku");
}
