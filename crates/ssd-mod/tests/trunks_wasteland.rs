//! "The Boy from the Future", the wasteland (64) redone and its cave (89): the camp by the ship, Bulma and her plane, the
//! scenes and the capsules. The pack opens without its art.

use ssd_mod::Pack;
use ssd_mod::trigger::{Test, Trigger};
use std::path::Path;

const DIR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples/story-trunks");

/// Flags: Bulma has landed, the chapter is over, the capsules of 64 (NE branch, SE pocket) and of the cave.
const LANDED: u16 = 66;
const OVER: u16 = 69;
const CAPSULES: [(u16, u8, u16); 3] = [(153, 64, 70), (154, 64, 71), (155, 89, 72)];

fn pack() -> Pack {
    Pack::open(Path::new(DIR)).unwrap()
}

fn triggers(pack: &Pack) -> Vec<Trigger> {
    pack.manifest.triggers.iter().flat_map(|e| pack.triggers(e).unwrap().unwrap()).collect()
}

fn source(pack: &Pack, scene: u16) -> String {
    let entry = pack.manifest.scene.iter().find(|e| e.id == scene).unwrap_or_else(|| {
        panic!("scene {scene} is declared");
    });
    let script = pack.scene(entry).unwrap().unwrap();
    assert!(script.commands().count() > 0, "scene {scene}");
    std::fs::read_to_string(Path::new(DIR).join(&entry.file)).unwrap()
}

/// The conditions of a trigger as `(flag, wanted set)`.
fn conditions(trigger: &Trigger) -> Vec<(u16, bool)> {
    trigger
        .conditions
        .iter()
        .map(|c| match c.test {
            Test::FlagX(flag) => (flag, !c.negated),
            other => panic!("a flagx condition, not {other:?}"),
        })
        .collect()
}

