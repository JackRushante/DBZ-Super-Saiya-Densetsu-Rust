//! Gingertown and the airfield town of "Perfect Cell" (`examples/story-trunks`): their doors, triggers, lines and shops.
//! Walking in from each cell of a door needs the game's ground: `ssd-game`'s `cell_towns_real_rom` does that.

use ssd_mod::door::Door;
use ssd_mod::shop::Shop;
use ssd_mod::trigger::{Test, Trigger};
use ssd_mod::{Pack, applies};
use std::collections::BTreeSet;
use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
const FILE: &str = "triggers-cell-towns.toml";
/// Each way in: the town, the room behind the door.
/// Gingertown's four emptied homes: the yellow dome (106), the white dome (107), the house with the red roof (108) and the
/// townhouse with the green door (109).
const HOMES: [u8; 4] = [106, 107, 108, 109];
const INSIDE: [(u8, u8); 8] =
    [(91, 92), (91, 93), (91, 106), (91, 107), (91, 108), (91, 109), (96, 97), (96, 98)];
const MAPS: [u8; 10] = [91, 92, 93, 96, 97, 98, 106, 107, 108, 109];

fn pack() -> Pack {
    Pack::open(Path::new(DIR)).unwrap()
}

fn places(pack: &Pack) -> (Vec<Trigger>, Vec<Door>, Vec<Shop>) {
    let entry = pack.manifest.triggers.iter().find(|e| e.file == FILE).expect("the towns' file");
    assert_eq!(entry.chapters, ["cell"]);
    (
        pack.triggers(entry).unwrap().unwrap(),
        pack.doors(entry).unwrap().unwrap(),
        pack.shops(entry).unwrap().unwrap(),
    )
}

fn map_of(pack: &Pack, id: u8) -> ssd_mod::map::PackMap {
    let entry = pack.manifest.map.iter().find(|e| e.id == id && applies(&e.chapters, Some("cell")));
    pack.map(entry.unwrap_or_else(|| panic!("map {id}"))).unwrap().unwrap()
}

/// The numbers of the messages of the chapter.
fn messages(pack: &Pack) -> BTreeSet<u16> {
    let entries = pack.manifest.messages.iter().filter(|e| applies(&e.chapters, Some("cell")));
    entries.flat_map(|e| pack.messages(e).unwrap().unwrap()).map(|m| m.id).collect()
}

/// Whether the two rectangles share a pixel.
fn overlap([ax, ay, aw, ah]: [u16; 4], [bx, by, bw, bh]: [u16; 4]) -> bool {
    ax < bx + bw && bx < ax + aw && ay < by + bh && by < ay + ah
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn every_door_leads_to_its_room_and_every_room_has_its_way_out() {
    let pack = pack();
    let (triggers, doors, _) = places(&pack);
    let ways_in: Vec<_> = doors.iter().filter(|d| !d.back).collect();
    assert_eq!(ways_in.len(), INSIDE.len());
    for (town, room) in INSIDE {
        let way = ways_in.iter().find(|d| d.dest.as_ref().is_some_and(|to| to.map == room));
        let way = way.unwrap_or_else(|| panic!("no way into {room}"));
        assert_eq!(way.map, town);
        let out: Vec<_> = doors.iter().filter(|d| d.map == room).collect();
        assert_eq!(out.len(), 1, "room {room}");
        assert!(out[0].back, "room {room}: the way out leads back to where the party came from");
        // The party arrives beside the way out, not on it.
        let to = way.dest.as_ref().unwrap();
        assert!(
            !overlap(out[0].rect, [to.x, to.y, 1, 1]),
            "room {room}: the arrival is in the door"
        );
    }
    for door in &doors {
        // The arrival bands (100, 110) cross the whole town and run once, on the first walk in.
        // The white dome stands in the square of Cell's scene (105): its door waits for the flag that scene sets.
        let waits = door.conditions.iter().any(|c| c.test == Test::FlagX(101) && !c.negated);
        for trigger in triggers.iter().filter(|t| {
            t.map == door.map && ![100, 110].contains(&t.scene) && !(waits && t.scene == 105)
        }) {
            assert!(!overlap(door.rect, trigger.rect), "scene {} is on a door", trigger.scene);
        }
    }
    for id in MAPS {
        assert!(map_of(&pack, id).zones.is_empty(), "map {id}: no random battles in the towns");
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn every_trigger_has_its_scene_and_every_line_its_message() {
    let pack = pack();
    let (triggers, _, shops) = places(&pack);
    let messages = messages(&pack);
    let mut scenes = BTreeSet::new();
    for trigger in &triggers {
        assert!(MAPS.contains(&trigger.map));
        scenes.insert(u16::from(trigger.scene));
    }
    assert_eq!(scenes, (100..=108).chain(110..=111).chain(112..=119).collect());
    for id in scenes {
        let entry =
            pack.manifest.scene.iter().find(|e| e.id == id && applies(&e.chapters, Some("cell")));
        let entry = entry.unwrap_or_else(|| panic!("scene {id}"));
        pack.scene(entry).unwrap().unwrap();
        let text = std::fs::read_to_string(Path::new(DIR).join(&entry.file)).unwrap();
        for line in text.lines().filter_map(|l| l.trim().strip_prefix("text ")) {
            let number: u16 = line.trim().parse().unwrap();
            assert!(messages.contains(&number), "scene {id}: message {number}");
        }
    }
    for id in MAPS {
        for object in &map_of(&pack, id).objects {
            assert!(messages.contains(&object.message), "map {id}: message {}", object.message);
        }
    }
    for shop in &shops {
        for (_, number) in &shop.own.lines {
            assert!(messages.contains(number), "shop of map {}: message {number}", shop.map);
        }
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn each_emptied_home_has_its_looks_and_between_them_one_capsule_and_a_few_zeni() {
    let pack = pack();
    let (triggers, _, _) = places(&pack);
    let (mut capsules, mut zeni) = (0, 0);
    for map in HOMES {
        let looks: Vec<_> = triggers.iter().filter(|t| t.map == map).collect();
        assert!((1..=2).contains(&looks.len()), "map {map}: {} looks", looks.len());
        assert!(map_of(&pack, map).objects.is_empty(), "map {map}: nobody is left");
        for look in looks {
            let entry = pack
                .manifest
                .scene
                .iter()
                .find(|e| e.id == u16::from(look.scene) && applies(&e.chapters, Some("cell")));
            let text = std::fs::read_to_string(Path::new(DIR).join(&entry.unwrap().file)).unwrap();
            capsules += text.lines().filter(|l| l.trim().starts_with("item.give ")).count();
            zeni += text.lines().filter(|l| l.trim().starts_with("zeni.give ")).count();
        }
    }
    assert_eq!((capsules, zeni), (1, 1));
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_airfields_shop_sells_what_the_empty_one_does_not() {
    let pack = pack();
    let (_, _, shops) = places(&pack);
    assert_eq!(shops.len(), 2);
    let sells = |map: u8| -> BTreeSet<u8> {
        let shop = shops.iter().find(|s| s.map == map).expect("the shop");
        assert!(usize::from(shop.object) < map_of(&pack, map).objects.len());
        assert!((10..=20).contains(&shop.sells.len()), "map {map}: {}", shop.sells.len());
        shop.sells.iter().map(|e| e.object).collect()
    };
    let (empty, kept) = (sells(92), sells(98));
    assert!(kept.difference(&empty).next().is_some());
    assert!(shops.iter().all(|s| s.own.keeperless == (s.map == 92)));
}
