//! The towns of "Perfect Cell" (`examples/story-trunks`, chapter `cell`) walked against the real game, headless:
//! Gingertown with its shop that has no keeper and its house, the arrival's scenes, the capsules and Piccolo against Cell;
//! the airfield town with its terminal and shop, its people, and the party against Cell on the runway. Every door is
//! entered from each of its cells, and every battle is fought by the game with the input a player gives.
//!
//! Needs the game's ROM and the pack's art:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test cell_towns_real_rom -- --ignored --nocapture`.
//! `SSD_FRAMES=<dir>` writes the frames ([`look`]).

#![allow(dead_code)]

mod cell_walk;
mod look;
mod nav;

use cell_walk::*;

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn gingertown_its_insides_and_piccolo_against_cell() {
    let mut play = Play::start(None);
    begin(&mut play);
    assert_eq!(play.map(), 91);

    scene(&mut play, "the arrival", [160, 544, 16, 8], 100, 120);
    assert!(!play.order().contains(&2), "Piccolo has gone ahead");
    scene(&mut play, "the clothes", [160, 488, 16, 8], 101, 121);

    // the shop with nobody in it
    each_side(&mut play, "Gingertown's shop", [240, 352, 32, 32], 92);
    play.door("into the shop", [240, 352, 32, 32], 92);
    shop(&mut play, "the empty shop", 232);
    play.door("out of the shop", [240, 352, 32, 32], 91);
    play.go("off the doorstep", [264, 390, 8, 8]);

    // the house: the table, the television, the shelf
    each_side(&mut play, "the house", [256, 544, 16, 32], 93);
    play.door("into the house", [256, 544, 16, 32], 93);
    scene(&mut play, "the table", [292, 296, 8, 16], 106, 125);
    scene(&mut play, "the television", [168, 248, 16, 16], 107, 126);
    let medkits = play.item_count(41);
    scene(&mut play, "the shelf", [200, 180, 16, 8], 108, 127);
    assert_eq!(play.item_count(41), medkits + 1);
    play.door("out of the house", [240, 352, 32, 32], 91);
    play.go("off the doorstep", [258, 592, 12, 12]);

    // the capsules at the dead ends
    for (what, goal, id, flag, object) in [
        ("the garden", [672, 656, 16, 16], 104, 124, 41),
        ("the hedge", [80, 96, 16, 8], 102, 122, 40),
        ("the lane", [376, 176, 16, 16], 103, 123, 41),
    ] {
        let held = play.item_count(object);
        scene(&mut play, what, goal, id, flag);
        assert_eq!(play.item_count(object), held + 1, "{what}");
    }

    // the square: Piccolo against Cell
    play.meet("the square", [584, 252, 8, 8], 105);
    let fought = play.fight("piccolo-against-cell");
    report(&mut play, "Piccolo against Cell", &fought);
    assert!(!fought.game_over);
    assert_eq!(fought.group, 159);
    play.through("after the Solar Flare", 20_000, |p| p.flagx(101));
    assert_eq!(play.map(), 91);
    let mut party = play.order();
    party.sort_unstable();
    assert_eq!(party, [0, 1, 2, 3, 4, 5, 9], "the party is together again");
    for id in [41, 42, 43] {
        assert!(play.stills.contains(&id), "still {id}");
    }
    if let Some(look) = &play.look {
        look.finish();
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_airfield_town_its_insides_and_the_party_against_cell() {
    // The story up to here, as the other places of the slice leave it, and the party put on the town's road.
    let stand_in = "scene stand_in:
    flagx.set 100
    unit.fuse 2, 121
    join 7
    flagx.set 101
                        flagx.set 102
    flagx.set 103
    gomap $80, 96, 40, 512
    end
";
    let mut play = Play::start(Some(stand_in));
    begin(&mut play);
    assert_eq!(play.map(), 96);

    scene(&mut play, "the arrival", [160, 544, 16, 8], 110, 128);

    for (what, at) in [("neighbour", (120, 232)), ("old man", (280, 584)), ("mother", (344, 664))] {
        play.talk(what, at, 18);
    }
    each_side(&mut play, "the terminal", [352, 192, 32, 32], 97);
    play.door("into the terminal", [352, 192, 32, 32], 97);
    // The clerk hides behind the counter and answers across it.
    for (what, at, below) in
        [("clerk", (184, 264), 48), ("traveller", (296, 200), 18), ("woman", (216, 328), 18)]
    {
        play.talk(what, at, below);
    }
    play.door("out of the terminal", [240, 352, 32, 32], 96);
    play.go("off the doorstep", [362, 240, 12, 12]);
    each_side(&mut play, "the airfield's shop", [240, 352, 32, 32], 98);
    play.door("into the shop", [240, 352, 32, 32], 98);
    shop(&mut play, "the airfield's shop", 264);
    play.door("out of the shop", [240, 352, 32, 32], 96);

    play.meet("the runway", [584, 224, 16, 8], 111);
    play.weaken = Some(60);
    let fought = play.fight("the-party-against-cell");
    report(&mut play, "the party against Cell", &fought);
    assert!(!fought.game_over);
    assert_eq!(fought.group, 159);
    play.through("the children", 20_000, |p| p.flagx(104));
    for id in [43, 44] {
        assert!(play.stills.contains(&id), "still {id}");
    }
    // the town after Cell has gone
    play.talk("neighbour-after", (120, 232), 18);
    if let Some(look) = &play.look {
        look.finish();
    }
}
