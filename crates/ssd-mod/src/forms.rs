//! Forms (`docs/mods/forms.md`): a `[[form]]` row of a tables file is a form a fighter takes in battle by a card of his
//! command list, as the Super Saiyan of `super_saiyan_card` is one.
//!
//! ```toml
//! [[form]]
//! id = 1                # 0 to 63: of two rows of one fighter that are both open, the higher id is his card
//! fighter = "vegeta"    # "goku", "vegeta", or a slot of the chapter's cast (8 to 11)
//! attack = 110          # the card: the attack of the command that transforms (1 to 254)
//! unit = 132            # the unit he turns into (0 to 254)
//! bp_percent = 250      # 100 to 1000: the form's battle power, in hundredths of his
//! ki_cost = 20          # 0 to 255: the KI each move of the form costs besides its own
//! open = 220            # "always", or an extended flag (0 to 2047) from which the card is in his list
//! line = 3300           # optional: a message of the pack said on the turn that transforms
//! accuracy = 15         # optional, 0 to 100 (default 100): the percent of his attacks that may land
//! acts_last = true      # optional (default false): in a round he comes after every other fighter
//! over = 2              # optional: a form over form 2, taken from that form's unit
//! ```
//!
//! A file's row is checked here ([`row`]) and is a slot of [`Family::Form`] by its id. The image does not place those
//! slots: the build of a session ([`session`]) checks the rows against the rest of the session (the cast, the units, the
//! attacks, the messages, the `super_saiyan_card` of the session) and writes one table, slot 0 of [`Family::Form`], and the
//! command lists the cards give ([`Family::FormList`]).
//!
//! **The table**: a count, then [`ROW_LEN`] bytes a row, in the order of their ids: the fighter's character, the card, the
//! form's unit, `bp_percent` (2), `ki_cost`, the opening (2: [`OPEN_ALWAYS`] or a flag), the accuracy, the flags
//! ([`ACTS_LAST`], [`OVER`] and above [`OVER_SHIFT`] the id of the row it is over), the line (2, [`NO_LINE`] for none), the
//! unit he turns back into when nothing else is remembered, and his [`BASES`] units before the form ([`NO_UNIT`] for none):
//! a form over a form has the other form's unit there, and turns back into the fighter's own.
//!
//! **The lists**: slot `(k << 8) | unit` is the command list of one of a fighter's units while his row `k - 1` (in the
//! table's order) is his card, and `unit` alone (`k = 0`) the list while none of his rows is open. A list is given only
//! where it differs from the unit's own. The card of an open row takes the place of the fighter's card in his list (the
//! `super_saiyan_card`'s attack, or another row's), and the other cards leave it; a list without a card gets it at its end.
//! The card of a row that is not open is not in the list.

use crate::Family;
use crate::feature::{SAIYAN_CHARACTERS, SUPER_SAIYAN_CARD, UNLOCK_NEVER};
use crate::tables::{self, Compiled, ORIGINAL_UNITS, TablesError};
use serde::Deserialize;
use std::collections::BTreeMap;

/// The characters whose units the game has: Goku and Vegeta.
pub const GOKU: u8 = 0;
pub const VEGETA: u8 = 7;
/// The cast slots a row may name.
pub const CAST_SLOTS: std::ops::RangeInclusive<i64> = 8..=11;
/// The largest row id.
pub const MAX_ID: i64 = 63;
/// The opening of a row that is always open.
pub const OPEN_ALWAYS: u16 = 0xFFFE;
/// The largest extended flag.
pub const MAX_FLAG: i64 = 2047;
/// The line of a row that says none.
pub const NO_LINE: u16 = 0xFFFF;
/// The flags of a row.
pub const ACTS_LAST: u8 = 0x01;
/// The row is a form over a form: the id of that form is in the flags' bits from [`OVER_SHIFT`] up.
pub const OVER: u8 = 0x02;
pub const OVER_SHIFT: u8 = 2;
/// An unused place of a row's base units.
pub const NO_UNIT: u8 = 0xFF;
/// The number of a fighter's units before the form.
pub const BASES: usize = 3;

/// The bytes of a row: the file's ([`FILE_ROW_LEN`]), then the session's.
pub const ROW_CHARACTER: u32 = 0;
pub const ROW_ATTACK: u32 = 1;
pub const ROW_UNIT: u32 = 2;
pub const ROW_BP_PERCENT: u32 = 3;
pub const ROW_KI_COST: u32 = 5;
pub const ROW_OPEN: u32 = 6;
pub const ROW_ACCURACY: u32 = 8;
pub const ROW_FLAGS: u32 = 9;
pub const ROW_LINE: u32 = 10;
pub const ROW_NORMAL: u32 = 12;
pub const ROW_BASES: u32 = 13;
pub const FILE_ROW_LEN: usize = 12;
pub const ROW_LEN: usize = 16;

