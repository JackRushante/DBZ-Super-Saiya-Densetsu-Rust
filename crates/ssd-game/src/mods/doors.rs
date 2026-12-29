//! The doors of a pack (`docs/mods/triggers.md`, "Doors"): a `[[door]]` table of a triggers file leads the party from a rectangle
//! of a map to a place on another map, and a way out leads it back to the exact place and facing it came in from. The set's
//! doors are one data item of the image (`ssd_mod::door`, `Family::Triggers` slot 1), read through the machine's bus.
//!
//! The evaluation is [`super::triggers`]'s hook (`03:F163`), run first on the frames the triggers run on (the party free, the
//! frame counter not at a multiple of 64): a door that acts takes the frame, as a trigger that starts a scene does.
//!
//! - **Which door.** The first door of the map, in the order of the set, whose rectangle holds the leader and whose
//!   conditions hold. A door whose conditions fail is skipped, unless it has a `locked_scene`: then it starts that scene (the
//!   pack's message, written as scene commands) and counts as the one the party stands in.
//! - **The stay.** The number of the door the party stands in (from 1) is kept in the door block (`state::DOOR_STAY_AT`). While
//!   the leader is inside that door's rectangle on its map, no door acts, so a way out that lands the party inside the rectangle
//!   of the door it went in by does not send it in again. After a way out the party also stands in any way in of that map
//!   whose rectangle holds the return place (the place stays in the block until the next way in): two ways in may overlap
//!   there. The stay is not saved.
//! - **A way in** keeps the return point (the map, the leader's position, the facing `$0D59` and the door's number) in the
//!   door block, then goes. A way out reads the return point, clears it and goes there, with the facing it saved or the way
//!   out's own; the stay is then the first door of the return map whose rectangle holds the return place (the door the party
//!   went in by). The door's number of the return point is kept for its layout and never read: a save made with another set
//!   of doors (another chapter's session, an older pack) numbers the doors otherwise. A way out without a return point goes
//!   to its own place when it has one, else it does nothing. One return point is kept: a way in taken from inside a house
//!   replaces it.
//! - **How it goes.** As the original's `go to map` (script `2C`, handler `03:B4D9`, `docs/re/data/maps.md`, section 8), with
//!   no scene: the map in `$01A0`, the leader's place in `$01AA` and `$01AC`, the camera's spot in `$01A6` and `$01A8` (the
//!   leader's place less `$80` and `$78`, at 0 at the least), the figure byte `$164B` at `$80` (seen), `$0716 = $A1` (the fade),
//!   `field_state = 3` and `game_mode = 0`. The original's fade and its map load follow. The leader's place of a door is the
//!   leader's own position, where `gomap` takes the position 128 pixels left and 120 above it.

use super::redirect::overlay;
use super::scene_ext::{Bus, Cpu};
use super::state::{DOOR_ACTIVE_AT, DOOR_MARK, DOOR_MARKER_AT, DOOR_RETURN_AT, DOOR_STAY_AT};
use super::triggers::{FRAME, FRAME_MASK, SCENE_ON, inside, party_free, test_holds, word};
use crate::data as d;
use ssd_mod::Family;
use ssd_mod::door::{FLAG_BACK, FLAG_DEST, FLAG_LOCKED, HEADER_LEN, NO_FACING};
use ssd_mod::trigger::{CONDITION_LEN, KIND_NOT, Test};
use ssd_oracle::Ctx;

