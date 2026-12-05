//! The story pack, `examples/story-trunks`: the data of its chapters. The pack opens without its art, which is not
//! tracked.

use ssd_mod::chapter::{Chapter, unlocked};
use ssd_mod::{Family, Pack, ParamValue, applies};
use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");

fn pack() -> Pack {
    Pack::open(Path::new(DIR)).unwrap()
}

fn chapters(pack: &Pack) -> Vec<Chapter> {
    pack.manifest.chapters.iter().flat_map(|entry| pack.chapters(entry).unwrap().unwrap()).collect()
}

fn androids(pack: &Pack) -> Chapter {
    chapters(pack).into_iter().find(|chapter| chapter.id == "androids").expect("the chapter")
}

/// The new objects the tables of a session give.
fn objects_of(pack: &Pack, session: Option<&str>) -> Vec<u16> {
    let mut found: Vec<u16> = pack
        .manifest
        .tables
        .iter()
        .filter(|entry| applies(&entry.chapters, session))
        .flat_map(|entry| pack.tables(entry).unwrap().unwrap())
        .filter(|slot| slot.family == Family::Object)
        .map(|slot| slot.id)
        .collect();
    found.sort_unstable();
    found
}

/// An installed pack is `<id>.ssdpack` and `mods.toml` enables it by that id: another id would install a second copy
/// beside the old one, both with the chapter `trunks`. A chapter's saves are in a folder named by the chapter's id.
#[test]
fn the_pack_keeps_its_id_and_the_first_chapters_id_under_the_storys_title() {
    let pack = pack();
    assert_eq!(pack.manifest.pack.id, "story.trunks");
    assert_eq!(pack.manifest.pack.name, "Story Chapters");
    let ids: Vec<String> = chapters(&pack).into_iter().map(|chapter| chapter.id).collect();
    assert_eq!(ids, ["trunks", "androids"]);
}

#[test]
fn the_androids_chapter_is_open_to_everyone_and_starts_at_level_60() {
    let pack = pack();
    let chapter = androids(&pack);
    assert_eq!(chapter.name, "The Androids");
    assert!(unlocked(&chapter, false, |_| false, false));
    // Gohan leads: Piccolo, Krillin, Tien, Yamcha and Goku. Vegeta arrives in the wasteland and Trunks in the mountains,
    // from the roster.
    let party: Vec<(u8, Option<u8>)> =
        chapter.party.iter().map(|member| (member.character, member.level)).collect();
    assert_eq!(party, [1, 2, 3, 4, 5, 0].map(|character| (character, Some(60))));
    assert_eq!(chapter.roster, [7, 9]);
    let cast: Vec<u8> = chapter.cast.iter().map(|member| member.slot).collect();
    assert_eq!(cast, [9], "Trunks, who joins in the mountains");
    assert_eq!(chapter.map, 65);
    // The floor of a start from a saved game.
    assert_eq!(chapter.level_floor, 60);
}

/// Level 60 is past the game's own tables: the chapter needs the level cap, for itself alone.
#[test]
fn only_the_androids_chapter_gets_the_level_cap() {
    let pack = pack();
    let progression: Vec<_> =
        pack.manifest.feature.iter().filter(|entry| entry.name == "free_progression").collect();
    assert_eq!(progression.len(), 1);
    assert_eq!(progression[0].chapters, ["androids"]);
    assert_eq!(progression[0].params.get("level_cap"), Some(&ParamValue::Number(999)));
    pack.features(Some("androids")).unwrap();
}

#[test]
fn the_androids_chapter_shares_the_objects_and_has_its_own_tables() {
    let pack = pack();
    assert_eq!(objects_of(&pack, Some("trunks")), [40, 41, 42]);
    assert_eq!(
        objects_of(&pack, Some("androids")),
        [40, 41, 42, 43, 44, 45, 46],
        "the heart medicine, the remote, the robot parts and the cape are its own"
    );
    assert_eq!(objects_of(&pack, None), [] as [u16; 0], "the main story has none");
    for item in &androids(&pack).items {
        assert!(objects_of(&pack, Some("androids")).contains(&u16::from(item.object)));
    }
    // The units, attacks and groups of the androids' file are the chapter's alone.
    let entry = pack.manifest.tables.iter().find(|e| e.file == "androids-tables.toml").unwrap();
    assert_eq!(entry.chapters, ["androids"]);
    let slots = pack.tables(entry).unwrap().unwrap();
    assert!(slots.iter().any(|slot| slot.family == Family::Unit && slot.id == 113));
}

/// The prototypes and the guard robots (units 115 and 116) may leave robot parts (object 45, which Capsule Corp buys); the
/// cape (46) is Piccolo's (character 2) and cannot be bought or thrown away.
#[test]
fn robots_drop_parts_and_the_cape_weighs_on_piccolo() {
    let pack = pack();
    let entry = pack.manifest.tables.iter().find(|e| e.file == "androids-tables.toml").unwrap();
    let slots = pack.tables(entry).unwrap().unwrap();
    let rules = |unit: u16| {
        slots
            .iter()
            .find(|slot| slot.family == Family::UnitRules && slot.id == unit)
            .map(|s| s.bytes.clone())
    };
    assert_eq!(rules(115), Some(vec![0, 45, 35]));
    assert_eq!(rules(116), Some(vec![0, 45, 30]));
    assert_eq!(rules(117), None, "the soldiers drop nothing");
    let object = |id: u16| {
        slots
            .iter()
            .find(|slot| slot.family == Family::Object && slot.id == id)
            .unwrap()
            .bytes
            .clone()
    };
    let parts = object(45);
    assert_ne!(parts[1], ssd_mod::tables::NO_PRICE, "the parts have a price: they are sold");
    assert_eq!(object(44)[1], ssd_mod::tables::NO_PRICE, "the remote is a story object");
    assert_eq!(object(46)[1], ssd_mod::tables::NO_PRICE, "the cape is not sold");
    let cape = object(46);
    assert_eq!(cape[cape.len() - 3..], [50, 40, 2], "50 percent more EXP, 40 slower, Piccolo's");
    assert_eq!(parts[parts.len() - 3..], [0, 0, ssd_mod::tables::NO_WEARER]);
}

