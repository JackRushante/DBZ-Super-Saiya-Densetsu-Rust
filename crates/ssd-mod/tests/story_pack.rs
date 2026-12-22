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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_pack_keeps_its_id_and_the_first_chapters_id_under_the_storys_title() {
    let pack = pack();
    assert_eq!(pack.manifest.pack.id, "story.trunks");
    assert_eq!(pack.manifest.pack.name, "Story Chapters");
    let ids: Vec<String> = chapters(&pack).into_iter().map(|chapter| chapter.id).collect();
    assert_eq!(ids, ["trunks", "androids", "cell"]);
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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

/// Every chapter's levels go on past the game's tables, on one EXP curve, with the five higher in battle power; the main
/// story gets none of it.
#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn every_chapter_has_the_level_rules_and_the_main_story_none() {
    let pack = pack();
    let progression: Vec<_> =
        pack.manifest.feature.iter().filter(|entry| entry.name == "free_progression").collect();
    assert_eq!(progression.len(), 1);
    assert_eq!(progression[0].chapters, ["trunks", "androids", "cell"]);
    let number = |key: &str| progression[0].params.get(key).cloned();
    assert_eq!(number("level_cap"), Some(ParamValue::Number(999)));
    assert_eq!(number("exp_at_48"), Some(ParamValue::Number(400_000)));
    for who in ["gohan", "krillin", "tien", "yamcha", "chiaotzu"] {
        assert_eq!(number(&format!("{who}_bp_percent")), Some(ParamValue::Number(250)), "{who}");
    }
    for chapter in chapters(&pack) {
        pack.features(Some(&chapter.id)).unwrap();
        assert!(chapter.wide_bp, "{}: a battle power may pass 24 bits", chapter.id);
        for slot in &chapter.cast {
            assert_eq!(slot.cap, 999, "{}: {}", chapter.id, slot.name);
        }
    }
}

/// The Free progression pack is for the main story: a chapter's own features replace its features, so a chapter's
/// session is the same with it beside the story pack.
#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn the_free_progression_pack_beside_changes_no_chapters_session() {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let rom = std::fs::read(path).unwrap();
    let free = Pack::open(Path::new(DIR).join("../free-progression").as_path()).unwrap();
    let alone = [pack()];
    let beside = [pack(), free];
    for session in ["trunks", "androids", "cell"] {
        let one = ssd_mod::build(&rom, &alone, Some(session)).unwrap().bytes;
        let two = ssd_mod::build(&rom, &beside, Some(session)).unwrap().bytes;
        assert!(one == two, "{session}: another pack's features reached the chapter");
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
    assert_eq!(entry.chapters, ["androids", "cell"]);
    let slots = pack.tables(entry).unwrap().unwrap();
    assert!(slots.iter().any(|slot| slot.family == Family::Unit && slot.id == 113));
}

/// The prototypes and the guard robots (units 115 and 116) may leave robot parts (object 45, which Capsule Corp buys); the
/// cape (46) is Piccolo's (character 2) and cannot be bought or thrown away.
#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
        // The Trunks chapter's rework has ids of its own, 1200 to 1399, and the line of Trunks' Super Saiyan card is
        // the three chapters' (text/forms.toml, 3310 to 3319).
        let own = |id: u16| {
            session.is_some() && ((1200..1400).contains(&id) || (3310..3320).contains(&id))
        };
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
    // "Perfect Cell" is a session of its own, with scene numbers the other chapters use too (`cell_towns.rs`).
    for entry in pack.manifest.triggers.iter().filter(|e| e.chapters != ["cell"]) {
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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

/// The random groups of "Perfect Cell", for the zones of its lab route and basement (cell-tables.toml, at its end).
const CELL_PICKS: std::ops::RangeInclusive<u16> = 162..=177;

/// The random battles of the chapters: their enemies use the plain attack only (`normal_attacks`), as the original's random
/// enemies do. The story battles and the capsule's own groups keep their moves.
#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_random_battles_attack_normally_and_the_bosses_keep_their_moves() {
    let pack = pack();
    let mut random = std::collections::BTreeSet::new();
    for entry in &pack.manifest.map {
        let map = pack.map(entry).unwrap().unwrap();
        random.extend(map.zones.iter().flat_map(|zone| zone.groups).map(u16::from));
    }
    random.extend(CELL_PICKS);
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
    random.extend(CELL_PICKS);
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_extensions_places_and_boss_have_their_themes() {
    let pack = pack();
    let session = Some("androids");
    for map in [77, 78] {
        assert_eq!(cue(&pack, session, "map", map), Some("tension"), "map {map}");
    }
    for map in [79, 80, 83, 85] {
        assert_eq!(cue(&pack, session, "map", map), Some("field"), "map {map}");
    }
    assert_eq!(cue(&pack, session, "group", 155), Some("boss"));
}

/// The theme a session's cues give the map, scene or group `id`.
fn cue(pack: &Pack, session: Option<&str>, what: &str, id: u8) -> Option<&'static str> {
    let cues = pack.compiled_cues(session).unwrap();
    let list = match what {
        "map" => &cues.maps,
        "scene" => &cues.scenes,
        _ => &cues.groups,
    };
    list.get(&id).map(|code| ssd_mod::music::name(*code).unwrap())
}

