//! "Perfect Cell" round Gero's lab (`examples/story-trunks`): the maps of the lab's route, the basement and the canyon,
//! their doors, triggers, scenes, lines and random battles. The walk with the real ROM is
//! `ssd-game/tests/cell_lab_real_rom.rs`.

use ssd_mod::map::NEW_BLOCK_BASE;
use ssd_mod::{Pack, applies};
use std::collections::BTreeSet;
use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
const CELL: Option<&str> = Some("cell");
const MAPS: [u8; 7] = [67, 68, 69, 77, 78, 94, 95];

fn pack() -> Pack {
    Pack::open(Path::new(DIR)).unwrap()
}

fn read(file: &str) -> String {
    std::fs::read_to_string(Path::new(DIR).join(file)).unwrap_or_else(|e| panic!("{file}: {e}"))
}

fn map_file(pack: &Pack, id: u8, chapter: Option<&str>) -> String {
    let found: Vec<_> = pack
        .manifest
        .map
        .iter()
        .filter(|entry| entry.id == id && applies(&entry.chapters, chapter))
        .collect();
    assert_eq!(found.len(), 1, "map {id} of {chapter:?}");
    found[0].file.clone()
}

fn scenes(pack: &Pack) -> BTreeSet<u16> {
    let cell = pack.manifest.scene.iter().filter(|s| applies(&s.chapters, CELL));
    cell.map(|s| s.id).collect()
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_lab_the_basement_and_the_canyon_are_maps_of_the_chapter() {
    let pack = pack();
    for id in MAPS {
        map_file(&pack, id, CELL);
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_copies_of_the_androids_maps_are_the_same_ground() {
    let pack = pack();
    for id in [67, 68, 69, 77, 78] {
        // The metatile of each cell, block by block of the grid.
        let ground = |chapter| {
            let entry = map_file(&pack, id, Some(chapter));
            let entry = pack.manifest.map.iter().find(|e| e.file == entry).unwrap();
            let map = pack.map(entry).unwrap().unwrap();
            let cells: Vec<u16> = map
                .grid
                .iter()
                .flat_map(|&block| map.blocks[usize::from(block - NEW_BLOCK_BASE)].cells.clone())
                .collect();
            (cells, map.field_set)
        };
        let (cell, androids) = (ground("cell"), ground("androids"));
        assert_eq!((cell.0.len(), &cell.1), (androids.0.len(), &androids.1), "map {id}");
        let differing = cell.0.iter().zip(&androids.0).filter(|(a, b)| a != b).count();
        // The stairwell down to the basement is in map 78 of this chapter alone: 2 x 3 cells.
        assert_eq!(differing, if id == 78 { 6 } else { 0 }, "map {id}");
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_random_battles_are_the_escaped_creatures() {
    let pack = pack();
    for id in MAPS {
        let file = map_file(&pack, id, CELL);
        let entry = pack.manifest.map.iter().find(|e| e.file == file).unwrap();
        let map = pack.map(entry).unwrap().unwrap();
        let wanted: [u8; 8] = if id == 94 {
            [170, 171, 172, 173, 174, 175, 176, 177]
        } else if id == 95 {
            // The canyon: the stronger picks of the lab's route and the weaker ones of the basement.
            [166, 167, 168, 169, 170, 171, 172, 174]
        } else {
            [162, 163, 164, 165, 166, 167, 168, 169]
        };
        // The room of the androids has no battles.
        assert_eq!(map.zones.is_empty(), id == 69, "map {id}");
        assert!(map.zones.iter().all(|zone| zone.groups == wanted), "map {id}");
        assert!(map.objects.is_empty(), "map {id}: nobody of the other chapter");
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_ways_go_from_the_mountains_to_the_basement_and_back() {
    let pack = pack();
    let entry = pack.session_triggers(CELL).find(|e| e.file == "triggers-cell-lab.toml").unwrap();
    let doors = pack.doors(entry).unwrap().unwrap();
    let ways: BTreeSet<(u8, u8)> =
        doors.iter().map(|door| (door.map, door.dest.as_ref().unwrap().map)).collect();
    for (a, b) in [(67, 68), (68, 77), (77, 78), (78, 69), (78, 94)] {
        assert!(ways.contains(&(a, b)) && ways.contains(&(b, a)), "{a} and {b}");
    }
    // The embryo's room: in by the sealed door, which the computer opens, and out again.
    let inside: Vec<_> =
        doors.iter().filter(|d| d.map == 94 && d.dest.as_ref().unwrap().map == 94).collect();
    assert_eq!(inside.len(), 2);
    assert_eq!(inside.iter().filter(|d| d.locked_scene == Some(144)).count(), 1);
    // Nobody is set down inside a door.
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
fn every_scene_started_exists_and_the_flight_mouths_have_no_trigger() {
    let pack = pack();
    let scenes = scenes(&pack);
    let entry = pack.session_triggers(CELL).find(|e| e.file == "triggers-cell-lab.toml").unwrap();
    let triggers = pack.triggers(entry).unwrap().unwrap();
    for trigger in &triggers {
        assert!(MAPS.contains(&trigger.map), "map {}", trigger.map);
        assert!(scenes.contains(&u16::from(trigger.scene)), "scene {}", trigger.scene);
        assert!((140..=179).contains(&trigger.scene), "scene {}", trigger.scene);
    }
    for door in pack.doors(entry).unwrap().unwrap() {
        assert!(door.locked_scene.is_none_or(|scene| scenes.contains(&u16::from(scene))));
    }
    // Map 67 and map 95 are left and reached by flight at their south mouths.
    for (map, [x, y, w, h]) in [(67_u8, [96_u16, 736, 64, 32]), (95, [176, 736, 128, 32])] {
        for trigger in triggers.iter().filter(|t| t.map == map) {
            let [a, b, c, d] = trigger.rect;
            assert!(a >= x + w || a + c <= x || b >= y + h || b + d <= y, "map {map}: {trigger:?}");
        }
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn every_line_of_the_scenes_has_its_message() {
    let pack = pack();
    let messages: toml::Table = read("text/cell-lab.toml").parse().unwrap();
    let ids: BTreeSet<i64> = messages["message"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_integer().unwrap())
        .collect();
    assert!(ids.iter().all(|id| (2900..=3299).contains(id)));
    let mut used = BTreeSet::new();
    for scene in pack
        .manifest
        .scene
        .iter()
        .filter(|s| applies(&s.chapters, CELL) && (140..=179).contains(&s.id))
    {
        for line in read(&scene.file).lines() {
            if let Some(rest) = line.trim().strip_prefix("text ") {
                let id: i64 = rest.split_whitespace().next().unwrap().parse().unwrap();
                assert!(ids.contains(&id), "{}: message {id}", scene.file);
                used.insert(id);
            }
        }
    }
    assert_eq!(used, ids, "no line is left unsaid");
}

#[test]
fn the_basement_and_the_canyon_end_in_the_storys_flags() {
    let guardian = read("scenes/142-basement-guardian.scene");
    for line in ["battle guardian, $00, won", "item.give plans", "flagx.set 102"] {
        assert!(guardian.contains(line), "{line}");
    }
    let canyon = read("scenes/150-canyon-vegeta.scene");
    let order =
        ["battle.until 50", "battle.with.lose trunks, sparring", "join vegeta", "flagx.set 103"];
    let at: Vec<usize> =
        order.iter().map(|l| canyon.find(l).unwrap_or_else(|| panic!("{l}"))).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]));
}
