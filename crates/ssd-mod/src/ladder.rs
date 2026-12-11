//! The ladders of trials of a data pack (`docs/mods/trials.md`): a `[[ladder]]` table of a triggers file holds trials in
//! order, each a fight that the scene command `trial` runs as `gravity` runs its own, with whole levels as its prize.
//!
//! ```toml
//! [[ladder]]
//! id = 1                     # 0 to 15: the ladder's number, one per session
//! ki_per_round = 3           # 0 to 255, optional (0): the KI each fighter loses when a round of a trial is over
//!
//! [[ladder.trial]]           # the trials in order: the first is trial 1
//! group = 170                # 0 to 255: the encounter group fought
//! level = 0                  # -10 to 50: the levels over the party's that its enemies are made for
//! hp = 100                   # 1 to 65535: the enemies' HP, in percent of what their level gives
//! exp = 100                  # 0 to 65535: the EXP the trial pays, in percent of what the level gives
//! levels = 2                 # 0 to 20: the whole levels a won trial gives each fighter
//! flag = 225                 # 0 to 2047, optional: the extended flag a won trial sets
//! ```
//!
//! A ladder is one item of [`Family::Ladder`] in the slot of its number (all numbers little-endian): `ki_per_round:u8`,
//! `trials:u8`, then the trials: `group:u8`, `level:i8`, `hp:u16`, `exp:u16`, `levels:u8`, `flag:u16` ([`NO_FLAG`] for
//! none).

use crate::gravity::{LEVEL_MAX, LEVEL_MIN};
use serde::Deserialize;
use std::fmt;

/// The highest ladder number: a set holds at most one ladder of each number.
pub const MAX_ID: i64 = 15;
/// The most trials of a ladder.
pub const MAX_TRIALS: usize = 16;
/// The most levels a trial gives.
pub const MAX_LEVELS: i64 = 20;
/// The highest extended flag, and the word of a trial that sets none.
pub const MAX_FLAG: i64 = 2047;
pub const NO_FLAG: u16 = 0xFFFF;
/// The item's header and a trial's record.
pub const HEADER_LEN: usize = 2;
pub const TRIAL_LEN: usize = 9;

/// One trial of a ladder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Trial {
    pub group: u8,
    pub level: i8,
    pub hp: u16,
    pub exp: u16,
    pub levels: u8,
    pub flag: Option<u16>,
}

/// One ladder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ladder {
    pub id: u8,
    pub ki_per_round: u8,
    pub trials: Vec<Trial>,
}

/// A triggers file whose ladders are refused, or a set whose ladders do not agree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LadderError {
    /// The file's TOML does not parse, or `ladder` is not a list of tables.
    File(String),
    /// Ladder `index` (counted from 1) is refused for `problem`.
    Ladder { index: usize, problem: String },
    /// Two ladders of a set have one number.
    Twice(u8),
}

impl fmt::Display for LadderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(message) => write!(f, "the file is not a triggers file: {message}"),
            Self::Ladder { index, problem } => write!(f, "ladder {index}: {problem}"),
            Self::Twice(id) => write!(f, "two ladders have the number {id}"),
        }
    }
}