/// The extension's end: scene 125 gives three senzu and goes on to the fusion (106), and only the empty time machine (127), after
/// setting flag 50, completes the chapter. The way there: the old town's east edge (123) to Karin's tower (124), the radio's call
/// after the last fight (126), the woods, and from them back to the old town once the chapter is done.
#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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

/// The rework's music (themes-trunks.toml and themes-androids.toml): its new scenes, the town and the crater walked, the
/// cave tense, and the villains' and the turns' themes of both chapters.
#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_trunks_rework_has_its_themes() {
    let pack = pack();
    let (trunks, androids) = (Some("trunks"), Some("androids"));
    for (map, theme) in [(86, "field"), (89, "tension"), (90, "field")] {
        assert_eq!(cue(&pack, trunks, "map", map), Some(theme), "map {map}");
    }
    for (session, theme, scenes) in [
        (trunks, "menace", &[83, 84, 148, 149][..]),
        (androids, "menace", &[89, 90, 93, 98, 99, 100, 101, 105][..]),
        (androids, "hype", &[91, 92, 104][..]),
        (androids, "story", &[118][..]),
        (trunks, "story", &[150, 151, 152][..]),
        (trunks, "tension", &[86][..]),
        (androids, "tension", &[127, 128][..]),
    ] {
        for &scene in scenes {
            assert_eq!(cue(&pack, session, "scene", scene), Some(theme), "scene {scene}");
        }
    }
    assert_eq!(cue(&pack, trunks, "scene", 82), Some("recap"));
}

/// The rework's end: the landing shows stills 29 and 30, Goku's return (85) goes to the crater through the wait (150) and
/// Goku's pod (151) and comes back for the talk and the test, the warning (86) leads to the time machine (152), and only that
/// scene completes the chapter, after flag 69, with `chapter.complete`. The pod is on the crater once Goku has landed, the
/// time machine from the won test until Trunks has left, and the way west answers (158) until the chapter is over.
#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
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

/// What a session holds of the pack's scenes, maps and triggers files, each list in the pack's order. A scene or a map
/// is its id; a trigger its map, the corner of its rectangle and its scene; a door its map and the corner of its
/// rectangle; a shop its map; a machine its map and scene.
#[derive(Debug, Default, PartialEq, Eq)]
struct Held {
    scenes: Vec<u8>,
    maps: Vec<u8>,
    triggers: Vec<(u8, u16, u16, u8)>,
    doors: Vec<(u8, u16, u16)>,
    shops: Vec<u8>,
    machines: Vec<(u8, u8)>,
    gravities: usize,
    /// The music cues: `map`, `scene` or `group`, its id and the theme, sorted.
    cues: Vec<(&'static str, u8, &'static str)>,
}

struct Own {
    scenes: &'static [u8],
    maps: &'static [u8],
    triggers: &'static [(u8, u16, u16, u8)],
    doors: &'static [(u8, u16, u16)],
    shops: &'static [u8],
    machines: &'static [(u8, u8)],
    gravities: usize,
    /// As in the themes files: `map`, `scene` or `group`, the ids and their theme.
    cues: &'static [(&'static str, &'static [u8], &'static str)],
}

