//! The doors of a data pack: a `[[door]]` table of a triggers file names a rectangle of a map where the leader goes through to
//! another map, and, for the way back, a door that leads to the place the party came in from. The doors of all the packs of a
//! set are compiled into one data item of the image (`Family::Triggers`, slot 1), which the game's trigger dispatch reads
//! (`ssd_game::mods::doors`). The conditions are the triggers' (`trigger.rs`).
//!
//! ```toml
//! [[door]]                       # a way in: the leader appears on map 65 at (160, 200), facing up
//! map = 64                       # 0 to 127: the map the door is on
//! rect = [960, 704, 32, 16]      # x, y, width, height in pixels: tested on the leader's position, as a trigger's
//! when = ["flag 3"]              # optional: the door opens only when all hold
//! to = 65                        # 0 to 127: the map it leads to
//! x = 160                        # 0 to 65535: where the leader stands on that map
//! y = 200
//! facing = "up"                  # optional: "down", "up", "left" or "right"; without it the party keeps its facing
//! locked_scene = 90              # optional: the scene that starts when the conditions do not hold
//!
//! [[door]]                       # the way out: the exact place and facing the party came in from
//! map = 65
//! rect = [128, 232, 64, 16]
//! back = true
//! ```
//!
//! A way in keeps the place and the facing the party leaves from, in the mod state (`ssd_game::mods::state`), and a way out
//! (`back = true`) returns the party there, so the pack never lists the return spot. A way out may also carry `to`, `x` and `y`
//! (and `facing`): where it leads when no way in was taken, for instance after a chapter's start inside a house. A way out's
//! `facing` replaces the facing it saved. Any other key is an error. Every error names the door by its number in the file,
//! counted from 1.
//!
//! The data item (all numbers little-endian): `count:u8`, then `count` records sorted by map id (the doors of one map keep the
//! order of their packs and files). A record is `map:u8`, `flags:u8` ([`FLAG_BACK`], [`FLAG_DEST`], [`FLAG_LOCKED`]),
//! `to_map:u8`, `to_x:u16`, `to_y:u16`, `facing:u8` ([`NO_FACING`] or 0 down, 1 up, 2 left, 3 right), `locked_scene:u8`,
//! `x:u16`, `y:u16`, `width:u16`, `height:u16` and `n:u8` (the number of conditions), then `n` conditions as the triggers'.

use crate::trigger::{
    CONDITION_LEN, Condition, KIND_NOT, MAX_CONDITIONS, MAX_MAP, Test, condition,
};
use serde::Deserialize;
use std::fmt;

/// The most doors in a set: the game keeps the number of the door the party stands in (from 1) in one byte.
pub const MAX_DOORS: usize = 255;
/// The length of a record's header (up to the count of its conditions, inclusive).
pub const HEADER_LEN: usize = 18;
/// The bits of a record's flags: a way out, a place to go (a way in's, or a way out's fallback), a scene when locked.
pub const FLAG_BACK: u8 = 1;
pub const FLAG_DEST: u8 = 2;
pub const FLAG_LOCKED: u8 = 4;
/// The facing byte of a door that gives none.
pub const NO_FACING: u8 = 0xFF;

/// A facing, as the game's code `$0D59` has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Facing {
    Down = 0,
    Up = 1,
    Left = 2,
    Right = 3,
}

impl Facing {
    /// The facing of a byte of the item or of `$0D59`, `None` for a byte past 3.
    #[must_use]
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            0 => Some(Self::Down),
            1 => Some(Self::Up),
            2 => Some(Self::Left),
            3 => Some(Self::Right),
            _ => None,
        }
    }

    fn parse(text: &str) -> Option<Self> {
        match text {
            "down" => Some(Self::Down),
            "up" => Some(Self::Up),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            _ => None,
        }
    }
}

/// A place the leader goes to: a map and the leader's position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dest {
    pub map: u8,
    pub x: u16,
    pub y: u16,
}

/// One door. `back` makes it a way out; `dest` is a way in's place, or a way out's fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Door {
    pub map: u8,
    pub rect: [u16; 4],
    pub conditions: Vec<Condition>,
    pub back: bool,
    pub dest: Option<Dest>,
    pub facing: Option<Facing>,
    pub locked_scene: Option<u8>,
}

/// A triggers file whose doors are refused. Each names the door by its number, counted from 1.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DoorError {
    /// The file's TOML does not parse, or `door` is not a list of tables.
    File(String),
    /// Door `index` is refused for `problem`.
    Door { index: usize, problem: String },
    /// A set has `count` doors, more than [`MAX_DOORS`].
    Doors { count: usize },
}