/// The slot of the doors in `Family::Triggers`.
const SLOT: u16 = 1;
/// `$01A6`, `$01A8`, `$01AA`, `$01AC`: the camera's spot and the leader's place the map load reads (`00:8BA3..8BC4`).
const SPOT_X: u32 = 0x7E_01A6;
const SPOT_Y: u32 = 0x7E_01A8;
const PLACE_X: u32 = 0x7E_01AA;
const PLACE_Y: u32 = 0x7E_01AC;
/// How far the camera's spot is from the leader's place (`gomap`'s offsets).
const SPOT_PAST: (u16, u16) = (0x80, 0x78);
/// `$164B`: the figure byte of `gomap`; bit 7 set: the walking figure is seen.
const FIGURE: u32 = 0x7E_164B;
const FIGURE_SEEN: u8 = 0x80;
/// `$0D59`: the leader's facing (0 down, 1 up, 2 left, 3 right).
const FACING: u32 = 0x7E_0D59;
/// `$0716`: the map change's fade, set to `$A1` as `gomap` does; `field_state` (3: a change on its way).
const FADE: u32 = 0x7E_0716;
const FADE_ON: u8 = 0xA1;
const CHANGING: u8 = 3;
/// `scene_id` (`$01D8`).
const SCENE_ID: u32 = 0x7E_01D8;

/// One door of the set as the image holds it: its number from 1 (its position in the item). A door whose conditions do not
/// decode has `None` and never acts.
struct Record {
    index: u8,
    map: u8,
    back: bool,
    dest: Option<(u8, u16, u16)>,
    facing: Option<u8>,
    locked_scene: Option<u8>,
    rect: [u16; 4],
    conditions: Option<Vec<(Test, bool)>>,
}

/// A place to go: the map, the leader's position and the facing byte to write (`None` keeps the leader's).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Go {
    map: u8,
    x: u16,
    y: u16,
    facing: Option<u8>,
}

/// The return point as the door block keeps it: the place and facing the party went in from, and the number of the door.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Return {
    map: u8,
    x: u16,
    y: u16,
    facing: u8,
    door: u8,
}

/// What a door does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    /// Nothing starts.
    None,
    /// A way in (the door's number from 1): go, and keep the return point.
    In(Go, u8),
    /// A way out with the return point: go and clear it.
    Out(Go),
    /// A way out without a return point, to its own place.
    Fallback(Go),
    /// A locked door: its scene starts.
    Locked(u8),
}

/// What the dispatch does for the frame: the number of the door the party stands in afterwards (0 for none), and the act.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Decision {
    stay: u8,
    act: Act,
}

/// The records of the item at `list` (the layout of `ssd_mod::door`).
fn read_set(bus: &impl Bus, list: u32) -> Vec<Record> {
    let count = bus.read(list);
    let mut at = list + 1;
    let mut records = Vec::with_capacity(usize::from(count));
    for index in 1..=count {
        let flags = bus.read(at + 1);
        let facing = bus.read(at + 7);
        let rect = [word(bus, at + 9), word(bus, at + 11), word(bus, at + 13), word(bus, at + 15)];
        let conditions_len = bus.read(at + 17);
        records.push(Record {
            index,
            map: bus.read(at),
            back: flags & FLAG_BACK != 0,
            dest: (flags & FLAG_DEST != 0)
                .then(|| (bus.read(at + 2), word(bus, at + 3), word(bus, at + 5))),
            facing: (facing != NO_FACING && facing <= 3).then_some(facing),
            locked_scene: (flags & FLAG_LOCKED != 0).then(|| bus.read(at + 8)),
            rect,
            conditions: Some(Vec::with_capacity(usize::from(conditions_len))),
        });
        at += HEADER_LEN as u32;
        let record = records.last_mut().expect("just pushed");
        for _ in 0..conditions_len {
            let kind = bus.read(at);
            let test = Test::decode(kind & !KIND_NOT, word(bus, at + 1));
            record.conditions = match (record.conditions.take(), test) {
                (Some(mut list), Some(test)) => {
                    list.push((test, kind & KIND_NOT != 0));
                    Some(list)
                }
                _ => None,
            };
            at += CONDITION_LEN as u32;
        }
    }
    records
}

/// The return point the door block keeps, `None` when no door was gone through (the marker or the flag is not there).
fn read_return(bus: &impl Bus) -> Option<Return> {
    let marked =
        DOOR_MARK.iter().enumerate().all(|(k, &b)| bus.read(DOOR_MARKER_AT + k as u32) == b);
    if !marked || bus.read(DOOR_ACTIVE_AT) != 1 {
        return None;
    }
    let at = DOOR_RETURN_AT;
    Some(Return {
        map: bus.read(at),
        x: word(bus, at + 1),
        y: word(bus, at + 3),
        facing: bus.read(at + 5),
        door: bus.read(at + 6),
    })
}