impl Own {
    fn held(&self) -> Held {
        Held {
            scenes: self.scenes.to_vec(),
            maps: self.maps.to_vec(),
            triggers: self.triggers.to_vec(),
            doors: self.doors.to_vec(),
            shops: self.shops.to_vec(),
            machines: self.machines.to_vec(),
            gravities: self.gravities,
            cues: {
                let mut cues: Vec<_> = self
                    .cues
                    .iter()
                    .flat_map(|&(what, ids, theme)| ids.iter().map(move |&id| (what, id, theme)))
                    .collect();
                cues.sort_unstable();
                cues
            },
        }
    }
}

fn held(pack: &Pack, session: Option<&str>) -> Held {
    let scenes = pack
        .manifest
        .scene
        .iter()
        .filter(|entry| applies(&entry.chapters, session))
        .map(|entry| u8::try_from(entry.id).unwrap())
        .collect();
    let maps = pack
        .manifest
        .map
        .iter()
        .filter(|entry| applies(&entry.chapters, session))
        .map(|entry| entry.id)
        .collect();
    let mut held = Held { scenes, maps, ..Held::default() };
    for entry in pack.session_triggers(session) {
        for t in pack.triggers(entry).unwrap().unwrap_or_default() {
            held.triggers.push((t.map, t.rect[0], t.rect[1], t.scene));
        }
        for d in pack.doors(entry).unwrap().unwrap_or_default() {
            held.doors.push((d.map, d.rect[0], d.rect[1]));
        }
        held.shops.extend(pack.shops(entry).unwrap().unwrap_or_default().iter().map(|s| s.map));
        if let Some(capsule) = pack.capsule(entry).unwrap() {
            held.machines.extend(capsule.machines.iter().map(|m| (m.map, m.scene)));
            held.gravities += capsule.gravities.len();
        }
    }
    let cues = pack.compiled_cues(session).unwrap();
    let theme = |code: &u8| ssd_mod::music::name(*code).unwrap();
    for (what, list) in [("map", &cues.maps), ("scene", &cues.scenes), ("group", &cues.groups)] {
        held.cues.extend(list.iter().map(|(&id, code)| (what, id, theme(code))));
    }
    held.cues.sort_unstable();
    held
}

/// Each chapter's own scenes, maps and triggers, with the numbers and the order it had when every session held all of
/// them: a session numbers its triggers, doors and shops in this order, and its saves name scenes and maps by id. The
/// main story holds none.
#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_existing_chapters_keep_their_scenes_maps_and_doors() {
    let pack = pack();
    assert_eq!(held(&pack, Some("trunks")), TRUNKS.held());
    assert_eq!(held(&pack, Some("androids")), ANDROIDS.held());
    assert_eq!(held(&pack, None), Held::default());
}

const TRUNKS: Own = Own {
    scenes: &[82, 83, 84, 85, 86, 148, 156, 157, 159, 149, 153, 154, 155, 150, 151, 152, 158],
    maps: &[64, 86, 87, 88, 89, 90],
    triggers: &[
        (64, 112, 592, 82),
        (64, 720, 288, 83),
        (64, 368, 208, 84),
        (64, 64, 80, 85),
        (86, 368, 376, 148),
        (86, 288, 560, 156),
        (86, 0, 352, 159),
        (64, 144, 464, 149),
        (64, 920, 240, 153),
        (64, 792, 656, 154),
        (89, 552, 80, 155),
    ],
    doors: &[
        (86, 736, 352),
        (86, 176, 256),
        (86, 560, 272),
        (87, 240, 352),
        (88, 240, 352),
        (64, 0, 592),
        (64, 544, 432),
        (89, 0, 240),
        (90, 0, 368),
    ],
    shops: &[87],
    machines: &[(88, 157)],
    gravities: 0,
    cues: &[
        ("map", &[64, 86, 87, 88, 90], "field"),
        ("map", &[89], "tension"),
        ("scene", &[82], "recap"),
        ("scene", &[86], "tension"),
        ("scene", &[83, 84, 148, 149], "menace"),
        ("scene", &[85, 150, 151, 152], "story"),
        ("group", &[116, 117, 118], "boss"),
    ],
};

