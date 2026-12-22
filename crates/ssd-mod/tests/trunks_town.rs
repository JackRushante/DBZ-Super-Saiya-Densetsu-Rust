//! The town of "The Boy from the Future" (`examples/story-trunks`, maps 86 to 88): its people, shop, house and scenes.

use ssd_mod::Pack;
use ssd_mod::door::Door;
use ssd_mod::home::{bring_home, open_quarters};
use ssd_mod::map::PackMap;
use ssd_mod::trigger::{Condition, Test, Trigger};
use std::collections::BTreeSet;
use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");
const TOWN: u8 = 86;
const SHOP: u8 = 87;
const HOUSE: u8 = 88;
/// Set once Trunks has left: the town's people are back home.
const OVER: u16 = 69;

fn pack() -> Pack {
    Pack::open(Path::new(DIR)).unwrap()
}

fn map_of(pack: &Pack, id: u8) -> PackMap {
    let entry = pack.manifest.map.iter().find(|entry| entry.id == id).expect("the map");
    pack.map(entry).unwrap().unwrap()
}

fn source(pack: &Pack, scene: u16) -> String {
    let entry = pack.manifest.scene.iter().find(|entry| entry.id == scene);
    let entry = entry.unwrap_or_else(|| panic!("scene {scene}"));
    let text = std::fs::read_to_string(Path::new(DIR).join(&entry.file)).unwrap();
    let code = text.lines().map(|line| line.split('#').next().unwrap().trim());
    code.collect::<Vec<_>>().join("\n")
}

fn triggers_of(pack: &Pack) -> Vec<Trigger> {
    let files = pack.manifest.triggers.iter();
    files.flat_map(|entry| pack.triggers(entry).unwrap().unwrap()).collect()
}

fn doors_of(pack: &Pack) -> Vec<Door> {
    let files = pack.manifest.triggers.iter();
    files.flat_map(|entry| pack.doors(entry).unwrap().unwrap()).collect()
}