impl fmt::Display for DoorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(message) => write!(f, "the file is not a triggers file: {message}"),
            Self::Door { index, problem } => write!(f, "door {index}: {problem}"),
            Self::Doors { count } => {
                write!(f, "the set has {count} doors: at most {MAX_DOORS} are allowed")
            }
        }
    }
}

impl std::error::Error for DoorError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawDoor {
    map: i64,
    rect: Vec<i64>,
    #[serde(default)]
    when: Vec<String>,
    to: Option<i64>,
    x: Option<i64>,
    y: Option<i64>,
    facing: Option<String>,
    #[serde(default)]
    back: bool,
    locked_scene: Option<i64>,
}

fn within(value: i64, low: i64, high: i64) -> bool {
    (low..=high).contains(&value)
}

/// The doors of a triggers file (its `[[door]]` tables), in the order the file gives them. A file without any has none.
///
/// # Errors
///
/// [`DoorError::File`] if the text is not TOML, and [`DoorError::Door`] for the first door that is refused.
pub fn parse(text: &str) -> Result<Vec<Door>, DoorError> {
    let table: toml::Table =
        toml::from_str(text).map_err(|error| DoorError::File(error.to_string()))?;
    let Some(value) = table.get("door") else { return Ok(Vec::new()) };
    let toml::Value::Array(items) = value else {
        return Err(DoorError::File("`door` is not a list of `[[door]]` tables".into()));
    };
    items.iter().enumerate().map(|(at, item)| parse_door(at + 1, item)).collect()
}

fn parse_door(index: usize, value: &toml::Value) -> Result<Door, DoorError> {
    let refused = |problem: String| DoorError::Door { index, problem };
    let raw: RawDoor =
        value.clone().try_into().map_err(|error: toml::de::Error| refused(error.to_string()))?;
    if !within(raw.map, 0, i64::from(MAX_MAP)) {
        return Err(refused(format!("map {} is not 0 to {MAX_MAP}", raw.map)));
    }
    let &[x, y, width, height] = raw.rect.as_slice() else {
        return Err(refused(format!(
            "rect has {} numbers: it takes x, y, width and height",
            raw.rect.len()
        )));
    };
    for (name, value) in [("x", x), ("y", y)] {
        if !within(value, 0, 65535) {
            return Err(refused(format!("rect {name} {value} is not 0 to 65535")));
        }
    }
    for (name, value) in [("width", width), ("height", height)] {
        if !within(value, 1, 65535) {
            return Err(refused(format!("rect {name} {value} is not 1 to 65535")));
        }
    }
    if raw.when.len() > MAX_CONDITIONS {
        return Err(refused(format!(
            "{} conditions: at most {MAX_CONDITIONS} are allowed",
            raw.when.len()
        )));
    }
    let conditions = raw
        .when
        .iter()
        .map(|text| condition(text))
        .collect::<Result<Vec<_>, _>>()
        .map_err(refused)?;
    let dest = match (raw.to, raw.x, raw.y) {
        (None, None, None) => None,
        (Some(to), Some(px), Some(py)) => {
            if !within(to, 0, i64::from(MAX_MAP)) {
                return Err(refused(format!("to {to} is not 0 to {MAX_MAP}")));
            }
            for (name, value) in [("x", px), ("y", py)] {
                if !within(value, 0, 65535) {
                    return Err(refused(format!("{name} {value} is not 0 to 65535")));
                }
            }
            Some(Dest { map: to as u8, x: px as u16, y: py as u16 })
        }
        _ => return Err(refused("`to`, `x` and `y` go together".into())),
    };
    if !raw.back && dest.is_none() {
        return Err(refused(
            "a door needs `to`, `x` and `y` (a way in) or `back = true` (a way out)".into(),
        ));
    }
    let facing = match raw.facing.as_deref() {
        None => None,
        Some(text) => Some(Facing::parse(text).ok_or_else(|| {
            refused(format!("facing \"{text}\" is not \"down\", \"up\", \"left\" or \"right\""))
        })?),
    };
    let locked_scene = match raw.locked_scene {
        None => None,
        Some(scene) if within(scene, 0, 255) => Some(scene as u8),
        Some(scene) => {
            return Err(refused(format!("locked_scene {scene} is not 0 to 255")));
        }
    };
    Ok(Door {
        map: raw.map as u8,
        rect: [x as u16, y as u16, width as u16, height as u16],
        conditions,
        back: raw.back,
        dest,
        facing,
        locked_scene,
    })
}