/// The map and place of the last return point, spent or not: a way out clears the flag and leaves the place, which the next
/// way in replaces. `None` when the marker is not in place.
fn last_place(bus: &impl Bus) -> Option<(u8, u16, u16)> {
    let marked =
        DOOR_MARK.iter().enumerate().all(|(k, &b)| bus.read(DOOR_MARKER_AT + k as u32) == b);
    marked.then(|| {
        (bus.read(DOOR_RETURN_AT), word(bus, DOOR_RETURN_AT + 1), word(bus, DOOR_RETURN_AT + 3))
    })
}

/// The stay, 0 when the marker is not in place.
fn read_stay(bus: &impl Bus) -> u8 {
    let marked =
        DOOR_MARK.iter().enumerate().all(|(k, &b)| bus.read(DOOR_MARKER_AT + k as u32) == b);
    if marked { bus.read(DOOR_STAY_AT) } else { 0 }
}

/// Puts the door block in place (the marker, no return point, no stay), unless it already is.
fn mark(bus: &mut impl Bus) {
    let marked =
        DOOR_MARK.iter().enumerate().all(|(k, &b)| bus.read(DOOR_MARKER_AT + k as u32) == b);
    if marked {
        return;
    }
    for k in 0..=(DOOR_STAY_AT - DOOR_ACTIVE_AT) {
        bus.write(DOOR_ACTIVE_AT + k, 0);
    }
    for (k, &byte) in DOOR_MARK.iter().enumerate() {
        bus.write(DOOR_MARKER_AT + k as u32, byte);
    }
}

/// Keeps `stay`; the block is marked first when a stay is kept and the marker is not in place.
fn write_stay(bus: &mut impl Bus, stay: u8) {
    if stay == 0 && read_stay(&*bus) == 0 {
        return;
    }
    mark(bus);
    bus.write(DOOR_STAY_AT, stay);
}

fn write_word(bus: &mut impl Bus, address: u32, value: u16) {
    let [low, high] = value.to_le_bytes();
    bus.write(address, low);
    bus.write(address + 1, high);
}

/// What the dispatch does for this frame: the door the party stands in afterwards, and the act of the first door of `map` whose
/// rectangle holds the leader and whose conditions hold (or that is locked with a scene), unless the party stands in a door
/// already (its stay).
fn decide(
    bus: &impl Bus,
    records: &[Record],
    map: u8,
    leader: (u16, u16),
    stay: u8,
    returning: Option<Return>,
) -> Decision {
    // The party stands in the stay's door; and after a way out, in any way in of the map that holds the place it came back
    // to as the stay's door does (two ways in may overlap there, and the party went in by either).
    let came_back = last_place(bus).filter(|&(on, x, y)| {
        on == map
            && records.iter().any(|r| r.index == stay && r.map == map && inside(r.rect, (x, y)))
    });
    let standing = records.iter().any(|record| {
        record.map == map
            && inside(record.rect, leader)
            && (record.index == stay
                || (!record.back && came_back.is_some_and(|(_, x, y)| inside(record.rect, (x, y)))))
    });
    if stay != 0 && standing {
        return Decision { stay, act: Act::None };
    }
    for record in records.iter().filter(|r| r.map == map && inside(r.rect, leader)) {
        let Some(conditions) = &record.conditions else { continue };
        // Fly over a building as over the original's entrances (03:967E). Its map has a
        // way out to the place the party entered from. Roads between maps use doors too.
        if test_holds(bus, Test::Flying)
            && !record.back
            && !conditions.iter().any(|&(test, _)| test == Test::Flying)
            && let Some((to, ..)) = record.dest
            && records.iter().any(|exit| exit.map == to && exit.back)
        {
            continue;
        }
        let holds = conditions.iter().all(|&(test, negated)| test_holds(bus, test) != negated);
        if !holds {
            if let Some(scene) = record.locked_scene {
                return Decision { stay: record.index, act: Act::Locked(scene) };
            }
            continue;
        }
        let own = record.dest.map(|(map, x, y)| Go { map, x, y, facing: record.facing });
        let act = match (record.back, returning, own) {
            (false, _, Some(go)) => Act::In(go, record.index),
            (true, Some(back), _) => Act::Out(Go {
                map: back.map,
                x: back.x,
                y: back.y,
                facing: Some(record.facing.unwrap_or(back.facing)),
            }),
            (true, None, Some(go)) => Act::Fallback(go),
            _ => continue,
        };
        // After a way out the party stands at the place it went in from: the stay is the first door of that map whose
        // rectangle holds the place. The number the return point keeps is not read: a save made with another set of
        // doors (another chapter's session, an older pack) numbers them otherwise.
        let stay = match (act, returning) {
            (Act::Out(_), Some(back)) => records
                .iter()
                .find(|r| r.map == back.map && inside(r.rect, (back.x, back.y)))
                .map_or(0, |r| r.index),
            _ => 0,
        };
        return Decision { stay, act };
    }
    Decision { stay: 0, act: Act::None }
}

