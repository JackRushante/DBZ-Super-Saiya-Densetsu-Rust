//! The gravity capsule of a data pack: a `[[machine]]` table of a triggers file names an object of a pack map that starts a
//! scene when it is talked to, and the `[[gravity]]` tables are the gravities the scene's `gravity` command offers. The
//! machines and the gravities of all the packs of a set are compiled into one data item of the image (`Family::Triggers`, slot
//! 4), which the game reads (`ssd_game::mods::gravity`).
//!
//! ```toml
//! [[machine]]                # an object that starts a scene when it is talked to
//! map = 66                   # 64 to 127: the pack map the object is on
//! object = 2                 # 0 to 15: the object's number on the map (the order of the points of `objects`, from 0)
//! scene = 90                 # 0 to 255: the scene that starts (it holds the `gravity` command)
//!
//! [[gravity]]                # one gravity of the capsule
//! label = 100                # 1 to 9999: the number the selector shows ("100x Gravity")
//! group = 120                # 0 to 255: the encounter group of the trial (a group of the pack's tables)
//! level = 5                  # -10 to 50: the levels over the party's that the trial's enemies are made for
//! hp = 400                   # 1 to 65535: the enemies' HP, in percent of what their level gives (100: as it is)
//! exp = 800                  # 0 to 65535: the EXP the trial pays, in percent of what the level gives
//! ```
//!
//! A set holds at most [`MAX_GRAVITIES`] gravities, whose labels differ; the selector offers them from the smallest label to
//! the largest. Any other key is an error. Every error names the table by its number in the file, counted from 1.
//!
//! The data item (all numbers little-endian): `machines:u8`, then the machines (`map:u8`, `object:u8`, `scene:u8`), then
//! `gravities:u8`, then the gravities sorted by label: `label:u16`, `group:u8`, `level:i8`, `hp:u16`, `exp:u16`.

use serde::Deserialize;
use std::fmt;

/// The slot of `Family::Triggers` that holds the capsule (slot 0 is the triggers, slot 1 the doors).
pub const SLOT: u16 = 4;
/// The most gravities of a set: the selector's cursor is one byte and the number it shows is at most four digits.
pub const MAX_GRAVITIES: usize = 16;
/// The most machines of a set.
pub const MAX_MACHINES: usize = 32;
/// The lengths of a machine's record and of a gravity's.
pub const MACHINE_LEN: usize = 3;
pub const GRAVITY_LEN: usize = 8;
/// The pack maps, and the object slots of a map.
pub const FIRST_PACK_MAP: i64 = 64;
pub const LAST_PACK_MAP: i64 = 127;
pub const MAX_OBJECT: i64 = 15;
/// The range of a gravity's level over the party's.
pub const LEVEL_MIN: i64 = -10;
pub const LEVEL_MAX: i64 = 50;
/// The highest label.
pub const LABEL_MAX: i64 = 9999;

/// One machine: the object of a map that starts a scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Machine {
    pub map: u8,
    pub object: u8,
    pub scene: u8,
}

/// One gravity of the capsule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gravity {
    pub label: u16,
    pub group: u8,
    pub level: i8,
    pub hp: u16,
    pub exp: u16,
}

/// What a triggers file holds of the capsule.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Capsule {
    pub machines: Vec<Machine>,
    pub gravities: Vec<Gravity>,
}

/// A triggers file whose machines or gravities are refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GravityError {
    /// The file's TOML does not parse, or a key is not a list of tables.
    File(String),
    /// Machine `index` is refused for `problem`.
    Machine { index: usize, problem: String },
    /// Gravity `index` is refused for `problem`.
    Gravity { index: usize, problem: String },
    /// A set has more machines or gravities than it holds, or two gravities with one label.
    Set(String),
}

impl fmt::Display for GravityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(message) => write!(f, "the file is not a triggers file: {message}"),
            Self::Machine { index, problem } => write!(f, "machine {index}: {problem}"),
            Self::Gravity { index, problem } => write!(f, "gravity {index}: {problem}"),
            Self::Set(problem) => f.write_str(problem),
        }
    }
}

impl std::error::Error for GravityError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMachine {
    map: i64,
    object: i64,
    scene: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawGravity {
    label: i64,
    group: i64,
    level: i64,
    hp: i64,
    exp: i64,
}

fn within(value: i64, low: i64, high: i64) -> bool {
    (low..=high).contains(&value)
}

fn list<'a>(table: &'a toml::Table, key: &str) -> Result<&'a [toml::Value], GravityError> {
    match table.get(key) {
        None => Ok(&[]),
        Some(toml::Value::Array(items)) => Ok(items),
        Some(_) => Err(GravityError::File(format!("`{key}` is not a list of `[[{key}]]` tables"))),
    }
}