/// The slice's maps: the chapter starts on map 65 where its map starts, and the slice's scenes and triggers fit: every
/// scene a trigger names exists, the start's trigger holds the leader's start and sets the flag that frees the city, and
/// no trigger starts the scene that ended the first slice (it is chained, never started by a trigger). The chapter's end is
/// scene 127 (the woods): see `only_the_time_machine_ends_the_androids`.
#[test]
fn the_slice_one_maps_scenes_and_triggers_fit() {
    let pack = pack();
    let chapter = androids(&pack);
    let map_of = |id: u8| {
        let entry = pack.manifest.map.iter().find(|entry| entry.id == id).expect("the map");
        pack.map(entry).unwrap().unwrap()
    };
    assert_eq!(chapter.map, 65);
    assert_eq!(map_of(65).start, (chapter.follower.x, chapter.follower.y));
    map_of(66);
    let triggers: Vec<_> = pack
        .manifest
        .triggers
        .iter()
        .flat_map(|entry| pack.triggers(entry).unwrap().unwrap())
        .filter(|trigger| trigger.map == 65 || trigger.map == 66)
        .collect();
    let scene_ids: Vec<u16> = pack.manifest.scene.iter().map(|entry| entry.id).collect();
    for trigger in &triggers {
        assert!(scene_ids.contains(&u16::from(trigger.scene)), "scene {}", trigger.scene);
        assert_ne!(
            trigger.scene, 93,
            "the end of the slice is chained, never started by a trigger"
        );
    }
    let [x, y, width, height] = triggers.iter().find(|t| t.scene == 88).expect("the start").rect;
    assert!(
        (x..x + width).contains(&chapter.leader.x) && (y..y + height).contains(&chapter.leader.y)
    );
    for (id, last) in [(88, "flagx.set"), (127, "chapter.complete")] {
        let entry = pack.manifest.scene.iter().find(|entry| entry.id == id).unwrap();
        let script = pack.scene(entry).unwrap().unwrap();
        let keywords: Vec<&str> = script.commands().map(|(op, _)| op.keyword).collect();
        let at = keywords.iter().rposition(|k| *k == last);
        assert!(at.is_some(), "scene {id}: {keywords:?}");
    }
    // Only the start's trigger can hold the leader's start while the chapter is new; no other starts a scene there.
    for trigger in triggers.iter().filter(|t| t.map == 65 && t.scene != 88) {
        let [x, y, width, height] = trigger.rect;
        let inside = (x..x + width).contains(&chapter.leader.x)
            && (y..y + height).contains(&chapter.leader.y);
        assert!(!inside, "scene {} would start with the chapter", trigger.scene);
    }
}

/// Vegeta's Super Saiyan is unlocked by the flag his reveal's scene sets.
#[test]
fn vegeta_turns_super_saiyan_from_the_flag_of_his_reveal() {
    let pack = pack();
    let card: Vec<_> =
        pack.manifest.feature.iter().filter(|e| e.name == "super_saiyan_card").collect();
    let androids_card =
        card.iter().find(|e| e.chapters == ["androids"]).expect("the androids' card");
    assert_eq!(androids_card.params.get("vegeta"), Some(&ParamValue::Number(23)));
    let source =
        std::fs::read_to_string(Path::new(DIR).join("scenes/091-vegeta-arrives.scene")).unwrap();
    assert!(source.lines().any(|line| line.trim() == "flagx.set 23"));
    // He fights Android 19 as the Super Saiyan he arrived as.
    let fight =
        std::fs::read_to_string(Path::new(DIR).join("scenes/092-vegeta-against-19.scene")).unwrap();
    let lines: Vec<&str> = fight.lines().map(str::trim).collect();
    let marked = lines.iter().position(|&line| line == "saiyan.next 7").expect("saiyan.next");
    assert!(lines[marked + 1].starts_with("battle.with 7,"));
    pack.features(Some("androids")).unwrap();
    pack.features(Some("trunks")).unwrap();
}

/// The chapter's lines are compiled for its sessions alone, so no other session's strings move.
#[test]
fn the_androids_lines_are_the_chapters_own() {
    let pack = pack();
    let ids = |session| -> Vec<u16> {
        pack.manifest
            .messages
            .iter()
            .filter(|entry| applies(&entry.chapters, session))
            .flat_map(|entry| pack.messages(entry).unwrap().unwrap())
            .map(|message| message.id)
            .collect()
    };
    assert!(ids(Some("androids")).contains(&460));
    for session in [None, Some("trunks")] {
        // The Trunks chapter's rework has ids of its own, 1200 to 1399.
        let own = |id: u16| session.is_some() && (1200..1400).contains(&id);
        assert!(ids(session).iter().all(|&id| id < 458 || own(id)), "{session:?}");
    }
}

/// The triggers, doors, shops and machines of the pack, from every triggers file.
struct Places {
    triggers: Vec<ssd_mod::trigger::Trigger>,
    doors: Vec<ssd_mod::door::Door>,
    shops: Vec<ssd_mod::shop::Shop>,
    capsule: ssd_mod::gravity::Capsule,
}

fn places(pack: &Pack) -> Places {
    let mut places = Places {
        triggers: Vec::new(),
        doors: Vec::new(),
        shops: Vec::new(),
        capsule: ssd_mod::gravity::Capsule::default(),
    };
    for entry in &pack.manifest.triggers {
        places.triggers.extend(pack.triggers(entry).unwrap().unwrap());
        places.doors.extend(pack.doors(entry).unwrap().unwrap());
        places.shops.extend(pack.shops(entry).unwrap().unwrap());
        let capsule = pack.capsule(entry).unwrap().unwrap();
        places.capsule.machines.extend(capsule.machines);
        places.capsule.gravities.extend(capsule.gravities);
    }
    places
}

fn map_of(pack: &Pack, id: u8) -> ssd_mod::map::PackMap {
    let entry = pack.manifest.map.iter().find(|entry| entry.id == id).expect("the map");
    pack.map(entry).unwrap().unwrap()
}

fn scene_keywords(pack: &Pack, id: u16) -> Vec<&'static str> {
    let entry = pack.manifest.scene.iter().find(|entry| entry.id == id).expect("the scene");
    let script = pack.scene(entry).unwrap().unwrap();
    script.commands().map(|(op, _)| op.keyword).collect()
}

/// The slice's units in a group: the enemies of a group are the non-empty slots of its five bytes.
fn group_units(pack: &Pack, id: u16) -> Vec<u8> {
    let slots: Vec<_> = ["androids-tables.toml", "androids-ext-tables.toml"]
        .iter()
        .flat_map(|file| {
            let entry = pack.manifest.tables.iter().find(|e| e.file == *file).unwrap();
            pack.tables(entry).unwrap().unwrap()
        })
        .collect();
    let group = slots.iter().find(|s| s.family == Family::Group && s.id == id).expect("the group");
    group.bytes.iter().copied().filter(|&b| b != 0xFF).collect()
}