/// The data item of `doors`: the layout of the module documentation, the records sorted by map id (a stable sort).
///
/// # Errors
///
/// [`DoorError::Doors`] for more than [`MAX_DOORS`] doors.
pub fn encode(doors: &[Door]) -> Result<Vec<u8>, DoorError> {
    if doors.len() > MAX_DOORS {
        return Err(DoorError::Doors { count: doors.len() });
    }
    let mut sorted: Vec<&Door> = doors.iter().collect();
    sorted.sort_by_key(|door| door.map);
    let mut bytes = vec![sorted.len() as u8];
    for door in sorted {
        let flags = [
            (door.back, FLAG_BACK),
            (door.dest.is_some(), FLAG_DEST),
            (door.locked_scene.is_some(), FLAG_LOCKED),
        ]
        .iter()
        .filter(|(set, _)| *set)
        .fold(0, |bits, (_, flag)| bits | flag);
        let dest = door.dest.unwrap_or(Dest { map: 0, x: 0, y: 0 });
        bytes.extend([door.map, flags, dest.map]);
        bytes.extend(dest.x.to_le_bytes());
        bytes.extend(dest.y.to_le_bytes());
        bytes.push(door.facing.map_or(NO_FACING, |facing| facing as u8));
        bytes.push(door.locked_scene.unwrap_or(0));
        for value in door.rect {
            bytes.extend(value.to_le_bytes());
        }
        bytes.push(door.conditions.len() as u8);
        for condition in &door.conditions {
            let (kind, arg) = condition.test.encode();
            bytes.push(if condition.negated { kind | KIND_NOT } else { kind });
            bytes.extend(arg.to_le_bytes());
        }
    }
    Ok(bytes)
}

/// The doors of an item written by [`encode`], in the item's order; `None` when the bytes are not a whole item.
#[must_use]
pub fn decode(bytes: &[u8]) -> Option<Vec<Door>> {
    let (&count, mut rest) = bytes.split_first()?;
    let mut doors = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let header = rest.get(..HEADER_LEN)?;
        let word = |at: usize| u16::from_le_bytes([header[at], header[at + 1]]);
        let flags = header[1];
        let conditions_len = usize::from(header[17]);
        rest = &rest[HEADER_LEN..];
        let body = rest.get(..CONDITION_LEN * conditions_len)?;
        let mut conditions = Vec::with_capacity(conditions_len);
        for chunk in body.as_chunks::<CONDITION_LEN>().0 {
            let test =
                Test::decode(chunk[0] & !KIND_NOT, u16::from_le_bytes([chunk[1], chunk[2]]))?;
            conditions.push(Condition { test, negated: chunk[0] & KIND_NOT != 0 });
        }
        rest = &rest[CONDITION_LEN * conditions_len..];
        doors.push(Door {
            map: header[0],
            rect: [word(9), word(11), word(13), word(15)],
            conditions,
            back: flags & FLAG_BACK != 0,
            dest: (flags & FLAG_DEST != 0).then(|| Dest { map: header[2], x: word(3), y: word(5) }),
            facing: Facing::from_code(header[7]),
            locked_scene: (flags & FLAG_LOCKED != 0).then_some(header[8]),
        });
    }
    rest.is_empty().then_some(doors)
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"
[[door]]
map = 64
rect = [960, 704, 32, 16]
when = ["flag 3", "not flagx 9"]
to = 65
x = 160
y = 200
facing = "up"
locked_scene = 90

[[door]]
map = 65
rect = [128, 232, 64, 16]
back = true

