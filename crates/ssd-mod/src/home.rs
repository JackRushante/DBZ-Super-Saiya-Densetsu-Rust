//! A chapter's save after its pack's maps changed. The battery save keeps the party's place in pixels of its map, and
//! nothing of the pack: after an update that draws a pack map anew, that place can be outside the map, in a wall, or in
//! ground no path leads to, and the party could not move. [`bring_home`] looks at every slot of a chapter's save and
//! puts such a party back on the chapter's start. Everything else in the slot stays.
//!
//! A place is good when the party can walk to it from the start of its map: the walk is followed over the 8 x 8 quarters
//! of the metatiles, through the attribute table of the field (`06:E035`, `docs/re/data/maps.md`, section 5), or through the
//! walk table of the map's field set (`crate::field_set`), which the caller gives.

use crate::chapter::{COUNTDOWN_AT, Chapter, MAP_AT, countdown};
use crate::map::{CELL_BITS, FIRST_ID, NEW_BLOCK_BASE, PackMap};
use ssd_save::{BACKUP_OFFSET, CHECKSUM_OFFSET, Position, SLOT_BASES, SaveFile, SlotStatus};
use std::collections::BTreeMap;

/// The file offsets of the field's attribute table (`06:E035`) and of the block definition table (`06:F1EE`).
const ATTRIBUTES: usize = 0x06 * 0x8000 + 0x6035;
const BLOCK_TABLE: usize = 0x06 * 0x8000 + 0x71EE;
/// The pixels of a metatile's quarter, and the quarters along a side of a block.
const QUARTER: usize = 8;
const QUARTERS_PER_BLOCK: usize = 32;
/// How far from the walked ground a leader still stands on it, in pixels.
const REACH: usize = 8;
/// The leader's place from the follower's.
const LEADER_RIGHT: u16 = 128;
const LEADER_BELOW: u16 = 120;

/// A slot whose party was put back: the sidecar files of the save keep their entries by the slot's checksum word, so
/// the host re-keys them from `old` to `new`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moved {
    /// The save slot, 0 to 2.
    pub slot: u8,
    pub old: u16,
    pub new: u16,
}

/// A save with at least one party put back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Home {
    /// The whole battery save.
    pub sram: Vec<u8>,
    pub moved: Vec<Moved>,
}

/// The save `sram` of `chapter` with every party the maps of the set (`maps`) would strand put back on the chapter's
/// start; `None` when no slot needs it. A slot on an original map is left alone, as is every slot when the walk cannot
/// judge (the chapter's own start is not open ground). `walks` holds the walk table of each map that names a field set (by
/// map id, see `image::field_set_walks`); a map of a set that has none there cannot be judged.
#[must_use]
pub fn bring_home(
    rom: &[u8],
    chapter: &Chapter,
    maps: &[PackMap],
    walks: &BTreeMap<u8, Vec<u8>>,
    sram: &[u8],
) -> Option<Home> {
    let mut file = SaveFile::from_bytes(sram).ok()?;
    let pack_map = |id: u8| maps.iter().find(|map| map.id == id);
    // The ground the party walks from the start of `map`: the chapter's leader on its own map, else the leader at the
    // map's start (which is the follower's spot). `None` when that place is not open: nothing can be judged.
    let ground = |map: &PackMap| {
        let from = if map.id == chapter.map {
            chapter.leader
        } else {
            let (x, y) = map.start;
            Position { x: x.saturating_add(LEADER_RIGHT), y: y.saturating_add(LEADER_BELOW) }
        };
        Ground::walked_from(&Attributes::of(rom, map, walks)?, map, from)
    };
    // A party is never put on a place the walk itself refuses.
    if let Some(start) = pack_map(chapter.map) {
        ground(start)?;
    }
    let mut moved = Vec::new();
    for (index, &slot_base) in SLOT_BASES.iter().enumerate() {
        let Ok(status @ (SlotStatus::Good | SlotStatus::FromBackup)) = file.status(index) else {
            continue;
        };
        let Ok(mut slot) = file.slot(index) else { continue };
        if slot.map_id() < FIRST_ID {
            continue;
        }
        let stranded = match pack_map(slot.map_id()) {
            Some(map) => ground(map).is_some_and(|ground| !ground.holds(slot.leader())),
            None => true,
        };
        if !stranded {
            continue;
        }
        let backup = if status == SlotStatus::FromBackup { BACKUP_OFFSET } else { 0 };
        let old = checksum_word(file.as_bytes(), slot_base + backup);
        slot.set_page_byte(MAP_AT, chapter.map);
        slot.set_position(chapter.leader, chapter.follower);
        slot.set_page_byte(COUNTDOWN_AT, countdown(chapter.map));
        file.set_slot(index, &slot).ok()?;
        let new = checksum_word(file.as_bytes(), slot_base);
        moved.push(Moved { slot: index as u8, old, new });
    }
    (!moved.is_empty()).then(|| Home { sram: file.as_bytes().to_vec(), moved })
}

/// The checksum word of the slot's copy at `base`.
fn checksum_word(sram: &[u8], base: usize) -> u16 {
    let at = base + CHECKSUM_OFFSET;
    u16::from_le_bytes([sram[at], sram[at + 1]])
}

/// The attribute tables a walk reads: the ROM (the field's table and the original blocks), and the map's field set's walk table
/// when it names one.
struct Attributes<'a> {
    rom: &'a [u8],
    set: Option<&'a [u8]>,
}

impl<'a> Attributes<'a> {
    /// The tables for `map`; `None` when it names a field set that `walks` does not hold.
    fn of(rom: &'a [u8], map: &PackMap, walks: &'a BTreeMap<u8, Vec<u8>>) -> Option<Self> {
        let set = match map.field_set {
            Some(_) => Some(walks.get(&map.id)?.as_slice()),
            None => None,
        };
        Some(Self { rom, set })
    }
}

/// The quarters of a pack map the party can walk to.
struct Ground {
    width: usize,
    reached: Vec<bool>,
}

impl Ground {
    /// The ground walked from `from`; `None` when `from` is not on open ground of the map.
    fn walked_from(walk: &Attributes<'_>, map: &PackMap, from: Position) -> Option<Self> {
        let width = usize::from(map.width) * QUARTERS_PER_BLOCK;
        let height = usize::from(map.height) * QUARTERS_PER_BLOCK;
        let start = (usize::from(from.x) / QUARTER, usize::from(from.y) / QUARTER);
        if start.0 >= width || start.1 >= height || !open(walk, map, start.0, start.1) {
            return None;
        }
        let mut reached = vec![false; width * height];
        reached[start.1 * width + start.0] = true;
        let mut next = vec![start];
        while let Some((x, y)) = next.pop() {
            let around = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)];
            for (x, y) in around {
                if x < width && y < height && !reached[y * width + x] && open(walk, map, x, y) {
                    reached[y * width + x] = true;
                    next.push((x, y));
                }
            }
        }
        Some(Self { width, reached })
    }

    /// Whether the leader at `at` stands on this ground: a quarter within [`REACH`] pixels is part of it (the game's walk
    /// probes 4 and 8 pixels around the leader, so a leader against a wall may be a little over it).
    fn holds(&self, at: Position) -> bool {
        let near = |v: u16| {
            let v = usize::from(v);
            v.saturating_sub(REACH) / QUARTER..=(v + REACH) / QUARTER
        };
        near(at.y).any(|y| {
            near(at.x)
                .any(|x| x < self.width && self.reached.get(y * self.width + x) == Some(&true))
        })
    }
}

/// The open ground of the pack's map `id` for a tool or a test that plans a way: the map's width in quarters (8 x 8
/// pixels) and, row by row, whether each quarter is open; `None` when the pack has no such map. The first `[[map]]` of that
/// id counts, whatever its scope: [`session_open_quarters`] gives the map of a session.
#[must_use]
pub fn open_quarters(rom: &[u8], pack: &crate::Pack, id: u8) -> Option<(usize, Vec<bool>)> {
    let walks = crate::field_set_walks(rom, pack).ok()?;
    let entry = pack.manifest.map.iter().find(|entry| entry.id == id)?;
    quarters(rom, pack, entry, &walks)
}

