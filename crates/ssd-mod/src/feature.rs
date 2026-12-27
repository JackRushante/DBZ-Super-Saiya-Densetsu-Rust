//! The named features of a pack (M10, Task 10): a behaviour the game has by name, which a pack selects in `pack.toml`.
//!
//! ```toml
//! [[feature]]                       # one per feature; the name selects a behaviour the game has
//! name = "ssj_kaioken"
//! max_factor = 10                   # its parameters: the keys of the same table, all required
//! hp_cost_percent = 10
//! ```
//!
//! A pack holds no code: the behaviour is in the game (`ssd-game::mods::features`), and the pack selects it and gives its
//! parameters. Each feature is one slot of [`Family::Feature`], numbered by its id here, whose bytes are its parameters,
//! one byte each, in the order of the table. The game finds the slot as it finds any other, so a feature whose slot is not
//! in the image (no pack, or a pack without it) is off, and its hooks decline.
//!
//! A parameter is a whole number in a range, or one of the names the feature gives to its values (`difficulty = "hard"`):
//! the names of a parameter are in [`NAMED`], and a parameter that has names takes only them.
//!
//! A feature has one **set** of parameters, or more than one when it grew a second way to be set while its first one stays
//! valid (`enemy_scaling`: `difficulty`, or `random_offset` with `boss_offset`, alone or with `base`). A manifest gives every parameter of exactly one
//! set; the keys of two sets together are refused. A set may begin its slot with fixed bytes (its `prefix`) that tell the game
//! which set the slot is: the first set has none, so a pack written for it compiles to the same bytes as before.

use crate::Family;
use crate::manifest::{FeatureEntry, ParamValue};
use crate::tables::Compiled;
use std::collections::BTreeSet;
use std::fmt;

/// The id of `ssj_kaioken`, the Kaioken of a Super Saiyan (`docs/re/data/kaioken-bp.md`). The features are numbered from 1.
pub const SSJ_KAIOKEN: u16 = 1;
/// The id of `enemy_scaling`, the enemies that follow the party's level (`docs/mods/free-progression.md`).
pub const ENEMY_SCALING: u16 = 2;

/// The id of `free_progression`, the story without level, EXP or BP gates (`docs/re/data/free-progression.md`). The ids are
/// not contiguous: the number of a feature is only its slot.
pub const FREE_PROGRESSION: u16 = 3;

/// The id of `party_boosts`, the Guru and Porunga's level wish objects that act on the whole party
/// (`docs/mods/features.md`).
pub const PARTY_BOOSTS: u16 = 4;

/// The id of `vegeta_obeys`, a Vegeta who never refuses a command (`docs/mods/features.md`).
pub const VEGETA_OBEYS: u16 = 5;

/// The id of `super_saiyan_card`, a command with which the player turns Goku into a Super Saiyan
/// (`docs/mods/features.md`).
pub const SUPER_SAIYAN_CARD: u16 = 6;

/// The id of `battle_money`, won battles that pay zeni (`docs/mods/features.md`).
pub const BATTLE_MONEY: u16 = 7;

/// The id of `leader_walks`, the walking figure of the party's first fighter (`docs/mods/features.md`): one byte for each
/// character, 0 to 9, the figure that walks while he leads (0 Goku, 1 Gohan, 2 Piccolo, the game's three).
pub const LEADER_WALKS: u16 = 8;

/// The characters `leader_walks` names, in the order of the game's character numbers.
const CHARACTERS: [&str; 10] = [
    "goku",
    "gohan",
    "piccolo",
    "krillin",
    "tien",
    "chiaotzu",
    "yamcha",
    "vegeta",
    "android16",
    "trunks",
];

/// The names of the game's walking figures.
const FIGURE_NAMES: &[(&str, i64)] = &[("goku", 0), ("gohan", 1), ("piccolo", 2)];

/// The first byte of the slot of `super_saiyan_card` when it names its characters (`ki_cost`, `goku`, `vegeta`). The first
/// set's slot begins with its attack, which is never 0.
pub const SAIYAN_CHARACTERS: u8 = 0;

/// What `super_saiyan_card` keeps for a character it names: one of these two (`"always"`, `"never"` in the manifest), or the
/// number of the extended flag that unlocks the form.
pub const UNLOCK_ALWAYS: u16 = 0xFFFE;
pub const UNLOCK_NEVER: u16 = 0xFFFF;

/// The first byte of the slot of `free_progression` when it has a `level_cap`; the values 0 to 3 are the first set's `ginyu_arrival`.
pub const LEVEL_CAP_SET: u8 = 0x80;

/// The first byte of the slot of `free_progression` when it also has the rules of a chapter's levels (`exp_at_48` and the
/// five `*_bp_percent`): the arrival, the cap, then those.
pub const CHAPTER_LEVELS_SET: u8 = 0x81;

/// The first byte of the slot of `enemy_scaling` when it is set by offsets (`random_offset`, `boss_offset`); the values 0 to 2
/// are the difficulties of the first set, which has no prefix.
pub const SCALING_OFFSETS: u8 = 3;

/// The first byte of the slot of `enemy_scaling` when the offsets are from the party's weakest fighter (`base = "weakest"`):
/// then the base (1) and the two offsets.
pub const SCALING_WEAKEST: u8 = 4;

/// The offsets (random battles, every other battle) of an `enemy_scaling` slot whose base is the party's weakest fighter, or
/// `None` for a slot with any other base.
#[must_use]
pub fn weakest_offsets(slot: &[u8]) -> Option<(i8, i8)> {
    match *slot {
        [SCALING_WEAKEST, _, random, boss, ..] => Some((random as i8, boss as i8)),
        _ => None,
    }
}

/// One parameter of a feature: its key in the manifest and the values it may take (a byte each).
struct Parameter {
    name: &'static str,
    min: i64,
    max: i64,
    /// The bytes the value takes in the slot: 1, or 2 for a value that does not fit a byte (little endian).
    width: usize,
}

