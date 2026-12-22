//! The story of the second part of "Perfect Cell" (`examples/story-trunks`, scenes 210 to 249): every trigger has its
//! scene, every scene its lines, every flag is in its range. The play with the real ROM is
//! `ssd-game/tests/cell_play2_real_rom.rs`.

use ssd_mod::trigger::Test;
use ssd_mod::{Pack, applies};
use std::collections::BTreeSet;
use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
const CELL: Option<&str> = Some("cell");
const TRIGGERS: &str = "triggers-cell-story2.toml";
const SCENES: std::ops::RangeInclusive<u16> = 210..=249;
const LINES: std::ops::RangeInclusive<i64> = 3600..=3999;
/// The story flags of the task (105 to 109), its own (260 to 289), the forms' (220, 221) and the ladder's (225 to 229).
fn mine(flag: u16) -> bool {
    (105..=109).contains(&flag) || (260..=289).contains(&flag) || (220..=229).contains(&flag)
}
/// The places of the flights, one on each outdoor map of the second part: the story's take-off scenes are there.
const TAKE_OFFS: [(u8, [u16; 4], u8); 5] = [
    (101, [336, 672, 64, 32], 224),
    (102, [80, 512, 48, 48], 225),
    (103, [144, 656, 96, 32], 227),
    (104, [480, 336, 64, 32], 215),
    (105, [368, 464, 32, 32], 212),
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

/// The scenes of the chapter in this task's range, with their scripts.
fn story_scenes(pack: &Pack) -> Vec<(u16, String, String)> {
    pack.manifest
        .scene
        .iter()
        .filter(|s| applies(&s.chapters, CELL) && SCENES.contains(&s.id))
        .map(|s| (s.id, s.file.clone(), read(&s.file)))
        .collect()
}

/// The numbers after `command` on the lines of a script that begin with it.
fn operands<'a>(script: &'a str, command: &'a str) -> impl Iterator<Item = Vec<&'a str>> + 'a {
    script.lines().filter_map(move |line| {
        let rest = line.split('#').next()?.trim().strip_prefix(command)?;
        rest.starts_with(' ').then(|| rest.split([',', ' ']).filter(|w| !w.is_empty()).collect())
    })
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn every_trigger_has_its_scene_and_the_take_off_places_have_theirs() {
    let pack = pack();
    let scenes: BTreeSet<u16> = story_scenes(&pack).iter().map(|s| s.0).collect();
    let entry = pack.session_triggers(CELL).find(|e| e.file == TRIGGERS).unwrap();
    let triggers = pack.triggers(entry).unwrap().unwrap();
    for trigger in &triggers {
        assert!(SCENES.contains(&u16::from(trigger.scene)), "scene {}", trigger.scene);
        assert!(scenes.contains(&u16::from(trigger.scene)), "scene {}", trigger.scene);
        assert!((99..=105).contains(&trigger.map), "map {}", trigger.map);
    }
    for (map, spot, scene) in TAKE_OFFS {
        let held: Vec<_> = triggers.iter().filter(|t| t.map == map && t.rect == spot).collect();
        assert_eq!(held.len(), 1, "map {map}: one trigger on the take-off place");
        assert_eq!(held[0].scene, scene);
        assert!(held[0].conditions.is_empty(), "a take-off has no condition: its scene decides");
        // The story's own triggers stand off the place, or they would start the window.
        for other in triggers.iter().filter(|t| t.map == map && t.rect != spot) {
            assert!(
                apart(spot, other.rect),
                "map {map}: {:?} lies on the take-off place",
                other.rect
            );
        }
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn every_scene_has_its_lines_and_no_line_is_left_unsaid() {
    let pack = pack();
    let messages: toml::Table = read("text/cell-story2.toml").parse().unwrap();
    let ids: BTreeSet<i64> = messages["message"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_integer().unwrap())
        .collect();
    assert!(ids.iter().all(|id| LINES.contains(id)), "the ids of the task");
    let mut used = BTreeSet::new();
    // The first part's last scene (87) is the passage and says its own line; the take-offs of the old places say theirs.
    let mut files: Vec<(String, String)> =
        story_scenes(&pack).into_iter().map(|(_, file, script)| (file, script)).collect();
    for old in [
        "scenes/083-cell-leave-gingertown.scene",
        "scenes/084-cell-leave-lab.scene",
        "scenes/085-cell-leave-canyon.scene",
        "scenes/086-cell-leave-airfield.scene",
        "scenes/087-cell-slice-end.scene",
    ] {
        files.push((old.to_owned(), read(old)));
    }
    for (file, script) in &files {
        for command in ["text", "choose"] {
            for operands in operands(script, command) {
                let id: i64 = operands[0].parse().unwrap();
                if (2400..2500).contains(&id) {
                    continue; // slice 1's own lines (the old take-offs)
                }
                assert!(ids.contains(&id), "{file}: message {id}");
                used.insert(id);
            }
        }
    }
    assert_eq!(used, ids, "no line is left unsaid");
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn every_scene_jumps_to_scenes_and_maps_the_chapter_has() {
    let pack = pack();
    let all: BTreeSet<u16> =
        pack.manifest.scene.iter().filter(|s| applies(&s.chapters, CELL)).map(|s| s.id).collect();
    let maps: BTreeSet<u8> =
        pack.manifest.map.iter().filter(|m| applies(&m.chapters, CELL)).map(|m| m.id).collect();
    for (_, file, script) in story_scenes(&pack) {
        // `scene <name>:` is the script's own header: only a number is a jump.
        for operands in operands(&script, "scene").filter(|o| o[0].parse::<u16>().is_ok()) {
            let id: u16 = operands[0].parse().unwrap();
            assert!(all.contains(&id), "{file}: scene {id}");
        }
        for operands in operands(&script, "gomap") {
            let map: u8 = operands[1].parse().unwrap();
            assert!(maps.contains(&map), "{file}: map {map}");
        }
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn every_flag_is_in_its_range() {
    let pack = pack();
    for (_, file, script) in story_scenes(&pack) {
        for command in ["flagx.set", "flagx.clear"] {
            for operands in operands(&script, command) {
                let flag: u16 = operands[0].parse().unwrap();
                assert!(mine(flag), "{file}: {command} {flag}");
            }
        }
        for operands in operands(&script, "flagx.if") {
            let flag: u16 = operands[0].parse().unwrap();
            assert!(mine(flag) || flag == 104, "{file}: flagx.if {flag}");
        }
    }
    let entry = pack.session_triggers(CELL).find(|e| e.file == TRIGGERS).unwrap();
    for trigger in pack.triggers(entry).unwrap().unwrap() {
        for condition in &trigger.conditions {
            if let Test::FlagX(flag) = condition.test {
                assert!(mine(flag) || flag == 104, "trigger on map {}: flag {flag}", trigger.map);
            }
        }
    }
    let room: toml::Table = read("triggers-cell-room.toml").parse().unwrap();
    for ladder in room["ladder"].as_array().unwrap() {
        for trial in ladder["trial"].as_array().unwrap() {
            if let Some(flag) = trial.get("flag") {
                assert!(mine(flag.as_integer().unwrap() as u16), "ladder flag {flag}");
            }
        }
    }
}

#[test]
fn the_ladder_has_the_four_phantoms_and_the_two_partners() {
    let room: toml::Table = read("triggers-cell-room.toml").parse().unwrap();
    let ladders = room["ladder"].as_array().unwrap();
    assert_eq!(ladders.len(), 1);
    let groups: Vec<i64> = ladders[0]["trial"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["group"].as_integer().unwrap())
        .collect();
    assert_eq!(groups, [180, 181, 182, 183, 191, 192]);
    // The scene runs each trial of the ladder, and puts one partner alone in the party for each of the last two.
    let script = read("scenes/217-room-trials.scene");
    let trials: Vec<_> = operands(&script, "trial").collect();
    let wanted: BTreeSet<&str> = ["1", "2", "3", "4", "5", "6"].into();
    assert_eq!(trials.iter().map(|t| t[1]).collect::<BTreeSet<_>>(), wanted);
    assert!(trials.iter().all(|t| t[0] == "1"));
    // The forms' flags are set by that scene alone.
    for flag in ["220", "221"] {
        assert!(operands(&script, "flagx.set").any(|o| o[0] == flag), "flag {flag}");
    }
}

#[test]
fn the_story_ends_the_chapter_with_the_party_back_and_goku_and_gohan_in_the_room() {
    let script = read("scenes/230-coast-perfect-cell.scene");
    let lines: Vec<&str> = script.lines().map(str::trim).collect();
    let back = lines.iter().position(|l| *l == "party.back").unwrap();
    let complete = lines.iter().position(|l| *l == "chapter.complete").unwrap();
    assert!(back < complete);
    assert!(lines[back..complete].contains(&"leave goku"));
    assert!(lines[back..complete].contains(&"leave gohan"));
    // The first part's temporary end is gone: the passage goes on to Kame House.
    let passage = read("scenes/087-cell-slice-end.scene");
    assert!(passage.contains("scene 210") && !passage.contains("chapter."));
}