/// [`open_quarters`] of the map `id` of the session of `chapter` (see [`crate::applies`]).
#[must_use]
pub fn session_open_quarters(
    rom: &[u8],
    pack: &crate::Pack,
    chapter: Option<&str>,
    id: u8,
) -> Option<(usize, Vec<bool>)> {
    let walks = crate::session_field_set_walks(rom, pack, chapter).ok()?;
    quarters(rom, pack, pack.session_map(id, chapter)?, &walks)
}

/// The open ground of the map of `entry`, with the walk tables of its session.
fn quarters(
    rom: &[u8],
    pack: &crate::Pack,
    entry: &crate::MapEntry,
    walks: &std::collections::BTreeMap<u8, Vec<u8>>,
) -> Option<(usize, Vec<bool>)> {
    let map = pack.map(entry).ok()??;
    let walk = Attributes::of(rom, &map, walks)?;
    let width = usize::from(map.width) * QUARTERS_PER_BLOCK;
    let height = usize::from(map.height) * QUARTERS_PER_BLOCK;
    let quarters = (0..width * height).map(|at| open(&walk, &map, at % width, at / width));
    Some((width, quarters.collect()))
}

/// Whether quarter (`x`, `y`) of the map is open ground: the attribute of its metatile's quarter is 0, or a partial
/// block's (bit 7). A block or a byte that is not there is not open.
fn open(walk: &Attributes<'_>, map: &PackMap, x: usize, y: usize) -> bool {
    let rom = walk.rom;
    let block = map.grid[y / QUARTERS_PER_BLOCK * usize::from(map.width) + x / QUARTERS_PER_BLOCK];
    let cell = (y % QUARTERS_PER_BLOCK) / 2 * 16 + (x % QUARTERS_PER_BLOCK) / 2;
    let word = match block.checked_sub(NEW_BLOCK_BASE) {
        Some(new) => {
            map.blocks.get(usize::from(new)).and_then(|block| block.cells.get(cell).copied())
        }
        None => original_cell(rom, block, cell),
    };
    let attribute = word.and_then(|word| {
        let at = usize::from(word & CELL_BITS) + x % 2 + 0x20 * (y % 2);
        match walk.set {
            Some(table) => table.get(at),
            None => rom.get(ATTRIBUTES + at),
        }
    });
    attribute.is_some_and(|&value| value == 0 || value & 0x80 != 0)
}

/// Cell `cell` of the original block `block`: the table's word (`06:F1EE`) gives its definition's bank and middle byte.
fn original_cell(rom: &[u8], block: u8, cell: usize) -> Option<u16> {
    let word = le_word(rom, BLOCK_TABLE + 2 * usize::from(block))?;
    let (bank, middle) = (usize::from(word >> 8), usize::from(word & 0xFF));
    let definition = bank * 0x8000 + (middle.checked_sub(0x80)? << 8);
    le_word(rom, definition + 2 * cell)
}