/// Starts the change of map: what `gomap` writes, with the leader's own place.
fn go(bus: &mut impl Bus, to: Go) {
    bus.write(d::MAP_ID, to.map);
    write_word(bus, PLACE_X, to.x);
    write_word(bus, PLACE_Y, to.y);
    write_word(bus, SPOT_X, to.x.saturating_sub(SPOT_PAST.0));
    write_word(bus, SPOT_Y, to.y.saturating_sub(SPOT_PAST.1));
    bus.write(FIGURE, FIGURE_SEEN);
    if let Some(facing) = to.facing {
        bus.write(FACING, facing);
    }
    bus.write(FADE, FADE_ON);
    bus.write(d::FIELD_STATE, CHANGING);
    bus.write(d::GAME_MODE, 0);
}

/// Decides for the frame and does it, on a free party: the stay, and a change of map or a scene. Returns whether a door took
/// the frame.
fn step(bus: &mut impl Bus, records: &[Record]) -> bool {
    let map = bus.read(d::MAP_ID);
    let leader = (word(&*bus, d::FOLLOW_TARGET_X), word(&*bus, d::FOLLOW_TARGET));
    let stay = read_stay(&*bus);
    let decision = decide(&*bus, records, map, leader, stay, read_return(&*bus));
    if decision.stay != stay {
        write_stay(bus, decision.stay);
    }
    match decision.act {
        Act::None => false,
        Act::Locked(scene) => {
            bus.write(SCENE_ID, scene);
            bus.write(d::STATE_1648, SCENE_ON);
            true
        }
        Act::In(to, door) => {
            // The way in: the return point is the place and facing the party leaves from, and the door the way out skips.
            mark(bus);
            bus.write(DOOR_ACTIVE_AT, 1);
            bus.write(DOOR_RETURN_AT, map);
            write_word(bus, DOOR_RETURN_AT + 1, leader.0);
            write_word(bus, DOOR_RETURN_AT + 3, leader.1);
            let facing = bus.read(FACING);
            bus.write(DOOR_RETURN_AT + 5, facing);
            bus.write(DOOR_RETURN_AT + 6, door);
            go(bus, to);
            true
        }
        Act::Out(to) => {
            bus.write(DOOR_ACTIVE_AT, 0);
            go(bus, to);
            true
        }
        Act::Fallback(to) => {
            go(bus, to);
            true
        }
    }
}