fn one_trigger(pack: &Pack, scene: u16) -> Trigger {
    let found: Vec<_> =
        triggers(pack).into_iter().filter(|t| u16::from(t.scene) == scene).collect();
    assert_eq!(found.len(), 1, "scene {scene}");
    found.into_iter().next().unwrap()
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn bulma_lands_once_and_never_in_a_save_past_the_vanguard() {
    let pack = pack();
    let scene = source(&pack, 149);
    for line in ["still 28,", "flagx.set 66", "still.off"] {
        assert!(scene.contains(line), "{line}");
    }
    let trigger = one_trigger(&pack, 149);
    assert_eq!(trigger.map, 64);
    let when = conditions(&trigger);
    assert!(when.contains(&(LANDED, false)) && when.contains(&(2, false)), "{when:?}");

    // Bulma (record 18: record 11 is Trunks in this chapter) stands by her plane from her landing to the chapter's end.
    let entry = pack.manifest.map.iter().find(|e| e.id == 64).unwrap();
    let map = pack.map(entry).unwrap().unwrap();
    let bulma = map.objects.iter().find(|o| o.object == 18).expect("Bulma");
    assert_eq!((bulma.shown_if, bulma.hidden_if), (Some(LANDED), Some(OVER)));
    assert!((1270..1330).contains(&bulma.message), "{}", bulma.message);
    let plane = pack
        .manifest
        .map_prop
        .iter()
        .find(|p| p.map == 64 && p.file.ends_with("/bulma-plane.png"))
        .expect("the plane");
    assert_eq!(plane.when, ["flagx 66", "not flagx 69"]);
    // Her figure is the chapter's own picture, on a record no other figure of the chapter has.
    let figure = pack
        .manifest
        .pose_variant
        .iter()
        .find(|v| v.art == "field-frieza-force-003" && v.chapters == ["trunks"])
        .expect("Bulma's figure");
    assert_eq!(figure.when, "always");
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_vanguard_scene_opens_on_the_ships_still() {
    let scene = source(&pack(), 83);
    let still = scene.find("still 27,").expect("still 27");
    assert!(still < scene.find("text 410").unwrap(), "at the start of the scene");
    assert!(still < scene.find("still.off").unwrap());
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_capsules_of_the_wasteland_and_the_cave_are_taken_once_each() {
    let pack = pack();
    // A Medkit, an Armor and, deepest, a Senzu.
    for ((scene, map, flag), object) in CAPSULES.into_iter().zip([41, 42, 40]) {
        let text = source(&pack, scene);
        let room = text.find("item.room 1,").expect("asks for room first");
        let give = text.find(&format!("item.give {object}")).expect("the gift");
        let taken = text.find(&format!("flagx.set {flag}")).expect("the flag");
        assert!(room < give && give < taken, "scene {scene}");
        let trigger = one_trigger(&pack, scene);
        assert_eq!(trigger.map, map, "scene {scene}");
        assert_eq!(conditions(&trigger), [(flag, false)], "scene {scene}");
        let [left, top, width, height] = trigger.rect;
        let capsule = pack.manifest.map_prop.iter().find(|p| {
            p.map == map
                && p.file.ends_with("/capsule.png")
                && (left..left + width).contains(&p.at[0])
                && (top..=top + height).contains(&p.at[1])
        });
        assert_eq!(capsule.expect("its capsule").when, [format!("not flagx {flag}")]);
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_camp_stands_round_the_ship_until_the_landing_is_won() {
    let pack = pack();
    let props = |name: &str| -> Vec<_> {
        pack.manifest
            .map_prop
            .iter()
            .filter(|p| p.map == 64 && p.file.ends_with(&format!("/{name}.png")))
            .collect()
    };
    // Tents and crates, gone once King Cold is beaten.
    let (tents, crates) = (props("frieza-tent"), props("frieza-crates"));
    assert!(tents.len() >= 3 && crates.len() >= 2, "{} {}", tents.len(), crates.len());
    for prop in tents.iter().chain(&crates) {
        assert_eq!(prop.when, ["not flagx 3"], "{}", prop.file);
    }
    // Five soldiers in the camp (the ship's plain, west of x 384) and the vanguard still in the pass, nobody in a clump.
    let soldiers: Vec<_> =
        ["soldier", "trooper", "elite", "captain"].into_iter().flat_map(props).collect();
    let camp: Vec<_> = soldiers.iter().filter(|p| p.at[0] < 384 && p.at[1] < 320).collect();
    assert_eq!(camp.len(), 5, "the camp");
    for prop in &camp {
        assert_eq!(prop.when, ["not flagx 3"], "{}", prop.file);
    }
    let pass: Vec<_> = soldiers.iter().filter(|p| p.at[0] >= 720 && p.at[1] >= 288).collect();
    assert_eq!(pass.len(), 3, "the vanguard");
    assert_eq!(soldiers.len(), 8);
    for prop in &pass {
        assert_eq!(prop.when, ["not flagx 2"], "{}", prop.file);
    }
    for (k, a) in soldiers.iter().enumerate() {
        for b in &soldiers[k + 1..] {
            let apart = a.at[0].abs_diff(b.at[0]).max(a.at[1].abs_diff(b.at[1]));
            assert!(apart >= 24, "{:?} and {:?}", a.at, b.at);
        }
    }
}

#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_cave_has_its_two_chambers_pool_and_the_way_back_to_the_wasteland() {
    let pack = pack();
    let doors: Vec<_> =
        pack.manifest.triggers.iter().flat_map(|e| pack.doors(e).unwrap().unwrap()).collect();
    // The way back to the town leaves by the map's west edge.
    let town = doors.iter().find(|d| d.map == 64 && d.dest.is_some_and(|at| at.map == 86));
    let [left, _, width, _] = town.expect("the way to the town").rect;
    assert_eq!((left, width), (0, 32));
    assert!(doors.iter().any(|d| d.map == 89 && d.dest.is_some_and(|at| at.map == 64)));
    // The cave's capsule is in its far chamber, past the middle of the map.
    let capsule = one_trigger(&pack, 155);
    assert!(capsule.rect[0] > 384, "{:?}", capsule.rect);
}

/// The south-west passage to the town is as wide as its door, not a slit under the cliff's face: from the arrival out of
/// the town the leader reaches the map's edge on five rows of 8 pixels, the road's among them.
///
/// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-mod -- --ignored`.
#[test]
#[ignore = "needs SSD_ROM_PATH"]
fn the_way_back_to_the_town_is_open_across_its_passage() {
    let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
    let rom = ssd_rom::normalize(&rom, None).unwrap().bytes;
    let (width, open) = ssd_mod::home::open_quarters(&rom, &pack(), 64).expect("the map");
    for y in [600_usize, 608, 616, 624, 632] {
        let blocked: Vec<_> =
            (16..=136).step_by(8).filter(|x| !open[y / 8 * width + x / 8]).collect();
        assert!(blocked.is_empty(), "row {y}: blocked at x {blocked:?}");
    }
}

/// The cave's door is the mouth's own cells, as drawn (the leader walks as high as y 454 before the rock).
#[test]
#[cfg_attr(not(story_drawings), ignore = "needs the story pack's drawings (see CONTRIBUTING.md)")]
fn the_cave_mouths_door_is_the_mouth_alone() {
    let pack = pack();
    let doors: Vec<_> =
        pack.manifest.triggers.iter().flat_map(|e| pack.doors(e).unwrap().unwrap()).collect();
    let mouth = doors.iter().find(|d| d.map == 64 && d.dest.is_some_and(|at| at.map == 89));
    assert_eq!(mouth.expect("the cave mouth").rect, [544, 432, 32, 16]);
}