/// The machines and gravities of a triggers file (its `[[machine]]` and `[[gravity]]` tables), in the order the file gives
/// them. A file without any holds none.
///
/// # Errors
///
/// [`GravityError::File`] if the text is not TOML, and the error of the first table that is refused.
pub fn parse(text: &str) -> Result<Capsule, GravityError> {
    let table: toml::Table =
        toml::from_str(text).map_err(|error| GravityError::File(error.to_string()))?;
    let machines = list(&table, "machine")?
        .iter()
        .enumerate()
        .map(|(at, item)| parse_machine(at + 1, item))
        .collect::<Result<_, _>>()?;
    let gravities = list(&table, "gravity")?
        .iter()
        .enumerate()
        .map(|(at, item)| parse_gravity(at + 1, item))
        .collect::<Result<_, _>>()?;
    Ok(Capsule { machines, gravities })
}

fn parse_machine(index: usize, value: &toml::Value) -> Result<Machine, GravityError> {
    let refused = |problem: String| GravityError::Machine { index, problem };
    let raw: RawMachine =
        value.clone().try_into().map_err(|error: toml::de::Error| refused(error.to_string()))?;
    if !within(raw.map, FIRST_PACK_MAP, LAST_PACK_MAP) {
        return Err(refused(format!(
            "map {} is not a pack map ({FIRST_PACK_MAP} to {LAST_PACK_MAP})",
            raw.map
        )));
    }
    if !within(raw.object, 0, MAX_OBJECT) {
        return Err(refused(format!("object {} is not 0 to {MAX_OBJECT}", raw.object)));
    }
    if !within(raw.scene, 0, 255) {
        return Err(refused(format!("scene {} is not 0 to 255", raw.scene)));
    }
    Ok(Machine { map: raw.map as u8, object: raw.object as u8, scene: raw.scene as u8 })
}

fn parse_gravity(index: usize, value: &toml::Value) -> Result<Gravity, GravityError> {
    let refused = |problem: String| GravityError::Gravity { index, problem };
    let raw: RawGravity =
        value.clone().try_into().map_err(|error: toml::de::Error| refused(error.to_string()))?;
    if !within(raw.label, 1, LABEL_MAX) {
        return Err(refused(format!("label {} is not 1 to {LABEL_MAX}", raw.label)));
    }
    if !within(raw.group, 0, 255) {
        return Err(refused(format!("group {} is not 0 to 255", raw.group)));
    }
    if !within(raw.level, LEVEL_MIN, LEVEL_MAX) {
        return Err(refused(format!("level {} is not {LEVEL_MIN} to {LEVEL_MAX}", raw.level)));
    }
    if !within(raw.hp, 1, 65535) {
        return Err(refused(format!("hp {} is not 1 to 65535", raw.hp)));
    }
    if !within(raw.exp, 0, 65535) {
        return Err(refused(format!("exp {} is not 0 to 65535", raw.exp)));
    }
    Ok(Gravity {
        label: raw.label as u16,
        group: raw.group as u8,
        level: raw.level as i8,
        hp: raw.hp as u16,
        exp: raw.exp as u16,
    })
}

/// The data item of a set's capsule: the layout of the module documentation, the gravities sorted by label.
///
/// # Errors
///
/// [`GravityError::Set`] for too many machines or gravities, or two gravities with one label.
pub fn encode(capsule: &Capsule) -> Result<Vec<u8>, GravityError> {
    if capsule.machines.len() > MAX_MACHINES {
        return Err(GravityError::Set(format!(
            "the set has {} machines: at most {MAX_MACHINES} are allowed",
            capsule.machines.len()
        )));
    }
    if capsule.gravities.len() > MAX_GRAVITIES {
        return Err(GravityError::Set(format!(
            "the set has {} gravities: at most {MAX_GRAVITIES} are allowed",
            capsule.gravities.len()
        )));
    }
    let mut sorted = capsule.gravities.clone();
    sorted.sort_by_key(|gravity| gravity.label);
    if let Some(pair) = sorted.windows(2).find(|pair| pair[0].label == pair[1].label) {
        return Err(GravityError::Set(format!("two gravities have the label {}", pair[0].label)));
    }
    let mut bytes = vec![capsule.machines.len() as u8];
    for machine in &capsule.machines {
        bytes.extend([machine.map, machine.object, machine.scene]);
    }
    bytes.push(sorted.len() as u8);
    for gravity in sorted {
        bytes.extend(gravity.label.to_le_bytes());
        bytes.extend([gravity.group, gravity.level as u8]);
        bytes.extend(gravity.hp.to_le_bytes());
        bytes.extend(gravity.exp.to_le_bytes());
    }
    Ok(bytes)
}