[[door]]
map = 66
rect = [0, 0, 8, 8]
back = true
to = 64
x = 100
y = 120
facing = "down"
"#;

    fn refused(text: &str) -> String {
        match parse(text) {
            Err(error) => error.to_string(),
            Ok(doors) => panic!("accepted: {doors:?}"),
        }
    }

    #[test]
    fn a_file_parses_each_door() {
        let doors = parse(EXAMPLE).unwrap();
        assert_eq!(doors.len(), 3);
        assert_eq!(doors[0].dest, Some(Dest { map: 65, x: 160, y: 200 }));
        assert_eq!(doors[0].facing, Some(Facing::Up));
        assert_eq!(doors[0].locked_scene, Some(90));
        assert_eq!(doors[0].conditions.len(), 2);
        assert!(!doors[0].back);
        assert!(doors[1].back && doors[1].dest.is_none() && doors[1].facing.is_none());
        assert!(doors[2].back && doors[2].dest.is_some(), "a way out with a fallback");
        assert_eq!(parse("").unwrap(), Vec::new(), "no `[[door]]` is no door");
        assert_eq!(parse("[[trigger]]\nmap = 1\n").unwrap(), Vec::new(), "triggers are not doors");
    }

    #[test]
    fn every_refusal_names_the_door_and_the_value() {
        let one = |body: &str| format!("[[door]]\nmap = 64\nrect = [0, 0, 8, 8]\n{body}");
        let way_in = one("to = 65\nx = 1\ny = 2\n");
        let refusals = [
            (way_in.replace("map = 64", "map = 128"), "door 1: map 128 is not 0 to 127"),
            (way_in.replace("[0, 0, 8, 8]", "[0, 0, 8]"), "door 1: rect has 3 numbers"),
            (way_in.replace("[0, 0, 8, 8]", "[0, 0, 0, 8]"), "door 1: rect width 0"),
            (way_in.replace("to = 65", "to = 200"), "door 1: to 200 is not 0 to 127"),
            (way_in.replace("x = 1", "x = 70000"), "door 1: x 70000 is not 0 to 65535"),
            (one("to = 65\nx = 1\n"), "door 1: `to`, `x` and `y` go together"),
            (one(""), "door 1: a door needs `to`, `x` and `y`"),
            (one("back = false\n"), "door 1: a door needs `to`, `x` and `y`"),
            (format!("{way_in}facing = \"north\"\n"), "door 1: facing \"north\" is not"),
            (format!("{way_in}locked_scene = 256\n"), "door 1: locked_scene 256"),
            (format!("{way_in}when = [\"flag 128\"]\n"), "door 1: the condition \"flag 128\""),
            (format!("{way_in}scene = 3\n"), "door 1: unknown field `scene`"),
            (format!("{way_in}\n[[door]]\nmap = 1\nrect = [0, 0, 1, 1]\n"), "door 2: a door needs"),
            ("door = 3\n".to_owned(), "`door` is not a list of `[[door]]` tables"),
            ("[[door]\n".to_owned(), "the file is not a triggers file"),
        ];
        for (text, expected) in &refusals {
            let message = refused(text);
            assert!(message.contains(expected), "`{expected}` not in `{message}`");
        }
    }

    #[test]
    fn the_binary_layout_is_the_documented_one_and_round_trips() {
        let doors = parse(
            "[[door]]\nmap = 64\nrect = [960, 704, 32, 16]\nwhen = [\"not flag 3\"]\nto = 65\nx = 160\ny = 200\nfacing = \"left\"\nlocked_scene = 90\n",
        )
        .unwrap();
        let bytes = encode(&doors).unwrap();
        assert_eq!(
            bytes,
            [
                0x01, // one record
                0x40, 0x06, 0x41, // map 64, dest + locked flags, to map 65
                0xA0, 0x00, 0xC8, 0x00, // to x 160, to y 200
                0x02, 0x5A, // facing left, locked scene 90
                0xC0, 0x03, 0xC0, 0x02, 0x20, 0x00, 0x10, 0x00, // rect
                0x01, // one condition
                0x80, 0x03, 0x00, // not flag 3
            ]
        );
        assert_eq!(bytes.len(), 1 + HEADER_LEN + CONDITION_LEN);
        assert_eq!(decode(&bytes), Some(doors));
        assert_eq!(decode(&bytes[..bytes.len() - 1]), None, "a cut item is refused");
        let all = parse(EXAMPLE).unwrap();
        assert_eq!(decode(&encode(&all).unwrap()), Some(all), "back doors round-trip too");
    }

    #[test]
    fn the_records_are_sorted_by_map_and_keep_their_order_within_a_map() {
        let make = |map: u8, scene: u8| Door {
            map,
            rect: [0, 0, 1, 1],
            conditions: Vec::new(),
            back: true,
            dest: None,
            facing: None,
            locked_scene: Some(scene),
        };
        let bytes = encode(&[make(70, 1), make(64, 2), make(70, 3), make(0, 4)]).unwrap();
        let order: Vec<(u8, Option<u8>)> =
            decode(&bytes).unwrap().iter().map(|d| (d.map, d.locked_scene)).collect();
        assert_eq!(order, [(0, Some(4)), (64, Some(2)), (70, Some(1)), (70, Some(3))]);
    }

    #[test]
    fn a_set_of_too_many_doors_is_refused() {
        let door = Door {
            map: 0,
            rect: [0, 0, 1, 1],
            conditions: Vec::new(),
            back: true,
            dest: None,
            facing: None,
            locked_scene: None,
        };
        assert!(encode(&vec![door.clone(); MAX_DOORS]).is_ok());
        assert_eq!(
            encode(&vec![door; MAX_DOORS + 1]),
            Err(DoorError::Doors { count: MAX_DOORS + 1 })
        );
    }
}