/// The slot of [`Family::FormList`] of `unit` while the row `k - 1` of the table is the fighter's card (`k = 0`: none
/// of his rows is open).
#[must_use]
pub fn list_slot(k: u16, unit: u8) -> u16 {
    k << 8 | u16::from(unit)
}

/// A command a card takes at the end of a list that has none: the attribute and factor of the `super_saiyan_card`'s card
/// in the story pack (the turn that transforms uses neither).
const CARD_ATTR: u8 = 16;
const CARD_FACTOR: u8 = 14;
/// The original attacks: ids `0..=68`.
const ORIGINAL_ATTACKS: i64 = tables::ORIGINAL_ATTACKS;
/// The battle's window: cells of a line and lines of a page.
const LINE_CELLS: usize = 17;
const LINE_LINES: usize = 3;

/// A `[[form]]` of a tables file.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FormDef {
    pub(crate) id: i64,
    fighter: Named,
    attack: i64,
    unit: i64,
    bp_percent: i64,
    ki_cost: i64,
    open: Named,
    #[serde(default)]
    line: Option<i64>,
    #[serde(default)]
    accuracy: Option<i64>,
    #[serde(default)]
    acts_last: bool,
    #[serde(default)]
    over: Option<i64>,
}

/// A value that is a name or a number.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Named {
    Name(String),
    Number(i64),
}

fn bounded(what: String, value: i64, min: i64, max: i64) -> Result<i64, TablesError> {
    if (min..=max).contains(&value) {
        Ok(value)
    } else {
        Err(TablesError::Range { what, value, min, max })
    }
}

/// A `[[form]]` row, checked by itself: its slot of [`Family::Form`], the [`FILE_ROW_LEN`] bytes of the file.
pub(crate) fn row(def: &FormDef) -> Result<Vec<Compiled>, TablesError> {
    let id = bounded("form id".to_owned(), def.id, 0, MAX_ID)?;
    let what = |field: &str| format!("form {id}: {field}");
    let fighter = match &def.fighter {
        Named::Name(name) if name == "goku" => GOKU,
        Named::Name(name) if name == "vegeta" => VEGETA,
        Named::Name(name) => {
            return Err(TablesError::Row(format!(
                "form {id}: the fighter `{name}` is not \"goku\", \"vegeta\" or a cast slot (8 to 11)"
            )));
        }
        Named::Number(slot) => {
            bounded(what("fighter"), *slot, *CAST_SLOTS.start(), *CAST_SLOTS.end())? as u8
        }
    };
    let attack = bounded(what("attack"), def.attack, 1, 254)? as u8;
    let unit = bounded(what("unit"), def.unit, 0, 254)? as u8;
    let bp_percent = bounded(what("bp_percent"), def.bp_percent, 100, 1000)? as u16;
    let ki_cost = bounded(what("ki_cost"), def.ki_cost, 0, 255)? as u8;
    let open = match &def.open {
        Named::Name(name) if name == "always" => OPEN_ALWAYS,
        Named::Name(name) => {
            return Err(TablesError::Row(format!(
                "form {id}: `open` is `{name}`, it must be \"always\" or an extended flag (0 to 2047)"
            )));
        }
        Named::Number(flag) => bounded(what("open"), *flag, 0, MAX_FLAG)? as u16,
    };
    let line = match def.line {
        Some(line) => bounded(what("line"), line, 0, i64::from(crate::text::MAX_ID))? as u16,
        None => NO_LINE,
    };
    let accuracy = bounded(what("accuracy"), def.accuracy.unwrap_or(100), 0, 100)? as u8;
    let mut flags = if def.acts_last { ACTS_LAST } else { 0 };
    if let Some(over) = def.over {
        let over = bounded(what("over"), over, 0, MAX_ID)?;
        if over == id {
            return Err(TablesError::Row(format!("form {id}: it is over itself")));
        }
        flags |= OVER | (over as u8) << OVER_SHIFT;
    }
    let mut bytes = vec![fighter, attack, unit];
    bytes.extend(bp_percent.to_le_bytes());
    bytes.push(ki_cost);
    bytes.extend(open.to_le_bytes());
    bytes.extend([accuracy, flags]);
    bytes.extend(line.to_le_bytes());
    Ok(vec![Compiled { family: Family::Form, id: id as u16, bytes }])
}

/// A row of a session, with where it is from.
#[derive(Debug, Clone)]
pub(crate) struct Given {
    pub(crate) pack: String,
    pub(crate) file: String,
    pub(crate) row: Compiled,
}

/// Why the rows of a session are refused: the pack, the file and what is wrong.
fn refused(given: &Given, problem: String) -> crate::PackError {
    crate::PackError::Form { pack: given.pack.clone(), file: given.file.clone(), problem }
}

/// A row's file bytes, read.
#[derive(Debug, Clone, Copy)]
struct Row {
    character: u8,
    attack: u8,
    unit: u8,
    open: u16,
    line: u16,
    /// The id of the row it is over.
    over: Option<u16>,
}