impl std::error::Error for LadderError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLadder {
    id: i64,
    #[serde(default)]
    ki_per_round: i64,
    #[serde(default)]
    trial: Vec<RawTrial>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTrial {
    group: i64,
    level: i64,
    hp: i64,
    exp: i64,
    levels: i64,
    flag: Option<i64>,
}

/// The ladders of a triggers file (its `[[ladder]]` tables), in the order the file gives them.
///
/// # Errors
///
/// [`LadderError::File`] if the text is not TOML, and the error of the first ladder that is refused.
pub fn parse(text: &str) -> Result<Vec<Ladder>, LadderError> {
    let table: toml::Table =
        toml::from_str(text).map_err(|error| LadderError::File(error.to_string()))?;
    let items = match table.get("ladder") {
        None => return Ok(Vec::new()),
        Some(toml::Value::Array(items)) => items,
        Some(_) => {
            return Err(LadderError::File("`ladder` is not a list of `[[ladder]]` tables".into()));
        }
    };
    items.iter().enumerate().map(|(at, item)| parse_ladder(at + 1, item)).collect()
}

fn parse_ladder(index: usize, value: &toml::Value) -> Result<Ladder, LadderError> {
    let refused = |problem: String| LadderError::Ladder { index, problem };
    let raw: RawLadder =
        value.clone().try_into().map_err(|error: toml::de::Error| refused(error.to_string()))?;
    let within = |name: &str, value: i64, low: i64, high: i64| {
        if (low..=high).contains(&value) {
            Ok(value)
        } else {
            Err(refused(format!("{name} {value} is not {low} to {high}")))
        }
    };
    let id = within("id", raw.id, 0, MAX_ID)? as u8;
    let ki_per_round = within("ki_per_round", raw.ki_per_round, 0, 255)? as u8;
    if raw.trial.is_empty() || raw.trial.len() > MAX_TRIALS {
        return Err(refused(format!(
            "it has {} trials: 1 to {MAX_TRIALS} are allowed",
            raw.trial.len()
        )));
    }
    let trials = raw
        .trial
        .iter()
        .map(|trial| {
            Ok(Trial {
                group: within("group", trial.group, 0, 255)? as u8,
                level: within("level", trial.level, LEVEL_MIN, LEVEL_MAX)? as i8,
                hp: within("hp", trial.hp, 1, 65535)? as u16,
                exp: within("exp", trial.exp, 0, 65535)? as u16,
                levels: within("levels", trial.levels, 0, MAX_LEVELS)? as u8,
                flag: trial
                    .flag
                    .map(|flag| within("flag", flag, 0, MAX_FLAG).map(|flag| flag as u16))
                    .transpose()?,
            })
        })
        .collect::<Result<_, LadderError>>()?;
    Ok(Ladder { id, ki_per_round, trials })
}

/// Refuses a set of ladders with a number twice.
///
/// # Errors
///
/// [`LadderError::Twice`] with the number.
pub fn distinct(ladders: &[Ladder]) -> Result<(), LadderError> {
    for (at, ladder) in ladders.iter().enumerate() {
        if ladders[..at].iter().any(|other| other.id == ladder.id) {
            return Err(LadderError::Twice(ladder.id));
        }
    }
    Ok(())
}

/// The data item of a ladder: the layout of the module documentation.
#[must_use]
pub fn encode(ladder: &Ladder) -> Vec<u8> {
    let mut bytes = vec![ladder.ki_per_round, ladder.trials.len() as u8];
    for trial in &ladder.trials {
        bytes.extend([trial.group, trial.level as u8]);
        bytes.extend(trial.hp.to_le_bytes());
        bytes.extend(trial.exp.to_le_bytes());
        bytes.push(trial.levels);
        bytes.extend(trial.flag.unwrap_or(NO_FLAG).to_le_bytes());
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = "[[ladder]]\nid = 1\nki_per_round = 3\n\
        [[ladder.trial]]\ngroup = 170\nlevel = 0\nhp = 100\nexp = 100\nlevels = 2\nflag = 225\n\
        [[ladder.trial]]\ngroup = 171\nlevel = -10\nhp = 65535\nexp = 0\nlevels = 0\n";

    #[test]
    fn a_file_gives_its_ladders_and_their_trials_in_order() {
        let ladders = parse(EXAMPLE).expect("parses");
        assert_eq!(ladders.len(), 1);
        assert_eq!((ladders[0].id, ladders[0].ki_per_round), (1, 3));
        assert_eq!(
            ladders[0].trials[0],
            Trial { group: 170, level: 0, hp: 100, exp: 100, levels: 2, flag: Some(225) }
        );
        assert_eq!(ladders[0].trials[1].flag, None);
        assert_eq!(parse("[[trigger]]\nmap = 1\n"), Ok(Vec::new()));
    }

    #[test]
    fn the_item_is_the_air_the_count_and_the_trials() {
        let ladder = parse(EXAMPLE).unwrap().remove(0);
        let bytes = encode(&ladder);
        assert_eq!(bytes.len(), HEADER_LEN + 2 * TRIAL_LEN);
        assert_eq!(&bytes[..11], [3, 2, 170, 0, 100, 0, 100, 0, 2, 225, 0]);
        assert_eq!(&bytes[11..], [171, 0xF6, 0xFF, 0xFF, 0, 0, 0, 0xFF, 0xFF]);
    }

    #[test]
    fn a_number_out_of_its_range_is_refused_with_the_ladders_number() {
        let file = |field: &str, value: &str| {
            let mut fields = [
                ("id", "15"),
                ("ki_per_round", "255"),
                ("group", "255"),
                ("level", "50"),
                ("hp", "1"),
                ("exp", "65535"),
                ("levels", "20"),
                ("flag", "2047"),
            ];
            fields.iter_mut().filter(|(name, _)| *name == field).for_each(|entry| entry.1 = value);
            let rows: Vec<String> =
                fields.iter().map(|(name, value)| format!("{name} = {value}")).collect();
            format!(
                "[[ladder]]\n{}\n[[ladder.trial]]\n{}\n",
                rows[..2].join("\n"),
                rows[2..].join("\n")
            )
        };
        assert!(parse(&file("none", "0")).is_ok(), "the limits themselves");
        for (field, value) in [
            ("id", "16"),
            ("id", "-1"),
            ("ki_per_round", "256"),
            ("ki_per_round", "-1"),
            ("group", "256"),
            ("level", "51"),
            ("level", "-11"),
            ("hp", "0"),
            ("exp", "65536"),
            ("levels", "21"),
            ("levels", "-1"),
            ("flag", "2048"),
        ] {
            assert!(
                matches!(parse(&file(field, value)), Err(LadderError::Ladder { index: 1, .. })),
                "{field} = {value}"
            );
        }
    }

    #[test]
    fn a_ladder_needs_one_to_sixteen_trials_and_no_other_key() {
        let one = "[[ladder.trial]]\ngroup = 1\nlevel = 0\nhp = 1\nexp = 1\nlevels = 1\n";
        let with = |count: usize| format!("[[ladder]]\nid = 0\n{}", one.repeat(count));
        assert!(parse(&with(16)).is_ok());
        assert!(parse(&with(0)).is_err());
        assert!(parse(&with(17)).is_err());
        assert!(parse(&format!("{}extra = 1\n", with(1))).is_err());
        assert!(parse("ladder = 3\n").is_err());
    }

    #[test]
    fn two_ladders_of_one_number_are_refused() {
        let ladder = parse(EXAMPLE).unwrap().remove(0);
        assert_eq!(distinct(std::slice::from_ref(&ladder)), Ok(()));
        assert_eq!(distinct(&[ladder.clone(), ladder]), Err(LadderError::Twice(1)));
    }
}