fn le_word(rom: &[u8], at: usize) -> Option<u16> {
    rom.get(at..at + 2).map(|bytes| u16::from_le_bytes([bytes[0], bytes[1]]))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::map::BlockDef;
    use ssd_save::{Item, Slot};

    /// The cell word of metatile 1, which the test ROM makes a wall.
    const WALL: u16 = 2;

    /// A ROM whose metatile 0 is open ground and whose metatile 1 is a wall.
    fn rom() -> Vec<u8> {
        let mut rom = vec![0_u8; 0x10_0000];
        for at in [0, 1, 0x20, 0x21] {
            rom[ATTRIBUTES + usize::from(WALL) + at] = 1;
        }
        rom
    }

    /// Map 64, three blocks wide: open ground, a block of wall, open ground that no path reaches.
    fn map() -> PackMap {
        PackMap {
            id: 64,
            width: 3,
            height: 1,
            grid: vec![NEW_BLOCK_BASE, NEW_BLOCK_BASE + 1, NEW_BLOCK_BASE],
            blocks: vec![BlockDef { cells: vec![0; 256] }, BlockDef { cells: vec![WALL; 256] }],
            music_like: 0,
            palette_like: 0,
            sprites_like: 0,
            start: (0, 8),
            objects: Vec::new(),
            zones: Vec::new(),
            field_set: None,
        }
    }

    fn at(x: u16, y: u16) -> Position {
        Position { x, y }
    }

    fn chapter() -> Chapter {
        crate::chapter::parse(
            "[[chapter]]\nid = \"t\"\nname = \"T\"\nmap = 64\nleader = [128, 128]\nfollower = [0, 8]\n\
             party = [{ character = 1 }]\n",
        )
        .unwrap()
        .remove(0)
    }

    fn slot_at(map: u8, leader: Position) -> Slot {
        let mut slot = Slot::empty();
        slot.set_page_byte(0xA0, map);
        slot.set_position(leader, at(leader.x.saturating_sub(128), leader.y.saturating_sub(120)));
        slot.set_flag(29, true).unwrap();
        slot.set_zeni(321).unwrap();
        slot.set_items(&[Item { id: 40, attr: 0xC8 }]).unwrap();
        slot
    }

    fn none() -> BTreeMap<u8, Vec<u8>> {
        BTreeMap::new()
    }

    fn save(slots: &[(usize, Slot)]) -> Vec<u8> {
        let mut file = SaveFile::blank();
        for (index, slot) in slots {
            file.set_slot(*index, slot).unwrap();
        }
        file.as_bytes().to_vec()
    }

    fn checksum(sram: &[u8], slot: usize) -> u16 {
        let at = SLOT_BASES[slot] + CHECKSUM_OFFSET;
        u16::from_le_bytes([sram[at], sram[at + 1]])
    }

    fn moved_from(map_id: u8, leader: Position) -> bool {
        bring_home(&rom(), &chapter(), &[map()], &none(), &save(&[(0, slot_at(map_id, leader))]))
            .is_some()
    }

    #[test]
    fn a_party_outside_the_map_in_a_wall_or_cut_off_from_the_start_is_put_back() {
        assert!(moved_from(64, at(2000, 5000)), "outside the map");
        assert!(moved_from(64, at(100, 300)), "below the map");
        assert!(moved_from(64, at(384, 128)), "in the wall");
        assert!(moved_from(64, at(640, 128)), "open ground no path leads to");
        assert!(moved_from(70, at(128, 128)), "a pack map the set no longer has");
    }

    #[test]
    fn a_party_that_can_walk_stays() {
        assert!(!moved_from(64, at(128, 128)), "the start");
        assert!(!moved_from(64, at(20, 240)), "across the open ground");
        assert!(
            !moved_from(64, at(260, 128)),
            "against the wall, a few pixels into its first quarter"
        );
        assert!(!moved_from(5, at(2000, 5000)), "an original map is not the pack's to change");
    }

    #[test]
    fn only_the_place_changes_and_the_checksums_are_reported() {
        let before = save(&[(0, slot_at(64, at(60, 60))), (2, slot_at(64, at(2000, 5000)))]);
        let home = bring_home(&rom(), &chapter(), &[map()], &none(), &before).unwrap();
        assert_eq!(
            home.moved,
            [Moved { slot: 2, old: checksum(&before, 2), new: checksum(&home.sram, 2) }]
        );
        let (old, new) =
            (SaveFile::from_bytes(&before).unwrap(), SaveFile::from_bytes(&home.sram).unwrap());
        assert_eq!(new.slot(0).unwrap(), old.slot(0).unwrap(), "the good slot is untouched");
        assert!(new.status(1).is_ok_and(|status| status == ssd_save::SlotStatus::Empty));
        let moved = new.slot(2).unwrap();
        assert_eq!(
            (moved.map_id(), moved.leader(), moved.follower()),
            (64, at(128, 128), at(0, 8))
        );
        let mut expected = old.slot(2).unwrap();
        expected.set_position(at(128, 128), at(0, 8));
        assert_eq!(moved, expected, "flags, items, money and records stay");
        assert_eq!(
            bring_home(&rom(), &chapter(), &[map()], &none(), &home.sram),
            None,
            "once is enough"
        );
    }

    #[test]
    fn a_map_of_a_field_set_is_walked_by_the_sets_table_and_not_the_roms() {
        // The ROM says wall for the second block's cells; the set's own table calls them open.
        let mut set_map = map();
        set_map.field_set = Some("city".into());
        let mut walks = BTreeMap::new();
        walks.insert(64_u8, vec![0_u8; 0x100]);
        let stranded = save(&[(0, slot_at(64, at(300, 8)))]);
        // Set's table all open: the party in the wall block of the ROM's table stays.
        assert!(bring_home(&rom(), &chapter(), &[set_map.clone()], &walks, &stranded).is_none());
        // The ROM's table is not read: the same map without the set's table cannot be judged, so nobody moves.
        assert!(bring_home(&rom(), &chapter(), &[set_map.clone()], &none(), &stranded).is_none());
        // The set's table with the wall quarters: the block of wall holds no one.
        let mut walled = vec![0_u8; 0x100];
        for at in [0, 1, 0x20, 0x21] {
            walled[usize::from(WALL) + at] = 1;
        }
        walks.insert(64, walled);
        assert!(bring_home(&rom(), &chapter(), &[set_map], &walks, &stranded).is_some());
    }

    #[test]
    fn a_start_that_is_not_open_ground_or_a_damaged_save_moves_nobody() {
        let mut walled = chapter();
        walled.leader = at(384, 128);
        let sram = save(&[(0, slot_at(64, at(2000, 5000)))]);
        assert_eq!(bring_home(&rom(), &walled, &[map()], &none(), &sram), None);
        assert_eq!(bring_home(&rom(), &chapter(), &[map()], &none(), &[1, 2, 3]), None);
    }

    /// The example chapter is offered on a fresh install: it waits for no finished game and no cheat.
    #[test]
    #[cfg_attr(
        not(story_drawings),
        ignore = "needs the story pack's drawings (see CONTRIBUTING.md)"
    )]
    fn the_example_chapter_is_open_to_everyone() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
        let pack = crate::Pack::open(std::path::Path::new(dir)).unwrap();
        let chapter = pack.chapters(&pack.manifest.chapters[0]).unwrap().unwrap().remove(0);
        assert!(crate::chapter::unlocked(&chapter, false, |_| false, false));
    }

    /// The walk against the example chapter's own map: the start, the way to every story place and the places on it are
    /// one ground, and a place of the older, larger map of that chapter is not on it.
    ///
    /// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-mod -- --ignored`.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn the_example_chapters_story_places_are_all_walked_from_its_start() {
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
        let pack = crate::Pack::open(std::path::Path::new(dir)).unwrap();
        let chapter = pack.chapters(&pack.manifest.chapters[0]).unwrap().unwrap().remove(0);
        let map = pack.map(&pack.manifest.map[0]).unwrap().unwrap();
        // The map is on a field set: its walk table is the set's.
        let walks = crate::field_set_walks(&rom, &pack).unwrap();
        // The wasteland is entered from the town, where the chapter starts: by its south-west way, onto its old start.
        assert_eq!((map.id, chapter.map), (64, 86));
        let from = Position { x: 136, y: 616 };
        let ground = Ground::walked_from(&Attributes::of(&rom, &map, &walks).unwrap(), &map, from)
            .expect("an open start");
        let mut places = 0;
        for trigger in pack.compiled_triggers(Some("trunks")).unwrap() {
            if trigger.map != map.id {
                continue;
            }
            let [x, y, width, height] = trigger.rect;
            let walked = (y..y + height)
                .step_by(8)
                .any(|y| (x..x + width).step_by(8).any(|x| ground.holds(Position { x, y })));
            assert!(walked, "no walk reaches the trigger at {x}, {y}");
            places += 1;
        }
        assert!(places >= 4);
        // The scenes' own places: where the party is seen from at the landing site, where Goku lands and where the two go for the
        // test (the leader's positions, 128 and 120 right of and below the numbers of the scenes' `gomap` and `fly.to`).
        for (x, y) in [(296, 232), (872, 136), (856, 632)] {
            assert!(ground.holds(Position { x, y }), "{x}, {y} is not ground");
        }
        // Where the chapter began on its first, 24 x 24 map: outside this one.
        assert!(!ground.holds(Position { x: 3000, y: 5000 }));
    }

    /// The walk on the first slice's maps of "The Androids": from the chapter's start every trigger of the city is reached,
    /// and so is the way east; from the place the way east lands on, in the wasteland, the arena and the way back.
    ///
    /// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-mod -- --ignored`.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn the_androids_slice_one_places_are_walked_from_its_start() {
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
        let pack = crate::Pack::open(std::path::Path::new(dir)).unwrap();
        let mut chapters = pack.chapters(&pack.manifest.chapters[0]).unwrap().unwrap();
        chapters.retain(|chapter| chapter.id == "androids");
        let chapter = chapters.remove(0);
        let triggers = pack.compiled_triggers(Some("androids")).unwrap();
        // The maps are on field sets: their walk tables are the sets' (the game reads them from the image).
        let walks = crate::field_set_walks(&rom, &pack).unwrap();
        // (map, where the party stands: the chapter's start, or the leader after the way east: gomap 8, 240 puts him 128 and 120 further)
        for (id, from) in [(65, chapter.leader), (66, Position { x: 136, y: 360 })] {
            let entry = pack.manifest.map.iter().find(|entry| entry.id == id).unwrap();
            let map = pack.map(entry).unwrap().unwrap();
            let ground =
                Ground::walked_from(&Attributes::of(&rom, &map, &walks).unwrap(), &map, from)
                    .expect("an open start");
            let mut places = 0;
            for trigger in triggers.iter().filter(|trigger| trigger.map == id) {
                let [x, y, width, height] = trigger.rect;
                let walked = (y..y + height)
                    .step_by(8)
                    .any(|y| (x..x + width).step_by(8).any(|x| ground.holds(Position { x, y })));
                assert!(walked, "map {id}: no walk reaches the trigger at {x}, {y}");
                places += 1;
            }
            assert!(places >= 3, "map {id}");
            // The scenes' own landing places are ground too: the way east and back, and the aftermath of a fight.
            let landings: &[(u16, u16)] = if id == 65 {
                &[(984, 472), (536, 312)]
            } else {
                &[(136, 360), (824, 456), (888, 456)]
            };
            for &(x, y) in landings {
                assert!(ground.holds(Position { x, y }), "map {id}: {x}, {y} is not ground");
            }
        }
    }

    /// Every `gomap` of the chapter's scenes (82 to 146 and 240 to 254) lands the leader, 128 and 120 right of and below its
    /// numbers, on open ground of a map of the pack that has room round it (a pocket of a few cells would trap the party).
    ///
    /// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-mod -- --ignored`.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn every_gomap_of_the_androids_scenes_lands_the_leader_on_free_ground() {
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
        let dir = std::path::Path::new(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../examples/story-trunks"
        ));
        let pack = crate::Pack::open(dir).unwrap();
        let walks = crate::field_set_walks(&rom, &pack).unwrap();
        let mut seen = 0;
        let mut files: Vec<_> =
            std::fs::read_dir(dir.join("scenes")).unwrap().map(|f| f.unwrap().path()).collect();
        files.sort();
        for file in files {
            let name = file.file_name().unwrap().to_string_lossy().into_owned();
            let Some(id) = name.get(..3).and_then(|n| n.parse::<u16>().ok()) else { continue };
            if !(82..=146).contains(&id) && !(240..=254).contains(&id) {
                continue;
            }
            let text = std::fs::read_to_string(&file).unwrap();
            // A load that leaves the walking figure out (`$00`) puts the leader a block further east, out of sight: only a scene
            // that goes on to another (or to a last load that shows it) may end on one, else the player walks on from there.
            let last = text
                .lines()
                .enumerate()
                .filter(|(_, line)| line.trim().starts_with("gomap "))
                .map(|(k, _)| k)
                .last()
                .unwrap_or(0);
            if let Some(line) =
                text.lines().nth(last).filter(|line| line.trim().starts_with("gomap $00"))
            {
                let goes_on =
                    text.lines().skip(last + 1).any(|rest| rest.trim().starts_with("scene "));
                assert!(
                    goes_on,
                    "scene {id}: its last gomap ({}) hides the walking figure and nothing follows",
                    line.trim()
                );
            }
            for line in text.lines() {
                let Some(operands) = line.trim().strip_prefix("gomap ") else { continue };
                let numbers: Vec<u16> = operands
                    .split(',')
                    .map(str::trim)
                    .map(|n| {
                        n.strip_prefix('$').map_or_else(
                            || n.parse().unwrap(),
                            |h| u16::from_str_radix(h, 16).unwrap(),
                        )
                    })
                    .collect();
                let (map_id, x, y) = (numbers[1], numbers[2] + 0x80, numbers[3] + 0x78);
                let Some(entry) =
                    pack.manifest.map.iter().find(|entry| u16::from(entry.id) == map_id)
                else {
                    continue;
                };
                let map = pack.map(entry).unwrap().unwrap();
                let ground = Ground::walked_from(
                    &Attributes::of(&rom, &map, &walks).unwrap(),
                    &map,
                    Position { x, y },
                )
                .unwrap_or_else(|| {
                    panic!("scene {id}: gomap to map {map_id} lands on a wall at {x}, {y}")
                });
                let room = ground.reached.iter().filter(|r| **r).count();
                assert!(
                    room > 400,
                    "scene {id}: gomap to map {map_id} lands at {x}, {y} in a pocket of {room} quarters"
                );
                seen += 1;
            }
        }
        assert!(seen >= 10, "only {seen} gomaps were checked");
    }

    /// The doors of the island city and the insides: every doorway is reached on foot from the map's start, every place a
    /// way in lands on is open ground of its map and outside that map's way out, and the shopkeeper, the operator, the
    /// neighbour and the nurse have room to be talked to.
    ///
    /// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-mod -- --ignored`.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn the_androids_doors_and_insides_are_walkable() {
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
        let pack = crate::Pack::open(std::path::Path::new(dir)).unwrap();
        let mut chapters = pack.chapters(&pack.manifest.chapters[0]).unwrap().unwrap();
        chapters.retain(|chapter| chapter.id == "androids");
        let chapter = chapters.remove(0);
        let walks = crate::field_set_walks(&rom, &pack).unwrap();
        let doors: Vec<crate::door::Door> = pack
            .manifest
            .triggers
            .iter()
            .flat_map(|entry| pack.doors(entry).unwrap().unwrap_or_default())
            .collect();
        let ground_of = |id: u8| {
            let entry = pack.manifest.map.iter().find(|entry| entry.id == id).unwrap();
            let map = pack.map(entry).unwrap().unwrap();
            let from =
                if id == 65 { chapter.leader } else { Position { x: map.start.0, y: map.start.1 } };
            let ground =
                Ground::walked_from(&Attributes::of(&rom, &map, &walks).unwrap(), &map, from)
                    .unwrap_or_else(|| panic!("map {id}: an open start"));
            (map, ground)
        };
        let open = |ground: &Ground, rect: [u16; 4]| {
            let [x, y, width, height] = rect;
            (y..y + height)
                .step_by(8)
                .any(|y| (x..x + width).step_by(8).any(|x| ground.holds(Position { x, y })))
        };
        let (mut ways_in, mut ways_out) = (0, 0);
        for door in doors.iter().filter(|door| door.map == 65 || (120..=123).contains(&door.map)) {
            let (_, ground) = ground_of(door.map);
            assert!(
                open(&ground, door.rect),
                "map {}: the door at {:?} is not reached",
                door.map,
                door.rect
            );
            if let Some(dest) = door.dest {
                ways_in += 1;
                let (_, inside) = ground_of(dest.map);
                assert!(
                    inside.holds(Position { x: dest.x, y: dest.y }),
                    "map {}: the way in lands on a wall at {}, {}",
                    dest.map,
                    dest.x,
                    dest.y
                );
                for out in doors.iter().filter(|out| out.map == dest.map && out.back) {
                    let [x, y, width, height] = out.rect;
                    assert!(
                        !((x..x + width).contains(&dest.x) && (y..y + height).contains(&dest.y)),
                        "map {}: the way in lands inside the way out",
                        dest.map
                    );
                }
            } else {
                ways_out += 1;
            }
        }
        assert_eq!((ways_in, ways_out), (4, 4), "four buildings, each with a way in and a way out");
        // The people inside have a free cell next to them to be talked from.
        for (id, object) in [(120_u8, 0_usize), (121, 0), (122, 0), (123, 0)] {
            let entry = pack.manifest.map.iter().find(|entry| entry.id == id).unwrap();
            let map = pack.map(entry).unwrap().unwrap();
            let (_, ground) = ground_of(id);
            let at = (map.objects[object].x, map.objects[object].y);
            let free = [(0_i32, 16_i32), (0, -16), (16, 0), (-16, 0)].iter().any(|&(dx, dy)| {
                let (x, y) = (i32::from(at.0) + dx, i32::from(at.1) + dy);
                ground.holds(Position { x: x as u16, y: y as u16 })
            });
            assert!(free, "map {id}: nobody can stand next to the object at {at:?}");
        }
    }

    /// The walk on the maps of the second and third slices of "The Androids": from the place each is entered at, every trigger, door and
    /// shopkeeper or machine of the map is reached, and so are the places the scenes land on.
    ///
    /// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-mod -- --ignored`.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn the_androids_slice_three_places_are_walked_from_where_each_map_is_entered() {
        type Entry = (u8, Position, &'static [(u16, u16)]);
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
        let pack = crate::Pack::open(std::path::Path::new(dir)).unwrap();
        let triggers = pack.compiled_triggers(Some("androids")).unwrap();
        let doors = pack.compiled_doors(Some("androids")).unwrap();
        let walks = crate::field_set_walks(&rom, &pack).unwrap();
        // A shop's keeper stands behind the counter, off the ground, and is talked to across it.
        let shops: Vec<_> = pack
            .manifest
            .triggers
            .iter()
            .flat_map(|entry| pack.shops(entry).unwrap().unwrap_or_default())
            .collect();
        // (map, where the leader stands on entering, the other places the scenes land on)
        let maps: [Entry; 13] = [
            (67, Position { x: 120, y: 680 }, &[(136, 648), (264, 184), (152, 184)]),
            (68, Position { x: 40, y: 296 }, &[(648, 328)]),
            (69, Position { x: 136, y: 216 }, &[]),
            (70, Position { x: 136, y: 392 }, &[(568, 168)]),
            (71, Position { x: 56, y: 488 }, &[(136, 488), (392, 488), (888, 200)]),
            (72, Position { x: 88, y: 328 }, &[(552, 360), (600, 520)]),
            (73, Position { x: 256, y: 328 }, &[]),
            (74, Position { x: 256, y: 328 }, &[]),
            (75, Position { x: 256, y: 328 }, &[]),
            (76, Position { x: 360, y: 168 }, &[]),
            (124, Position { x: 256, y: 328 }, &[]),
            (125, Position { x: 256, y: 328 }, &[]),
            (126, Position { x: 256, y: 328 }, &[]),
        ];
        for (id, from, landings) in maps {
            let entry = pack.manifest.map.iter().find(|entry| entry.id == id).unwrap();
            let map = pack.map(entry).unwrap().unwrap();
            let ground =
                Ground::walked_from(&Attributes::of(&rom, &map, &walks).unwrap(), &map, from)
                    .expect("an open entry");
            let rects = triggers
                .iter()
                .filter(|t| t.map == id && t.rect[2] < 2560)
                .map(|t| ("trigger", t.rect))
                .chain(doors.iter().filter(|d| d.map == id).map(|d| ("door", d.rect)));
            for (kind, [x, y, width, height]) in rects {
                let walked = (y..y + height)
                    .step_by(8)
                    .any(|y| (x..x + width).step_by(8).any(|x| ground.holds(Position { x, y })));
                assert!(walked, "map {id}: no walk reaches the {kind} at {x}, {y}");
            }
            for (index, object) in map.objects.iter().enumerate() {
                let at = Position { x: object.x, y: object.y };
                let keeper = shops.iter().any(|s| s.map == id && usize::from(s.object) == index);
                let across = keeper
                    && (16..=48)
                        .step_by(8)
                        .any(|dy| ground.holds(Position { x: at.x, y: at.y + dy }));
                assert!(
                    across || ground.holds(at),
                    "map {id}: an object at {}, {} is off the ground",
                    at.x,
                    at.y
                );
            }
            for &(x, y) in landings {
                assert!(ground.holds(Position { x, y }), "map {id}: {x}, {y} is not ground");
            }
        }
    }

    /// The way down through Gero's lab (68, 77, 78, 69) is plain doors both ways: a way out that uses the return point
    /// (`back`) would lead a floor wrong, for one place only is kept.
    #[test]
    #[cfg_attr(
        not(story_drawings),
        ignore = "needs the story pack's drawings (see CONTRIBUTING.md)"
    )]
    fn no_door_of_the_lab_uses_the_return_point() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
        let pack = crate::Pack::open(std::path::Path::new(dir)).unwrap();
        let doors = pack.compiled_doors(Some("androids")).unwrap();
        let mut ways: Vec<(u8, u8)> = Vec::new();
        for door in doors.iter().filter(|door| [68, 69, 77, 78].contains(&door.map)) {
            assert!(!door.back, "map {}: the door at {:?} is a way out", door.map, door.rect);
            ways.push((door.map, door.dest.expect("a way somewhere").map));
        }
        ways.sort_unstable();
        assert_eq!(ways, [(68, 67), (68, 77), (69, 78), (77, 68), (77, 78), (78, 69), (78, 77)]);
    }

    /// Gero's lab walked down and up: from every place the party arrives at on 68, 77, 78 and 69, each of the map's doors
    /// and story places is reached, no arrival is inside a door, and the console room's trigger (scene 128) lies across the
    /// only way east of the second floor.
    ///
    /// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-mod -- --ignored`.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn the_lab_dungeon_is_walked_down_and_up() {
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
        let pack = crate::Pack::open(std::path::Path::new(dir)).unwrap();
        let walks = crate::field_set_walks(&rom, &pack).unwrap();
        let doors = pack.compiled_doors(Some("androids")).unwrap();
        let triggers = pack.compiled_triggers(Some("androids")).unwrap();
        let map_of = |id: u8| {
            let entry = pack.manifest.map.iter().find(|entry| entry.id == id).unwrap();
            pack.map(entry).unwrap().unwrap()
        };
        let inside = |[x, y, width, height]: [u16; 4], at: Position| {
            (x..x + width).contains(&at.x) && (y..y + height).contains(&at.y)
        };
        let reached = |ground: &Ground, [x, y, width, height]: [u16; 4]| {
            (y..y + height)
                .step_by(8)
                .any(|y| (x..x + width).step_by(8).any(|x| ground.holds(Position { x, y })))
        };
        // The arrivals: by the doors of the four maps (and of the mountains into the cave).
        let arrivals: Vec<(u8, Position)> = doors
            .iter()
            .filter_map(|door| door.dest)
            .filter(|dest| [68, 69, 77, 78].contains(&dest.map))
            .map(|dest| (dest.map, Position { x: dest.x, y: dest.y }))
            .collect();
        assert_eq!(arrivals.len(), 7, "{arrivals:?}");
        for &(id, from) in &arrivals {
            let map = map_of(id);
            let ground =
                Ground::walked_from(&Attributes::of(&rom, &map, &walks).unwrap(), &map, from)
                    .unwrap_or_else(|| {
                        panic!("map {id}: arrival on a wall at {}, {}", from.x, from.y)
                    });
            for door in doors.iter().filter(|door| door.map == id) {
                assert!(
                    !inside(door.rect, from),
                    "map {id}: arrival inside the door {:?}",
                    door.rect
                );
                assert!(
                    reached(&ground, door.rect),
                    "map {id}: from {}, {} the door {:?} is not reached",
                    from.x,
                    from.y,
                    door.rect
                );
            }
            for trigger in triggers.iter().filter(|trigger| trigger.map == id) {
                assert!(reached(&ground, trigger.rect), "map {id}: {:?} not reached", trigger.rect);
            }
        }
        // The console room cannot be passed by: without its quarters the way down is cut.
        let map = map_of(78);
        let walk = Attributes::of(&rom, &map, &walks).unwrap();
        let console = triggers.iter().find(|t| t.map == 78 && t.scene == 128).expect("scene 128");
        let down = doors.iter().find(|d| d.map == 78 && d.dest.is_some_and(|to| to.map == 69));
        let [x, y, width, height] = down.expect("the way down").rect;
        let width_in_quarters = usize::from(map.width) * QUARTERS_PER_BLOCK;
        let height_in_quarters = usize::from(map.height) * QUARTERS_PER_BLOCK;
        let start = (40 / QUARTER, 264 / QUARTER);
        let mut seen = std::collections::BTreeSet::from([start]);
        let mut next = vec![start];
        while let Some((qx, qy)) = next.pop() {
            for (qx, qy) in
                [(qx.wrapping_sub(1), qy), (qx + 1, qy), (qx, qy.wrapping_sub(1)), (qx, qy + 1)]
            {
                if qx >= width_in_quarters || qy >= height_in_quarters {
                    continue;
                }
                let at = Position { x: (qx * QUARTER) as u16, y: (qy * QUARTER) as u16 };
                if open(&walk, &map, qx, qy) && !inside(console.rect, at) && seen.insert((qx, qy)) {
                    next.push((qx, qy));
                }
            }
        }
        let around = seen.iter().any(|&(qx, qy)| {
            let at = Position { x: (qx * QUARTER) as u16, y: (qy * QUARTER) as u16 };
            inside([x, y, width, height], at)
        });
        assert!(!around, "the way down is reached around the console room");
    }

    /// The Proto Android's room has no random battles. A zone is tested with the camera's block (the camera is 128 pixels
    /// left of and 120 above the leader), so every place of the room, from the foot of its mouth down, is checked.
    #[test]
    #[cfg_attr(
        not(story_drawings),
        ignore = "needs the story pack's drawings (see CONTRIBUTING.md)"
    )]
    fn the_proto_androids_room_has_no_zone() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
        let pack = crate::Pack::open(std::path::Path::new(dir)).unwrap();
        let entry = pack.manifest.map.iter().find(|entry| entry.id == 78).unwrap();
        let map = pack.map(entry).unwrap().unwrap();
        assert_eq!(map.zones.len(), 3);
        for y in (384_u16..480).step_by(8) {
            for x in (400_u16..624).step_by(8) {
                let (cx, cy) = (((x - 128) >> 8) as u8, ((y - 120) >> 8) as u8);
                assert!(
                    !map.zones
                        .iter()
                        .any(|z| (z.x0..=z.x1).contains(&cx) && (z.y0..=z.y1).contains(&cy)),
                    "a battle zone holds the room at {x}, {y}"
                );
            }
        }
    }

    /// The maps of the villages on the androids' trail are walked from every place each is entered at: the shop's door, every
    /// person (room to talk) and every exit are reached. The locked way east counts: it is walked to be refused.
    ///
    /// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-mod -- --ignored`.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn the_villages_are_walked_from_every_arrival() {
        // (map, its shop's interior, where the leader stands on each arrival and each scene's landing)
        type Village = (u8, u8, &'static [(u16, u16)]);
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
        let pack = crate::Pack::open(std::path::Path::new(dir)).unwrap();
        let triggers = pack.compiled_triggers(Some("androids")).unwrap();
        let doors = pack.compiled_doors(Some("androids")).unwrap();
        let walks = crate::field_set_walks(&rom, &pack).unwrap();
        let maps: [Village; 3] = [
            (79, 124, &[(136, 392), (632, 392), (584, 392), (248, 280)]),
            (80, 125, &[(40, 392), (568, 424), (120, 312)]),
            (72, 126, &[(88, 328), (136, 328), (552, 360), (360, 328), (152, 312)]),
        ];
        for (id, shop, arrivals) in maps {
            let entry = pack.manifest.map.iter().find(|entry| entry.id == id).unwrap();
            let map = pack.map(entry).unwrap().unwrap();
            let way_in =
                doors.iter().find(|d| d.map == id && d.dest.is_some_and(|to| to.map == shop));
            assert!(way_in.is_some(), "map {id}: no door to its shop");
            for &(x, y) in arrivals {
                let ground = Ground::walked_from(
                    &Attributes::of(&rom, &map, &walks).unwrap(),
                    &map,
                    Position { x, y },
                )
                .unwrap_or_else(|| panic!("map {id}: {x}, {y} is not ground"));
                let reaches = |[x, y, width, height]: [u16; 4]| {
                    (y..y + height)
                        .step_by(8)
                        .any(|y| (x..x + width).step_by(8).any(|x| ground.holds(Position { x, y })))
                };
                // A way out that stays on this side of a fight's or a story's narrow way is part of the same ground: the
                // walk knows no flags, so every door and trigger must be reached.
                for door in doors.iter().filter(|d| d.map == id) {
                    assert!(reaches(door.rect), "map {id} from {x}, {y}: the door {:?}", door.rect);
                }
                for trigger in triggers.iter().filter(|t| t.map == id && t.rect[2] < 2560) {
                    assert!(
                        reaches(trigger.rect),
                        "map {id} from {x}, {y}: the trigger {:?}",
                        trigger.rect
                    );
                }
                for object in &map.objects {
                    let (ox, oy) = (i32::from(object.x), i32::from(object.y));
                    let room = [(0, 16), (0, -16), (16, 0), (-16, 0)].iter().any(|&(dx, dy)| {
                        ground.holds(Position { x: (ox + dx) as u16, y: (oy + dy) as u16 })
                    });
                    assert!(room, "map {id} from {x}, {y}: no room to talk at {ox}, {oy}");
                }
            }
        }
    }

    /// The three shops of the villages: each interior has its keeper as object 0, a counter that sells and buys, and no
    /// battle indoors.
    #[test]
    #[cfg_attr(
        not(story_drawings),
        ignore = "needs the story pack's drawings (see CONTRIBUTING.md)"
    )]
    fn the_villages_have_a_shop_each_and_no_zone_indoors() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
        let pack = crate::Pack::open(std::path::Path::new(dir)).unwrap();
        let shops: Vec<_> = pack
            .manifest
            .triggers
            .iter()
            .flat_map(|entry| pack.shops(entry).unwrap().unwrap_or_default())
            .collect();
        for id in [124_u8, 125, 126] {
            let entry = pack.manifest.map.iter().find(|entry| entry.id == id).unwrap();
            let map = pack.map(entry).unwrap().unwrap();
            assert!(map.zones.is_empty(), "map {id}: a battle zone indoors");
            assert!(!map.objects.is_empty(), "map {id}: nobody behind the counter");
            let shop = shops.iter().find(|shop| shop.map == id);
            let shop = shop.unwrap_or_else(|| panic!("map {id}: no shop"));
            assert_eq!(shop.object, 0, "map {id}");
            assert!(!shop.sells.is_empty() && !shop.buys.is_empty(), "map {id}");
        }
    }

    fn story_dir() -> &'static std::path::Path {
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks"))
    }

    /// The source of the pack's scene `id`.
    fn scene_source(pack: &crate::Pack, id: u16) -> String {
        let entry = pack.manifest.scene.iter().find(|entry| entry.id == id);
        let entry = entry.unwrap_or_else(|| panic!("scene {id}"));
        std::fs::read_to_string(story_dir().join(&entry.file)).unwrap()
    }

    /// The `gomap`s of a scene: the map and the leader's place on it (128 and 120 right of and below the numbers).
    fn gomaps(source: &str) -> Vec<(u8, u16, u16)> {
        source
            .lines()
            .filter_map(|line| line.trim().strip_prefix("gomap "))
            .map(|operands| {
                let n: Vec<u16> =
                    operands.split(',').skip(1).map(|n| n.trim().parse().unwrap()).collect();
                (u8::try_from(n[0]).unwrap(), n[1] + 128, n[2] + 120)
            })
            .collect()
    }

    /// Kame House in the pack's data: Chi-Chi takes the medicine at Goku's house and the party flies to the island, Goku
    /// recovers in the room of Kame House, and the road east of the countryside opens once he has.
    #[test]
    #[cfg_attr(
        not(story_drawings),
        ignore = "needs the story pack's drawings (see CONTRIBUTING.md)"
    )]
    fn goku_recovers_at_kame_house() {
        use crate::trigger::{Condition, Test};
        let on = |flag| Condition { test: Test::FlagX(flag), negated: false };
        let off = |flag| Condition { test: Test::FlagX(flag), negated: true };
        let pack = crate::Pack::open(story_dir()).unwrap();
        let triggers = pack.compiled_triggers(Some("androids")).unwrap();
        let of = |scene: u8| {
            let mut found = triggers.iter().filter(|t| t.scene == scene);
            let trigger = found.next().unwrap_or_else(|| panic!("a trigger of scene {scene}"));
            assert!(found.next().is_none(), "one trigger of scene {scene}");
            trigger
        };
        // Goku's house: scene 114 takes the place of 104.
        assert_eq!((of(114).map, &of(114).conditions), (73, &vec![on(32), off(41), off(33)]));
        assert_eq!((of(104).map, &of(104).conditions), (82, &vec![on(52), off(33)]));
        assert_eq!((of(115).map, &of(115).conditions), (81, &vec![on(41), off(53)]));
        assert_eq!(of(120).map, 81);
        assert_eq!((of(144).map, &of(144).conditions), (71, &vec![on(50)]));
        // The medicine is given up once, in scene 114.
        assert!(!scene_source(&pack, 104).contains("item.take"));
        let flown = scene_source(&pack, 114);
        assert!(flown.contains("item.take 43") && flown.contains("flagx.set 41"));
        assert_eq!(gomaps(&flown), [(81, 384, 392)]);
        assert_eq!(gomaps(&scene_source(&pack, 104)), [(82, 256, 328)]);
        let welcome = scene_source(&pack, 115);
        assert!(welcome.contains("still ") && welcome.contains("flagx.set 53"));
        // The south beach: the farm village on the way out, the old town once Goku is up.
        let beach = scene_source(&pack, 120);
        assert!(beach.contains("flagx.if 33"));
        let mut ways = gomaps(&beach);
        ways.sort_unstable();
        assert_eq!(ways, [(72, 136, 328), (79, 136, 392)]);
        assert_eq!(gomaps(&scene_source(&pack, 144)), [(81, 384, 392)]);
        // The doors: the countryside's way east waits for Goku; the island's house and its way out.
        let doors = pack.compiled_doors(Some("androids")).unwrap();
        let east = doors.iter().find(|d| d.map == 71 && d.dest.is_some_and(|to| to.map == 72));
        let east = east.expect("71's east door");
        assert_eq!((&east.conditions, east.locked_scene), (&vec![on(33)], Some(142)));
        let into = doors.iter().find(|d| d.map == 81).expect("the door of Kame House");
        let to = into.dest.expect("a way in");
        assert_eq!((to.map, to.x, to.y), (82, 256, 328));
        // Once the radio has called, a scene has put the party in the room: the way out is the island, whatever door was
        // saved before the flight. Before that, the usual way back.
        let mats: Vec<_> = doors.iter().filter(|d| d.map == 82).collect();
        let [called, usual] = mats[..] else { panic!("two doors on the mat") };
        assert_eq!((called.back, &called.conditions), (false, &vec![on(52)]));
        assert!(usual.back && usual.conditions.is_empty());
        for mat in mats {
            let to = mat.dest.expect("a place to go");
            assert_eq!((to.map, to.x, to.y), (81, 384, 264));
        }
        // Goku lies in one bed at a time, and Chi-Chi is where he is.
        let prop = |map: u8| {
            let mut props = pack.manifest.map_prop.iter().filter(|p| p.map == map);
            props.next().unwrap_or_else(|| panic!("map {map}: Goku's bed")).when.clone()
        };
        assert_eq!(prop(73), ["flagx 31", "not flagx 41", "not flagx 33"]);
        assert_eq!(prop(82), ["flagx 41", "not flagx 33"]);
        let objects = |id: u8| {
            let entry = pack.manifest.map.iter().find(|entry| entry.id == id).unwrap();
            pack.map(entry).unwrap().unwrap().objects
        };
        assert_eq!(objects(73)[0].hidden_if, Some(41), "Chi-Chi goes with him");
        let records = |id| objects(id).iter().map(|o| o.object).collect::<Vec<_>>();
        assert_eq!(records(81), [34], "Master Roshi");
        assert_eq!(records(82), [18], "Chi-Chi");
    }

    /// The two small things the integration added: a Medkit in a dead end of the lab's first floor, found once, and a line
    /// at the countryside's way south before the story's end.
    #[test]
    #[cfg_attr(
        not(story_drawings),
        ignore = "needs the story pack's drawings (see CONTRIBUTING.md)"
    )]
    fn the_lab_cabinet_is_taken_once_and_the_south_path_answers() {
        use crate::trigger::{Condition, Test};
        let on = |flag| Condition { test: Test::FlagX(flag), negated: false };
        let off = |flag| Condition { test: Test::FlagX(flag), negated: true };
        let pack = crate::Pack::open(story_dir()).unwrap();
        let triggers = pack.compiled_triggers(Some("androids")).unwrap();
        let of = |scene: u8| triggers.iter().find(|t| t.scene == scene).expect("a trigger");
        let cabinet = of(146);
        assert_eq!((cabinet.map, &cabinet.conditions), (77, &vec![off(54)]));
        let found = scene_source(&pack, 146);
        assert!(found.contains("item.give 41") && found.contains("flagx.set 54"));
        let south = of(145);
        assert_eq!((south.map, &south.conditions), (71, &vec![off(50)]));
        assert_eq!(south.rect, of(144).rect);
        assert_eq!(of(144).conditions, vec![on(50)]);
        assert!(!scene_source(&pack, 145).contains("gomap"));
    }

    /// A trigger keeps the party's stay while the leader is in its rectangle, and no other starts meanwhile
    /// (`ssd_game::mods::triggers`): the arrival scenes of a map with more to find hold the arrival only, not the map.
    #[test]
    #[cfg_attr(
        not(story_drawings),
        ignore = "needs the story pack's drawings (see CONTRIBUTING.md)"
    )]
    fn an_arrival_scene_does_not_hold_the_other_triggers_of_its_map() {
        let pack = crate::Pack::open(story_dir()).unwrap();
        let overlap = |[ax, ay, aw, ah]: [u16; 4], [bx, by, bw, bh]: [u16; 4]| {
            ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
        };
        // (chapter, map, its arrival scene, the leader's arrival)
        for (chapter, map, scene, (x, y)) in [
            ("androids", 77, 108, (40, 264)),
            ("androids", 81, 115, (384, 392)),
            ("trunks", 86, 148, (384, 392)),
        ] {
            let triggers = pack.compiled_triggers(Some(chapter)).unwrap();
            let arrival = triggers.iter().find(|t| t.scene == scene).expect("the arrival scene");
            assert!(overlap(arrival.rect, [x, y, 1, 1]), "scene {scene}: the arrival is outside");
            for other in triggers.iter().filter(|t| t.map == map && t.scene != scene) {
                assert!(!overlap(arrival.rect, other.rect), "scene {scene} holds {}", other.scene);
            }
        }
    }

    /// Bulma waits by the time machine to be spoken to: no place to talk to her from starts the machine's scene.
    #[test]
    #[cfg_attr(
        not(story_drawings),
        ignore = "needs the story pack's drawings (see CONTRIBUTING.md)"
    )]
    fn bulma_can_be_spoken_to_before_the_machine() {
        let pack = crate::Pack::open(story_dir()).unwrap();
        let triggers = pack.compiled_triggers(Some("androids")).unwrap();
        let [x, y, width, height] = triggers.iter().find(|t| t.scene == 127).expect("127").rect;
        let entry = pack.manifest.map.iter().find(|entry| entry.id == 85).unwrap();
        let bulma = pack.map(entry).unwrap().unwrap().objects[0];
        for (dx, dy) in [(0_i32, 16_i32), (-16, 0), (16, 0)] {
            let at = (i32::from(bulma.x) + dx, i32::from(bulma.y) + dy);
            let held = (i32::from(x)..i32::from(x + width)).contains(&at.0)
                && (i32::from(y)..i32::from(y + height)).contains(&at.1);
            assert!(!held, "talking from {at:?} starts the machine's scene");
        }
    }

    /// The walk on Kame House: from where the party lands on the island the house's door and the jetty are reached and
    /// Roshi has room to be talked to; from the room's way in the mat and Chi-Chi are; every landing of the part's scenes is
    /// open ground, and so is the way to the countryside's south edge.
    ///
    /// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-mod -- --ignored`.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn kame_house_is_walked_from_the_beach() {
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
        let pack = crate::Pack::open(story_dir()).unwrap();
        let walks = crate::field_set_walks(&rom, &pack).unwrap();
        let triggers = pack.compiled_triggers(Some("androids")).unwrap();
        let doors = pack.compiled_doors(Some("androids")).unwrap();
        let ground_of = |id: u8, from: Position| {
            let entry = pack.manifest.map.iter().find(|entry| entry.id == id).unwrap();
            let map = pack.map(entry).unwrap().unwrap();
            let ground =
                Ground::walked_from(&Attributes::of(&rom, &map, &walks).unwrap(), &map, from)
                    .unwrap_or_else(|| panic!("map {id}: {}, {} is a wall", from.x, from.y));
            (map, ground)
        };
        let reaches = |ground: &Ground, [x, y, width, height]: [u16; 4]| {
            (y..y + height)
                .step_by(8)
                .any(|y| (x..x + width).step_by(8).any(|x| ground.holds(Position { x, y })))
        };
        let talk = |map: &PackMap, ground: &Ground| {
            for object in &map.objects {
                let free =
                    [(0_i32, 16_i32), (0, -16), (16, 0), (-16, 0)].iter().any(|&(dx, dy)| {
                        let x = u16::try_from(i32::from(object.x) + dx).unwrap();
                        let y = u16::try_from(i32::from(object.y) + dy).unwrap();
                        ground.holds(Position { x, y })
                    });
                assert!(free, "map {}: no room to talk at {}, {}", map.id, object.x, object.y);
            }
        };
        // The island, from the landing (scenes 114, 139, 144) and from the house's way out.
        let (island, ground) = ground_of(81, at(384, 392));
        let house = doors.iter().find(|d| d.map == 81).unwrap().rect;
        assert!(reaches(&ground, house), "the door of Kame House");
        let beach = triggers.iter().find(|t| t.map == 81 && t.scene == 120).unwrap().rect;
        assert!(reaches(&ground, beach), "the jetty");
        assert!(ground.holds(at(384, 264)), "the way out's fallback");
        talk(&island, &ground);
        // No landing is inside the jetty's way or the house's door.
        for (x, y) in [(384, 392), (384, 264)] {
            for [left, top, width, height] in [house, beach] {
                assert!(
                    !(left..left + width).contains(&x) || !(top..top + height).contains(&y),
                    "{x}, {y} is inside a way"
                );
            }
        }
        let (room, ground) = ground_of(82, at(256, 328));
        let mat = doors.iter().find(|d| d.map == 82).unwrap().rect;
        assert!(reaches(&ground, mat), "the mat");
        assert!(!(mat[1]..mat[1] + mat[3]).contains(&328), "the way in lands beside the mat");
        talk(&room, &ground);
        // The part's scenes land on open ground with room round it.
        for scene in [104_u16, 114, 120, 144] {
            for (map, x, y) in gomaps(&scene_source(&pack, scene)) {
                let (_, ground) = ground_of(map, at(x, y));
                let room = ground.reached.iter().filter(|r| **r).count();
                assert!(room > 400, "scene {scene}: map {map} at {x}, {y}: {room} quarters");
            }
        }
        // The countryside: from the farm road, the new path to the south edge.
        let (_, ground) = ground_of(71, at(40, 488));
        let south = triggers.iter().find(|t| t.map == 71 && t.scene == 144).unwrap().rect;
        assert!(reaches(&ground, south), "the path to the south edge");
    }

    /// Karin's tower, her room and the woods: from every place the party arrives at, the tower's foot, the ways out and the
    /// time machine are walked to, nobody is set down in a way, and the people stand where they can be talked to.
    ///
    /// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-mod -- --ignored`.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn karin_and_the_woods_are_walked() {
        type Arrival = (u8, (u16, u16), &'static [u8], usize);
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
        let pack = crate::Pack::open(std::path::Path::new(dir)).unwrap();
        let walks = crate::field_set_walks(&rom, &pack).unwrap();
        let triggers = pack.compiled_triggers(Some("androids")).unwrap();
        let doors = pack.compiled_doors(Some("androids")).unwrap();
        // (map, the leader's arrival, the scenes it must reach, the doors it must reach)
        let arrivals: [Arrival; 4] = [
            (83, (384, 392), &[124, 143], 0),
            (84, (256, 328), &[125], 0),
            (85, (136, 264), &[127], 1),
            (72, (552, 360), &[123], 0),
        ];
        for (id, (x, y), scenes, ways) in arrivals {
            let entry = pack.manifest.map.iter().find(|entry| entry.id == id).unwrap();
            let map = pack.map(entry).unwrap().unwrap();
            let from = Position { x, y };
            let ground =
                Ground::walked_from(&Attributes::of(&rom, &map, &walks).unwrap(), &map, from)
                    .unwrap_or_else(|| panic!("map {id}: ({x}, {y}) is not open ground"));
            let inside = |[left, top, width, height]: [u16; 4], x: u16, y: u16| {
                (left..left + width).contains(&x) && (top..top + height).contains(&y)
            };
            let open = |[left, top, width, height]: [u16; 4]| {
                (top..top + height).step_by(8).any(|y| {
                    (left..left + width).step_by(8).any(|x| ground.holds(Position { x, y }))
                })
            };
            for &scene in scenes {
                let trigger = triggers.iter().find(|t| t.map == id && t.scene == scene);
                let trigger = trigger.unwrap_or_else(|| panic!("map {id}: scene {scene}"));
                assert!(open(trigger.rect), "map {id}: no walk to scene {scene}");
                // A whole-map trigger starts on arrival; no other holds the place the party is set down at.
                if trigger.rect[2] < 512 {
                    assert!(!inside(trigger.rect, x, y), "map {id}: arrival in scene {scene}");
                }
            }
            for door in doors.iter().filter(|door| door.map == id) {
                assert!(!inside(door.rect, x, y), "map {id}: arrival in a door");
            }
            if ways > 0 {
                let out: Vec<_> = doors.iter().filter(|door| door.map == id).collect();
                assert_eq!(out.len(), ways, "map {id}");
                assert!(out.iter().all(|door| open(door.rect)), "map {id}: no walk to the way out");
            }
            for object in map.objects.iter().filter(|_| id != 72) {
                let talk =
                    [(0_i32, 16_i32), (0, -16), (16, 0), (-16, 0)].iter().any(|&(dx, dy)| {
                        let x = i32::from(object.x) + dx;
                        let y = i32::from(object.y) + dy;
                        ground.holds(Position { x: x as u16, y: y as u16 })
                    });
                assert!(talk, "map {id}: nobody can stand by ({}, {})", object.x, object.y);
            }
        }
    }

    /// The rework of "The Boy from the Future": from where each of its maps is entered, every way out of it is walked, no
    /// arrival is inside a way, and the map's `start` is a place the walk can be judged from ([`bring_home`]).
    ///
    /// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-mod -- --ignored`.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn the_trunks_reworks_ways_are_walked_from_every_arrival() {
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
        let pack = crate::Pack::open(std::path::Path::new(dir)).unwrap();
        let walks = crate::field_set_walks(&rom, &pack).unwrap();
        let doors = pack.compiled_doors(Some("trunks")).unwrap();
        let chapter = pack.chapters(&pack.manifest.chapters[0]).unwrap().unwrap().remove(0);
        let map = |id: u8| {
            let entry = pack.manifest.map.iter().find(|entry| entry.id == id).unwrap();
            pack.map(entry).unwrap().unwrap()
        };
        let inside = |[left, top, width, height]: [u16; 4], x: u16, y: u16| {
            (left..left + width).contains(&x) && (top..top + height).contains(&y)
        };
        // Every place the party is set down at on these maps: the chapter's start and each door's destination.
        let mut arrivals = vec![(chapter.map, chapter.leader.x, chapter.leader.y)];
        arrivals.extend(
            doors
                .iter()
                .filter_map(|door| door.dest.map(|to| (to.map, to.x, to.y)))
                .filter(|&(to, ..)| to == 64 || (86..=90).contains(&to)),
        );
        // The crater is reached by a scene alone.
        arrivals.push((90, 136, 392));
        for (id, x, y) in arrivals {
            let map = map(id);
            let attributes = Attributes::of(&rom, &map, &walks).unwrap();
            let ground = Ground::walked_from(&attributes, &map, Position { x, y })
                .unwrap_or_else(|| panic!("map {id}: ({x}, {y}) is not open ground"));
            for door in doors.iter().filter(|door| door.map == id) {
                assert!(!inside(door.rect, x, y), "map {id}: ({x}, {y}) is in a door");
                let [left, top, width, height] = door.rect;
                let walked = (top..top + height).step_by(8).any(|y| {
                    (left..left + width).step_by(8).any(|x| ground.holds(Position { x, y }))
                });
                assert!(walked, "map {id}: no walk from ({x}, {y}) to the door at {left}, {top}");
            }
            if (86..=90).contains(&id) {
                let (left, top) = map.start;
                let home = Position { x: left + LEADER_RIGHT, y: top + LEADER_BELOW };
                assert!(
                    Ground::walked_from(&attributes, &map, home).is_some(),
                    "map {id}: its start"
                );
            }
        }
    }
}