/// One way to set a feature: the bytes its slot begins with, then its parameters in the slot's byte order, all required.
struct ParameterSet {
    prefix: &'static [u8],
    parameters: &'static [Parameter],
}

/// A feature the game has: its name in a manifest, its slot's id, and the sets of parameters it accepts (at least one).
struct Known {
    name: &'static str,
    id: u16,
    sets: &'static [ParameterSet],
}

/// The parameters of `leader_walks`: one for each of [`CHARACTERS`].
const WALKERS: [Parameter; CHARACTERS.len()] = {
    let mut parameters =
        [const { Parameter { name: "", min: 0, max: 2, width: 1 } }; CHARACTERS.len()];
    let mut at = 0;
    while at < CHARACTERS.len() {
        parameters[at].name = CHARACTERS[at];
        at += 1;
    }
    parameters
};

/// The features the game has. A manifest that names another one is refused, with this list.
const KNOWN: &[Known] = &[
    Known {
        name: "ssj_kaioken",
        id: SSJ_KAIOKEN,
        sets: &[ParameterSet {
            prefix: &[],
            parameters: &[
                // The largest factor of the Kaioken is `1 + m / 2` with `m` at most 20 (the table `1D:8E7B`), so 11 is the top:
                // the cap on `m` is `2 * (max_factor - 1)`, and a larger `max_factor` would cap nothing.
                Parameter { name: "max_factor", min: 1, max: 11, width: 1 },
                Parameter { name: "hp_cost_percent", min: 0, max: 100, width: 1 },
            ],
        }],
    },
    Known {
        name: "free_progression",
        id: FREE_PROGRESSION,
        sets: &[
            ParameterSet {
                prefix: &[],
                parameters: &[
                    // Which of the three arrivals of Goku in the Ginyu squad's chapter the story gives: 0 is the original's rule
                    // (his level decides), 1 to 3 are the arrival during the first fight, the second, or at the last one.
                    Parameter { name: "ginyu_arrival", min: 0, max: 3, width: 1 },
                ],
            },
            // The same with the level cap: the slot is [`LEVEL_CAP_SET`], the arrival, and the cap as two bytes. A pack that does
            // not give `level_cap` keeps the first set (and the game's own cap, 47 or 48 per character).
            ParameterSet {
                prefix: &[LEVEL_CAP_SET],
                parameters: &[
                    Parameter { name: "ginyu_arrival", min: 0, max: 3, width: 1 },
                    // The highest level a character reaches (the party's growth past the game's own table is extrapolated,
                    // `docs/mods/free-progression.md`).
                    Parameter { name: "level_cap", min: 48, max: 999, width: 2 },
                ],
            },
            // The same with the rules a chapter's levels follow from 48 on (`docs/mods/chapters.md`): one EXP curve, which
            // begins level 48 at `exp_at_48`, and the battle power of the five without a form's row of 48, in hundredths of
            // their own curve's. A session that is no chapter's reads none of them.
            ParameterSet {
                prefix: &[CHAPTER_LEVELS_SET],
                parameters: &[
                    Parameter { name: "ginyu_arrival", min: 0, max: 3, width: 1 },
                    Parameter { name: "level_cap", min: 48, max: 999, width: 2 },
                    // At level 999 the curve is 359 times this: ten million stays in the EXP's 32 bits.
                    Parameter { name: "exp_at_48", min: 1, max: 10_000_000, width: 3 },
                    Parameter { name: "gohan_bp_percent", min: 100, max: 1000, width: 2 },
                    Parameter { name: "krillin_bp_percent", min: 100, max: 1000, width: 2 },
                    Parameter { name: "tien_bp_percent", min: 100, max: 1000, width: 2 },
                    Parameter { name: "yamcha_bp_percent", min: 100, max: 1000, width: 2 },
                    Parameter { name: "chiaotzu_bp_percent", min: 100, max: 1000, width: 2 },
                ],
            },
        ],
    },
    Known {
        name: "party_boosts",
        id: PARTY_BOOSTS,
        // Each is a switch: 1 makes the object act on every member of the party, 0 leaves it on the one the player chose.
        sets: &[ParameterSet {
            prefix: &[],
            parameters: &[
                Parameter { name: "guru", min: 0, max: 1, width: 1 },
                Parameter { name: "porunga_level", min: 0, max: 1, width: 1 },
                Parameter { name: "lunch", min: 0, max: 1, width: 1 },
            ],
        }],
    },
    Known {
        name: "vegeta_obeys",
        id: VEGETA_OBEYS,
        // A switch: 1 has the party's Vegeta carry out every command, 0 leaves him the original's refusals.
        sets: &[ParameterSet {
            prefix: &[],
            parameters: &[Parameter { name: "on", min: 0, max: 1, width: 1 }],
        }],
    },
    Known {
        name: "battle_money",
        id: BATTLE_MONEY,
        // A switch: 1 has a won battle pay zeni by the strength of its enemy team.
        sets: &[ParameterSet {
            prefix: &[],
            parameters: &[Parameter { name: "on", min: 0, max: 1, width: 1 }],
        }],
    },
    Known {
        name: "leader_walks",
        id: LEADER_WALKS,
        sets: &[ParameterSet { prefix: &[], parameters: &WALKERS }],
    },
    Known {
        name: "super_saiyan_card",
        id: SUPER_SAIYAN_CARD,
        sets: &[
            // The first set: Goku alone, with no KI cost.
            ParameterSet {
                prefix: &[],
                parameters: &[
                    // The command: an attack in the character's command list, the original's or a pack's.
                    Parameter { name: "attack", min: 1, max: 254, width: 1 },
                    // The battle power of the Super Saiyan, as a percentage of what the fighter has when he turns.
                    Parameter { name: "bp_percent", min: 100, max: 1000, width: 2 },
                ],
            },
            // The second: the characters that may turn, and the KI each move of a Super Saiyan costs.
            ParameterSet {
                prefix: &[SAIYAN_CHARACTERS],
                parameters: &[
                    Parameter { name: "attack", min: 1, max: 254, width: 1 },
                    Parameter { name: "bp_percent", min: 100, max: 1000, width: 2 },
                    Parameter { name: "ki_cost", min: 0, max: 255, width: 1 },
                    // The range is the extended flags'; the names of [`NAMED`] stand outside it.
                    Parameter { name: "goku", min: 0, max: 2047, width: 2 },
                    Parameter { name: "vegeta", min: 0, max: 2047, width: 2 },
                ],
            },
        ],
    },
    Known {
        name: "enemy_scaling",
        id: ENEMY_SCALING,
        sets: &[
            // The first set, the only one up to the pack 0.2.0 of Free progression: the difficulty is one of the names of
            // [`NAMED`], easy, normal or hard (the byte is 0, 1 or 2), a factor on the party's level.
            ParameterSet {
                prefix: &[],
                parameters: &[Parameter { name: "difficulty", min: 0, max: 2, width: 1 }],
            },
            // The second: two offsets in levels from the party's, one for the random battles and one for every other battle.
            // The slot is [`SCALING_OFFSETS`] and the two offsets as signed bytes (two's complement).
            ParameterSet {
                prefix: &[SCALING_OFFSETS],
                parameters: &[
                    Parameter { name: "random_offset", min: -10, max: 10, width: 1 },
                    Parameter { name: "boss_offset", min: -10, max: 10, width: 1 },
                ],
            },
            // The third: the same offsets, from the party's weakest fighter in place of the mean of the three highest. A
            // pack without `base` compiles as before.
            ParameterSet {
                prefix: &[SCALING_WEAKEST],
                parameters: &[
                    Parameter { name: "base", min: 1, max: 1, width: 1 },
                    Parameter { name: "random_offset", min: -10, max: 10, width: 1 },
                    Parameter { name: "boss_offset", min: -10, max: 10, width: 1 },
                ],
            },
        ],
    },
];