/// Evaluates the doors for the frame. Returns whether a door took the frame (a change of map, or the scene of a locked door).
pub(super) fn evaluate(ctx: &mut Ctx<'_>) -> bool {
    let Some(list) = overlay(ctx, Family::Triggers, SLOT) else { return false };
    let mut bus = Cpu(ctx);
    if !party_free(&bus) || bus.read(FRAME) & FRAME_MASK == 0 {
        return false;
    }
    let records = read_set(&bus, list);
    step(&mut bus, &records)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssd_mod::door::{Dest, Door, Facing};
    use ssd_mod::trigger::Condition;
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Memory(BTreeMap<u32, u8>);

    impl Bus for Memory {
        fn read(&self, address: u32) -> u8 {
            self.0.get(&address).copied().unwrap_or(0)
        }

        fn write(&mut self, address: u32, value: u8) {
            self.0.insert(address, value);
        }
    }

    const LIST: u32 = 0x7E_9000;

    fn way_in(map: u8, rect: [u16; 4], to: (u8, u16, u16), facing: Option<Facing>) -> Door {
        Door {
            map,
            rect,
            conditions: Vec::new(),
            back: false,
            dest: Some(Dest { map: to.0, x: to.1, y: to.2 }),
            facing,
            locked_scene: None,
        }
    }

    fn way_out(map: u8, rect: [u16; 4]) -> Door {
        Door { back: true, dest: None, ..way_in(map, rect, (0, 0, 0), None) }
    }

    fn load(doors: &[Door]) -> (Memory, Vec<Record>) {
        let mut memory = Memory::default();
        for (k, &byte) in ssd_mod::door::encode(doors).unwrap().iter().enumerate() {
            memory.write(LIST + k as u32, byte);
        }
        let records = read_set(&memory, LIST);
        (memory, records)
    }

    /// Puts the party on `map` at `(x, y)` facing `facing`.
    fn stand(memory: &mut Memory, map: u8, x: u16, y: u16, facing: u8) {
        memory.write(d::MAP_ID, map);
        write_word(memory, d::FOLLOW_TARGET_X, x);
        write_word(memory, d::FOLLOW_TARGET, y);
        memory.write(FACING, facing);
    }

    fn pending(memory: &Memory) -> (u8, u16, u16) {
        (memory.read(d::MAP_ID), word(memory, PLACE_X), word(memory, PLACE_Y))
    }

    #[test]
    fn the_records_read_back_what_the_packer_wrote() {
        let mut locked = way_in(66, [1, 2, 3, 4], (67, 5, 6), Some(Facing::Left));
        locked.conditions = vec![Condition { test: Test::Flag(3), negated: true }];
        locked.locked_scene = Some(90);
        let (_, records) = load(&[locked, way_out(64, [0, 0, 8, 8])]);
        assert_eq!((records[0].map, records[0].back, records[0].dest), (64, true, None));
        let second = &records[1];
        assert_eq!((second.index, second.map, second.rect), (2, 66, [1, 2, 3, 4]));
        assert_eq!(second.dest, Some((67, 5, 6)));
        assert_eq!((second.facing, second.locked_scene), (Some(2), Some(90)));
        assert_eq!(second.conditions.as_deref(), Some(&[(Test::Flag(3), true)][..]));
    }

    #[test]
    fn a_way_in_keeps_the_return_point_and_goes_with_the_originals_writes() {
        let (mut memory, records) =
            load(&[way_in(64, [100, 200, 32, 16], (65, 160, 220), Some(Facing::Up))]);
        stand(&mut memory, 64, 110, 205, 1);
        assert!(step(&mut memory, &records));
        assert_eq!(pending(&memory), (65, 160, 220));
        assert_eq!((word(&memory, SPOT_X), word(&memory, SPOT_Y)), (160 - 0x80, 220 - 0x78));
        assert_eq!(memory.read(FACING), 1, "the way in's facing");
        assert_eq!(memory.read(FADE), 0xA1);
        assert_eq!(memory.read(d::FIELD_STATE), 3);
        assert_eq!(memory.read(FIGURE), 0x80);
        assert_eq!(
            read_return(&memory),
            Some(Return { map: 64, x: 110, y: 205, facing: 1, door: 1 }),
            "the place and facing it left from"
        );
        assert_eq!(memory.read(DOOR_STAY_AT), 0);
    }

    #[test]
    fn a_way_out_returns_to_the_exact_place_and_facing_and_the_door_does_not_send_the_party_in_again()
     {
        let (mut memory, records) = load(&[
            way_in(64, [100, 200, 32, 16], (65, 160, 220), None),
            way_out(65, [150, 230, 32, 16]),
        ]);
        stand(&mut memory, 64, 111, 207, 3);
        assert!(step(&mut memory, &records));
        // In the house, the party walks to the way out, facing down.
        stand(&mut memory, 65, 160, 236, 0);
        assert!(step(&mut memory, &records));
        assert_eq!(pending(&memory), (64, 111, 207), "the place it came in from");
        assert_eq!(memory.read(FACING), 3, "the facing it came in with");
        assert_eq!(read_return(&memory), None, "the return point is spent");
        // Back on the map, inside the way in's rectangle: the stay keeps it quiet.
        stand(&mut memory, 64, 111, 207, 3);
        assert_eq!(read_stay(&memory), 1);
        assert!(!step(&mut memory, &records), "no second way in while the party stands there");
        stand(&mut memory, 64, 111, 300, 0);
        assert!(!step(&mut memory, &records));
        assert_eq!(read_stay(&memory), 0, "left the rectangle: the stay ends");
        stand(&mut memory, 64, 111, 207, 3);
        assert!(step(&mut memory, &records), "back in it: the door opens again");
    }

    #[test]
    fn after_a_way_out_the_party_stands_in_every_way_in_that_holds_the_return_place() {
        // Two ways in of map 64 overlap at the return place: the small one (door 1, first in the order) and the large one
        // the party went in by (door 2).
        let doors = [
            way_in(64, [100, 200, 32, 16], (66, 10, 10), None),
            way_in(64, [90, 190, 64, 48], (65, 160, 220), None),
            way_out(65, [150, 230, 32, 16]),
        ];
        let (mut memory, records) = load(&doors);
        stand(&mut memory, 64, 95, 195, 3);
        assert!(step(&mut memory, &records));
        assert_eq!(pending(&memory).0, 65, "in by the large door");
        stand(&mut memory, 65, 160, 236, 0);
        assert!(step(&mut memory, &records));
        assert_eq!(pending(&memory), (64, 95, 195));
        // Back at the place: it is inside the large door alone, the small one does not hold it.
        stand(&mut memory, 64, 95, 195, 3);
        assert!(!step(&mut memory, &records), "not sent in again");
        // The same with a return place inside both: the leader leaves the small one, still in the large one.
        let (mut memory, records) = load(&doors);
        stand(&mut memory, 64, 111, 207, 3);
        assert!(step(&mut memory, &records));
        assert_eq!(pending(&memory).0, 66, "the first door that holds the leader");
        let (mut memory, records) = load(&doors);
        mark(&mut memory);
        memory.write(DOOR_ACTIVE_AT, 1);
        memory.write(DOOR_RETURN_AT, 64);
        write_word(&mut memory, DOOR_RETURN_AT + 1, 111);
        write_word(&mut memory, DOOR_RETURN_AT + 3, 207);
        memory.write(DOOR_RETURN_AT + 6, 2);
        stand(&mut memory, 65, 160, 236, 0);
        assert!(step(&mut memory, &records));
        assert_eq!(pending(&memory), (64, 111, 207));
        stand(&mut memory, 64, 111, 207, 3);
        assert!(!step(&mut memory, &records));
        stand(&mut memory, 64, 95, 225, 3);
        assert!(!step(&mut memory, &records), "out of the small door, still in the large one");
        assert_ne!(read_stay(&memory), 0);
        stand(&mut memory, 64, 300, 300, 3);
        assert!(!step(&mut memory, &records));
        assert_eq!(read_stay(&memory), 0, "out of both: the stay ends");
        stand(&mut memory, 64, 95, 225, 3);
        assert!(step(&mut memory, &records), "back in the large one: it opens again");
        assert_eq!(pending(&memory).0, 65);
    }

    #[test]
    fn a_way_out_finds_its_stay_by_the_return_place_not_by_the_saved_number() {
        // A save made with another set of doors (another session, an older pack): the number it keeps names no door here,
        // or another one. The doors are numbered in the order of their maps: the way in of map 64 is door 1.
        let doors = [
            way_in(66, [0, 0, 8, 8], (67, 1, 1), None),
            way_in(64, [100, 200, 32, 16], (65, 160, 220), None),
            way_out(65, [150, 230, 32, 16]),
        ];
        for saved in [0, 2, 3, 255] {
            let (mut memory, records) = load(&doors);
            mark(&mut memory);
            memory.write(DOOR_ACTIVE_AT, 1);
            memory.write(DOOR_RETURN_AT, 64);
            write_word(&mut memory, DOOR_RETURN_AT + 1, 111);
            write_word(&mut memory, DOOR_RETURN_AT + 3, 207);
            memory.write(DOOR_RETURN_AT + 5, 3);
            memory.write(DOOR_RETURN_AT + 6, saved);
            stand(&mut memory, 65, 160, 236, 0);
            assert!(step(&mut memory, &records), "saved {saved}: the way out");
            assert_eq!(pending(&memory), (64, 111, 207), "saved {saved}");
            assert_eq!(
                read_stay(&memory),
                1,
                "saved {saved}: the door whose rectangle holds the place"
            );
            stand(&mut memory, 64, 111, 207, 3);
            assert!(!step(&mut memory, &records), "saved {saved}: not sent in again");
        }
        // A return place outside every door of its map: no stay.
        let (mut memory, records) = load(&doors);
        mark(&mut memory);
        memory.write(DOOR_ACTIVE_AT, 1);
        memory.write(DOOR_RETURN_AT, 64);
        write_word(&mut memory, DOOR_RETURN_AT + 1, 500);
        write_word(&mut memory, DOOR_RETURN_AT + 3, 500);
        memory.write(DOOR_RETURN_AT + 6, 1);
        stand(&mut memory, 65, 160, 236, 0);
        assert!(step(&mut memory, &records));
        assert_eq!(read_stay(&memory), 0);
    }

    #[test]
    fn a_way_out_with_its_own_facing_replaces_the_saved_one_and_one_without_a_return_point_uses_its_fallback()
     {
        let mut out = way_out(65, [0, 0, 64, 64]);
        out.facing = Some(Facing::Down);
        let (mut memory, records) = load(&[way_in(64, [0, 0, 8, 8], (65, 10, 10), None), out]);
        stand(&mut memory, 64, 2, 2, 3);
        assert!(step(&mut memory, &records));
        stand(&mut memory, 65, 10, 10, 1);
        assert!(step(&mut memory, &records));
        assert_eq!((pending(&memory), memory.read(FACING)), ((64, 2, 2), 0));
        // No return point and no fallback: nothing happens.
        let (mut none, records) = load(&[way_out(65, [0, 0, 64, 64])]);
        stand(&mut none, 65, 10, 10, 1);
        assert!(!step(&mut none, &records));
        // With a fallback.
        let mut fallback = way_out(65, [0, 0, 64, 64]);
        fallback.dest = Some(Dest { map: 64, x: 500, y: 600 });
        let (mut memory, records) = load(&[fallback]);
        stand(&mut memory, 65, 10, 10, 1);
        assert!(step(&mut memory, &records));
        assert_eq!(pending(&memory), (64, 500, 600));
        assert_eq!(memory.read(FACING), 1, "no facing given: the party keeps its own");
    }

    #[test]
    fn flight_skips_buildings_and_keeps_roads_and_explicit_flight_doors() {
        let clinic = way_in(65, [624, 400, 16, 32], (123, 256, 328), None);
        let exit = way_out(123, [240, 352, 32, 32]);
        let mut sky = way_in(65, [700, 400, 16, 32], (123, 256, 328), None);
        sky.conditions.push(Condition { test: Test::Flying, negated: false });
        let road = way_in(86, [736, 352, 32, 80], (64, 136, 616), Some(Facing::Right));
        let (mut memory, records) = load(&[clinic, exit, sky, road]);
        memory.write(d::GATE_FLAG_01BC, 1);
        stand(&mut memory, 65, 624, 424, 3);
        assert!(!step(&mut memory, &records), "fly past the clinic");
        assert_eq!(read_return(&memory), None);
        stand(&mut memory, 65, 700, 424, 3);
        assert!(step(&mut memory, &records), "a door for a flying party");
        assert_eq!(pending(&memory), (123, 256, 328));
        stand(&mut memory, 86, 736, 392, 3);
        assert!(step(&mut memory, &records), "fly east out of town");
        assert_eq!(pending(&memory), (64, 136, 616));
    }

    #[test]
    fn a_door_with_conditions_opens_only_when_they_hold_and_a_locked_one_starts_its_scene_once() {
        let mut door = way_in(64, [0, 0, 32, 32], (65, 50, 60), None);
        door.conditions = vec![Condition { test: Test::Flag(3), negated: false }];
        door.locked_scene = Some(90);
        let mut hidden = way_in(64, [0, 0, 32, 32], (66, 1, 1), None);
        hidden.conditions = vec![Condition { test: Test::Flag(3), negated: true }];
        let (mut memory, records) = load(&[door.clone(), hidden]);
        stand(&mut memory, 64, 5, 5, 0);
        // Locked: the first door's scene starts and the party stands in it.
        assert!(step(&mut memory, &records));
        assert_eq!((memory.read(SCENE_ID), memory.read(d::STATE_1648)), (90, SCENE_ON));
        assert_eq!(read_stay(&memory), 1);
        memory.write(d::STATE_1648, 0);
        assert!(
            !step(&mut memory, &records),
            "the scene does not start again while the party stands there"
        );
        // Flag 3 set: it opens once the party has left and come back.
        memory.write(d::STORY_FLAGS, 0b1000);
        stand(&mut memory, 64, 500, 500, 0);
        assert!(!step(&mut memory, &records));
        stand(&mut memory, 64, 5, 5, 0);
        assert!(step(&mut memory, &records));
        assert_eq!(pending(&memory), (65, 50, 60));
        // Without a locked scene a closed door is skipped, so the next door of the rectangle is tried.
        door.locked_scene = None;
        let mut other = Memory::default();
        let (_, records) = load(&[door, way_in(64, [0, 0, 32, 32], (66, 1, 1), None)]);
        stand(&mut other, 64, 5, 5, 0);
        assert!(step(&mut other, &records));
        assert_eq!(pending(&other), (66, 1, 1));
    }

    #[test]
    fn other_maps_and_a_position_outside_do_nothing() {
        let (mut memory, records) = load(&[way_in(64, [100, 100, 10, 10], (65, 1, 1), None)]);
        stand(&mut memory, 65, 105, 105, 0);
        assert!(!step(&mut memory, &records), "another map");
        stand(&mut memory, 64, 110, 105, 0);
        assert!(!step(&mut memory, &records), "the right edge is outside");
        assert_eq!(memory.read(FADE), 0);
    }

    #[test]
    fn the_camera_spot_is_clamped_at_zero_and_the_addresses_are_the_documented_ones() {
        let (mut memory, records) = load(&[way_in(64, [0, 0, 8, 8], (65, 40, 30), None)]);
        stand(&mut memory, 64, 1, 1, 0);
        assert!(step(&mut memory, &records));
        assert_eq!((word(&memory, SPOT_X), word(&memory, SPOT_Y)), (0, 0));
        assert_eq!((word(&memory, PLACE_X), word(&memory, PLACE_Y)), (40, 30));
        assert_eq!(
            (SPOT_X, SPOT_Y, PLACE_X, PLACE_Y),
            (0x7E_01A6, 0x7E_01A8, 0x7E_01AA, 0x7E_01AC)
        );
        assert_eq!((FIGURE, FACING, FADE, SCENE_ID), (0x7E_164B, 0x7E_0D59, 0x7E_0716, 0x7E_01D8));
    }
}
