//! Gingertown's emptied homes and the canyon's creatures (`examples/story-trunks`, chapter `cell`), walked against the real
//! game, headless: each of the four doors in and out, what there is to look at inside, and a random battle in the canyon.
//!
//! Needs the game's ROM and the pack's art:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test cell_places3_real_rom -- --ignored --nocapture`.
//! `SSD_FRAMES=<dir>` writes the frames ([`look`]) and `SSD_CLASSIC=<dir>` the game's own pictures.

#![allow(dead_code)]

mod cell_walk;
mod look;
mod nav;

use cell_walk::*;

/// A picture in both looks, under `name`.
fn pictures(play: &mut Play, name: &str) {
    play.picture(name);
    if let Some(look) = play.look.as_mut() {
        look.sample(name);
    }
}

/// A home's two looks: where to walk, the scene, the flag.
type Looks = [(&'static str, [u16; 4], u8, usize); 2];

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn gingertowns_emptied_homes() {
    // Gingertown after Cell has gone, the party on the road into the town.
    let stand_in = "scene stand_in:
    flagx.set 100
    unit.fuse 2, 121
    flagx.set 120
    flagx.set 121
    flagx.set 101
    gomap $80, 91, 40, 512
    end
";
    let mut play = Play::start(Some(stand_in));
    begin(&mut play);
    assert_eq!(play.map(), 91);

    // Each home: the door's rectangle, its map, and its two looks.
    let homes: [(&str, [u16; 4], u8, Looks); 4] = [
        (
            "the-yellow-dome",
            [304, 656, 16, 32],
            106,
            [("computer", [284, 300, 8, 24], 112, 190), ("capsule", [268, 236, 8, 24], 113, 191)],
        ),
        (
            "the-white-dome",
            [560, 144, 16, 32],
            107,
            [("television", [300, 308, 8, 24], 114, 192), ("bench", [292, 204, 8, 24], 115, 193)],
        ),
        (
            "the-red-house",
            [480, 544, 16, 32],
            108,
            [("telephone", [338, 234, 8, 8], 116, 194), ("meal", [196, 204, 8, 24], 117, 195)],
        ),
        (
            "the-townhouse",
            [272, 192, 16, 32],
            109,
            [("chair", [292, 292, 8, 24], 118, 196), ("sofa", [204, 232, 8, 8], 119, 197)],
        ),
    ];
    for (name, way_in, map, looks) in homes {
        let [x, y, width, height] = way_in;
        play.go(name, [x + width / 2 - 2, y + height + 6, 5, 9]);
        pictures(&mut play, &format!("{name}-doorstep"));
        each_side(&mut play, name, way_in, map);
        // Off the doorstep, so that the door opens again.
        play.go(name, [x + 40, y + height + 4, 8, 8]);
        play.door(name, way_in, map);
        play.wait(120);
        pictures(&mut play, &format!("{name}-inside"));
        let (medkits, zeni) = (play.item_count(41), play.zeni());
        for (what, goal, id, flag) in looks {
            scene(&mut play, what, goal, id, flag);
            pictures(&mut play, &format!("{name}-{what}"));
        }
        assert_eq!(play.item_count(41) - medkits, usize::from(map == 106), "{name}: the capsule");
        assert_eq!(play.zeni() - zeni, if map == 109 { 30 } else { 0 }, "{name}: the coins");
        play.door(name, [240, 352, 32, 32], 91);
        assert!(
            play.leader().0.abs_diff(x + width / 2) <= 16
                && play.leader().1.abs_diff(y + height) <= 16,
            "{name}: back on its own doorstep, not {:?}",
            play.leader()
        );
        play.wait(120);
        in_bounds(&play, name);
        play.wait(120);
        pictures(&mut play, &format!("{name}-out"));
        play.go(name, [x + 40, y + height + 4, 8, 8]);
    }
    if let Some(look) = &play.look {
        look.finish();
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_battle_in_the_canyon() {
    let stand_in = "scene stand_in:
    flagx.set 100
    unit.fuse 2, 121
    flagx.set 101
    flagx.set 102
    gomap $80, 95, 104, 528
    end
";
    let mut play = Play::start(Some(stand_in));
    begin(&mut play);
    assert_eq!(play.map(), 95);
    pictures(&mut play, "canyon-field");
    // A weak group runs from so strong a party at once: walk on until one stands and fights.
    for lap in 0..120 {
        if play.random.iter().any(|fought| fought.frames > 600) {
            break;
        }
        let goal = if lap % 2 == 0 { [264, 640, 16, 16] } else { [168, 640, 16, 16] };
        play.go("the south field", goal);
    }
    assert!(play.random.iter().any(|fought| fought.frames > 600), "a battle that is fought");
    for fought in &play.random {
        assert!(
            [166, 167, 168, 169, 170, 171, 172, 174].contains(&fought.group),
            "{}",
            fought.group
        );
    }
    play.randoms("the canyon");
    pictures(&mut play, "canyon-after");
    // One more, brought on, for its picture: `encounter_level` at 16 and the timer run out.
    play.machine.write_wram(0x7E_0D8A, &[16]).unwrap();
    play.machine.write_wram(0x7E_00AA, &[0]).unwrap();
    assert!(play.hold_until(up(), 600, cell_walk::Play::in_battle), "the battle comes");
    play.wait(420);
    pictures(&mut play, "canyon-battle");
    play.press_a(400);
    pictures(&mut play, "canyon-battle-enemies");
    let fought = play.fight("random-pictured");
    report(&mut play, "the pictured battle", &fought);
    play.settle();
    if let Some(look) = &play.look {
        look.finish();
    }
}

/// The camera (`$33`, `$35`) is inside the map, as the walk keeps it: `0 ..= (blocks - 1) * 256` on each axis.
fn in_bounds(play: &Play, what: &str) {
    let camera = (play.word(0x7E_0033), play.word(0x7E_0035));
    let most = |size: u32| (u16::from(play.byte(size)) - 1) * 256;
    assert!(
        camera.0 <= most(0x7E_0703) && camera.1 <= most(0x7E_0702),
        "{what}: the camera {camera:?} is outside the map"
    );
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn an_arrival_near_an_edge_keeps_the_maps_bounds() {
    // `gomap` takes the camera's spot: the leader is 128 right of and 120 below it. Map 91 is 768 pixels square.
    for (edge, x, y, camera) in [
        ("left", 65_504_u16, 300_u16, (0, 300)),
        ("top", 184, 65_480, (184, 0)),
        ("right", 560, 300, (512, 300)),
        ("bottom", 184, 568, (184, 512)),
    ] {
        let stand_in = format!(
            "scene stand_in:
    flagx.set 100
    flagx.set 120
    flagx.set 121
    flagx.set 101
    gomap $80, 91, {x}, {y}
    end
"
        );
        let mut play = Play::start(Some(&stand_in));
        begin(&mut play);
        assert_eq!(play.map(), 91);
        play.wait(120);
        assert_eq!((play.word(0x7E_0033), play.word(0x7E_0035)), camera, "{edge}");
    }
}
