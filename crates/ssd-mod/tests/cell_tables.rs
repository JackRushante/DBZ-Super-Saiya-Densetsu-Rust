//! The tables of the first slice of "Perfect Cell" (`examples/story-trunks/cell-tables.toml`).

use ssd_mod::tables::{Compiled, GROUP_LOOT_AT, NO_PRICE};
use ssd_mod::{Family, Pack, applies};
use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");

/// The eight picks of the random zones: the lab's route and Gero's basement.
const LAB: [u8; 8] = [162, 163, 164, 165, 166, 167, 168, 169];
const BASEMENT: [u8; 8] = [170, 171, 172, 173, 174, 175, 176, 177];
const CELL: u8 = 126;
const LARVA: u8 = 127;
const CHRYSALIS: u8 = 128;
const WINGED: u8 = 129;

fn session(session: Option<&str>) -> Vec<Compiled> {
    let pack = Pack::open(Path::new(DIR)).unwrap();
    pack.manifest
        .tables
        .iter()
        .filter(|entry| applies(&entry.chapters, session))
        .flat_map(|entry| pack.tables(entry).unwrap().unwrap())
        .collect()
}

/// The text of `cell-tables.toml` as TOML.
fn rows(table: &str, id: u8) -> toml::Table {
    let text = std::fs::read_to_string(Path::new(DIR).join("cell-tables.toml")).unwrap();
    let all: toml::Table = text.parse().unwrap();
    all[table]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row.as_table().unwrap())
        .find(|row| row["id"].as_integer() == Some(i64::from(id)))
        .unwrap_or_else(|| panic!("{table} {id}"))
        .clone()
}

fn number(row: &toml::Table, key: &str) -> i64 {
    row.get(key).and_then(toml::Value::as_integer).unwrap_or(0)
}

fn commands(unit: u8) -> Vec<(u8, i64)> {
    rows("unit", unit)["command"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c.as_table().unwrap())
        .map(|c| (number(c, "id") as u8, number(c, "factor")))
        .collect()
}

fn units_of(slots: &[Compiled], group: u8) -> Vec<u8> {
    let found = slots.iter().find(|s| s.family == Family::Group && s.id == u16::from(group));
    let bytes = &found.unwrap_or_else(|| panic!("group {group}")).bytes;
    bytes.iter().copied().filter(|&unit| unit != 0xFF).collect()
}

#[test]
fn cell_regenerates_and_his_three_special_moves_carry_their_rules() {
    // 1 percent a round: with more, the airfield's fight went past twelve rounds with Auto's choice.
    assert_eq!(number(&rows("unit", CELL), "regenerates"), 1);
    let ids: Vec<u8> = commands(CELL).iter().map(|c| c.0).collect();
    // The blow, the Tail, the Solar Flare and the Kamehameha (the original's attack 5).
    assert_eq!(ids, [0, 84, 85, 5]);
    let tail = rows("attack", 84);
    assert_eq!((number(&tail, "drain_hp"), number(&tail, "drain_ki")), (50, 30));
    let flare = rows("attack", 85);
    assert_eq!(flare["stun"].as_bool(), Some(true));
    assert_eq!(number(&flare, "animation_like"), 4, "the original's Solar Flare");
    assert!(commands(CELL)[2].1 <= 1, "the flare hardly hurts");
    assert!(commands(CELL)[3].1 > commands(CELL)[1].1, "the Kamehameha is his strong move");
}