fn off(flag: u16) -> Condition {
    Condition { test: Test::FlagX(flag), negated: true }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_town_starts_with_the_streak_and_closes_its_west_road() {
    let pack = pack();
    let triggers = triggers_of(&pack);
    let of = |scene: u8| {
        let mut found = triggers.iter().filter(|t| t.scene == scene);
        let trigger = found.next().unwrap_or_else(|| panic!("a trigger of scene {scene}"));
        assert!(found.next().is_none(), "one trigger of scene {scene}");
        assert_eq!(trigger.map, TOWN, "scene {scene}");
        trigger
    };
    // On arrival, once; never to a party past the huge ki (a save that walks back to the town).
    assert_eq!(
        of(148).rect,
        [368, 376, 32, 32],
        "round the start only, or it holds the other triggers"
    );
    assert_eq!(of(148).conditions, [off(65), off(1)]);
    assert_eq!(of(156).conditions, [off(73)]);
    assert_eq!(of(159).rect[0], 0, "the west edge");
    assert_eq!(of(159).conditions, []);

    let streak = source(&pack, 148);
    assert!(streak.contains("const town_streak = 26") && streak.contains("still town_streak,"));
    assert!(streak.contains("flagx.set 65"));
    let capsule = source(&pack, 156);
    for line in ["item.room 1,", "item.give 41", "flagx.set 73"] {
        assert!(capsule.contains(line), "156: {line}");
    }
    assert!(capsule.find("item.room") < capsule.find("item.give"));
    let rest = source(&pack, 157);
    assert!(rest.contains("party.restore") && rest.contains("flagx.set 74"));
    assert!(rest.contains("flagx.if 74") && rest.contains(&format!("flagx.if {OVER}")));
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_town_has_its_people_before_and_after_the_end() {
    let pack = pack();
    let town = map_of(&pack, TOWN);
    let records = |keep: &dyn Fn(Option<u16>, Option<u16>) -> bool| {
        let mut found: Vec<u8> = town
            .objects
            .iter()
            .filter(|object| keep(object.shown_if, object.hidden_if))
            .map(|object| object.object)
            .collect();
        found.sort_unstable();
        found
    };
    // A policeman, a bus driver, a boy and an old man (record 16) and a woman (17), then the same back home.
    assert_eq!(
        records(&|shown, hidden| shown.is_none() && hidden == Some(OVER)),
        [16, 16, 16, 16, 17]
    );
    assert_eq!(
        records(&|shown, hidden| shown == Some(OVER) && hidden.is_none()),
        [16, 16, 16, 16, 17]
    );
    assert_eq!(town.objects.len(), 10);

    let shop: Vec<u8> = map_of(&pack, SHOP).objects.iter().map(|object| object.object).collect();
    assert_eq!(shop, [16]);
    let house = map_of(&pack, HOUSE);
    assert_eq!(house.objects[0].object, 17, "the mother, there before and after");
    assert_eq!((house.objects[0].shown_if, house.objects[0].hidden_if), (None, None));
    assert_eq!(house.objects.len(), 3, "and her son, with a line before and after");
    for id in [TOWN, SHOP, HOUSE] {
        assert!(map_of(&pack, id).zones.is_empty(), "map {id}: no battle in the town");
    }

    // Every line the maps and the scenes of the town show is in the town's own file, ids 1200 to 1269.
    let entry = pack.manifest.messages.iter().find(|e| e.file == "text/trunks-town.toml").unwrap();
    let ids: BTreeSet<u16> =
        pack.messages(entry).unwrap().unwrap().iter().map(|message| message.id).collect();
    assert!(ids.iter().all(|id| (1200..=1269).contains(id)), "{ids:?}");
    let mut used: BTreeSet<u16> = [TOWN, HOUSE]
        .iter()
        .flat_map(|&id| map_of(&pack, id).objects)
        .map(|object| object.message)
        .collect();
    used.extend(map_of(&pack, SHOP).objects.iter().map(|object| object.message));
    for scene in [148, 156, 157, 159] {
        for line in source(&pack, scene).lines() {
            if let Some(id) = line.strip_prefix("text ") {
                used.insert(id.trim().parse().unwrap());
            }
        }
    }
    assert!(used.is_subset(&ids), "{used:?} in {ids:?}");
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_town_has_a_shop_like_the_country_store_and_a_house_to_rest_in() {
    let pack = pack();
    let shops: Vec<_> = pack
        .manifest
        .triggers
        .iter()
        .flat_map(|entry| pack.shops(entry).unwrap().unwrap_or_default())
        .collect();
    let of = |map: u8| shops.iter().find(|shop| shop.map == map).expect("the shop");
    let (town, country) = (of(SHOP), of(74));
    assert_eq!(town.object, 0);
    assert_eq!(town.sells, country.sells, "map 74's list");
    assert_eq!(town.buys.len(), 1);

    let machines: Vec<_> = pack
        .manifest
        .triggers
        .iter()
        .flat_map(|entry| pack.capsule(entry).unwrap().unwrap().machines)
        .filter(|machine| machine.map == HOUSE)
        .collect();
    assert_eq!(machines.len(), 1);
    assert_eq!((machines[0].object, machines[0].scene), (0, 157), "talking to the mother");
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_towns_figures_are_townsfolk_in_this_chapter_too() {
    let pack = pack();
    let civilians = |art: &str| {
        let found: Vec<_> = pack
            .manifest
            .pose_variant
            .iter()
            .filter(|entry| entry.art == art && entry.chapters.iter().any(|c| c == "trunks"))
            .collect();
        assert_eq!(found.len(), 1, "{art}: one picture in the chapter");
        // One picture for both chapters: the townsfolk's.
        assert!(found[0].chapters.iter().any(|c| c == "androids"), "{art}: {}", found[0].file);
    };
    // Records 16 and 17 of map 9's sprites.
    for frame in ["001", "002", "010", "011"] {
        civilians(&format!("field-frieza-force-{frame}"));
    }
    // The clerk's portrait.
    let clerk = pack.manifest.face.iter().find(|face| face.id == 175).unwrap();
    assert!(clerk.chapters.iter().any(|chapter| chapter == "trunks"));
    // The bus and the capsule of the back alley.
    for (file, when) in [("town-bus.png", None), ("capsule.png", Some("not flagx 73"))] {
        let prop = pack
            .manifest
            .map_prop
            .iter()
            .find(|prop| prop.map == TOWN && prop.file.ends_with(file));
        let prop = prop.unwrap_or_else(|| panic!("{file}"));
        assert_eq!(prop.when.first().map(String::as_str), when, "{file}");
    }
}

/// The ground the leader walks from `from` on map `id`, over the open 8 x 8 quarters.
fn walked(rom: &[u8], pack: &Pack, id: u8, from: (u16, u16)) -> impl Fn(i32, i32) -> bool {
    let (width, open) = open_quarters(rom, pack, id).expect("the map");
    let start = usize::from(from.1) / 8 * width + usize::from(from.0) / 8;
    assert!(open[start], "map {id}: {from:?} is not open ground");
    let mut reached = vec![false; open.len()];
    reached[start] = true;
    let mut next = vec![start];
    while let Some(at) = next.pop() {
        let (x, y) = (at % width, at / width);
        let around = [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)];
        for (x, y) in around {
            let there = y.wrapping_mul(width).wrapping_add(x);
            if x < width && there < open.len() && open[there] && !reached[there] {
                reached[there] = true;
                next.push(there);
            }
        }
    }
    move |x: i32, y: i32| {
        let (Ok(x), Ok(y)) = (usize::try_from(x / 8), usize::try_from(y / 8)) else { return false };
        x < width && reached.get(y * width + x) == Some(&true)
    }
}

fn holds(ground: &impl Fn(i32, i32) -> bool, [x, y, w, h]: [u16; 4]) -> bool {
    (y..y + h).step_by(8).any(|y| (x..x + w).step_by(8).any(|x| ground(i32::from(x), i32::from(y))))
}

/// From a new start the town is walked: every door, trigger and person; the shop and the house are gone into and left;
/// a save made in the house keeps its place; and the east road leads to the wasteland.
///
/// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-mod -- --ignored`.
#[test]
#[ignore = "needs SSD_ROM_PATH"]
fn the_trunks_town_is_walked_from_a_new_start() {
    let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
    let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
    let pack = pack();
    let doors = doors_of(&pack);
    let triggers = triggers_of(&pack);
    let chapter = pack.chapters(&pack.manifest.chapters[0]).unwrap().unwrap().remove(0);
    let inside = |[x, y, w, h]: [u16; 4], (px, py): (u16, u16)| {
        (x..x + w).contains(&px) && (y..y + h).contains(&py)
    };

    assert_eq!(chapter.map, TOWN);
    let start = (chapter.leader.x, chapter.leader.y);
    // The start, the way back from the wasteland, and the ground before each of the two buildings.
    let way = |from: u8, to: u8| {
        let door = doors.iter().find(|d| d.map == from && d.dest.is_some_and(|at| at.map == to));
        door.unwrap_or_else(|| panic!("a door of map {from} to {to}"))
    };
    let mut arrivals = vec![start, (632, 392)];
    for room in [SHOP, HOUSE] {
        let out = way(room, TOWN).dest.unwrap();
        arrivals.push((out.x, out.y));
    }
    for from in arrivals {
        let ground = walked(&rom, &pack, TOWN, from);
        for door in doors.iter().filter(|door| door.map == TOWN) {
            assert!(!inside(door.rect, from), "{from:?} is in a door");
            assert!(holds(&ground, door.rect), "from {from:?}: the door {:?}", door.rect);
        }
        for trigger in triggers.iter().filter(|t| t.map == TOWN) {
            assert!(holds(&ground, trigger.rect), "from {from:?}: scene {}", trigger.scene);
            // The start's own scene is round the chapter's start.
            if trigger.scene != 148 {
                assert!(!inside(trigger.rect, from), "{from:?} is in scene {}", trigger.scene);
            }
        }
        for object in &map_of(&pack, TOWN).objects {
            let (x, y) = (i32::from(object.x), i32::from(object.y));
            let talk = [(0, 16), (0, -16), (16, 0), (-16, 0)];
            assert!(
                talk.iter().any(|&(dx, dy)| ground(x + dx, y + dy)),
                "from {from:?}: nobody can stand by ({x}, {y})"
            );
        }
    }

    // In and out of both rooms.
    for room in [SHOP, HOUSE] {
        let into = way(TOWN, room).dest.unwrap();
        let ground = walked(&rom, &pack, room, (into.x, into.y));
        let out = way(room, TOWN);
        assert!(out.back && !inside(out.rect, (into.x, into.y)), "map {room}");
        assert!(holds(&ground, out.rect), "map {room}: the way out");
        // The shopkeeper is talked to over the counter (`map-verify.py`); the house's people on foot.
        for object in map_of(&pack, room).objects.iter().filter(|_| room == HOUSE) {
            let (x, y) = (i32::from(object.x), i32::from(object.y));
            let talk = [(0, 16), (0, -16), (16, 0), (-16, 0)];
            assert!(talk.iter().any(|&(dx, dy)| ground(x + dx, y + dy)), "map {room}: ({x}, {y})");
        }
    }

    // A save made in the house is not put back on the start by Continue.
    let walks = ssd_mod::field_set_walks(&rom, &pack).unwrap();
    let maps: Vec<PackMap> = [TOWN, HOUSE].iter().map(|&id| map_of(&pack, id)).collect();
    let mut slot = ssd_save::Slot::empty();
    slot.set_page_byte(0xA0, HOUSE);
    let at = |x, y| ssd_save::Position { x, y };
    slot.set_position(at(256, 328), at(128, 208));
    slot.set_flag(29, true).unwrap();
    let mut file = ssd_save::SaveFile::blank();
    file.set_slot(0, &slot).unwrap();
    assert_eq!(bring_home(&rom, &chapter, &maps, &walks, file.as_bytes()), None);

    // The east road to the wasteland.
    let east = way(TOWN, 64);
    assert!(east.conditions.is_empty() && east.rect[0] + east.rect[2] == 768);
}