/// The names one parameter of one feature takes in place of its numbers, and the number each stands for.
struct Names {
    feature: &'static str,
    parameter: &'static str,
    names: &'static [(&'static str, i64)],
}

/// The names of an unlock of `super_saiyan_card`.
const UNLOCK_NAMES: &[(&str, i64)] =
    &[("never", UNLOCK_NEVER as i64), ("always", UNLOCK_ALWAYS as i64)];

/// The parameters that have names. A parameter with names takes only them (the manifest says `difficulty = "hard"`, not `2`),
/// unless [`takes_numbers_too`] says otherwise, and a parameter without takes only whole numbers.
const NAMED: &[Names] = &[
    Names {
        feature: "enemy_scaling",
        parameter: "difficulty",
        names: &[("easy", 0), ("normal", 1), ("hard", 2)],
    },
    Names { feature: "enemy_scaling", parameter: "base", names: &[("weakest", 1)] },
    Names { feature: "super_saiyan_card", parameter: "goku", names: UNLOCK_NAMES },
    Names { feature: "super_saiyan_card", parameter: "vegeta", names: UNLOCK_NAMES },
];

/// Whether a parameter with names takes a number of its range as well: the unlocks of `super_saiyan_card`, a name or an
/// extended flag.
fn takes_numbers_too(feature: &str, parameter: &str) -> bool {
    feature == "super_saiyan_card" && matches!(parameter, "goku" | "vegeta")
}

/// The names of a feature's parameter and the values they stand for, or `None` for a parameter that takes numbers.
fn names_of(feature: &str, parameter: &str) -> Option<&'static [(&'static str, i64)]> {
    if feature == "leader_walks" {
        return Some(FIGURE_NAMES);
    }
    NAMED
        .iter()
        .find(|known| known.feature == feature && known.parameter == parameter)
        .map(|known| known.names)
}

/// The names the game knows, in the order of [`KNOWN`].
#[must_use]
pub fn known_names() -> Vec<&'static str> {
    KNOWN.iter().map(|known| known.name).collect()
}

/// Why a feature of a manifest is refused. Each names the feature, and the parameter or the rule that is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FeatureError {
    /// The name is not one the game has (the message lists the known names).
    Unknown { name: String },
    /// The same feature is given twice.
    Twice { name: String },
    /// A parameter is missing, unknown, not a whole number or out of its range.
    Parameter { feature: String, message: String },
}

impl fmt::Display for FeatureError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unknown { name } => write!(
                f,
                "the feature `{name}` is not known; the known features are: {}",
                known_names().join(", ")
            ),
            Self::Twice { name } => write!(f, "the feature `{name}` is given twice"),
            Self::Parameter { feature, message } => {
                write!(f, "the feature `{feature}`: {message}")
            }
        }
    }
}

impl std::error::Error for FeatureError {}

/// How the sets of a feature are named in a message: the parameters of each set, the sets joined with `or`.
fn describe_sets(known: &Known) -> String {
    let each = |set: &ParameterSet| {
        let names: Vec<&str> = set.parameters.iter().map(|p| p.name).collect();
        names.join(", ")
    };
    known.sets.iter().map(each).collect::<Vec<_>>().join(" or ")
}

/// The set of parameters an entry gives. A key that is in no set is refused, and so are keys that no one set holds together;
/// the first set that holds every key given is the one (an entry with no key is taken for the first set, and the message then
/// names that set's first parameter as missing). A key two sets share (`ginyu_arrival`) does not choose between them.
fn choose_set<'a>(known: &'a Known, entry: &FeatureEntry) -> Result<&'a ParameterSet, String> {
    let in_a_set = |key: &String| {
        known.sets.iter().flat_map(|set| set.parameters).any(|p| p.name == key.as_str())
    };
    if let Some(key) = entry.params.keys().find(|key| !in_a_set(key)) {
        return Err(format!(
            "`{key}` is not a parameter of it; its parameters are {}",
            describe_sets(known)
        ));
    }
    known
        .sets
        .iter()
        .find(|set| {
            entry.params.keys().all(|key| set.parameters.iter().any(|p| p.name == key.as_str()))
        })
        .ok_or_else(|| {
            format!(
                "its parameters are mixed: give all of one set and none of the other, {}",
                describe_sets(known)
            )
        })
}