/// The capsule of an item written by [`encode`]; `None` when the bytes are not a whole item.
#[must_use]
pub fn decode(bytes: &[u8]) -> Option<Capsule> {
    let (&machines, rest) = bytes.split_first()?;
    let (machine_bytes, rest) = rest.split_at_checked(usize::from(machines) * MACHINE_LEN)?;
    let (&gravities, rest) = rest.split_first()?;
    let (gravity_bytes, rest) = rest.split_at_checked(usize::from(gravities) * GRAVITY_LEN)?;
    if !rest.is_empty() {
        return None;
    }
    Some(Capsule {
        machines: machine_bytes
            .as_chunks::<MACHINE_LEN>()
            .0
            .iter()
            .map(|chunk| Machine { map: chunk[0], object: chunk[1], scene: chunk[2] })
            .collect(),
        gravities: gravity_bytes
            .as_chunks::<GRAVITY_LEN>()
            .0
            .iter()
            .map(|chunk| Gravity {
                label: u16::from_le_bytes([chunk[0], chunk[1]]),
                group: chunk[2],
                level: chunk[3] as i8,
                hp: u16::from_le_bytes([chunk[4], chunk[5]]),
                exp: u16::from_le_bytes([chunk[6], chunk[7]]),
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r"
[[machine]]
map = 66
object = 2
scene = 90

[[gravity]]
label = 100
group = 121
level = 5
hp = 400
exp = 800

[[gravity]]
label = 10
group = 120
level = -2
hp = 100
exp = 100
";

    #[test]
    fn a_file_gives_its_machines_and_gravities_in_its_order() {
        let capsule = parse(EXAMPLE).expect("parses");
        assert_eq!(capsule.machines, [Machine { map: 66, object: 2, scene: 90 }]);
        assert_eq!(capsule.gravities.len(), 2);
        assert_eq!(
            capsule.gravities[0],
            Gravity { label: 100, group: 121, level: 5, hp: 400, exp: 800 }
        );
        assert_eq!(capsule.gravities[1].level, -2);
    }

    #[test]
    fn a_file_without_either_is_empty() {
        assert_eq!(parse("[[trigger]]\nmap = 1\n").unwrap(), Capsule::default());
    }

    #[test]
    fn the_item_sorts_the_gravities_by_label_and_reads_back() {
        let capsule = parse(EXAMPLE).unwrap();
        let bytes = encode(&capsule).unwrap();
        assert_eq!(&bytes[..4], [1, 66, 2, 90]);
        assert_eq!(bytes[4], 2);
        assert_eq!(&bytes[5..13], [10, 0, 120, 0xFE, 100, 0, 100, 0]);
        let back = decode(&bytes).expect("a whole item");
        assert_eq!(back.machines, capsule.machines);
        assert_eq!(back.gravities.iter().map(|g| g.label).collect::<Vec<_>>(), [10, 100]);
        assert_eq!(back.gravities[0].level, -2);
        assert_eq!(decode(&bytes[..bytes.len() - 1]), None);
        assert_eq!(decode(&[bytes.as_slice(), &[0]].concat()), None);
    }

    #[test]
    fn a_table_that_is_refused_is_refused_with_its_number() {
        let bad = |text: &str| parse(text).unwrap_err();
        assert!(matches!(
            bad(
                "[[machine]]\nmap = 66\nobject = 2\nscene = 90\n[[machine]]\nmap = 3\nobject = 0\nscene = 1\n"
            ),
            GravityError::Machine { index: 2, .. }
        ));
        assert!(matches!(
            bad("[[machine]]\nmap = 66\nobject = 16\nscene = 1\n"),
            GravityError::Machine { index: 1, .. }
        ));
        let gravity = |field: &str, value: &str| {
            let mut fields =
                [("label", "10"), ("group", "1"), ("level", "0"), ("hp", "100"), ("exp", "100")];
            fields.iter_mut().filter(|(name, _)| *name == field).for_each(|entry| entry.1 = value);
            let rows: Vec<String> =
                fields.iter().map(|(name, text_value)| format!("{name} = {text_value}")).collect();
            format!("[[gravity]]\n{}\n", rows.join("\n"))
        };
        for (field, value) in [
            ("label", "0"),
            ("label", "10000"),
            ("group", "256"),
            ("level", "51"),
            ("level", "-11"),
            ("hp", "0"),
            ("hp", "65536"),
            ("exp", "-1"),
        ] {
            assert!(
                matches!(bad(&gravity(field, value)), GravityError::Gravity { index: 1, .. }),
                "{field} = {value}"
            );
        }
        assert!(matches!(
            bad("[[gravity]]\nlabel = 10\ngroup = 1\nlevel = 0\nhp = 100\nexp = 100\nextra = 1\n"),
            GravityError::Gravity { .. }
        ));
    }

    #[test]
    fn a_set_with_a_repeated_label_or_too_many_gravities_does_not_encode() {
        let one = Gravity { label: 10, group: 1, level: 0, hp: 100, exp: 100 };
        let twice = Capsule { machines: Vec::new(), gravities: vec![one, one] };
        assert!(matches!(encode(&twice), Err(GravityError::Set(_))));
        let many = Capsule {
            machines: Vec::new(),
            gravities: (1..=17).map(|label| Gravity { label, ..one }).collect(),
        };
        assert!(matches!(encode(&many), Err(GravityError::Set(_))));
        let machines = Capsule {
            machines: vec![Machine { map: 64, object: 0, scene: 1 }; 33],
            gravities: Vec::new(),
        };
        assert!(matches!(encode(&machines), Err(GravityError::Set(_))));
    }
}