impl Row {
    fn of(bytes: &[u8]) -> Self {
        let word = |at: u32| u16::from_le_bytes([bytes[at as usize], bytes[at as usize + 1]]);
        let flags = bytes[ROW_FLAGS as usize];
        Self {
            character: bytes[ROW_CHARACTER as usize],
            attack: bytes[ROW_ATTACK as usize],
            unit: bytes[ROW_UNIT as usize],
            open: word(ROW_OPEN),
            line: word(ROW_LINE),
            over: (flags & OVER != 0).then(|| u16::from(flags >> OVER_SHIFT)),
        }
    }
}

/// The card of `super_saiyan_card` for `character`, from the feature's slot: its attack when it names the character and
/// does not set him to "never".
fn saiyan_card(slot: Option<&[u8]>, character: u8) -> Option<u8> {
    let slot = slot?;
    if slot.first() == Some(&SAIYAN_CHARACTERS) {
        let unlock = match character {
            GOKU => slot.get(5..7),
            VEGETA => slot.get(7..9),
            _ => None,
        }?;
        (u16::from_le_bytes([unlock[0], unlock[1]]) != UNLOCK_NEVER).then(|| slot[1])
    } else {
        // The first set is Goku's alone.
        (character == GOKU).then(|| slot[0])
    }
}

/// The units of a fighter before a form, and the one he turns back into when no other is remembered.
fn bases(character: u8, have: &impl Fn(Family, u16) -> Option<Vec<u8>>) -> Option<(Vec<u8>, u8)> {
    match character {
        GOKU => Some((vec![0x00, 0x39, 0x3A], 0x39)),
        VEGETA => Some((vec![80], 80)),
        slot => {
            let unit = *have(Family::Cast, u16::from(slot))?.first()?;
            Some((vec![unit], unit))
        }
    }
}

/// Whether the string of a message fits the battle's window: one page, no portrait, at most [`LINE_LINES`] lines of
/// [`LINE_CELLS`] cells.
fn fits_battle(string: &[u8]) -> Result<(), String> {
    let body = string.strip_suffix(&[0xFF, 0xFF]).unwrap_or(string);
    if body.contains(&0xF4) {
        return Err("it has a portrait, which the battle's window does not show".to_owned());
    }
    if body.contains(&0xFE) {
        return Err("it has more than one page".to_owned());
    }
    let cells = |byte: &u8| match byte {
        0xF9..=0xFB => crate::text::NAME_CELLS,
        0xF6..=0xF8 => crate::text::NUMBER_CELLS,
        _ => 1,
    };
    let lines: Vec<usize> =
        body.split(|&byte| byte == 0xFF).map(|line| line.iter().map(cells).sum()).collect();
    if lines.len() > LINE_LINES {
        return Err(format!(
            "it has {} lines, the battle's window shows {LINE_LINES}",
            lines.len()
        ));
    }
    match lines.iter().position(|&cells| cells > LINE_CELLS) {
        Some(at) => Err(format!(
            "its line {} is {} cells, the battle's window holds {LINE_CELLS}",
            at + 1,
            lines[at]
        )),
        None => Ok(()),
    }
}

/// The command list of `unit` in the session: the session's own, else the original's.
fn list_of(
    rom: &[u8],
    unit: u8,
    have: &impl Fn(Family, u16) -> Option<Vec<u8>>,
) -> Option<Vec<[u8; 3]>> {
    match have(Family::CommandList, u16::from(unit)) {
        Some(bytes) => tables::command_list_commands(&bytes),
        None if i64::from(unit) < ORIGINAL_UNITS => {
            tables::original_command_list(rom, u16::from(unit))
        }
        None => None,
    }
}

/// `list` with `card` as the fighter's card: the first of `cards` takes its place, the others leave; a list without any
/// gets it at its end. `card` `None`: the cards of `hidden` leave and the rest stays.
fn with_card(list: &[[u8; 3]], cards: &[u8], card: Option<u8>, hidden: &[u8]) -> Vec<[u8; 3]> {
    let Some(card) = card else {
        return list.iter().filter(|command| !hidden.contains(&command[0])).copied().collect();
    };
    let mut placed = false;
    let mut out = Vec::with_capacity(list.len() + 1);
    for command in list {
        if !cards.contains(&command[0]) {
            out.push(*command);
        } else if !placed {
            out.push([card, command[1], command[2]]);
            placed = true;
        }
    }
    if !placed {
        out.push([card, CARD_ATTR, CARD_FACTOR]);
    }
    out
}