/// The third slice's maps: the countryside and the ruined town have the random battles, the houses and the Lookout have none,
/// and every object a shop, a machine or a door names is on its map.
#[test]
fn the_slice_three_maps_have_battles_only_outdoors_and_their_places_exist() {
    let pack = pack();
    for id in 71..=76_u8 {
        let map = map_of(&pack, id);
        let outdoors = id == 71 || id == 72;
        assert_eq!(!map.zones.is_empty(), outdoors, "map {id}: zones only outdoors");
        for zone in &map.zones {
            for group in zone.groups {
                let units = group_units(&pack, u16::from(group));
                assert!(
                    units.iter().all(|u| (115..=117).contains(u)),
                    "only the discarded robots, guards and soldiers"
                );
            }
        }
        assert!(map.objects.len() <= 16);
    }
    let places = places(&pack);
    let objects = |map: u8| map_of(&pack, map).objects.len();
    for shop in &places.shops {
        assert!(
            usize::from(shop.object) < objects(shop.map),
            "the shopkeeper is on map {}",
            shop.map
        );
    }
    for machine in &places.capsule.machines {
        assert!(
            usize::from(machine.object) < objects(machine.map),
            "machine of map {}",
            machine.map
        );
    }
    // Each shop has its clerk's name and portrait, sells the Medkit first and at least ten objects, none of them the
    // Senzu or one of the story's (43 on), and buys the robot parts.
    for map in [74, 120] {
        let shop = places.shops.iter().find(|shop| shop.map == map).expect("the shop");
        assert_eq!(shop.portrait, Some(175), "map {map}");
        assert!(shop.name.is_some(), "map {map}");
        let sold: Vec<u8> = shop.sells.iter().map(|entry| entry.object).collect();
        assert!(sold.len() >= 10, "map {map}: {sold:?}");
        assert_eq!(sold[..2], [41, 42], "map {map}");
        assert!(sold[2..].iter().all(|&object| object < 40), "map {map}: {sold:?}");
        assert_eq!(shop.buys.iter().map(|entry| entry.object).collect::<Vec<_>>(), [45]);
    }
    // Every house has a way in and a way out.
    for house in [73_u8, 74, 75] {
        assert!(places.doors.iter().any(|d| d.back && d.map == house), "a way out of map {house}");
        assert!(
            places.doors.iter().any(|d| d.dest.is_some_and(|dest| dest.map == house)),
            "a way in to {house}"
        );
    }
    // The capsule: 10 times to 1000 times, each with a group of the pack.
    let labels: Vec<u16> = places.capsule.gravities.iter().map(|g| g.label).collect();
    assert_eq!((labels.first(), labels.last()), (Some(&10), Some(&1000)));
    assert!(labels.windows(2).all(|pair| pair[0] < pair[1]));
    for gravity in &places.capsule.gravities {
        group_units(&pack, u16::from(gravity.group));
    }
    let top = places.capsule.gravities.last().unwrap();
    assert!(top.level > 10 && top.exp > 100, "the top gravity is hard and pays for it");
}

/// The last fight. Scene 102 leads into the countryside (it no longer ends the chapter); Piccolo's fusion makes him the unit of
/// the cast of 121; the fight with Seventeen is the chapter's last: it is held or brought to a share of his HP, and both its
/// labels set flag 36, which stops its trigger. The chapter goes on from there to the woods.
#[test]
fn the_last_fight_ends_the_chapter_and_cannot_start_again() {
    let pack = pack();
    let last = scene_keywords(&pack, 102);
    assert!(!last.contains(&"chapter.end"), "scene 102 goes on to the countryside: {last:?}");
    assert_eq!(last.iter().filter(|k| **k == "scene").count(), 1, "{last:?}");
    let fusion = scene_keywords(&pack, 106);
    assert!(fusion.contains(&"unit.fuse") && fusion.contains(&"still"), "{fusion:?}");
    let end = scene_keywords(&pack, 107);
    assert!(end.contains(&"battle.hold") && end.contains(&"battle.until"), "{end:?}");
    assert!(end.contains(&"battle.with.lose") && end.contains(&"still"), "{end:?}");
    let source =
        std::fs::read_to_string(Path::new(DIR).join("scenes/107-seventeen.scene")).unwrap();
    assert!(source.matches("flagx.set 36").count() == 2, "both labels set flag 36");
    let places = places(&pack);
    let fights: Vec<_> = places.triggers.iter().filter(|t| t.scene == 107).collect();
    assert_eq!(fights.len(), 1);
    let negated: Vec<bool> = fights[0].conditions.iter().map(|c| c.negated).collect();
    assert!(
        negated.contains(&true),
        "the trigger stops once flag 36 is set: {:?}",
        fights[0].conditions
    );
    // No scene but the trigger starts it, and the scenes of the slice that go on to others do so in order.
    for id in (103..=107_u16).chain(109..=112) {
        scene_keywords(&pack, id);
    }
    // Every scene a trigger names exists.
    let scene_ids: Vec<u16> = pack.manifest.scene.iter().map(|entry| entry.id).collect();
    for trigger in &places.triggers {
        assert!(scene_ids.contains(&u16::from(trigger.scene)), "scene {}", trigger.scene);
    }
}

/// Piccolo with Kami is the cast of 121, named without parentheses, and stronger than a fighter of the party at level 60.
#[test]
fn piccolo_with_kami_is_unit_121_with_his_own_name() {
    let pack = pack();
    let entry = pack.manifest.tables.iter().find(|e| e.file == "androids-tables.toml").unwrap();
    let slots = pack.tables(entry).unwrap().unwrap();
    let name = slots.iter().find(|s| s.family == Family::UnitName && s.id == 121).expect("a name");
    assert!(slots.iter().any(|s| s.family == Family::Unit && s.id == 121));
    // The name is stored as tiles; it is twelve letters, "Piccolo Kami".
    assert!(name.bytes.len() >= 12, "{:?}", name.bytes);
    let text = std::fs::read_to_string(Path::new(DIR).join("androids-tables.toml")).unwrap();
    assert!(text.contains("name = \"Piccolo Kami\""));
    assert!(!text.contains("Piccolo (Kami)") && !text.contains("Piccolo (Kami"));
}

/// The people of the chapter's maps and their object records. Record 11 is Bulma's figure, which is Bulma's alone; 16, 17
/// and 18 are redrawn in the chapter as a townsman, a townswoman and Chi-Chi; 12 and 13 are Kami and Mr. Popo.
#[test]
fn the_townspeople_of_the_androids_have_figures_of_their_own() {
    let pack = pack();
    let mut people = Vec::new();
    for map in
        [65, 66, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 79, 80, 120, 121, 122, 123, 124, 125, 126]
    {
        let entry = pack.manifest.map.iter().find(|entry| entry.id == map).expect("the map");
        let records = pack.map(entry).unwrap().unwrap().objects;
        if !records.is_empty() {
            people.push((map, records.iter().map(|object| object.object).collect::<Vec<_>>()));
        }
    }
    assert_eq!(
        people,
        [
            (65, vec![11, 16, 17, 16]),
            (71, vec![16, 17, 16]),
            (72, vec![16, 16]),
            (73, vec![18]),
            (74, vec![16]),
            (75, vec![17]),
            (76, vec![12, 13]),
            (79, vec![16, 17, 17]),
            (80, vec![17, 16, 16]),
            (120, vec![16]),
            (121, vec![16]),
            (122, vec![17]),
            (123, vec![17]),
            (124, vec![16]),
            (125, vec![16]),
            (126, vec![16]),
        ]
    );
}