const ANDROIDS: Own = Own {
    scenes: &[
        88, 89, 90, 91, 92, 93, 94, 95, 96, 97, 98, 99, 100, 101, 102, 240, 241, 242, 243, 244,
        245, 103, 104, 105, 106, 107, 109, 110, 111, 112, 113, 130, 131, 132, 133, 134, 135, 136,
        137, 250, 251, 252, 253, 254, 108, 128, 129, 138, 146, 116, 117, 118, 119, 121, 122, 139,
        140, 114, 115, 120, 142, 144, 145, 123, 124, 125, 126, 127, 143, 147, 160, 161,
    ],
    maps: &[
        65, 66, 120, 121, 122, 123, 67, 68, 69, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 81, 82,
        124, 125, 126, 83, 84, 85,
    ],
    triggers: &[
        (65, 440, 248, 88),
        (65, 800, 320, 89),
        (65, 976, 432, 89),
        (65, 976, 432, 94),
        (66, 800, 368, 90),
        (66, 0, 0, 91),
        (66, 0, 0, 92),
        (66, 0, 320, 95),
        (66, 0, 320, 95),
        (67, 208, 160, 97),
        (69, 0, 0, 98),
        (69, 0, 0, 99),
        (70, 0, 0, 100),
        (70, 0, 0, 101),
        (70, 0, 0, 102),
        (71, 0, 0, 103),
        (73, 0, 0, 114),
        (82, 0, 0, 104),
        (72, 64, 288, 105),
        (72, 736, 320, 123),
        (72, 560, 480, 107),
        (72, 64, 128, 111),
        (71, 88, 584, 112),
        (65, 104, 8, 240),
        (65, 920, 120, 242),
        (65, 56, 456, 243),
        (65, 520, 536, 244),
        (65, 984, 664, 245),
        (66, 80, 624, 250),
        (66, 912, 96, 251),
        (76, 288, 48, 252),
        (76, 208, 192, 253),
        (76, 336, 336, 254),
        (66, 240, 624, 130),
        (67, 96, 736, 131),
        (67, 624, 240, 132),
        (70, 80, 368, 133),
        (70, 736, 144, 134),
        (71, 0, 472, 135),
        (72, 736, 320, 136),
        (76, 480, 232, 137),
        (77, 0, 224, 108),
        (78, 432, 128, 128),
        (78, 480, 320, 138),
        (78, 448, 416, 129),
        (77, 128, 368, 146),
        (79, 80, 336, 116),
        (79, 624, 352, 117),
        (79, 0, 352, 139),
        (80, 16, 352, 118),
        (80, 592, 384, 119),
        (80, 736, 384, 121),
        (72, 384, 288, 122),
        (81, 336, 368, 115),
        (81, 368, 464, 120),
        (71, 896, 736, 144),
        (71, 896, 736, 145),
        (83, 416, 128, 124),
        (83, 336, 480, 143),
        (84, 0, 0, 125),
        (72, 0, 0, 126),
        (85, 560, 240, 127),
    ],
    doors: &[
        (67, 144, 160),
        (68, 0, 272),
        (68, 640, 288),
        (69, 80, 192),
        (65, 512, 224),
        (65, 532, 400),
        (65, 96, 544),
        (65, 624, 400),
        (120, 240, 352),
        (121, 240, 352),
        (122, 240, 352),
        (123, 240, 352),
        (71, 1000, 184),
        (72, 0, 288),
        (71, 384, 112),
        (71, 456, 400),
        (72, 100, 464),
        (73, 240, 352),
        (74, 240, 352),
        (75, 240, 352),
        (77, 0, 240),
        (77, 720, 208),
        (78, 0, 240),
        (78, 720, 208),
        (79, 752, 352),
        (80, 0, 352),
        (79, 232, 224),
        (80, 112, 256),
        (72, 128, 256),
        (124, 240, 352),
        (125, 240, 352),
        (126, 240, 352),
        (81, 368, 208),
        (82, 240, 352),
        (82, 240, 352),
        (85, 0, 224),
    ],
    shops: &[120, 74, 124, 125, 126],
    machines: &[(123, 113), (121, 241), (71, 109), (71, 110), (71, 147), (84, 125), (84, 125)],
    gravities: 6,
    cues: &[
        (
            "map",
            &[
                65, 66, 67, 70, 71, 72, 73, 74, 75, 76, 79, 80, 81, 82, 83, 84, 85, 120, 121, 122,
                123, 124, 125, 126,
            ],
            "field",
        ),
        ("map", &[68, 69, 77, 78], "tension"),
        ("scene", &[88, 103], "recap"),
        ("scene", &[96, 97, 107, 108, 117, 119, 122, 129, 127, 128], "tension"),
        ("scene", &[89, 90, 93, 98, 99, 100, 101, 105], "menace"),
        ("scene", &[102, 106, 118, 114, 115, 121, 125, 126], "story"),
        ("scene", &[91, 92, 104], "hype"),
        ("group", &[123, 124, 125, 126, 130, 155], "boss"),
    ],
};