/// The items of the forms of a session: the table ([`Family::Form`], slot 0) and the command lists of the cards
/// ([`Family::FormList`]); none without a row. `have` gives the session's other items (the cast, the units, the attacks,
/// the command lists, the messages and their strings, the features).
///
/// # Errors
///
/// [`crate::PackError::Form`] for a row that the session refuses: a fighter not in the cast, a unit or an attack that the
/// session does not have, a line that is not a message of the session or that does not fit the battle's window, two rows
/// of one fighter that share a unit, or that are taken from the same units and open together or share a card, a row over
/// a row it may not be over, a card that is the fighter's `super_saiyan_card`, a list too long.
pub(crate) fn session(
    rom: &[u8],
    have: impl Fn(Family, u16) -> Option<Vec<u8>>,
    mut given: Vec<Given>,
) -> Result<Vec<Compiled>, crate::PackError> {
    if given.is_empty() {
        return Ok(Vec::new());
    }
    given.sort_by_key(|one| one.row.id);
    for pair in given.windows(2) {
        if pair[0].row.id == pair[1].row.id {
            return Err(refused(&pair[1], format!("form {} is given twice", pair[1].row.id)));
        }
    }
    let saiyan = have(Family::Feature, SUPER_SAIYAN_CARD);
    let rows: Vec<Row> = given.iter().map(|one| Row::of(&one.row.bytes)).collect();
    let mut table = vec![given.len() as u8];
    // Each fighter's own units and rows, by character.
    let mut fighters: BTreeMap<u8, (Vec<u8>, Vec<usize>)> = BTreeMap::new();
    // The rows taken from the same units (his own, or a form's for the forms over it), by character and those units.
    let mut levels: BTreeMap<(u8, Vec<u8>), Vec<usize>> = BTreeMap::new();
    for (index, one) in given.iter().enumerate() {
        let row = rows[index];
        let id = one.row.id;
        let fail = |problem: String| Err(refused(one, format!("form {id}: {problem}")));
        let Some((units, normal)) = bases(row.character, &have) else {
            return fail(format!(
                "the fighter is cast slot {}, which is not a slot of the chapter's cast",
                row.character
            ));
        };
        // The units he turns from: his own, or the unit of the form this one is over.
        let from = match row.over {
            None => units.clone(),
            Some(over) => {
                let Some(below) = given.iter().position(|other| other.row.id == over) else {
                    return fail(format!(
                        "it is over form {over}, which the session does not have"
                    ));
                };
                if rows[below].character != row.character {
                    return fail(format!("it is over form {over}, a form of another fighter"));
                }
                if rows[below].over.is_some() {
                    return fail(format!(
                        "it is over form {over}, which is a form over a form itself"
                    ));
                }
                vec![rows[below].unit]
            }
        };
        if i64::from(row.unit) >= ORIGINAL_UNITS
            && have(Family::Unit, u16::from(row.unit)).is_none()
        {
            return fail(format!(
                "unit {} is not an original unit or a `[[unit]]` of the session",
                row.unit
            ));
        }
        if units.contains(&row.unit) {
            return fail(format!("unit {} is the fighter's own, not a form", row.unit));
        }
        if from.contains(&row.unit) {
            return fail(format!("unit {} is the unit of the form it is over", row.unit));
        }
        if i64::from(row.attack) >= ORIGINAL_ATTACKS
            && have(Family::Attack, u16::from(row.attack)).is_none()
        {
            return fail(format!(
                "attack {} is not an original attack or an `[[attack]]` of the session",
                row.attack
            ));
        }
        if saiyan_card(saiyan.as_deref(), row.character) == Some(row.attack) {
            return fail(format!(
                "attack {} is the fighter's `super_saiyan_card` already",
                row.attack
            ));
        }
        if row.line != NO_LINE {
            let string = have(Family::Message, row.line).and_then(|list| {
                let index = u16::from_le_bytes([*list.get(2)?, *list.get(3)?]);
                let family =
                    if list.first() == Some(&3) { Family::String3 } else { Family::String2 };
                have(family, index)
            });
            let Some(string) = string else {
                return fail(format!("line {} is not a message of the session", row.line));
            };
            if let Err(problem) = fits_battle(&string) {
                return fail(format!("line {}: {problem}", row.line));
            }
        }
        let (_, all) = fighters.entry(row.character).or_insert_with(|| (units.clone(), Vec::new()));
        for &earlier in all.iter() {
            let first = rows[earlier];
            // Rows taken from the same units compete for his card; any two rows of his turn him into different units.
            let level = first.over == row.over;
            let clash = if level && first.open == row.open {
                Some("opens with it, so both would be his card at once")
            } else if first.unit == row.unit {
                Some("turns him into the same unit")
            } else if level && first.attack == row.attack {
                Some("has the same card")
            } else {
                None
            };
            if let Some(clash) = clash {
                return fail(format!("form {} of the same fighter {clash}", given[earlier].row.id));
            }
        }
        all.push(index);
        levels.entry((row.character, from.clone())).or_default().push(index);
        table.extend(&one.row.bytes);
        table.push(normal);
        table.extend((0..BASES).map(|k| from.get(k).copied().unwrap_or(NO_UNIT)));
    }
    // A unit is one fighter's.
    let mut owners: BTreeMap<u8, u8> = BTreeMap::new();
    for (&character, (units, all)) in &fighters {
        for &unit in units {
            if let Some(other) = owners.insert(unit, character) {
                return Err(refused(
                    &given[all[0]],
                    format!("unit {unit} is a unit of characters {other} and {character}"),
                ));
            }
        }
    }
    let mut items = vec![Compiled { family: Family::Form, id: 0, bytes: table }];
    for ((character, units), level) in &levels {
        let attacks: Vec<u8> = level.iter().map(|&k| rows[k].attack).collect();
        let mut cards = attacks.clone();
        // The Super Saiyan's card is in the list of his own units.
        if rows[level[0]].over.is_none() {
            cards.extend(saiyan_card(saiyan.as_deref(), *character));
        }
        for &unit in units {
            let Some(list) = list_of(rom, unit, &have) else { continue };
            let mut variants = vec![(0_u16, with_card(&list, &cards, None, &attacks))];
            variants.extend(
                level
                    .iter()
                    .zip(&attacks)
                    .map(|(&k, &card)| (k as u16 + 1, with_card(&list, &cards, Some(card), &[]))),
            );
            for (k, variant) in variants {
                if variant == list {
                    continue;
                }
                if variant.len() > 255 {
                    return Err(refused(
                        &given[level[0]],
                        format!("the command list of unit {unit} with the card is too long"),
                    ));
                }
                items.push(Compiled {
                    family: Family::FormList,
                    id: list_slot(k, unit),
                    bytes: tables::command_list_bytes(&variant),
                });
            }
        }
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PackError;

    /// A row of a file as `[[form]]` text gives it, with `extra` lines.
    fn file_row(id: i64, fighter: &str, attack: u8, unit: u8, open: &str, extra: &str) -> Compiled {
        let text = format!(
            "[[form]]\nid = {id}\nfighter = {fighter}\nattack = {attack}\nunit = {unit}\nbp_percent = 250\nki_cost = 20\nopen = {open}\n{extra}"
        );
        tables::compile(&text).unwrap().remove(0)
    }

    fn given(rows: &[Compiled]) -> Vec<Given> {
        rows.iter()
            .map(|row| Given { pack: "p".into(), file: "forms.toml".into(), row: row.clone() })
            .collect()
    }

    /// A session of these items.
    fn items(entries: &[(Family, u16, Vec<u8>)]) -> impl Fn(Family, u16) -> Option<Vec<u8>> + '_ {
        move |family, id| {
            entries
                .iter()
                .find(|(f, i, _)| *f == family && *i == id)
                .map(|(_, _, bytes)| bytes.clone())
        }
    }

    fn list(commands: &[[u8; 3]]) -> Vec<u8> {
        tables::command_list_bytes(commands)
    }

    /// A session with Vegeta's list (unit 80: the blow and the card 75), Trunks as cast slot 9 (unit 105, the blow and a
    /// move), units 132 and 133, attacks 110 and 111, the Super Saiyan card 75 for both Saiyans, and message 3300.
    fn session_items() -> Vec<(Family, u16, Vec<u8>)> {
        let ssj = vec![SAIYAN_CHARACTERS, 75, 150, 0, 12, 0xFE, 0xFF, 0xFE, 0xFF];
        vec![
            (Family::CommandList, 80, list(&[[0, 16, 4], [75, 16, 14]])),
            (Family::CommandList, 105, list(&[[0, 16, 4], [76, 16, 20]])),
            (Family::Cast, 9, vec![105, 6]),
            (Family::Unit, 105, vec![0; 15]),
            (Family::Unit, 132, vec![0; 15]),
            (Family::Unit, 133, vec![0; 15]),
            (Family::Attack, 75, vec![0; 3]),
            (Family::Attack, 110, vec![0; 3]),
            (Family::Attack, 111, vec![0; 3]),
            (Family::Feature, SUPER_SAIYAN_CARD, ssj),
            (Family::Message, 3300, vec![2, 0xD0, 0x10, 0x02, 0xFF, 0xFF]),
            (Family::String2, 0x210, vec![0x7E, 0x20, 0x21, 0xFF, 0x01, 0x22, 0x7F, 0xFF, 0xFF]),
        ]
    }

    fn vegeta(open: &str) -> Compiled {
        file_row(1, "\"vegeta\"", 110, 132, open, "line = 3300\n")
    }

    fn trunks() -> Compiled {
        file_row(2, "9", 111, 133, "221", "accuracy = 15\nacts_last = true\n")
    }

    fn problem(result: Result<Vec<Compiled>, PackError>) -> String {
        match result {
            Err(PackError::Form { problem, .. }) => problem,
            other => panic!("not refused: {other:?}"),
        }
    }

    #[test]
    fn a_file_row_is_its_twelve_bytes_by_its_id() {
        let row = vegeta("220");
        assert_eq!((row.family, row.id), (Family::Form, 1));
        assert_eq!(row.bytes, [7, 110, 132, 250, 0, 20, 220, 0, 100, 0, 0xE4, 0x0C]);
        let row = trunks();
        assert_eq!(row.bytes, [9, 111, 133, 250, 0, 20, 221, 0, 15, ACTS_LAST, 0xFF, 0xFF]);
        let always = file_row(3, "\"goku\"", 112, 59, "\"always\"", "");
        assert_eq!(always.bytes[..9], [0, 112, 59, 250, 0, 20, 0xFE, 0xFF, 100]);
        assert_eq!(row.bytes.len(), FILE_ROW_LEN);
    }

    #[test]
    fn a_rows_fields_have_their_ranges() {
        let base = "[[form]]\nid = 1\nfighter = \"vegeta\"\nattack = 110\nunit = 132\nbp_percent = 250\nki_cost = 20\nopen = 220\n";
        let cases = [
            ("id = 1", "id = 64", "form id is 64, it must be 0 to 63"),
            ("fighter = \"vegeta\"", "fighter = 7", "form 1: fighter is 7, it must be 8 to 11"),
            ("fighter = \"vegeta\"", "fighter = 12", "form 1: fighter is 12, it must be 8 to 11"),
            ("attack = 110", "attack = 0", "form 1: attack is 0, it must be 1 to 254"),
            ("unit = 132", "unit = 255", "form 1: unit is 255, it must be 0 to 254"),
            (
                "bp_percent = 250",
                "bp_percent = 99",
                "form 1: bp_percent is 99, it must be 100 to 1000",
            ),
            (
                "bp_percent = 250",
                "bp_percent = 1001",
                "form 1: bp_percent is 1001, it must be 100 to 1000",
            ),
            ("ki_cost = 20", "ki_cost = 256", "form 1: ki_cost is 256, it must be 0 to 255"),
            ("open = 220", "open = 2048", "form 1: open is 2048, it must be 0 to 2047"),
            (
                "open = 220",
                "open = 220\naccuracy = 101",
                "form 1: accuracy is 101, it must be 0 to 100",
            ),
            (
                "open = 220",
                "open = 220\nline = 16384",
                "form 1: line is 16384, it must be 0 to 16383",
            ),
        ];
        for (from, to, refusal) in cases {
            let error = tables::compile(&base.replace(from, to)).unwrap_err();
            assert_eq!(error.to_string(), refusal);
        }
        let named = tables::compile(&base.replace("\"vegeta\"", "\"gohan\"")).unwrap_err();
        assert!(named.to_string().contains("`gohan` is not"), "{named}");
        let open = tables::compile(&base.replace("open = 220", "open = \"never\"")).unwrap_err();
        assert!(open.to_string().contains("\"always\" or an extended flag"), "{open}");
        let twice = tables::compile(&format!("{base}{base}")).unwrap_err();
        assert_eq!(twice.to_string(), "form 1 is given twice");
        assert!(tables::compile(&base.replace("open = 220", "open = 0\naccuracy = 0")).is_ok());
    }

    #[test]
    fn the_table_holds_each_row_with_the_fighters_units_in_the_order_of_the_ids() {
        let entries = session_items();
        let out = session(&[], items(&entries), given(&[trunks(), vegeta("220")])).unwrap();
        let table = &out[0];
        assert_eq!((table.family, table.id), (Family::Form, 0));
        assert_eq!(table.bytes[0], 2, "two rows");
        let first = &table.bytes[1..=ROW_LEN];
        assert_eq!(first[..FILE_ROW_LEN], vegeta("220").bytes[..]);
        assert_eq!(first[FILE_ROW_LEN..], [80, 80, NO_UNIT, NO_UNIT], "Vegeta turns back into 80");
        let second = &table.bytes[1 + ROW_LEN..];
        assert_eq!(
            second[FILE_ROW_LEN..],
            [105, 105, NO_UNIT, NO_UNIT],
            "the cast's unit of slot 9"
        );
    }

    #[test]
    fn an_open_rows_card_replaces_the_super_saiyan_card_and_a_list_without_a_card_gets_it_at_its_end()
     {
        let entries = session_items();
        let out = session(&[], items(&entries), given(&[vegeta("220"), trunks()])).unwrap();
        let lists: BTreeMap<u16, Vec<u8>> = out
            .iter()
            .filter(|item| item.family == Family::FormList)
            .map(|item| (item.id, item.bytes.clone()))
            .collect();
        assert_eq!(
            lists[&list_slot(1, 80)],
            list(&[[0, 16, 4], [110, 16, 14]]),
            "row 0: Super Vegeta"
        );
        assert_eq!(
            lists[&list_slot(2, 105)],
            list(&[[0, 16, 4], [76, 16, 20], [111, CARD_ATTR, CARD_FACTOR]]),
            "row 1: the Ultra card after his moves"
        );
        assert_eq!(lists.len(), 2, "with no row open each list is its own: no other list");
        // A pack that put the card in the list itself: the list without it while the row is closed.
        let mut entries = session_items();
        entries[1].2 = list(&[[0, 16, 4], [111, 16, 30], [76, 16, 20]]);
        let out = session(&[], items(&entries), given(&[trunks()])).unwrap();
        let closed = out.iter().find(|item| item.id == 105).expect("the closed list");
        assert_eq!(closed.bytes, list(&[[0, 16, 4], [76, 16, 20]]));
        assert!(
            out.iter().all(|item| item.id != list_slot(1, 105)),
            "open, it is the list as it is"
        );
    }

    #[test]
    fn the_session_refuses_what_it_does_not_have_and_two_cards_open_at_once() {
        let entries = session_items();
        let have = items(&entries);
        let trunks_elsewhere = file_row(2, "10", 111, 133, "221", "");
        assert!(
            problem(session(&[], &have, given(&[trunks_elsewhere])))
                .contains("cast slot 10, which is not a slot of the chapter's cast")
        );
        let no_unit = file_row(1, "\"vegeta\"", 110, 140, "220", "");
        assert!(problem(session(&[], &have, given(&[no_unit]))).contains("unit 140 is not"));
        let no_attack = file_row(1, "\"vegeta\"", 120, 132, "220", "");
        assert!(problem(session(&[], &have, given(&[no_attack]))).contains("attack 120 is not"));
        let own = file_row(1, "\"vegeta\"", 110, 80, "220", "");
        assert!(problem(session(&[], &have, given(&[own]))).contains("the fighter's own"));
        let ssj = file_row(1, "\"vegeta\"", 75, 132, "220", "");
        assert!(
            problem(session(&[], &have, given(&[ssj]))).contains("`super_saiyan_card` already")
        );
        let together = [vegeta("220"), file_row(2, "\"vegeta\"", 111, 133, "220", "")];
        assert!(
            problem(session(&[], &have, given(&together)))
                .contains("both would be his card at once")
        );
        let always = [vegeta("\"always\""), file_row(2, "\"vegeta\"", 111, 133, "\"always\"", "")];
        assert!(
            problem(session(&[], &have, given(&always))).contains("both would be his card at once")
        );
        let same_unit = [vegeta("220"), file_row(2, "\"vegeta\"", 111, 132, "221", "")];
        assert!(problem(session(&[], &have, given(&same_unit))).contains("same unit"));
        let no_line = file_row(1, "\"vegeta\"", 110, 132, "220", "line = 3301\n");
        assert!(
            problem(session(&[], &have, given(&[no_line]))).contains("line 3301 is not a message")
        );
        // Two rows of one fighter with other flags are allowed, and so are two fighters' rows of one flag.
        let two = [vegeta("220"), file_row(2, "\"vegeta\"", 111, 133, "221", ""), trunks()];
        assert!(session(&[], &have, given(&two[..2])).is_ok());
        let one_flag = [vegeta("221"), trunks()];
        assert!(session(&[], &have, given(&one_flag)).is_ok());
        assert!(session(&[], &have, Vec::new()).unwrap().is_empty(), "no row, no item");
    }

    /// The session of [`session_items`] with a Super Saiyan Trunks: unit 145, with a list of its own.
    fn over_items() -> Vec<(Family, u16, Vec<u8>)> {
        let mut entries = session_items();
        entries.push((Family::Unit, 145, vec![0; 15]));
        entries.push((Family::CommandList, 145, list(&[[0, 16, 6], [77, 14, 34]])));
        entries
    }

    /// Trunks' Super Saiyan, his card from his own unit, always.
    fn ssj_trunks() -> Compiled {
        file_row(2, "9", 75, 145, "\"always\"", "")
    }

    /// Ultra Trunks over the Super Saiyan, from flag 221.
    fn ultra_over() -> Compiled {
        file_row(1, "9", 111, 133, "221", "acts_last = true\nover = 2\n")
    }

    #[test]
    fn a_form_over_a_form_names_the_row_it_is_over_in_its_flags() {
        let row = ultra_over();
        assert_eq!(row.bytes[ROW_FLAGS as usize], ACTS_LAST | OVER | 2 << OVER_SHIFT);
        assert_eq!(row.bytes.len(), FILE_ROW_LEN);
        let base = "[[form]]\nid = 1\nfighter = 9\nattack = 111\nunit = 133\nbp_percent = 400\nki_cost = 25\nopen = 221\n";
        let error = tables::compile(&format!("{base}over = 64\n")).unwrap_err();
        assert_eq!(error.to_string(), "form 1: over is 64, it must be 0 to 63");
        let error = tables::compile(&format!("{base}over = 1\n")).unwrap_err();
        assert_eq!(error.to_string(), "form 1: it is over itself");
        let top = tables::compile(&format!("{base}over = 63\n")).unwrap().remove(0);
        assert_eq!(top.bytes[ROW_FLAGS as usize], OVER | 63 << OVER_SHIFT);
    }

    #[test]
    fn a_form_over_a_form_is_taken_from_that_forms_unit_and_turns_back_into_the_fighters_own() {
        let entries = over_items();
        let out = session(&[], items(&entries), given(&[ssj_trunks(), ultra_over()])).unwrap();
        let table = &out[0].bytes;
        assert_eq!(table[0], 2);
        let ultra = &table[1..=ROW_LEN];
        assert_eq!(ultra[..FILE_ROW_LEN], ultra_over().bytes[..]);
        assert_eq!(ultra[FILE_ROW_LEN..], [105, 145, NO_UNIT, NO_UNIT], "from 145, back into 105");
        let ssj = &table[1 + ROW_LEN..];
        assert_eq!(ssj[FILE_ROW_LEN..], [105, 105, NO_UNIT, NO_UNIT]);
        let lists: BTreeMap<u16, Vec<u8>> = out
            .iter()
            .filter(|item| item.family == Family::FormList)
            .map(|item| (item.id, item.bytes.clone()))
            .collect();
        // The Super Saiyan's card (row index 1) in his own list; the Ultra card (row index 0) in the Super Saiyan's.
        assert_eq!(
            lists[&list_slot(2, 105)],
            list(&[[0, 16, 4], [76, 16, 20], [75, CARD_ATTR, CARD_FACTOR]])
        );
        assert_eq!(
            lists[&list_slot(1, 145)],
            list(&[[0, 16, 6], [77, 14, 34], [111, CARD_ATTR, CARD_FACTOR]])
        );
        assert_eq!(lists.len(), 2, "no other list differs from the unit's own");
        // Two rows of one fighter on two levels may open together: one is a card of his own units, the other of the form's.
        let both_always = file_row(1, "9", 111, 133, "\"always\"", "over = 2\n");
        assert!(session(&[], items(&entries), given(&[ssj_trunks(), both_always])).is_ok());
    }

    #[test]
    fn a_form_over_a_form_needs_a_form_of_the_same_fighter_that_is_not_over_one_itself() {
        let entries = over_items();
        let have = items(&entries);
        let lone = file_row(1, "9", 111, 133, "221", "over = 5\n");
        assert!(
            problem(session(&[], &have, given(&[ssj_trunks(), lone])))
                .contains("over form 5, which the session does not have")
        );
        let over_vegeta = file_row(1, "9", 111, 133, "221", "over = 3\n");
        let vegeta = file_row(3, "\"vegeta\"", 110, 132, "220", "");
        assert!(
            problem(session(&[], &have, given(&[over_vegeta, vegeta])))
                .contains("a form of another fighter")
        );
        let higher = file_row(3, "9", 112, 132, "222", "over = 1\n");
        assert!(
            problem(session(&[], &have, given(&[ssj_trunks(), ultra_over(), higher])))
                .contains("a form over a form itself")
        );
        let same = file_row(1, "9", 111, 145, "221", "over = 2\n");
        assert!(
            problem(session(&[], &have, given(&[ssj_trunks(), same])))
                .contains("unit 145 is the unit of the form it is over")
        );
        let own = file_row(1, "9", 111, 105, "221", "over = 2\n");
        assert!(problem(session(&[], &have, given(&[ssj_trunks(), own]))).contains("own"));
        let twin = file_row(1, "9", 111, 145, "221", "");
        let twin_over = file_row(3, "9", 112, 145, "222", "over = 2\n");
        let message = problem(session(&[], &have, given(&[ssj_trunks(), twin, twin_over])));
        assert!(message.contains("same unit") || message.contains("form it is over"), "{message}");
    }

    #[test]
    fn a_line_fits_the_battles_window() {
        assert!(fits_battle(&[0x7E, 0x20, 0xFF, 0x01, 0x21, 0x7F, 0xFF, 0xFF]).is_ok());
        let wide: Vec<u8> = std::iter::repeat_n(0x20, 18).chain([0xFF, 0xFF]).collect();
        assert!(fits_battle(&wide).unwrap_err().contains("18 cells"));
        let exact: Vec<u8> = std::iter::repeat_n(0x20, 17).chain([0xFF, 0xFF]).collect();
        assert!(fits_battle(&exact).is_ok());
        let four = [0x20, 0xFF, 0x20, 0xFF, 0x20, 0xFF, 0x20, 0xFF, 0xFF];
        assert!(fits_battle(&four).unwrap_err().contains("4 lines"));
        assert!(fits_battle(&[0xF4, 3, 0x20, 0xFF, 0xFF]).unwrap_err().contains("portrait"));
        assert!(fits_battle(&[0x20, 0xFE, 0xFF, 0x20, 0xFF, 0xFF]).unwrap_err().contains("page"));
        let named = [0x20, 0x20, 0xFB, 0x20, 0xFF, 0xFF];
        assert!(fits_battle(&named).unwrap_err().contains("is 18 cells"), "a name counts 15");
    }
}