/// `story-art.py` copies the pictures of both chapters into one folder. Both have townspeople on records 16 and 17 (the
/// Trunks chapter's town, the Androids' villages): one picture each, the civilians', for both.
#[test]
fn each_chapters_field_figures_have_files_of_their_own() {
    let files = |chapter: &str| -> std::collections::BTreeMap<String, String> {
        let mut found = std::collections::BTreeMap::new();
        for entry in pack().manifest.pose_variant {
            if entry.art.starts_with("field-frieza-force-")
                && entry.chapters.iter().any(|c| c == chapter)
            {
                let before = found.insert(entry.art.clone(), entry.file);
                assert_eq!(before, None, "{chapter}: {} has two pictures", entry.art);
            }
        }
        found
    };
    let (trunks, androids) = (files("trunks"), files("androids"));
    assert_eq!(androids.len(), 11, "five pictures of the civilians, six of the tower folk");
    assert_eq!(trunks.len(), 5, "the civilians and Bulma");
    for (art, file) in &trunks {
        // Record 18 is Chi-Chi's in the Androids chapter and Bulma's on the Trunks wasteland.
        if art == "field-frieza-force-003" {
            assert_eq!(file, "art/hd/variants/field-bulma-wasteland.png");
        } else {
            assert_eq!(androids.get(art), Some(file), "{art}");
        }
    }
}

/// A pack unit without a face of its own is portrayed by the unit it borrows its picture from: every enemy of the
/// chapter, the random battles' ones included, has its own.
#[test]
fn every_androids_enemy_has_its_own_battle_face() {
    let pack = pack();
    let entry = pack.manifest.tables.iter().find(|e| e.file == "androids-tables.toml").unwrap();
    let slots = pack.tables(entry).unwrap().unwrap();
    let mut enemies: Vec<u16> = slots
        .iter()
        .filter(|slot| slot.family == Family::Group)
        .flat_map(|slot| slot.bytes.iter().copied().filter(|&unit| unit != 0xFF))
        .map(u16::from)
        .filter(|&unit| unit >= 105)
        .collect();
    enemies.sort_unstable();
    enemies.dedup();
    let missing: Vec<u16> = enemies
        .into_iter()
        .filter(|&unit| {
            !pack.manifest.face.iter().any(|face| {
                u16::from(face.id) == unit && ssd_mod::applies(&face.chapters, Some("androids"))
            })
        })
        .collect();
    assert!(missing.is_empty(), "units without a face: {missing:?}");
}

/// The random battles of both chapters: their enemies use the plain attack only (`normal_attacks`), as the original's random
/// enemies do. The story battles and the capsule's own groups keep their moves.
#[test]
fn the_random_battles_attack_normally_and_the_bosses_keep_their_moves() {
    let pack = pack();
    let mut random = std::collections::BTreeSet::new();
    for entry in &pack.manifest.map {
        let map = pack.map(entry).unwrap().unwrap();
        random.extend(map.zones.iter().flat_map(|zone| zone.groups).map(u16::from));
    }
    // The original's own groups (below 112) keep the original's patterns.
    random.retain(|&group| group >= 112);
    assert!(random.contains(&112) && random.contains(&119) && random.contains(&127), "{random:?}");
    let normal: std::collections::BTreeSet<u16> = pack
        .manifest
        .tables
        .iter()
        .flat_map(|entry| pack.tables(entry).unwrap().unwrap())
        .filter(|slot| slot.family == Family::GroupRules)
        .map(|slot| slot.id)
        .collect();
    assert_eq!(normal, random, "exactly the groups of the maps' random battles");
}

/// The battle's message "attacks '''{name}!" has no space to wrap before the name: three apostrophes, a name of 13 cells
/// and the mark fill the window's 17 cells.
#[test]
fn a_units_name_fits_the_line_that_cannot_wrap() {
    let pack = pack();
    let long: Vec<(u16, u8)> = pack
        .manifest
        .tables
        .iter()
        .flat_map(|entry| pack.tables(entry).unwrap().unwrap())
        // A name's slot starts with its length.
        .filter(|slot| slot.family == Family::UnitName && slot.bytes[0] > 13)
        .map(|slot| (slot.id, slot.bytes[0]))
        .collect();
    assert!(long.is_empty(), "units with a name over 13 cells: {long:?}");
}

/// A chapter's start is drawn whole from its first frame: the camera's spot (`follower`) is 128 left of and 120 above
/// the leader, as the game's own `gomap` places it, and the start map's `start` is that spot.
#[test]
fn every_chapter_starts_with_the_camera_on_the_leader() {
    let pack = pack();
    for chapter in pack.chapters(&pack.manifest.chapters[0]).unwrap().unwrap() {
        let spot = (chapter.leader.x - 128, chapter.leader.y - 120);
        assert_eq!((chapter.follower.x, chapter.follower.y), spot, "{}", chapter.id);
        let entry =
            pack.manifest.map.iter().find(|entry| entry.id == chapter.map).expect("the map");
        assert_eq!(
            pack.map(entry).unwrap().unwrap().start,
            spot,
            "{}: the map's start",
            chapter.id
        );
    }
}

/// The `[[face]]` of a new unit's id is the face it fights with. A message may show one only when the speaker is that
/// unit: the androids themselves (Nineteen, Twenty, Seventeen, Eighteen and Sixteen). The random enemies' faces and the
/// clerk's are no message's.
#[test]
fn a_message_shows_a_new_units_face_only_when_that_unit_speaks() {
    let units = pack()
        .manifest
        .tables
        .iter()
        .flat_map(|entry| pack().tables(entry).unwrap().unwrap())
        .filter(|slot| slot.family == Family::Unit && slot.id >= 105)
        .map(|slot| i64::from(slot.id))
        .collect::<Vec<_>>();
    let text = std::fs::read_to_string(Path::new(DIR).join("text/androids.toml")).unwrap();
    let table: toml::Table = toml::from_str(&text).unwrap();
    let shown: std::collections::BTreeSet<i64> = table["message"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|message| message.get("portrait")?.as_integer())
        .filter(|portrait| units.contains(portrait))
        .collect();
    assert_eq!(shown.into_iter().collect::<Vec<_>>(), [113, 114, 118, 119, 120]);
}

/// A way between two maps is a trigger whose scene only loads the other map. `gomap` names the camera's spot, so the
/// leader arrives 128 right of and 120 below it: an arrival inside another way's rectangle would send the party straight
/// back.
#[test]
fn no_way_lands_the_party_in_another_way() {
    let pack = pack();
    let places = places(&pack);
    let is_way = |scene: u8| {
        let words = scene_keywords(&pack, u16::from(scene));
        words.contains(&"gomap")
            && words.iter().all(|word| ["fade", "wait", "gomap", "end"].contains(word))
    };
    let ways: Vec<_> = places.triggers.iter().filter(|trigger| is_way(trigger.scene)).collect();
    assert!(ways.len() >= 2, "a way there and a way back");
    for way in &ways {
        let entry = pack.manifest.scene.iter().find(|e| e.id == u16::from(way.scene)).unwrap();
        let text = std::fs::read_to_string(Path::new(DIR).join(&entry.file)).unwrap();
        for line in text.lines().filter_map(|line| line.trim().strip_prefix("gomap ")) {
            let numbers: Vec<u16> =
                line.split(',').skip(1).map(|word| word.trim().parse().unwrap()).collect();
            let (map, x, y) = (numbers[0], numbers[1] + 128, numbers[2] + 120);
            for other in ways.iter().filter(|other| u16::from(other.map) == map) {
                let [left, top, width, height] = other.rect;
                assert!(
                    !(left..left + width).contains(&x) || !(top..top + height).contains(&y),
                    "scene {} lands at ({x}, {y}) of map {map}, in the way of scene {}",
                    way.scene,
                    other.scene
                );
            }
        }
    }
}