/// The slots of the `[[feature]]` entries of a pack: one per entry, its bytes the parameters in the table's order.
///
/// # Errors
///
/// [`FeatureError::Unknown`] for a name the game does not have, [`FeatureError::Twice`] for a feature given twice, and
/// [`FeatureError::Parameter`] for a parameter that is missing, unknown, not a whole number, out of its range, or from two
/// sets of parameters at once.
pub fn compile(entries: &[FeatureEntry]) -> Result<Vec<Compiled>, FeatureError> {
    let mut seen = BTreeSet::new();
    let mut slots = Vec::with_capacity(entries.len());
    for entry in entries {
        let known = KNOWN
            .iter()
            .find(|known| known.name == entry.name)
            .ok_or_else(|| FeatureError::Unknown { name: entry.name.clone() })?;
        if !seen.insert(known.id) {
            return Err(FeatureError::Twice { name: entry.name.clone() });
        }
        let refused =
            |message: String| FeatureError::Parameter { feature: entry.name.clone(), message };
        let set = choose_set(known, entry).map_err(refused)?;
        let mut bytes = Vec::with_capacity(set.prefix.len() + set.parameters.len());
        bytes.extend_from_slice(set.prefix);
        for parameter in set.parameters {
            let Some(given) = entry.params.get(parameter.name) else {
                return Err(refused(format!("its parameter `{}` is missing", parameter.name)));
            };
            let value = match (names_of(known.name, parameter.name), given) {
                (Some(names), ParamValue::Name(name)) => names
                    .iter()
                    .find(|(known_name, _)| *known_name == name)
                    .map(|&(_, value)| value)
                    .ok_or_else(|| {
                        refused(format!(
                            "`{}` is `{name}`, it must be one of {}",
                            parameter.name,
                            names.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
                        ))
                    })?,
                (Some(names), ParamValue::Number(number))
                    if !takes_numbers_too(known.name, parameter.name) =>
                {
                    return Err(refused(format!(
                        "`{}` is {number}, it must be a name: one of {}",
                        parameter.name,
                        names.iter().map(|(n, _)| *n).collect::<Vec<_>>().join(", ")
                    )));
                }
                (None, ParamValue::Name(name)) => {
                    return Err(refused(format!(
                        "`{}` is `{name}`, it must be a whole number, {} to {}",
                        parameter.name, parameter.min, parameter.max
                    )));
                }
                (_, &ParamValue::Number(value)) => value,
            };
            // A name's value is the feature's own and may stand outside the range of the numbers.
            if matches!(given, ParamValue::Number(_))
                && !(parameter.min..=parameter.max).contains(&value)
            {
                return Err(refused(format!(
                    "`{}` is {value}, it must be {} to {}",
                    parameter.name, parameter.min, parameter.max
                )));
            }
            // A negative value is kept in its byte as two's complement (the offsets of `enemy_scaling`); a value of two
            // bytes is little endian.
            bytes.extend_from_slice(&value.to_le_bytes()[..parameter.width]);
        }
        slots.push(Compiled { family: Family::Feature, id: known.id, bytes });
    }
    Ok(slots)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A `[[feature]]` entry with the given parameters.
    fn entry(name: &str, params: &[(&str, i64)]) -> FeatureEntry {
        FeatureEntry {
            name: name.to_owned(),
            params: params
                .iter()
                .map(|&(key, value)| (key.to_owned(), ParamValue::Number(value)))
                .collect::<BTreeMap<_, _>>(),
            chapters: Vec::new(),
        }
    }

    /// A `[[feature]]` entry whose one parameter is a name.
    fn named(name: &str, parameter: &str, value: &str) -> FeatureEntry {
        FeatureEntry {
            name: name.to_owned(),
            params: BTreeMap::from([(parameter.to_owned(), ParamValue::from(value))]),
            chapters: Vec::new(),
        }
    }

    fn kaioken(max_factor: i64, hp_cost_percent: i64) -> FeatureEntry {
        entry("ssj_kaioken", &[("max_factor", max_factor), ("hp_cost_percent", hp_cost_percent)])
    }

    fn free_progression(ginyu_arrival: i64) -> FeatureEntry {
        entry("free_progression", &[("ginyu_arrival", ginyu_arrival)])
    }

    #[test]
    fn the_item_of_ssj_kaioken_is_its_two_parameters_as_bytes() {
        let slots = compile(&[kaioken(10, 10)]).unwrap();
        assert_eq!(
            slots,
            [Compiled { family: Family::Feature, id: SSJ_KAIOKEN, bytes: vec![10, 10] }]
        );
        let slots = compile(&[kaioken(11, 0)]).unwrap();
        assert_eq!(slots[0].bytes, [11, 0], "the ends of the ranges are accepted");
        assert!(compile(&[]).unwrap().is_empty(), "no features, no slots");
    }

    #[test]
    fn free_progression_is_its_one_parameter_as_a_byte_in_a_slot_of_its_own() {
        for arrival in 0..=3_i64 {
            let slots = compile(&[free_progression(arrival)]).unwrap();
            assert_eq!(
                slots,
                [Compiled {
                    family: Family::Feature,
                    id: FREE_PROGRESSION,
                    bytes: vec![arrival as u8]
                }]
            );
        }
        assert_ne!(FREE_PROGRESSION, SSJ_KAIOKEN, "one slot each");
        let both = compile(&[kaioken(10, 10), free_progression(3)]).unwrap();
        assert_eq!(both.len(), 2, "two features in one pack are two slots");
        assert_eq!((both[0].id, both[1].id), (SSJ_KAIOKEN, FREE_PROGRESSION));
        let text = compile(&[free_progression(4)]).unwrap_err().to_string();
        assert!(
            text.starts_with("the feature `free_progression`: ")
                && text.contains("`ginyu_arrival` is 4, it must be 0 to 3"),
            "{text}"
        );
        let missing = compile(&[entry("free_progression", &[])]).unwrap_err().to_string();
        assert!(missing.contains("its parameter `ginyu_arrival` is missing"), "{missing}");
        assert_eq!(
            compile(&[free_progression(1), free_progression(2)]).unwrap_err(),
            FeatureError::Twice { name: "free_progression".into() }
        );
    }

    #[test]
    fn a_chapters_level_rules_are_a_third_set_of_free_progression() {
        let all = [
            ("ginyu_arrival", 3),
            ("level_cap", 999),
            ("exp_at_48", 400_000),
            ("gohan_bp_percent", 250),
            ("krillin_bp_percent", 251),
            ("tien_bp_percent", 252),
            ("yamcha_bp_percent", 253),
            ("chiaotzu_bp_percent", 254),
        ];
        let slot = compile(&[entry("free_progression", &all)]).unwrap();
        assert_eq!(
            slot[0].bytes,
            [CHAPTER_LEVELS_SET, 3, 0xE7, 3, 0x80, 0x1A, 6, 250, 0, 251, 0, 252, 0, 253, 0, 254, 0]
        );
        let short = compile(&[entry("free_progression", &all[..7])]).unwrap_err().to_string();
        assert!(short.contains("`chiaotzu_bp_percent` is missing"), "{short}");
        let mut low = all;
        low[3].1 = 99;
        let low = compile(&[entry("free_progression", &low)]).unwrap_err().to_string();
        assert!(low.contains("`gohan_bp_percent` is 99, it must be 100 to 1000"), "{low}");
    }

    #[test]
    fn the_level_cap_is_a_second_set_with_a_prefix_and_two_bytes_and_its_absence_is_the_old_slot() {
        let with = |arrival: i64, cap: i64| {
            entry("free_progression", &[("ginyu_arrival", arrival), ("level_cap", cap)])
        };
        let slots = compile(&[with(3, 999)]).unwrap();
        assert_eq!(
            slots[0].bytes,
            [LEVEL_CAP_SET, 3, 0xE7, 0x03],
            "the prefix, the arrival, 999 little endian"
        );
        assert_eq!(compile(&[with(0, 48)]).unwrap()[0].bytes, [LEVEL_CAP_SET, 0, 48, 0]);
        assert_eq!(
            compile(&[free_progression(3)]).unwrap()[0].bytes,
            [3],
            "no cap: the slot of the old packs"
        );
        for cap in [47, 1000] {
            let text = compile(&[with(3, cap)]).unwrap_err().to_string();
            assert!(
                text.contains(&format!("`level_cap` is {cap}, it must be 48 to 999")),
                "{text}"
            );
        }
        let alone = compile(&[entry("free_progression", &[("level_cap", 99)])]).unwrap_err();
        assert!(alone.to_string().contains("its parameter `ginyu_arrival` is missing"), "{alone}");
    }

    fn party_boosts(guru: i64, porunga_level: i64, lunch: i64) -> FeatureEntry {
        entry("party_boosts", &[("guru", guru), ("porunga_level", porunga_level), ("lunch", lunch)])
    }

    #[test]
    fn party_boosts_is_its_three_switches_as_bytes_in_a_slot_of_its_own() {
        let slots = compile(&[party_boosts(1, 1, 1)]).unwrap();
        assert_eq!(
            slots,
            [Compiled { family: Family::Feature, id: PARTY_BOOSTS, bytes: vec![1, 1, 1] }]
        );
        assert_eq!(
            compile(&[party_boosts(1, 0, 0)]).unwrap()[0].bytes,
            [1, 0, 0],
            "guru, porunga_level, lunch"
        );
        assert_eq!(compile(&[party_boosts(0, 1, 0)]).unwrap()[0].bytes, [0, 1, 0]);
        assert_eq!(compile(&[party_boosts(0, 0, 1)]).unwrap()[0].bytes, [0, 0, 1]);
        assert_eq!(compile(&[party_boosts(0, 0, 0)]).unwrap()[0].bytes, [0, 0, 0]);
        for other in [SSJ_KAIOKEN, ENEMY_SCALING, FREE_PROGRESSION] {
            assert_ne!(PARTY_BOOSTS, other, "one slot each");
        }
        let both = compile(&[free_progression(3), party_boosts(1, 1, 1)]).unwrap();
        assert_eq!((both[0].id, both[1].id), (FREE_PROGRESSION, PARTY_BOOSTS));
        assert!(known_names().contains(&"party_boosts"));
    }

    #[test]
    fn a_party_boosts_parameter_that_is_missing_out_of_range_or_not_a_number_is_refused() {
        for missing in ["guru", "porunga_level", "lunch"] {
            let params: Vec<(&str, i64)> = [("guru", 1), ("porunga_level", 1), ("lunch", 1)]
                .into_iter()
                .filter(|&(key, _)| key != missing)
                .collect();
            let text = compile(&[entry("party_boosts", &params)]).unwrap_err().to_string();
            assert_eq!(
                text,
                format!("the feature `party_boosts`: its parameter `{missing}` is missing")
            );
        }
        let text = compile(&[party_boosts(2, 1, 1)]).unwrap_err().to_string();
        assert!(
            text.starts_with("the feature `party_boosts`: ")
                && text.ends_with("`guru` is 2, it must be 0 to 1"),
            "{text}"
        );
        let text = compile(&[party_boosts(1, -1, 1)]).unwrap_err().to_string();
        assert!(text.contains("`porunga_level` is -1"), "{text}");
        let text = compile(&[party_boosts(1, 7, 1)]).unwrap_err().to_string();
        assert!(text.contains("`porunga_level` is 7, it must be 0 to 1"), "{text}");
        let text = compile(&[party_boosts(1, 1, 3)]).unwrap_err().to_string();
        assert!(text.contains("`lunch` is 3, it must be 0 to 1"), "{text}");
        let mut by_name = party_boosts(1, 1, 1);
        by_name.params.insert("guru".to_owned(), ParamValue::from("yes"));
        let text = compile(&[by_name]).unwrap_err().to_string();
        assert!(text.contains("`guru` is `yes`, it must be a whole number, 0 to 1"), "{text}");
        let unknown = compile(&[entry(
            "party_boosts",
            &[("scouter", 1), ("guru", 1), ("porunga_level", 1), ("lunch", 1)],
        )])
        .unwrap_err()
        .to_string();
        assert!(unknown.contains("`scouter` is not a parameter of it"), "{unknown}");
        assert_eq!(
            compile(&[party_boosts(1, 1, 1), party_boosts(0, 0, 0)]).unwrap_err(),
            FeatureError::Twice { name: "party_boosts".into() }
        );
    }

    #[test]
    fn a_name_the_game_does_not_have_is_refused_with_the_known_ones() {
        let error = compile(&[entry("ssj_kamehameha", &[])]).unwrap_err();
        assert_eq!(error, FeatureError::Unknown { name: "ssj_kamehameha".into() });
        let text = error.to_string();
        assert!(
            text.contains("ssj_kamehameha")
                && text.contains("ssj_kaioken")
                && text.contains("free_progression"),
            "{text}"
        );
    }

    #[test]
    fn a_feature_given_twice_is_refused() {
        let error = compile(&[kaioken(10, 10), kaioken(9, 5)]).unwrap_err();
        assert_eq!(error, FeatureError::Twice { name: "ssj_kaioken".into() });
    }

    #[test]
    fn every_parameter_problem_names_the_feature_and_the_parameter() {
        let cases = [
            (
                entry("ssj_kaioken", &[("hp_cost_percent", 10)]),
                "its parameter `max_factor` is missing",
            ),
            (
                entry("ssj_kaioken", &[("max_factor", 10), ("hp_cost_percent", 10), ("factor", 2)]),
                "`factor` is not a parameter of it; its parameters are max_factor, hp_cost_percent",
            ),
            (kaioken(12, 10), "`max_factor` is 12, it must be 1 to 11"),
            (kaioken(0, 10), "`max_factor` is 0, it must be 1 to 11"),
            (kaioken(10, 101), "`hp_cost_percent` is 101, it must be 0 to 100"),
        ];
        for (entry, expected) in cases {
            let text = compile(&[entry]).unwrap_err().to_string();
            assert!(text.starts_with("the feature `ssj_kaioken`: "), "{text}");
            assert!(text.contains(expected), "{text} (want {expected})");
        }
    }

    #[test]
    fn a_number_parameter_refuses_a_name() {
        let mut bad = kaioken(10, 10);
        bad.params.insert("max_factor".into(), ParamValue::from("ten"));
        let text = compile(&[bad]).unwrap_err().to_string();
        assert_eq!(
            text,
            "the feature `ssj_kaioken`: `max_factor` is `ten`, it must be a whole number, 1 to 11"
        );
    }

    #[test]
    fn the_difficulty_of_enemy_scaling_is_a_name_and_its_byte_is_the_names_value() {
        for (name, byte) in [("easy", 0), ("normal", 1), ("hard", 2)] {
            let slots = compile(&[named("enemy_scaling", "difficulty", name)]).unwrap();
            assert_eq!(
                slots,
                [Compiled { family: Family::Feature, id: ENEMY_SCALING, bytes: vec![byte] }],
                "{name}"
            );
        }
    }

    #[test]
    fn the_difficulty_refuses_a_number_a_name_it_does_not_have_and_a_missing_value() {
        let number = compile(&[entry("enemy_scaling", &[("difficulty", 1)])]).unwrap_err();
        assert_eq!(
            number.to_string(),
            "the feature `enemy_scaling`: `difficulty` is 1, it must be a name: one of easy, normal, hard"
        );
        let unknown = compile(&[named("enemy_scaling", "difficulty", "brutal")]).unwrap_err();
        assert_eq!(
            unknown.to_string(),
            "the feature `enemy_scaling`: `difficulty` is `brutal`, it must be one of easy, normal, hard"
        );
        let missing = compile(&[entry("enemy_scaling", &[])]).unwrap_err();
        assert_eq!(
            missing.to_string(),
            "the feature `enemy_scaling`: its parameter `difficulty` is missing"
        );
        let extra = compile(&[entry("enemy_scaling", &[("difficulty", 1), ("margin", 3)])]);
        assert!(extra.unwrap_err().to_string().contains("`margin` is not a parameter of it"));
    }

    #[test]
    fn the_features_have_distinct_ids_and_the_names_belong_to_known_parameters() {
        let mut ids: Vec<u16> = KNOWN.iter().map(|known| known.id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), KNOWN.len(), "two features share an id");
        assert!(KNOWN.iter().all(|known| known.id != 0), "the ids start at 1");
        for named in NAMED {
            let (feature, names) = (named.feature, named.names);
            let known = KNOWN.iter().find(|known| known.name == feature).expect("a known feature");
            let parameter = known
                .sets
                .iter()
                .flat_map(|set| set.parameters)
                .find(|p| p.name == named.parameter)
                .expect("a known parameter");
            let values: Vec<i64> = names.iter().map(|&(_, value)| value).collect();
            let inside = |value: &i64| (parameter.min..=parameter.max).contains(value);
            if takes_numbers_too(feature, named.parameter) {
                assert!(
                    !values.iter().any(inside),
                    "{feature}: a name is not also one of the numbers"
                );
            } else {
                assert!(
                    values.iter().all(inside),
                    "{feature}: the names stay inside the parameter's range"
                );
            }
            let mut distinct = values.clone();
            distinct.sort_unstable();
            distinct.dedup();
            assert_eq!(distinct.len(), values.len(), "{feature}: two names share a value");
        }
        assert!(known_names().contains(&"enemy_scaling"));
    }

    /// `super_saiyan_card` with the characters named: each of `goku` and `vegeta` a name or an extended flag's number.
    fn saiyans(ki_cost: i64, goku: ParamValue, vegeta: ParamValue) -> FeatureEntry {
        let mut entry = entry(
            "super_saiyan_card",
            &[("attack", 74), ("bp_percent", 150), ("ki_cost", ki_cost)],
        );
        entry.params.insert("goku".to_owned(), goku);
        entry.params.insert("vegeta".to_owned(), vegeta);
        entry
    }

    #[test]
    fn the_old_form_of_super_saiyan_card_compiles_to_the_same_three_bytes() {
        let old = entry("super_saiyan_card", &[("attack", 74), ("bp_percent", 150)]);
        assert_eq!(
            compile(&[old]).unwrap(),
            [Compiled { family: Family::Feature, id: SUPER_SAIYAN_CARD, bytes: vec![74, 150, 0] }]
        );
    }

    #[test]
    fn super_saiyan_card_with_characters_has_a_prefix_a_ki_cost_and_each_unlock() {
        let slots = compile(&[saiyans(10, "always".into(), ParamValue::Number(300))]).unwrap();
        assert_eq!(slots[0].bytes, [SAIYAN_CHARACTERS, 74, 150, 0, 10, 0xFE, 0xFF, 44, 1]);
        let slots = compile(&[saiyans(0, ParamValue::Number(2047), "never".into())]).unwrap();
        assert_eq!(slots[0].bytes, [SAIYAN_CHARACTERS, 74, 150, 0, 0, 0xFF, 7, 0xFF, 0xFF]);
        assert_eq!((UNLOCK_ALWAYS, UNLOCK_NEVER), (0xFFFE, 0xFFFF));
    }

    #[test]
    fn super_saiyan_card_refuses_a_wrong_unlock_and_a_half_given_form() {
        let text = |entry: FeatureEntry| compile(&[entry]).unwrap_err().to_string();
        for number in [-1, 2048, i64::from(UNLOCK_ALWAYS)] {
            let refused = text(saiyans(10, "always".into(), ParamValue::Number(number)));
            assert!(
                refused.contains(&format!("`vegeta` is {number}, it must be 0 to 2047")),
                "{refused}"
            );
        }
        let refused = text(saiyans(10, "sometimes".into(), "never".into()));
        assert!(
            refused.contains("`goku` is `sometimes`, it must be one of never, always"),
            "{refused}"
        );
        let refused = text(saiyans(256, "always".into(), "never".into()));
        assert!(refused.contains("`ki_cost` is 256, it must be 0 to 255"), "{refused}");
        let half =
            entry("super_saiyan_card", &[("attack", 74), ("bp_percent", 150), ("ki_cost", 10)]);
        let refused = text(half);
        assert!(refused.contains("its parameter `goku` is missing"), "{refused}");
    }

    #[test]
    fn two_features_given_in_one_pack_compile_to_their_own_slots() {
        let slots =
            compile(&[kaioken(10, 10), named("enemy_scaling", "difficulty", "hard")]).unwrap();
        assert_eq!(slots.len(), 2);
        assert_eq!((slots[0].id, slots[1].id), (SSJ_KAIOKEN, ENEMY_SCALING));
    }

    /// An `enemy_scaling` entry given by offsets.
    fn offsets(random_offset: i64, boss_offset: i64) -> FeatureEntry {
        entry("enemy_scaling", &[("random_offset", random_offset), ("boss_offset", boss_offset)])
    }

    #[test]
    fn the_offsets_of_enemy_scaling_are_a_mode_byte_and_two_signed_bytes() {
        let slots = compile(&[offsets(-3, 3)]).unwrap();
        assert_eq!(
            slots,
            [Compiled {
                family: Family::Feature,
                id: ENEMY_SCALING,
                bytes: vec![SCALING_OFFSETS, 0xFD, 3]
            }]
        );
        assert_eq!(compile(&[offsets(-10, 10)]).unwrap()[0].bytes, [SCALING_OFFSETS, 0xF6, 10]);
        assert_eq!(compile(&[offsets(10, -10)]).unwrap()[0].bytes, [SCALING_OFFSETS, 10, 0xF6]);
        assert_eq!(compile(&[offsets(0, 0)]).unwrap()[0].bytes, [SCALING_OFFSETS, 0, 0]);
        const { assert!(SCALING_OFFSETS > 2, "the mode byte is outside the difficulties 0 to 2") };
    }

    #[test]
    fn a_pack_written_with_the_difficulty_alone_compiles_to_the_same_byte_as_before_the_offsets() {
        // The released pack 0.2.0 of Free progression: `difficulty` only. One byte, the difficulty's value, no prefix.
        for (name, byte) in [("easy", 0), ("normal", 1), ("hard", 2)] {
            let slots = compile(&[named("enemy_scaling", "difficulty", name)]).unwrap();
            assert_eq!(slots[0].bytes, [byte], "{name}");
        }
    }

    #[test]
    fn an_offset_that_is_missing_out_of_range_or_a_name_is_refused() {
        let missing = compile(&[entry("enemy_scaling", &[("random_offset", -3)])]).unwrap_err();
        assert_eq!(
            missing.to_string(),
            "the feature `enemy_scaling`: its parameter `boss_offset` is missing"
        );
        let missing = compile(&[entry("enemy_scaling", &[("boss_offset", 3)])]).unwrap_err();
        assert_eq!(
            missing.to_string(),
            "the feature `enemy_scaling`: its parameter `random_offset` is missing"
        );
        for (random, boss, wrong) in [(11, 0, "random_offset"), (0, -11, "boss_offset")] {
            let text = compile(&[offsets(random, boss)]).unwrap_err().to_string();
            assert!(
                text.starts_with("the feature `enemy_scaling`: `")
                    && text.contains(wrong)
                    && text.ends_with("it must be -10 to 10"),
                "{text}"
            );
        }
        let mut by_name = offsets(0, 0);
        by_name.params.insert("boss_offset".into(), ParamValue::from("hard"));
        let text = compile(&[by_name]).unwrap_err().to_string();
        assert!(text.contains("`boss_offset` is `hard`, it must be a whole number, -10 to 10"));
    }

    #[test]
    fn the_difficulty_and_the_offsets_together_are_refused_and_a_stray_key_names_both_sets() {
        let mut mixed = offsets(-3, 3);
        mixed.params.insert("difficulty".into(), ParamValue::from("normal"));
        let text = compile(&[mixed]).unwrap_err().to_string();
        assert!(
            text.starts_with("the feature `enemy_scaling`: its parameters are mixed")
                && text.ends_with(
                    "difficulty or random_offset, boss_offset or base, random_offset, boss_offset"
                ),
            "{text}"
        );
        let mut half = entry("enemy_scaling", &[("random_offset", 1)]);
        half.params.insert("difficulty".into(), ParamValue::from("easy"));
        assert!(compile(&[half]).unwrap_err().to_string().contains("mixed"));
        let stray = compile(&[entry("enemy_scaling", &[("random_offset", 1), ("margin", 3)])]);
        let text = stray.unwrap_err().to_string();
        assert!(
            text.contains("`margin` is not a parameter of it")
                && text.contains("difficulty or random_offset, boss_offset"),
            "{text}"
        );
    }

    #[test]
    fn enemy_scaling_in_either_form_is_one_slot_and_given_twice_is_refused() {
        assert_eq!(
            compile(&[offsets(-3, 3), named("enemy_scaling", "difficulty", "easy")]).unwrap_err(),
            FeatureError::Twice { name: "enemy_scaling".into() }
        );
        let both = compile(&[free_progression(3), offsets(-3, 3)]).unwrap();
        assert_eq!((both[0].id, both[1].id), (FREE_PROGRESSION, ENEMY_SCALING));
    }

    #[test]
    fn the_base_weakest_is_a_third_way_to_set_the_offsets_and_without_it_the_bytes_are_the_old_ones()
     {
        let mut weakest = offsets(3, 3);
        weakest.params.insert("base".into(), ParamValue::from("weakest"));
        let slots = compile(&[weakest.clone()]).unwrap();
        assert_eq!(slots[0].bytes, [SCALING_WEAKEST, 1, 3, 3]);
        assert_eq!(weakest_offsets(&slots[0].bytes), Some((3, 3)));
        weakest.params.insert("random_offset".into(), ParamValue::from(-10));
        assert_eq!(weakest_offsets(&compile(&[weakest.clone()]).unwrap()[0].bytes), Some((-10, 3)));
        // Without the key: the bytes of before, which are no weakest base.
        let old = compile(&[offsets(-3, 3)]).unwrap();
        assert_eq!(old[0].bytes, [SCALING_OFFSETS, 0xFD, 3]);
        assert_eq!(weakest_offsets(&old[0].bytes), None);
        assert_eq!(weakest_offsets(&[1]), None, "a difficulty");
        // The key takes one name, and needs both offsets.
        weakest.params.insert("base".into(), ParamValue::from("mean"));
        let text = compile(&[weakest.clone()]).unwrap_err().to_string();
        assert!(text.contains("`base` is `mean`, it must be one of weakest"), "{text}");
        let text = compile(&[named("enemy_scaling", "base", "weakest")]).unwrap_err().to_string();
        assert!(text.contains("`random_offset` is missing"), "{text}");
        let mut mixed = named("enemy_scaling", "base", "weakest");
        mixed.params.insert("difficulty".into(), ParamValue::from("normal"));
        assert!(compile(&[mixed]).unwrap_err().to_string().contains("mixed"));
    }

    /// The manifest of the released pack 0.2.0 of Free progression, as it was published (its two features).
    const RELEASED_0_2_0: &str = r#"
