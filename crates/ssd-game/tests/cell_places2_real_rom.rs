//! The walk of the places of the second part of "Perfect Cell" (`examples/story-trunks`, maps 99 to 105) against the
//! real game, headless: every door, every thing to look at, the people, the clearings of the story's fights and the
//! places of the flights. A stand-in opening puts the party on the map.
//!
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test cell_places2_real_rom -- --ignored --nocapture`. For the
//! frames run one test at a time with `SSD_FRAMES=<dir>/<test>` (Enhanced) and `SSD_CLASSIC=<dir>/<test>/classic`.

mod cell_walk;
mod look;
mod nav;

use cell_walk::{Play, begin, scene};

/// The chapter started with the leader at `(x, y)` of `map`.
fn start(map: u8, (x, y): (u16, u16)) -> Play {
    let opening = format!(
        "scene intro:\n    flagx.set 100\n    fade $8f\n    wait $10\n    gomap $80, {map}, {}, {}\n    \
         fade $0f\n    end\n",
        x.wrapping_sub(128),
        y.wrapping_sub(120)
    );
    let mut play = Play::start(Some(&opening));
    begin(&mut play);
    assert_eq!(play.map(), map);
    play.picture(&format!("map{map}-arrival"));
    play
}

/// Walks to the middle of `rect` and takes the picture there.
fn visit(play: &mut Play, what: &str, [x, y, width, height]: nav::Rect) {
    let map = play.map();
    let middle = [x + width / 2 - 8, y + height / 2 - 8, 17, 17];
    play.go(what, middle);
    play.wait(150);
    assert_eq!(play.map(), map, "{what}");
    assert!(nav::inside(middle, play.leader()), "{what}: at {:?}", play.leader());
    play.picture(what);
}

/// A thing to look at: its scene, with a picture of its first words.
fn look_at(play: &mut Play, what: &str, goal: nav::Rect, id: u8, flag: usize) {
    play.meet(what, goal, id);
    play.wait(200);
    play.picture(what);
    play.through(what, 20_000, |p| p.flagx(flag));
}

/// The way out of a place: the take-off scene of the story opens its window when the leader comes into the rectangle.
fn take_off(play: &mut Play, what: &str, rect: nav::Rect, id: u8) {
    play.meet(what, rect, id);
    play.wait(120);
    play.picture(what);
}

/// A person who speaks each time the party comes up.
fn come_up_to(play: &mut Play, what: &str, goal: nav::Rect, id: u8) {
    play.meet(what, goal, id);
    play.wait(200);
    play.picture(what);
    play.through(what, 20_000, |_| true);
}

fn door(play: &mut Play, what: &str, rect: nav::Rect, to: u8) {
    play.door(what, rect, to);
    play.wait(120);
    play.picture(what);
}

fn finish(play: &Play) {
    if let Some(look) = &play.look {
        look.finish();
    }
}

#[test]
#[ignore = "needs the ROM"]
fn the_lookout_and_the_room() {
    let mut play = start(104, (488, 296));
    come_up_to(&mut play, "popo", [624, 160, 32, 16], 183);
    door(&mut play, "lookout-to-room", [688, 128, 16, 32], 99);
    look_at(&mut play, "beds", [128, 240, 80, 16], 180, 230);
    look_at(&mut play, "hourglass", [272, 240, 32, 16], 181, 231);
    scene(&mut play, "larder", [320, 224, 64, 16], 182, 232);
    door(&mut play, "room-to-void", [240, 160, 32, 16], 100);
    visit(&mut play, "trials", [288, 416, 192, 128]);
    look_at(&mut play, "void-edge", [96, 384, 32, 48], 185, 233);
    door(&mut play, "void-to-room", [368, 272, 32, 32], 99);
    door(&mut play, "room-to-lookout", [240, 336, 32, 32], 104);
    take_off(&mut play, "take-off-104", [480, 336, 64, 32], 215);
    finish(&play);
}

#[test]
#[ignore = "needs the ROM"]
fn kame_house() {
    let mut play = start(105, (392, 408));
    play.talk("bulma", (376, 280), 20);
    play.talk("chichi", (424, 264), 20);
    come_up_to(&mut play, "roshi", [288, 272, 32, 16], 184);
    take_off(&mut play, "take-off-105", [368, 464, 32, 32], 212);
    finish(&play);
}

#[test]
#[ignore = "needs the ROM"]
fn the_western_islands() {
    let mut play = start(101, (360, 616));
    visit(&mut play, "clearing-101", [288, 240, 208, 144]);
    look_at(&mut play, "islands-view", [128, 192, 32, 32], 186, 234);
    take_off(&mut play, "take-off-101", [336, 672, 64, 32], 224);
    finish(&play);
}

#[test]
#[ignore = "needs the ROM"]
fn the_eastern_islands() {
    let mut play = start(102, (168, 536));
    visit(&mut play, "clearing-102", [400, 320, 208, 144]);
    look_at(&mut play, "footprints", [624, 640, 32, 32], 187, 235);
    take_off(&mut play, "take-off-102", [80, 512, 48, 48], 225);
    finish(&play);
}

#[test]
#[ignore = "needs the ROM"]
fn the_rocky_coast() {
    let mut play = start(103, (184, 616));
    visit(&mut play, "clearing-vegeta", [192, 176, 208, 144]);
    look_at(&mut play, "coast-view", [576, 160, 32, 32], 188, 236);
    visit(&mut play, "clearing-perfect", [352, 448, 208, 144]);
    take_off(&mut play, "take-off-103", [144, 656, 96, 32], 227);
    finish(&play);
}