/// A change of map shows the 256 x 224 screen from 128 left of and 120 above the leader, held back only at the map's top
/// and left: a party that lands near its right or bottom edge sees past the map until it walks.
#[test]
fn no_arrival_shows_past_the_right_or_the_bottom_of_its_map() {
    let pack = pack();
    let mut arrivals: Vec<(String, u8, u16, u16)> = places(&pack)
        .doors
        .iter()
        .filter_map(|door| {
            let to = door.dest?;
            Some((format!("a door of map {}", door.map), to.map, to.x, to.y))
        })
        .collect();
    for entry in &pack.manifest.scene {
        let text = std::fs::read_to_string(Path::new(DIR).join(&entry.file)).unwrap();
        for line in text.lines().filter_map(|line| line.trim().strip_prefix("gomap ")) {
            let numbers: Vec<u16> =
                line.split(',').skip(1).map(|word| word.trim().parse().unwrap()).collect();
            let map = u8::try_from(numbers[0]).unwrap();
            arrivals.push((format!("scene {}", entry.id), map, numbers[1] + 128, numbers[2] + 120));
        }
    }
    let past: Vec<String> = arrivals
        .into_iter()
        .filter(|&(_, map, x, y)| {
            pack.manifest.map.iter().any(|entry| entry.id == map) && {
                let size = map_of(&pack, map);
                x > u16::from(size.width) * 256 - 128 || y > u16::from(size.height) * 256 - 119
            }
        })
        .map(|(by, map, x, y)| format!("{by} lands at ({x}, {y}) of map {map}"))
        .collect();
    assert!(past.is_empty(), "{past:#?}");
}

/// The loot pool (`ssd_mod::loot`): every group of a map's random battles may leave an object of it, and no unit of any table of
/// the pack drops a story or a debug object.
#[test]
fn the_random_battles_leave_loot_and_nothing_drops_a_story_object() {
    let pack = pack();
    let mut random = std::collections::BTreeSet::new();
    for entry in &pack.manifest.map {
        let map = pack.map(entry).unwrap().unwrap();
        random.extend(
            map.zones
                .iter()
                .filter(|zone| zone.level > 0)
                .flat_map(|zone| zone.groups)
                .map(u16::from),
        );
    }
    let slots: Vec<_> = pack
        .manifest
        .tables
        .iter()
        .flat_map(|entry| pack.tables(entry).unwrap().unwrap())
        .collect();
    for &group in &random {
        let rules = slots.iter().find(|s| s.family == Family::GroupRules && s.id == group);
        let chance = rules.map(|s| s.bytes[ssd_mod::tables::GROUP_LOOT_AT as usize]);
        assert_eq!(chance, Some(60), "group {group}");
    }
    let attributes = |object: u8| {
        slots
            .iter()
            .find(|s| s.family == Family::Object && s.id == u16::from(object))
            .map(|s| s.bytes[0])
    };
    for unit in slots.iter().filter(|s| s.family == Family::UnitRules) {
        let object = unit.bytes[ssd_mod::tables::UNIT_DROP_AT as usize];
        if object != ssd_mod::tables::NO_DROP {
            assert!(ssd_mod::loot::in_pool(object, attributes(object)), "unit {}", unit.id);
        }
    }
    // The story's own objects of the chapters stay out of the pool, their remedies and the robot parts in it.
    let story: Vec<u8> = [40, 41, 42, 43, 44, 45, 46]
        .into_iter()
        .filter(|&object| !ssd_mod::loot::in_pool(object, attributes(object)))
        .collect();
    assert_eq!(story, [43, 44, 46], "the medicine, the remote and the cape");
}

/// Every shop of the pack sells ten to twenty objects of the loot pool, an object of the game at the game's own price.
#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn the_shops_sell_ten_to_twenty_objects_at_the_games_prices() {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let rom = ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap().bytes;
    // `item_prices` (`01:CB8B`), one byte an object of the game.
    let prices = &rom[0xCB8B..0xCB8B + usize::from(ssd_mod::loot::GAME_OBJECTS)];
    let places = places(&pack());
    assert_ne!(places.shops.len(), 0);
    for shop in &places.shops {
        let count = shop.sells.len();
        assert!((ssd_mod::shop::MIN_STOCK..=ssd_mod::shop::MAX_STOCK).contains(&count), "{count}");
        for entry in shop.sells.iter().filter(|entry| entry.object < ssd_mod::loot::GAME_OBJECTS) {
            assert!(
                ssd_mod::loot::in_pool(entry.object, None),
                "map {}: {}",
                shop.map,
                entry.object
            );
            assert_eq!(
                entry.price,
                prices[usize::from(entry.object)],
                "map {}: object {}",
                shop.map,
                entry.object
            );
        }
    }
}

/// Random battles vary in size as the original's: every zone of both chapters picks among eight groups of one to five enemies,
/// in the shares of the original's first areas on Earth (one in eight of one enemy, a quarter each of two, three and four, one
/// in eight of five).
#[test]
fn every_random_zone_has_one_to_five_enemies_in_the_originals_shares() {
    let pack = pack();
    let slots: Vec<_> = pack
        .manifest
        .tables
        .iter()
        .flat_map(|entry| pack.tables(entry).unwrap().unwrap())
        .collect();
    let size = |group: u8| {
        let found = slots.iter().find(|s| s.family == Family::Group && s.id == u16::from(group));
        found.expect("the group").bytes.iter().filter(|&&unit| unit != 0xFF).count()
    };
    let mut zones = 0;
    for entry in &pack.manifest.map {
        let map = pack.map(entry).unwrap().unwrap();
        for zone in map.zones.iter().filter(|zone| zone.level > 0) {
            let mut sizes: Vec<usize> = zone.groups.iter().map(|&group| size(group)).collect();
            sizes.sort_unstable();
            assert_eq!(sizes, [1, 2, 2, 3, 3, 4, 4, 5], "map {}: {:?}", map.id, zone.groups);
            zones += 1;
        }
    }
    assert!(zones >= 15, "the random zones of both chapters: {zones}");
}

