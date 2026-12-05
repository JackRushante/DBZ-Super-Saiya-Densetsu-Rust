//! A chapter's save as the source of another chapter's levels, with the game's own tables and the example chapter's cast:
//! the records the example chapter starts from, levelled past 99, are read back by a chapter with a `level_floor` of 60.
//!
//! `SSD_ROM_PATH=... cargo test -p ssd-catalogue --test chapter_source_real_rom -- --ignored`.

use ssd_catalogue::Game;
use ssd_mod::chapter::{Chapter, Source, Synthesized, Tables, synthesize};

/// The example chapter's file.
const CHAPTERS: &str = include_str!("../../../examples/story-trunks/chapters.toml");
const GOHAN: u8 = 1;
const PICCOLO: u8 = 2;
const TRUNKS: u8 = 9;

/// A level cap of 999, as `free_progression` gives it: the chapter's session of a set that has it.
fn game(dir: &std::path::Path) -> (Vec<u8>, ssd_mod::Image) {
    let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
    let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
    let manifest = format!(
        "[pack]\nid = \"chapter.source\"\nname = \"Source\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\
         [[feature]]\nname = \"free_progression\"\nginyu_arrival = 3\nlevel_cap = 999\n[[chapters]]\nfile = \"chapters.toml\"\n",
        ssd_rom::crc32(&rom)
    );
    std::fs::write(dir.join("pack.toml"), manifest).unwrap();
    std::fs::write(dir.join("chapters.toml"), CHAPTERS).unwrap();
    let packs = [ssd_mod::Pack::open(dir).unwrap()];
    let image = ssd_mod::build(&rom, &packs, Some("trunks")).unwrap();
    (rom, image)
}

fn level(synthesized: &Synthesized, id: u8) -> u16 {
    let byte = synthesized.save.slot(0).unwrap().record(id).unwrap().level();
    let wide = synthesized.levels.as_ref().map_or(0, |levels| {
        u16::from_le_bytes([levels[2 * usize::from(id)], levels[2 * usize::from(id) + 1]])
    });
    if wide > 99 { wide } else { u16::from(byte) }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_chapters_save_gives_the_next_chapter_its_levels() {
    let dir = tempfile::tempdir().unwrap();
    let (rom, image) = game(dir.path());
    let game = Game::from_rom(&rom).unwrap().with_image(&image.bytes);
    assert!(game.levels(GOHAN).unwrap().1 >= 130, "the level cap is in the image");
    // The chapter without its items, which are new objects of its pack.
    let chapter = || {
        let mut chapter: Chapter = ssd_mod::chapter::parse(CHAPTERS).unwrap().remove(0);
        chapter.items.clear();
        chapter
    };
    let mut ended = chapter();
    for member in &mut ended.party {
        member.level = match member.character {
            GOHAN => Some(100),
            PICCOLO => Some(50),
            _ => Some(72),
        };
    }
    let before = synthesize(&game, &ended, &Source::Fresh).unwrap();
    let source = Source::Chapter {
        sram: before.save.as_bytes().to_vec(),
        mods: before.sidecar(),
        bag: None,
    };

    let mut next = chapter();
    next.level_floor = 60;
    let after = synthesize(&game, &next, &source).unwrap();
    assert_eq!(level(&after, GOHAN), 100, "a wide level is copied");
    assert_eq!(level(&after, PICCOLO), 60, "the floor");
    assert_eq!(level(&after, 3), 72);
    assert_eq!(level(&after, TRUNKS), level(&before, TRUNKS), "the cast keeps its own level");
    for id in [GOHAN, 3, TRUNKS] {
        let (old, new) = (before.save.slot(0).unwrap(), after.save.slot(0).unwrap());
        let (old, new) = (old.record(id).unwrap(), new.record(id).unwrap());
        assert_eq!(
            (new.bp(), new.exp(), new.max_hp(), new.max_ki(), new.unit_id()),
            (old.bp(), old.exp(), old.max_hp(), old.max_ki(), old.unit_id()),
            "character {id}"
        );
    }
}