#[test]
fn the_creatures_have_their_order_of_strength() {
    let [larva, chrysalis, winged] = [LARVA, CHRYSALIS, WINGED].map(|unit| rows("unit", unit));
    let of = |key| [number(&larva, key), number(&chrysalis, key), number(&winged, key)];
    let [l, c, w] = of("bp");
    assert!(l < c && c < w, "battle power");
    let [l, c, w] = of("defence");
    assert!(c > l && c > w, "the chrysalis' shell");
    let [l, c, w] = of("tie");
    assert!(c < l && c < w && w > l, "the chrysalis is slow, the insect fast");
    // A random battle uses slot 0 alone: the insect's slot 0 is its sting, which drains a little HP.
    let first = [LARVA, CHRYSALIS, WINGED].map(|unit| commands(unit)[0]);
    assert!(first[1].1 < first[0].1 && first[0].1 < first[2].1, "{first:?}");
    assert_eq!(first[2].0, 86);
    assert_eq!(number(&rows("attack", 86), "drain_hp"), 25);
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn every_group_of_the_slice_names_units_of_the_cell_session() {
    let slots = session(Some("cell"));
    let known =
        |unit: u8| slots.iter().any(|s| s.family == Family::Unit && s.id == u16::from(unit));
    assert_eq!(units_of(&slots, 159), [CELL]);
    assert_eq!(units_of(&slots, 160), [130, CHRYSALIS, CHRYSALIS]);
    assert_eq!(units_of(&slots, 161), [131]);
    for group in (159..=177).collect::<Vec<u8>>() {
        for unit in units_of(&slots, group) {
            assert!(known(unit), "group {group}: unit {unit}");
        }
    }
    for other in [None, Some("trunks"), Some("androids")] {
        assert!(!session(other).iter().any(|s| s.family == Family::Group && s.id >= 159));
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_random_picks_have_the_originals_shares_and_the_basement_more_insects() {
    let slots = session(Some("cell"));
    let insects = |picks: [u8; 8]| {
        let mut sizes: Vec<usize> = picks.iter().map(|&g| units_of(&slots, g).len()).collect();
        sizes.sort_unstable();
        assert_eq!(sizes, [1, 2, 2, 3, 3, 4, 4, 5], "{picks:?}");
        let rules = |g: u8| {
            slots.iter().find(|s| s.family == Family::GroupRules && s.id == u16::from(g)).unwrap()
        };
        for group in picks {
            assert_eq!(rules(group).bytes[GROUP_LOOT_AT as usize], 60, "group {group}");
        }
        picks.iter().flat_map(|&g| units_of(&slots, g)).filter(|&u| u == WINGED).count()
    };
    assert!(insects(BASEMENT) > 2 * insects(LAB));
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn object_47_is_a_story_object_of_the_cell_session_alone() {
    let find = |name| session(name).into_iter().find(|s| s.family == Family::Object && s.id == 47);
    let plans = find(Some("cell")).expect("Gero's plans");
    assert_eq!(plans.bytes[0], 0x24, "never used from the menu, never thrown away");
    assert_eq!(plans.bytes[1], NO_PRICE);
    assert!(!ssd_mod::loot::in_pool(47, Some(plans.bytes[0])), "never dropped");
    for other in [None, Some("trunks"), Some("androids")] {
        assert!(find(other).is_none(), "{other:?}");
    }
}

/// A pack unit without a face of its own is portrayed by the unit it borrows its picture from.
#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn every_enemy_of_the_cell_session_has_its_own_battle_face() {
    let pack = Pack::open(Path::new(DIR)).unwrap();
    let missing: Vec<u8> = session(Some("cell"))
        .iter()
        .filter(|slot| slot.family == Family::Group)
        .flat_map(|slot| slot.bytes.iter().copied().filter(|&unit| unit != 0xFF && unit >= 105))
        .filter(|&unit| {
            !pack.manifest.face.iter().any(|f| f.id == unit && applies(&f.chapters, Some("cell")))
        })
        .collect();
    assert!(missing.is_empty(), "units without a face: {missing:?}");
}

/// The insect borrows the poses of a unit the original fights alone: only a formation's centre draws them, which is the
/// first unit of a group of one, three or five.
#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_winged_insect_stands_only_in_the_centre_of_a_formation() {
    let slots = session(Some("cell"));
    for group in 159..=177_u8 {
        let units = units_of(&slots, group);
        let at: Vec<usize> = (0..units.len()).filter(|&n| units[n] == WINGED).collect();
        assert!(at.is_empty() || (at == [0] && units.len() % 2 == 1), "group {group}: {units:?}");
    }
}

// Slice 2: the islands, the Room's last trials, Super Vegeta's fight and the perfect Cell.

const SECOND: u8 = 138;
const PERFECT: u8 = 139;

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_groups_of_slice_2_are_the_fights_of_the_story() {
    let slots = session(Some("cell"));
    let wanted: [(u8, u8); 10] = [
        (184, 118),
        (185, 142),
        (186, 143),
        (187, 144),
        (188, SECOND),
        (189, PERFECT),
        (190, PERFECT),
        (191, 141),
        (192, 140),
        (193, 143),
    ];
    for (group, unit) in wanted {
        assert_eq!(units_of(&slots, group), [unit], "group {group}");
    }
    for other in [None, Some("trunks"), Some("androids")] {
        assert!(!session(other).iter().any(|s| s.family == Family::Group && s.id >= 184));
    }
}

#[test]
fn cell_has_his_forms_rules_and_the_heroes_moves() {
    let ids = |unit| commands(unit).iter().map(|c| c.0).collect::<Vec<u8>>();
    // The second form keeps the drain and the regeneration; the perfect one regenerates and has no tail.
    // His Kamehameha and Destructo Disk are rows of the chapter (128, 129): the pictures of the second and the perfect
    // Cell have no frames for the charge of the original attacks.
    assert_eq!(ids(SECOND), [0, 84, 128, 129]);
    assert_eq!(ids(PERFECT), [0, 128, 129, 125, 126]);
    for unit in [142, 143, 144, PERFECT] {
        assert!(number(&rows("unit", unit), "regenerates") >= 5, "unit {unit}");
    }
    // The second form's boss fight is made for five to eight rounds: a little, so that blows are not undone.
    assert!(number(&rows("unit", SECOND), "regenerates") >= 1);
    // The first form on the islands can change by itself (`next_form`) or from an interlude (`battle.form`).
    assert_eq!(number(&rows("unit", 143), "next_form"), i64::from(SECOND));
    assert_eq!(number(&rows("unit", 142), "next_form"), 0);
    // The perfect Cell outlasts any one fighter.
    let perfect = rows("unit", PERFECT);
    assert!(number(&perfect, "hp") * number(&perfect, "regenerates") / 100 >= 2000);
}

#[test]
fn the_moves_of_slice_2_are_in_the_lists_of_those_who_use_them() {
    let ids = |unit| commands(unit).iter().map(|c| c.0).collect::<Vec<u8>>();
    assert_eq!(ids(132), [0, 1, 28, 121, 122], "Super Vegeta");
    assert_eq!(ids(133), [0, 69, 127], "Ultra Trunks");
    assert_eq!(ids(125), [0, 79, 82, 124], "Android 16");
    assert_eq!(ids(11), [120], "Tien, after his own");
    assert_eq!(ids(121), [123], "Piccolo, after the fusion's own");
    for (attack, name) in
        [(123, "Hellzone"), (124, "Hell's Flash"), (125, "Special Beam"), (126, "Kikoho")]
    {
        assert_eq!(rows("attack", attack)["name"].as_str(), Some(name));
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_lists_added_to_other_files_units_are_in_the_cell_session_alone() {
    let appends = |name| {
        session(name)
            .iter()
            .filter(|s| s.family == Family::CommandAppend && [11, 121].contains(&s.id))
            .count()
    };
    assert_eq!(appends(Some("cell")), 2);
    for other in [None, Some("trunks"), Some("androids")] {
        assert_eq!(appends(other), 0, "{other:?}");
    }
}

#[test]
fn the_moves_of_slice_2_say_their_own_names() {
    // A move that borrows an animation says the borrowed move's line unless it has its own, which must end the way the
    // original's do (`{auto}`): without it the battle stops there.
    let text = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../examples/story-trunks/text/cell-moves.toml"),
    )
    .unwrap()
    .parse::<toml::Table>()
    .unwrap();
    let lines = text["message"].as_array().unwrap();
    for attack in [120, 121, 122, 123, 124, 125, 126, 127, 128, 129] {
        let id = number(&rows("attack", attack), "announce");
        let line = lines
            .iter()
            .find(|m| m["id"].as_integer() == Some(id))
            .unwrap_or_else(|| panic!("message {id}"));
        let page = line["pages"].as_array().unwrap()[0].as_array().unwrap();
        let last = page.last().and_then(toml::Value::as_str).unwrap();
        assert!(last.ends_with("{auto}"), "attack {attack}: {last}");
        let name = rows("attack", attack)["name"].as_str().unwrap().to_owned();
        assert!(
            last.contains(name.split(' ').next().unwrap()) || attack == 123,
            "attack {attack}: {last}"
        );
    }
}