/// The extension's ledger: the enemies, groups, faces and
/// maps whose ids the rest of the extension names. The units keep ids below 128, which a battle portrait needs.
#[test]
fn the_extension_has_its_enemies_and_maps() {
    let pack = pack();
    let entry = pack
        .manifest
        .tables
        .iter()
        .find(|e| e.file == "androids-ext-tables.toml")
        .expect("the extension's tables");
    assert_eq!(entry.chapters, ["androids"]);
    let slots = pack.tables(entry).unwrap().unwrap();
    let text = std::fs::read_to_string(Path::new(DIR).join(&entry.file)).unwrap();
    let table: toml::Table = toml::from_str(&text).unwrap();
    let units: Vec<(i64, i64, i64)> = table["unit"]
        .as_array()
        .unwrap()
        .iter()
        .map(|unit| {
            let number = |key: &str| unit[key].as_integer().unwrap();
            (number("id"), number("hp"), number("bp"))
        })
        .collect();
    assert_eq!(units, [(122, 110, 4_000_000), (123, 480, 4_200_000), (124, 52, 2_800_000)]);
    assert!(units.iter().all(|&(id, ..)| id < 128));

    let slot = |family: Family, id: u16| slots.iter().find(|s| s.family == family && s.id == id);
    let group = |id: u16| -> Vec<u8> {
        let slot = slot(Family::Group, id).unwrap_or_else(|| panic!("group {id}"));
        slot.bytes.iter().copied().filter(|&unit| unit != 0xFF).collect()
    };
    let expected: [(u16, &[u8]); 10] = [
        (149, &[122]),
        (150, &[115, 116]),
        (151, &[116, 122, 116]),
        (152, &[115, 122, 115]),
        (153, &[122, 116, 115, 116]),
        (154, &[116, 115, 122, 115, 116]),
        (155, &[123]),
        (156, &[124, 124, 124]),
        (157, &[122, 116]),
        (158, &[124, 122, 124]),
    ];
    for (id, units) in expected {
        // The screen's order is not the list's (a group of three stands as 2, 1, 3): only who fights is checked.
        let sorted = |units: &[u8]| {
            let mut units = units.to_vec();
            units.sort_unstable();
            units
        };
        assert_eq!(sorted(&group(id)), sorted(units), "group {id}");
        let loot = slot(Family::GroupRules, id)
            .map(|rules| rules.bytes[ssd_mod::tables::GROUP_LOOT_AT as usize]);
        assert_eq!(loot, (id <= 154).then_some(60), "group {id}: only the random groups");
    }

    // Faces 181 to 183 are the new enemies' (their units too), 184 Roshi's and 185 Karin's.
    let face = |id: u8| {
        pack.manifest
            .face
            .iter()
            .find(|f| f.id == id && applies(&f.chapters, Some("androids")))
            .map(|f| f.hd.clone())
            .unwrap_or_else(|| panic!("face {id}"))
    };
    for id in 181..=185 {
        assert_eq!(face(id), format!("art/hd/faces/{id}.png"));
    }
    assert_eq!([face(122), face(123), face(124)], [face(182), face(181), face(183)]);

    // The maps: id, file, size in blocks, `sprites_like` and the first arrival of the spec's table.
    let maps = [
        (77, "lab-floor-1", (3, 2), 9, (40, 264)),
        (78, "lab-floor-2", (3, 2), 9, (40, 264)),
        (79, "farm-village", (3, 3), 9, (136, 392)),
        (80, "market-town", (3, 3), 9, (40, 392)),
        (81, "kame-island", (3, 2), 16, (384, 392)),
        (82, "kame-house", (2, 2), 9, (256, 328)),
        (83, "karin-foot", (3, 2), 9, (384, 392)),
        (84, "karin-room", (2, 2), 16, (256, 328)),
        (85, "woods", (3, 2), 9, (136, 264)),
        (124, "village-shop", (2, 2), 9, (256, 328)),
        (125, "town-shop", (2, 2), 9, (256, 328)),
        (126, "old-shop", (2, 2), 9, (256, 328)),
    ];
    for (id, name, size, sprites, start) in maps {
        let entry = pack.manifest.map.iter().find(|e| e.id == id).expect("the map's entry");
        assert_eq!(entry.file, format!("maps/{name}.tmj"), "map {id}");
        let map = map_of(&pack, id);
        assert_eq!((map.width, map.height), size, "map {id}");
        assert_eq!(map.sprites_like, sprites, "map {id}");
        assert_eq!(map.start, start, "map {id}");
    }
    // The lab's floors fight the new groups; the indoor places have no battles.
    for id in [77, 78] {
        let map = map_of(&pack, id);
        assert!(!map.zones.is_empty(), "map {id}");
        for zone in &map.zones {
            assert_eq!(zone.groups, [149, 150, 150, 151, 152, 153, 153, 154], "map {id}");
        }
    }
    for id in [81, 82, 83, 84, 85, 124, 125, 126] {
        assert!(map_of(&pack, id).zones.is_empty(), "map {id}");
    }
}

/// The extension's music: the lab's floors are tense, the places outdoors have the walking theme, and the Proto Android is a
/// boss.
#[test]
fn the_extensions_places_and_boss_have_their_themes() {
    let text = std::fs::read_to_string(Path::new(DIR).join("themes.toml")).unwrap();
    let table: toml::Table = toml::from_str(&text).unwrap();
    let listed = |entry: &str, key: &str, theme: &str, id: i64| {
        table[entry].as_array().unwrap().iter().any(|e| {
            e["theme"].as_str() == Some(theme)
                && e[key].as_array().unwrap().iter().any(|v| v.as_integer() == Some(id))
        })
    };
    for map in [77, 78] {
        assert!(listed("map", "maps", "tension", map), "map {map}");
    }
    for map in [79, 80, 83, 85] {
        assert!(listed("map", "maps", "field", map), "map {map}");
    }
    assert!(listed("battle", "groups", "boss", 155));
}

/// The extension's end: scene 125 gives three senzu and goes on to the fusion (106), and only the empty time machine (127), after
/// setting flag 50, completes the chapter. The way there: the old town's east edge (123) to Karin's tower (124), the radio's call
/// after the last fight (126), the woods, and from them back to the old town once the chapter is done.
#[test]
fn only_the_time_machine_ends_the_androids() {
    let pack = pack();
    let source = |id: u16| {
        let entry = pack.manifest.scene.iter().find(|e| e.id == id).expect("the scene");
        std::fs::read_to_string(Path::new(DIR).join(&entry.file)).unwrap()
    };
    let ends: Vec<u16> = pack
        .manifest
        .scene
        .iter()
        .map(|entry| entry.id)
        // The Androids' own: from 148 on the scenes are the first chapter's rework.
        .filter(|id| (88..148).contains(id))
        .filter(|&id| scene_keywords(&pack, id).contains(&"chapter.complete"))
        .collect();
    assert_eq!(ends, [127]);
    let end = scene_keywords(&pack, 127);
    assert_eq!(end.iter().rev().find(|k| **k != "end"), Some(&"chapter.complete"), "{end:?}");
    let flag = end.iter().position(|k| *k == "flagx.set").expect("flag 50");
    assert!(flag < end.iter().position(|k| *k == "chapter.complete").unwrap(), "{end:?}");
    assert!(source(127).contains("flagx.set 50") && source(127).contains("still machine"));
    let senzu = source(125).lines().filter(|line| line.trim() == "item.give 40").count();
    assert_eq!(senzu, 3);
    assert!(source(125).lines().any(|line| line.trim() == "scene 106"));
    let fusion = scene_keywords(&pack, 106);
    assert!(!fusion.contains(&"flagx.if"), "106 starts in Karin's room: {fusion:?}");
    assert!(!source(107).contains("still cell"), "the news moved to the woods");
    assert!(source(107).contains("gomap $80, 72, 424, 240"));

    let places = places(&pack);
    let triggers =
        |scene: u8| places.triggers.iter().filter(|t| t.scene == scene).collect::<Vec<_>>();
    for (scene, map) in [(123, 72), (124, 83), (125, 84), (126, 72), (127, 85), (143, 83)] {
        let found = triggers(scene);
        assert_eq!(found.len(), 1, "scene {scene}");
        assert_eq!(found[0].map, map, "scene {scene}");
    }
    assert!(
        !places
            .triggers
            .iter()
            .any(|t| t.scene == 106 || (t.map == 72 && t.scene == 107 && t.rect[2] > 96)),
        "the fusion starts in Karin's room alone"
    );
    let [x, y, width, height] = triggers(123)[0].rect;
    assert_eq!([x, y, width, height], [736, 320, 32, 80], "the old town's east edge");
    let way_back = places
        .doors
        .iter()
        .find(|d| d.map == 85 && d.dest.is_some_and(|dest| dest.map == 72))
        .expect("the way out of the woods");
    assert!(!way_back.back && way_back.conditions.len() == 1);
}

