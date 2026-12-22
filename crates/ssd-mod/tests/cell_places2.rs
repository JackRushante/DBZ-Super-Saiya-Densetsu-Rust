//! The places of the second part of "Perfect Cell" (`examples/story-trunks`, maps 99 to 105): the maps, their ways,
//! their scenes and lines. The walk with the real ROM is `ssd-game/tests/cell_places2_real_rom.rs`.

use ssd_mod::{Pack, applies};
use std::collections::BTreeSet;
use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
const CELL: Option<&str> = Some("cell");
const MAPS: std::ops::RangeInclusive<u8> = 99..=105;
const TRIGGERS: &str = "triggers-cell-places2.toml";
/// The places of the flights, one on each outdoor map: the story wires them.
const TAKE_OFFS: [(u8, [u16; 4]); 5] = [
    (101, [336, 672, 64, 32]),
    (102, [80, 512, 48, 48]),
    (103, [144, 656, 96, 32]),
    (104, [480, 336, 64, 32]),
    (105, [368, 464, 32, 32]),
];

fn pack() -> Pack {
    Pack::open(Path::new(DIR)).unwrap()
}

fn read(file: &str) -> String {
    std::fs::read_to_string(Path::new(DIR).join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

fn apart(one: [u16; 4], other: [u16; 4]) -> bool {
    (0..2).any(|axis| {
        other[axis] >= one[axis] + one[axis + 2] || other[axis] + other[axis + 2] <= one[axis]
    })
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_places_are_maps_of_the_chapter_alone_with_no_random_battles() {
    let pack = pack();
    for id in MAPS {
        let found: Vec<_> = pack.manifest.map.iter().filter(|e| e.id == id).collect();
        assert_eq!(found.len(), 1, "map {id}");
        assert!(applies(&found[0].chapters, CELL), "map {id}");
        for other in [None, Some("trunks"), Some("androids")] {
            assert!(!applies(&found[0].chapters, other), "map {id} is in {other:?}");
        }
        let map = pack.map(found[0]).unwrap().unwrap();
        assert!(map.zones.is_empty(), "map {id}");
        assert_eq!(map.objects.len(), if id == 105 { 2 } else { 0 }, "map {id}");
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn every_door_has_its_other_end() {
    let pack = pack();
    let entry = pack.session_triggers(CELL).find(|e| e.file == TRIGGERS).unwrap();
    let doors = pack.doors(entry).unwrap().unwrap();
    let ways: BTreeSet<(u8, u8)> =
        doors.iter().map(|door| (door.map, door.dest.as_ref().unwrap().map)).collect();
    assert_eq!(ways, BTreeSet::from([(104, 99), (99, 104), (99, 100), (100, 99)]));
    for door in &doors {
        let to = door.dest.as_ref().unwrap();
        for other in doors.iter().filter(|d| d.map == to.map) {
            let [x, y, w, h] = other.rect;
            let held = (x..x + w).contains(&to.x) && (y..y + h).contains(&to.y);
            assert!(!held, "the arrival of the door {:?} is in {:?}", door.rect, other.rect);
        }
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn every_trigger_has_its_scene_and_leaves_the_take_off_places_free() {
    let pack = pack();
    let scenes: BTreeSet<u16> =
        pack.manifest.scene.iter().filter(|s| applies(&s.chapters, CELL)).map(|s| s.id).collect();
    let entry = pack.session_triggers(CELL).find(|e| e.file == TRIGGERS).unwrap();
    let triggers = pack.triggers(entry).unwrap().unwrap();
    for trigger in &triggers {
        assert!(MAPS.contains(&trigger.map), "map {}", trigger.map);
        assert!((180..=209).contains(&trigger.scene), "scene {}", trigger.scene);
        assert!(scenes.contains(&u16::from(trigger.scene)), "scene {}", trigger.scene);
    }
    let doors = pack.doors(entry).unwrap().unwrap();
    for (map, spot) in TAKE_OFFS {
        for rect in triggers
            .iter()
            .filter(|t| t.map == map)
            .map(|t| t.rect)
            .chain(doors.iter().filter(|d| d.map == map).map(|d| d.rect))
        {
            assert!(apart(spot, rect), "map {map}: {rect:?} lies on the take-off place");
        }
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn every_line_of_the_places_has_its_message() {
    let pack = pack();
    let messages: toml::Table = read("text/cell-places2.toml").parse().unwrap();
    let ids: BTreeSet<i64> = messages["message"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_integer().unwrap())
        .collect();
    assert!(ids.iter().all(|id| (3400..=3599).contains(id)));
    let mut used = BTreeSet::new();
    let places = pack
        .manifest
        .scene
        .iter()
        .filter(|s| applies(&s.chapters, CELL) && (180..=209).contains(&s.id));
    for scene in places {
        for line in read(&scene.file).lines() {
            if let Some(rest) = line.trim().strip_prefix("text ") {
                let id: i64 = rest.split_whitespace().next().unwrap().parse().unwrap();
                assert!(ids.contains(&id), "{}: message {id}", scene.file);
                used.insert(id);
            }
        }
    }
    // The people of map 105 speak by their object's message.
    let entry = pack.manifest.map.iter().find(|e| e.id == 105).unwrap();
    used.extend(pack.map(entry).unwrap().unwrap().objects.iter().map(|o| i64::from(o.message)));
    assert_eq!(used, ids, "no line is left unsaid");
}