fn cell(pack: &Pack) -> Chapter {
    chapters(pack).into_iter().find(|chapter| chapter.id == "cell").expect("the chapter")
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_cell_chapter_is_open_to_everyone_and_starts_at_level_72() {
    let pack = pack();
    let chapter = cell(&pack);
    assert_eq!(chapter.name, "Perfect Cell");
    assert!(unlocked(&chapter, false, |_| false, false));
    // Gohan leads; Goku and Trunks are in the party from the start. Vegeta and Android 16 wait in the roster.
    let party: Vec<(u8, Option<u8>)> =
        chapter.party.iter().map(|member| (member.character, member.level)).collect();
    assert_eq!(party, [1, 2, 3, 4, 5, 0, 9].map(|character| (character, Some(72))));
    assert_eq!(chapter.roster, [7, 8]);
    assert_eq!((chapter.level_floor, chapter.join_below, chapter.wide_bp), (72, Some(3), true));
    assert_eq!(chapter.map, 91);
    assert_eq!(chapter.items, androids(&pack).items);
    assert_eq!(chapter.zeni, androids(&pack).zeni);
    let cast: Vec<(u8, &str, u8, u16)> =
        chapter.cast.iter().map(|c| (c.slot, c.name.as_str(), c.unit, c.cap)).collect();
    assert_eq!(cast, [(9, "Trunks", 105, 999), (8, "Android 16", 125, 999)]);
    assert_eq!(chapter.cast[0], androids(&pack).cast[0], "Trunks as in the other chapters");
    for slot in &chapter.cast {
        slot.compiled().unwrap();
    }
    pack.features(Some("cell")).unwrap();
    // The objects every chapter shares and those of "The Androids", with Gero's plans of its own.
    let shared: Vec<u16> = objects_of(&pack, Some("androids")).into_iter().chain([47]).collect();
    assert_eq!(objects_of(&pack, Some("cell")), shared);
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_cell_session_holds_its_own_entries_alone() {
    let pack = pack();
    let cell = held(&pack, Some("cell"));
    // The start, and the maps of its own (91 to 105) or crossed again from "The Androids".
    assert!(cell.scenes.contains(&82) && cell.maps.contains(&91));
    assert!(cell.triggers.contains(&(91, 72, 576, 82)));
    for map in &cell.maps {
        assert!([67, 68, 69, 77, 78].contains(map) || (91..=109).contains(map), "map {map}");
    }
    assert!(cell.cues.iter().any(|cue| format!("{cue:?}").contains("recap")));
    let own = Own {
        scenes: &[82, 100, 101, 102, 103, 104, 105, 106, 107, 108, 110, 111, 112, 119],
        maps: &[91, 92, 93, 96, 97, 98, 106, 107, 108, 109],
        triggers: &[
            (91, 72, 576, 82),
            (91, 64, 528, 100),
            (91, 128, 464, 101),
            (91, 432, 80, 105),
            (91, 72, 88, 102),
            (91, 376, 168, 103),
            (91, 664, 648, 104),
            (93, 288, 272, 106),
            (93, 160, 240, 107),
            (93, 192, 176, 108),
            (96, 64, 528, 110),
            (96, 544, 168, 111),
        ],
        doors: &[
            (91, 240, 352),
            (91, 256, 544),
            (91, 304, 656),
            (91, 560, 144),
            (91, 480, 544),
            (91, 272, 192),
            (106, 240, 352),
            (107, 240, 352),
            (108, 240, 352),
            (109, 240, 352),
            (96, 352, 192),
            (96, 240, 352),
            (92, 240, 352),
            (93, 240, 352),
            (97, 240, 352),
            (98, 240, 352),
        ],
        shops: &[92, 98],
        machines: &[],
        gravities: 0,
        cues: &[
            ("group", &[159], "cell"),
            ("map", &[91, 96, 97, 98], "field"),
            ("map", &[92, 93, 106, 107, 108, 109], "tension"),
            ("scene", &[82], "recap"),
            ("scene", &[100, 101], "menace"),
            ("scene", &[105, 111], "cell"),
            ("scene", &[110], "tension"),
        ],
    };
    // The towns' entries, in their order; the lab's, the canyon's and the travel's stand beside them.
    let (own, all) = (own.held(), held(&pack, Some("cell")));
    // The take-offs of the four outdoor places (task C1-T4), and the flights and the end they start.
    for take_off in [(91, 128, 720, 83), (67, 96, 736, 84), (95, 176, 736, 85), (96, 128, 720, 86)]
    {
        assert!(all.triggers.contains(&take_off), "{take_off:?}");
    }
    assert!((82..=91).all(|scene| all.scenes.contains(&scene)));
    assert!(own.scenes.iter().all(|scene| all.scenes.contains(scene)));
    assert!(own.maps.iter().all(|map| all.maps.contains(map)));
    assert!(own.triggers.iter().all(|trigger| all.triggers.contains(trigger)));
    assert!(own.doors.iter().all(|door| all.doors.contains(door)));
    assert!(own.shops.iter().all(|shop| all.shops.contains(shop)));
    assert!(own.cues.iter().all(|cue| all.cues.contains(cue)), "{:?}", all.cues);
    for session in [None, Some("trunks"), Some("androids")] {
        let maps = held(&pack, session).maps;
        assert!(!maps.iter().any(|map| (91..=109).contains(map)), "{session:?}");
    }
    let scene = pack
        .manifest
        .scene
        .iter()
        .find(|entry| entry.id == 82 && applies(&entry.chapters, Some("cell")))
        .unwrap();
    assert_eq!(scene.file, "scenes/082-cell-intro.scene");
    let text = std::fs::read_to_string(Path::new(DIR).join(&scene.file)).unwrap();
    for command in ["unit.fuse piccolo, 121", "flagx.set 100"] {
        assert!(text.contains(command), "{command}");
    }
    // What the party's pictures and forms need is in the session too.
    let card = pack
        .manifest
        .feature
        .iter()
        .find(|f| f.name == "super_saiyan_card" && f.chapters == ["cell"])
        .expect("the card");
    assert_eq!(card.params.get("attack"), Some(&ParamValue::Number(75)));
    assert!(pack.manifest.face.iter().any(|f| f.id == 125 && applies(&f.chapters, Some("cell"))));
    let variants = |unit: &str, session| {
        pack.manifest
            .pose_variant
            .iter()
            .filter(|v| v.when == format!("unit {unit}") && applies(&v.chapters, session))
            .map(|v| (v.art.clone(), v.file.clone(), v.margin))
            .collect::<Vec<_>>()
    };
    assert_eq!(variants("125", Some("cell")), variants("120", Some("androids")));
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_new_themes_stand_in_for_the_old_ones() {
    let cues = pack().compiled_cues(Some("cell")).unwrap();
    let code = |name| ssd_mod::music::code(name).unwrap();
    for (new, old) in
        [("cell", "menace"), ("room", "tension"), ("games", "boss"), ("awakening", "hype")]
    {
        assert_eq!(
            cues.fallback[usize::from(code(new) - 1)],
            ssd_mod::music::STAND_IN | code(old),
            "{new}"
        );
    }
    assert_eq!(cues.maps.get(&91), Some(&code("field")));
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn cell_has_the_moves_of_slice_two_with_their_rules() {
    let pack = pack();
    let slots: Vec<_> = pack
        .manifest
        .tables
        .iter()
        .filter(|entry| entry.file == "cell-tables.toml")
        .flat_map(|entry| pack.tables(entry).unwrap().unwrap())
        .collect();
    let rules = |id: u16| {
        slots.iter().find(|slot| slot.family == Family::AttackRules && slot.id == id).unwrap()
    };
    // Kikoho costs HP, stuns and acts first, Final Flash is charged and says a line of the chapter's, Big Bang Attack acts first.
    // (with its own announcement, message 3346, after the two bytes of a charge it has none of)
    assert_eq!(rules(120).bytes[..5], [0x0D, 0, 0, 15, 0]);
    assert_eq!(rules(120).bytes[7..], 3346_u16.to_le_bytes());
    assert_eq!(rules(121).bytes[..5], [0x0A, 0, 0, 0, 0]);
    assert_eq!(rules(121).bytes[5..7], 3340_u16.to_le_bytes());
    assert_eq!(rules(121).bytes[7..], 3341_u16.to_le_bytes());
    assert_eq!(rules(122).bytes[..5], [0x0C, 0, 0, 0, 0]);
    assert_eq!(rules(122).bytes[7..], 3342_u16.to_le_bytes());
}

/// The Super Saiyan Vegeta's beams (his unit of the card, and the two Vegetas of "Perfect Cell" who wear it) play the
/// close-ups and back views numbered from 800, whose pixels are the black-haired Vegeta's: each has a picture of its
/// own, like the Super Vegeta's, or the HD art shows him with black hair.
#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_super_saiyan_vegetas_have_their_own_close_ups_and_back_views() {
    let variants = pack().manifest.pose_variant;
    let of = |unit: u8| -> std::collections::BTreeSet<String> {
        let when = format!("unit {unit}");
        variants
            .iter()
            .filter(|v| v.when == when && v.chapters.iter().any(|c| c == "cell"))
            .filter(|v| v.art.strip_prefix("battle-vegeta-").is_some_and(|n| n >= "800"))
            .map(|v| v.art.clone())
            .collect()
    };
    let wanted = of(132);
    assert!(wanted.len() > 3, "{wanted:?}");
    for unit in [75, 131, 141] {
        let have = of(unit);
        let missing: Vec<&String> = wanted.difference(&have).collect();
        assert!(missing.is_empty(), "unit {unit}: {missing:?}");
    }
}

/// The Super Saiyan Vegetas (his unit of the card in "The Androids" and "Perfect Cell", and the two Vegetas of "Perfect
/// Cell" who wear it) have a picture for every pose of Vegeta's sets the Super Vegeta has one for: the frames of the Final
/// Buster and the black-haired Vegeta's battle poses have the black-haired Vegeta's pixels, and a fade's stripes are looked
/// for among the unit's own poses (without the battle poses facing the enemy, the flash was a piece of a close-up).
#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_super_saiyan_vegetas_have_every_picture_of_the_super_vegeta() {
    let variants = pack().manifest.pose_variant;
    let of = |unit: u8, chapter: &str| -> std::collections::BTreeSet<String> {
        let when = format!("unit {unit}");
        variants
            .iter()
            .filter(|v| v.when == when && v.chapters.iter().any(|c| c == chapter))
            .filter(|v| v.art != "closeup")
            .map(|v| v.art.clone())
            .collect()
    };
    let wanted = of(132, "cell");
    assert!(
        wanted.contains("battle-vegeta-000") && wanted.contains("gallery-party-vegeta-u80-038")
    );
    for (unit, chapter) in [(75, "androids"), (75, "cell"), (131, "cell"), (141, "cell")] {
        let have = of(unit, chapter);
        let missing: Vec<&String> = wanted.difference(&have).collect();
        assert!(missing.is_empty(), "unit {unit} in {chapter}: {missing:?}");
    }
}

/// A stand-in with a condition draws its pose as another whatever art the unit has: the frames of the Final Buster and of
/// the beams (Vegeta's poses 28 and 30 to 34: the back views 801 and 802, the two hands, the power-up among the lightning,
/// the flight and the face), which the Super Saiyan Vegetas, Super Vegeta and Ultra Trunks have pictures of, have none in
/// the chapters where those units have them (a standing figure was drawn there, the game's pixels around it).
#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn no_stand_in_hides_the_final_busters_pictures() {
    const FRAMES: [&str; 6] = [
        "f35dcc2c31b7c3f7",
        "9dcfda806ca4968f",
        "3e6c8d444b6365ff",
        "a1640117258506c7",
        "858f9703d15b129a",
        "1ce03c0c659a0dbe",
    ];
    let units = ["unit 75", "unit 131", "unit 132", "unit 133", "unit 141"];
    let found: Vec<_> = pack()
        .manifest
        .pose_stand_in
        .iter()
        .filter(|s| FRAMES.contains(&s.key.as_str()))
        .filter(|s| s.when.as_deref().is_some_and(|w| units.contains(&w)))
        .filter(|s| {
            s.chapters.is_empty() || s.chapters.iter().any(|c| c == "androids" || c == "cell")
        })
        .map(|s| (s.key.clone(), s.when.clone()))
        .collect();
    assert!(found.is_empty(), "{found:?}");
}