/// A gift is never lost to a full bag: every scene of the androids chapter that gives asks for the room first, with as
/// many entries as it then gives, and keeps its flag for after the gift. A scene that plays once leaves what did not fit
/// with the gardener of the farm road (scene 147, flags 55 to 59); Karin and Yajirobe give theirs when spoken to again.
#[test]
fn no_gift_of_the_androids_is_lost_to_a_full_bag() {
    let pack = pack();
    let lines = |id: u16| -> Vec<String> {
        let entry = pack.manifest.scene.iter().find(|e| e.id == id).expect("the scene");
        std::fs::read_to_string(Path::new(DIR).join(&entry.file))
            .unwrap()
            .lines()
            .map(|line| line.split('#').next().unwrap().trim().to_owned())
            .filter(|line| !line.is_empty())
            .collect()
    };
    let givers: Vec<u16> = pack
        .manifest
        .scene
        .iter()
        .map(|entry| entry.id)
        .filter(|&id| id >= 88)
        .filter(|&id| scene_keywords(&pack, id).contains(&"item.give"))
        .collect();
    assert!(givers.len() > 10, "{givers:?}");
    for &id in &givers {
        let mut room = 0_u32;
        for line in lines(id) {
            if let Some(operands) = line.strip_prefix("item.room ") {
                room = operands.split(',').next().unwrap().trim().parse().unwrap();
            } else if line.starts_with("item.give ") {
                assert!(room > 0, "scene {id}: `{line}` with no room asked for");
                room -= 1;
            }
        }
        assert_eq!(room, 0, "scene {id}: more room asked than given");
    }
    // What a scene that plays once could not give waits with the gardener, flag by flag.
    let held = lines(147);
    let owed = [(90, 55, 1), (100, 56, 1), (101, 57, 1), (129, 58, 2), (98, 59, 1)];
    for (scene, flag, count) in owed {
        let source = lines(scene);
        assert!(source.contains(&format!("flagx.set {flag}")), "scene {scene}: flag {flag}");
        let given: Vec<&String> =
            source.iter().filter(|line| line.starts_with("item.give ")).collect();
        assert_eq!(given.len(), count, "scene {scene}");
        let from = held.iter().position(|line| *line == format!("flagx.clear {flag}"));
        let from = from.unwrap_or_else(|| panic!("scene 147 never gives what flag {flag} holds"));
        assert!(held[..from].iter().any(|line| line.starts_with(&format!("item.room {count},"))));
    }
    let places = places(&pack);
    let machine = |map: u8, object: u8| {
        let found = places.capsule.machines.iter().find(|m| m.map == map && m.object == object);
        found.map(|m| m.scene)
    };
    assert_eq!(machine(71, 0), Some(147), "the gardener of the farm road");
    assert_eq!((machine(84, 0), machine(84, 1)), (Some(125), Some(125)), "Karin and Yajirobe");
}

/// "The Boy from the Future", the rework: the town (86) with its
/// shop and house (87, 88), the cave (89) and the crater (90), on which the later parts build. The chapter starts in the town,
/// the ways of the design's table lead where it says, each part has files of its own, and the ids it takes (flags 65 to 74,
/// stills 26 to 33) are no other chapter's.
#[test]
fn the_trunks_rework_has_its_maps_and_start() {
    let pack = pack();
    // The maps: id, file, size in blocks, `sprites_like` and the leader's first arrival.
    let maps = [
        (86, "trunks-town", (3, 3), (384, 392)),
        (87, "trunks-shop", (2, 2), (256, 328)),
        (88, "trunks-house", (2, 2), (256, 328)),
        (89, "trunks-cave", (3, 2), (136, 264)),
        (90, "trunks-crater", (3, 2), (136, 392)),
    ];
    for (id, name, size, (x, y)) in maps {
        let entry = pack.manifest.map.iter().find(|e| e.id == id).expect("the map's entry");
        assert_eq!(entry.file, format!("maps/{name}.tmj"), "map {id}");
        let map = map_of(&pack, id);
        assert_eq!((map.width, map.height), size, "map {id}");
        assert_eq!(map.sprites_like, 9, "map {id}");
        assert_eq!(map.start, (x - 128, y - 120), "map {id}");
        assert!(map.objects.len() <= 16, "map {id}");
        assert!(pack.manifest.map_art.iter().any(|art| art.map == id), "map {id}: its art");
        // Battles only in the cave, with the soldiers' mix of map 64's first stretch.
        assert_eq!(!map.zones.is_empty(), id == 89, "map {id}: zones");
        for zone in &map.zones {
            assert_eq!(zone.groups, [142, 112, 112, 113, 113, 143, 143, 144], "map {id}");
        }
    }

    // The chapter starts in the town.
    let trunks = chapters(&pack).into_iter().find(|c| c.id == "trunks").expect("the chapter");
    assert_eq!((trunks.map, trunks.leader.x, trunks.leader.y), (86, 384, 392));

    // The ways of the design's table: (from, to, the leader's place there).
    let places = places(&pack);
    let ways = [
        (86, 64, (136, 616)),
        (86, 87, (256, 328)),
        (86, 88, (256, 328)),
        (64, 86, (632, 392)),
        (64, 89, (136, 264)),
        (89, 64, (552, 472)),
        (90, 64, (872, 136)),
    ];
    for (from, to, (x, y)) in ways {
        let found = places
            .doors
            .iter()
            .any(|d| d.map == from && d.dest.is_some_and(|at| (at.map, at.x, at.y) == (to, x, y)));
        assert!(found, "a door of map {from} to ({x}, {y}) of map {to}");
    }
    for room in [87, 88] {
        let out = places.doors.iter().find(|d| d.map == room && d.back).expect("a way out");
        assert_eq!(out.dest.map(|at| at.map), Some(86), "map {room}: the fallback");
    }
    let crater = places.doors.iter().find(|d| d.map == 90).expect("the way back");
    assert_eq!(crater.conditions.len(), 1, "open once the chapter is over");

    // Each part has its triggers and its messages, the messages the chapter's alone.
    for part in ["town", "wasteland", "crater"] {
        let triggers = format!("triggers-trunks-{part}.toml");
        assert!(pack.manifest.triggers.iter().any(|e| e.file == triggers), "{triggers}");
        let text = format!("text/trunks-{part}.toml");
        let entry = pack.manifest.messages.iter().find(|e| e.file == text).expect("the messages");
        assert_eq!(entry.chapters, ["trunks"], "{text}");
    }

    // Stills 26 to 33.
    let stills = [
        "town-streak",
        "ship-landing",
        "bulma-plane",
        "trunks-cut",
        "king-cold",
        "capsule-drinks",
        "goku-pod",
        "time-machine-leaves",
    ];
    for (id, name) in (26_u8..).zip(stills) {
        let entry = pack.manifest.still.iter().find(|s| s.id == id).expect("the still");
        assert_eq!(entry.file, format!("art/hd/stills/{name}.png"), "still {id}");
        assert_eq!(entry.chapters, ["trunks"], "still {id}");
    }

    // Flags 65 to 74 are the rework's: no scene, trigger or prop of another chapter names one.
    let rework = |id: u16| (82..=86).contains(&id) || (148..=159).contains(&id);
    let flags = 65..=74_u16;
    for entry in pack.manifest.scene.iter().filter(|e| !rework(e.id)) {
        let source = std::fs::read_to_string(Path::new(DIR).join(&entry.file)).unwrap();
        for line in source.lines().map(|line| line.split('#').next().unwrap().trim()) {
            if let Some(operands) =
                line.strip_prefix("flagx.").and_then(|rest| rest.split_once(' '))
            {
                let flag: u16 = operands.1.split(',').next().unwrap().trim().parse().unwrap();
                assert!(!flags.contains(&flag), "scene {}: flag {flag}", entry.id);
            }
        }
    }
    let taken: Vec<String> = flags.map(|flag| format!("flagx {flag}\"")).collect();
    let androids = ["triggers.toml", "triggers-ext-lab.toml", "triggers-ext-villages.toml"];
    for file in androids.into_iter().chain(["triggers-ext-kame.toml", "triggers-ext-end.toml"]) {
        let source = std::fs::read_to_string(Path::new(DIR).join(file)).unwrap();
        assert!(!taken.iter().any(|flag| source.contains(flag)), "{file}");
    }
}

