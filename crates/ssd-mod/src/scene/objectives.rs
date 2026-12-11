//! The objectives of a battle (`battle.hold`, `battle.until`, and `battle.drain`, which is a status more than an
//! objective and goes where `hold` goes): an objective is for the battle that follows it, so
//! the assembler takes it only right before one it can end. `hold` ends a fight as lost, which only a battle with a
//! lost label goes on from; `until` ends it as won, which every story fight has a label for. A guest (`battle.guest`) is
//! for the next battle of chosen fighters, and goes right before it in the same way.

use super::SceneError;
use super::ast::{Item, Operand, Source};
use super::ops::{LAST_CHARACTER, Op};

const HOLD: &str = "battle.hold";
const UNTIL: &str = "battle.until";
/// `battle.until` with an enemy (the parser gives it this keyword), and the heart virus.
const UNTIL_ENEMY: &str = "battle.until.enemy";
const DRAIN: &str = "battle.drain";
const GUEST: &str = "battle.guest";
/// An interlude of the battle (`interludes`), which goes where `hold` goes and before a `trial` too.
const INTERLUDE: &str = "battle.interlude";
const OBJECTIVES: [&str; 6] = [HOLD, UNTIL, UNTIL_ENEMY, DRAIN, GUEST, INTERLUDE];

/// The highest unit a guest takes: a fighter's portrait keeps 7 bits of the unit id.
const LAST_GUEST_UNIT: u32 = 127;

/// The most enemies a battle has (slots `0` to `4`).
const LAST_ENEMY: u32 = 4;

/// The battles that take each objective.
const AFTER_HOLD: [&str; 2] = ["battle.lose", "battle.with.lose"];
const AFTER_INTERLUDE: [&str; 3] = ["battle.lose", "battle.with.lose", "trial"];
const AFTER_UNTIL: [&str; 4] = ["battle.lose", "battle.with.lose", "battle", "battle.with"];
const AFTER_GUEST: [&str; 2] = ["battle.with", "battle.with.lose"];

/// Checks that every objective is followed, with nothing but other objectives between, by a battle that takes it.
pub fn check_places(source: &Source) -> Result<(), SceneError> {
    for (at, item) in source.items.iter().enumerate() {
        let Item::Command { op, line, column, .. } = item else { continue };
        let battles: &[&str] = match op.keyword {
            HOLD | DRAIN => &AFTER_HOLD,
            INTERLUDE => &AFTER_INTERLUDE,
            UNTIL | UNTIL_ENEMY => &AFTER_UNTIL,
            GUEST => &AFTER_GUEST,
            _ => continue,
        };
        let next = source.items[at + 1..].iter().find(
            |item| !matches!(item, Item::Command { op, .. } if OBJECTIVES.contains(&op.keyword)),
        );
        let takes = matches!(next, Some(Item::Command { op, .. }) if battles.contains(&op.keyword));
        if !takes {
            return Err(SceneError::at(
                *line,
                *column,
                format!(
                    "`{}` goes right before the battle it is for: `{}`",
                    op.keyword,
                    battles.join("`, `")
                ),
            ));
        }
    }
    Ok(())
}

/// Checks the number of an objective, the operand `index` of it: `hold` 1 to 255 rounds, `until` 1 to 99 percent, its
/// enemy slot 0 to 4, for `drain` a character and 1 to 100 percent, and for `guest` a unit 0 to 127.
pub fn check_number(
    op: &Op,
    index: usize,
    value: u32,
    operand: &Operand,
    line: usize,
) -> Result<(), SceneError> {
    let (first, last, what) = match (op.keyword, index) {
        (HOLD, _) => (1, 255, "rounds"),
        (UNTIL | UNTIL_ENEMY, 0) => (1, 99, "percent"),
        (UNTIL_ENEMY, _) => (0, LAST_ENEMY, "as the enemy slot"),
        (DRAIN, 0) => (0, LAST_CHARACTER, "as the character"),
        (DRAIN, _) => (1, 100, "percent"),
        (GUEST, _) => (0, LAST_GUEST_UNIT, "as the unit"),
        _ => return Ok(()),
    };
    if (first..=last).contains(&value) {
        return Ok(());
    }
    let (Operand::Number { column, .. }
    | Operand::Name { column, .. }
    | Operand::List { column, .. }) = operand;
    let keyword = if op.keyword == UNTIL_ENEMY { UNTIL } else { op.keyword };
    Err(SceneError::at(line, *column, format!("`{keyword}` takes {first} to {last} {what}")))
}