[pack]
id = "free.progression"
name = "Free Progression"
version = "0.2.0"
game = "A8CF4F2A"
description = "The released pack."

[[feature]]
name = "free_progression"
ginyu_arrival = 3

[[feature]]
name = "enemy_scaling"
difficulty = "normal"
"#;

    #[test]
    fn the_released_free_progression_manifest_still_compiles_to_the_slots_it_always_did() {
        let manifest: crate::manifest::Manifest = toml::from_str(RELEASED_0_2_0).unwrap();
        let slots = compile(&manifest.feature).unwrap();
        assert_eq!(
            slots,
            [
                Compiled { family: Family::Feature, id: FREE_PROGRESSION, bytes: vec![3] },
                Compiled { family: Family::Feature, id: ENEMY_SCALING, bytes: vec![1] },
            ]
        );
        // The new pack: the same first feature, and the second with the offsets.
        let new = RELEASED_0_2_0.replace(
            "difficulty = \"normal\"",
            "random_offset = -3
boss_offset = 3",
        );
        let manifest: crate::manifest::Manifest = toml::from_str(&new).unwrap();
        let slots = compile(&manifest.feature).unwrap();
        assert_eq!(slots[1].bytes, [SCALING_OFFSETS, 0xFD, 3]);
    }

    #[test]
    fn leader_walks_names_a_figure_for_each_character() {
        let figures = [
            "goku", "gohan", "piccolo", "gohan", "goku", "gohan", "goku", "piccolo", "piccolo",
            "goku",
        ];
        let names = [
            "goku",
            "gohan",
            "piccolo",
            "krillin",
            "tien",
            "chiaotzu",
            "yamcha",
            "vegeta",
            "android16",
            "trunks",
        ];
        let entry = FeatureEntry {
            name: "leader_walks".to_owned(),
            chapters: Vec::new(),
            params: names
                .iter()
                .zip(figures)
                .map(|(&name, figure)| (name.to_owned(), ParamValue::Name(figure.to_owned())))
                .collect(),
        };
        let slots = compile(&[entry]).expect("the feature");
        assert_eq!(slots[0].id, LEADER_WALKS);
        assert_eq!(slots[0].bytes, [0, 1, 2, 1, 0, 1, 0, 2, 2, 0]);
    }
}