/// The rework's music (themes.toml): its new scenes, the town and the crater walked, the cave tense, and the villains' and
/// the turns' themes of both chapters.
#[test]
fn the_trunks_rework_has_its_themes() {
    let text = std::fs::read_to_string(Path::new(DIR).join("themes.toml")).unwrap();
    let table: toml::Table = toml::from_str(&text).unwrap();
    let listed = |entry: &str, key: &str, theme: &str, id: i64| {
        table[entry].as_array().unwrap().iter().any(|e| {
            e["theme"].as_str() == Some(theme)
                && e[key].as_array().unwrap().iter().any(|v| v.as_integer() == Some(id))
        })
    };
    for (map, theme) in [(86, "field"), (89, "tension"), (90, "field")] {
        assert!(listed("map", "maps", theme, map), "map {map}");
    }
    for (theme, scenes) in [
        ("menace", &[83, 84, 89, 90, 93, 98, 99, 100, 101, 105, 148, 149][..]),
        ("hype", &[91, 92, 104][..]),
        ("story", &[118, 150, 151, 152][..]),
        ("tension", &[86, 127, 128][..]),
    ] {
        for &scene in scenes {
            assert!(listed("scene", "scenes", theme, scene), "scene {scene}: {theme}");
        }
    }
    assert!(listed("scene", "scenes", "recap", 82));
}

/// The rework's end: the landing shows stills 29 and 30, Goku's return (85) goes to the crater through the wait (150) and
/// Goku's pod (151) and comes back for the talk and the test, the warning (86) leads to the time machine (152), and only that
/// scene completes the chapter, after flag 69, with `chapter.complete`. The pod is on the crater once Goku has landed, the
/// time machine from the won test until Trunks has left, and the way west answers (158) until the chapter is over.
#[test]
fn the_trunks_chapter_ends_at_the_crater_and_goes_on() {
    let pack = pack();
    let source = |id: u16| -> Vec<String> {
        let entry = pack.manifest.scene.iter().find(|e| e.id == id).expect("the scene");
        let text = std::fs::read_to_string(Path::new(DIR).join(&entry.file)).unwrap();
        text.lines().map(|line| line.split('#').next().unwrap().trim().to_owned()).collect()
    };
    let has = |id: u16, line: &str| source(id).iter().any(|l| l == line);
    for (id, line) in [
        (84, "still cut, right"),
        (84, "still cold, up"),
        (85, "flagx.if 68, talk"),
        (85, "scene 150"),
        (85, "scene 86"),
        (86, "scene 152"),
        (150, "still drinks, left"),
        (150, "flagx.set 67"),
        (150, "scene 151"),
        (151, "still pod, up"),
        (151, "flagx.set 68"),
        (151, "join 0"),
        (151, "scene 85"),
        (152, "still leaves, up"),
        (152, "flagx.set 69"),
        (152, "chapter.complete"),
    ] {
        scene_keywords(&pack, id);
        assert!(has(id, line), "scene {id}: {line}");
    }
    for (id, line) in [
        (84, "const cut = 29"),
        (84, "const cold = 30"),
        (150, "const drinks = 31"),
        (151, "const pod = 32"),
        (152, "const leaves = 33"),
    ] {
        assert!(has(id, line), "scene {id}: {line}");
    }
    assert!(source(85).iter().any(|l| l.starts_with("gomap $00, 90,")), "85 goes to the crater");

    // Only 152 ends the chapter, and it does not go back to the title.
    for id in (82..=86_u16).chain([150, 151, 152, 158]) {
        let words = scene_keywords(&pack, id);
        assert!(!words.contains(&"chapter.end"), "scene {id}: {words:?}");
        assert_eq!(words.contains(&"chapter.complete"), id == 152, "scene {id}: {words:?}");
    }
    let farewell = scene_keywords(&pack, 152);
    assert_eq!(farewell.iter().rev().find(|k| **k != "end"), Some(&"chapter.complete"));

    let places = places(&pack);
    let west = places.doors.iter().find(|d| d.map == 90).expect("the way back");
    assert_eq!(west.locked_scene, Some(158), "before the end the way answers");

    let prop = |file: &str| {
        let found = pack.manifest.map_prop.iter().find(|p| p.map == 90 && p.file.ends_with(file));
        let prop = found.unwrap_or_else(|| panic!("the prop {file}"));
        assert_eq!(prop.chapters, ["trunks"], "{file}");
        prop.when.clone()
    };
    assert_eq!(prop("goku-pod-crater.png"), ["flagx 68"]);
    assert_eq!(prop("trunks-time-machine.png"), ["flagx 4", "not flagx 69"]);
}
