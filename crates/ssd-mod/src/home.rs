//! A chapter's save after its pack's maps changed. The battery save keeps the party's place in pixels of its map, and
//! nothing of the pack: after an update that draws a pack map anew, that place can be outside the map, in a wall, or in
//! ground no path leads to, and the party could not move. [`bring_home`] looks at every slot of a chapter's save and
//! puts such a party back on the chapter's start. Everything else in the slot stays.
//!
//! A place is good when the party can walk to it from the start of its map: the walk is followed over the 8 x 8 quarters
//! of the metatiles, through the attribute table of the field (`06:E035`, `docs/re/data/maps.md`, section 5).

use crate::chapter::{COUNTDOWN_AT, Chapter, MAP_AT, countdown};
use crate::map::{CELL_BITS, FIRST_ID, NEW_BLOCK_BASE, PackMap};
use ssd_save::{BACKUP_OFFSET, CHECKSUM_OFFSET, Position, SLOT_BASES, SaveFile, SlotStatus};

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
/// judge (the chapter's own start is not open ground).
#[must_use]
pub fn bring_home(rom: &[u8], chapter: &Chapter, maps: &[PackMap], sram: &[u8]) -> Option<Home> {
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
        Ground::walked_from(rom, map, from)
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

/// The quarters of a pack map the party can walk to.
struct Ground {
    width: usize,
    reached: Vec<bool>,
}

impl Ground {
    /// The ground walked from `from`; `None` when `from` is not on open ground of the map.
    fn walked_from(rom: &[u8], map: &PackMap, from: Position) -> Option<Self> {
        let width = usize::from(map.width) * QUARTERS_PER_BLOCK;
        let height = usize::from(map.height) * QUARTERS_PER_BLOCK;
        let start = (usize::from(from.x) / QUARTER, usize::from(from.y) / QUARTER);
        if start.0 >= width || start.1 >= height || !open(rom, map, start.0, start.1) {
            return None;
        }
        let mut reached = vec![false; width * height];
        reached[start.1 * width + start.0] = true;
        let mut next = vec![start];
        while let Some((x, y)) = next.pop() {
            let around = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)];
            for (x, y) in around {
                if x < width && y < height && !reached[y * width + x] && open(rom, map, x, y) {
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

/// Whether quarter (`x`, `y`) of the map is open ground: the attribute of its metatile's quarter is 0, or a partial
/// block's (bit 7). A block or a byte that is not there is not open.
fn open(rom: &[u8], map: &PackMap, x: usize, y: usize) -> bool {
    let block = map.grid[y / QUARTERS_PER_BLOCK * usize::from(map.width) + x / QUARTERS_PER_BLOCK];
    let cell = (y % QUARTERS_PER_BLOCK) / 2 * 16 + (x % QUARTERS_PER_BLOCK) / 2;
    let word = match block.checked_sub(NEW_BLOCK_BASE) {
        Some(new) => {
            map.blocks.get(usize::from(new)).and_then(|block| block.cells.get(cell).copied())
        }
        None => original_cell(rom, block, cell),
    };
    let attribute = word.and_then(|word| {
        rom.get(ATTRIBUTES + usize::from(word & CELL_BITS) + x % 2 + 0x20 * (y % 2))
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
        bring_home(&rom(), &chapter(), &[map()], &save(&[(0, slot_at(map_id, leader))])).is_some()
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
        let home = bring_home(&rom(), &chapter(), &[map()], &before).unwrap();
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
        assert_eq!(bring_home(&rom(), &chapter(), &[map()], &home.sram), None, "once is enough");
    }

    #[test]
    fn a_start_that_is_not_open_ground_or_a_damaged_save_moves_nobody() {
        let mut walled = chapter();
        walled.leader = at(384, 128);
        let sram = save(&[(0, slot_at(64, at(2000, 5000)))]);
        assert_eq!(bring_home(&rom(), &walled, &[map()], &sram), None);
        assert_eq!(bring_home(&rom(), &chapter(), &[map()], &[1, 2, 3]), None);
    }

    /// The example chapter is offered on a fresh install: it waits for no finished game and no cheat.
    #[test]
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
        let ground = Ground::walked_from(&rom, &map, chapter.leader).expect("an open start");
        let mut places = 0;
        for trigger in pack.compiled_triggers().unwrap() {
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
        // Where the chapter began on its first, 24 x 24 map: outside this one.
        assert!(!ground.holds(Position { x: 3000, y: 5000 }));
    }
}
