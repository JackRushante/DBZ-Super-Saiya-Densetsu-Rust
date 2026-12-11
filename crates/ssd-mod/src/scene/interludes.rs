//! The numbers of the interlude commands (`docs/mods/scenes.md`, "Interludes"): `battle.interlude <scene>, <trigger>,
//! <a>, <b>` declares a scene played inside the story battle that follows it, and `battle.hp`, `battle.ki` and `battle.end`
//! are the commands of such a scene that change the battle. What `<a>` and `<b>` are depends on the trigger, so they are
//! checked once the whole command is read. Where `battle.interlude` stands is checked with the objectives (`objectives`).

use super::SceneError;
use super::ast::{Item, Operand, Source};
use super::ops::{LAST_CHARACTER, Op, TRIGGERS};

const INTERLUDE: &str = "battle.interlude";
const HP: &str = "battle.hp";
const KI: &str = "battle.ki";

/// The first scene id of a pack: an interlude is a pack's scene.
pub const FIRST_SCENE: u8 = 82;
/// The most interludes one battle takes.
pub const MAX_INTERLUDES: usize = 6;
/// The last enemy slot of a battle.
const LAST_ENEMY: u8 = 4;

/// The values of a trigger, as [`TRIGGERS`] orders them.
pub const ENEMY: u8 = 0;
pub const ENEMIES: u8 = 1;
pub const FIGHTER: u8 = 2;
pub const ROUND: u8 = 3;
pub const MOVE: u8 = 4;
pub const MOVE_INSTEAD: u8 = 5;

/// The column of operand `index`, for an error.
fn column(operands: &[Operand], index: usize) -> usize {
    match operands.get(index) {
        Some(
            Operand::Number { column, .. }
            | Operand::Name { column, .. }
            | Operand::List { column, .. },
        ) => *column,
        None => 0,
    }
}

/// Checks the operands of an interlude command, `bytes` as assembled: the scene, the numbers of its trigger, a fighter of
/// the side named and the percent.
pub(crate) fn check_numbers(
    op: &Op,
    bytes: &[u8],
    operands: &[Operand],
    line: usize,
) -> Result<(), SceneError> {
    let fail =
        |index: usize, message: String| Err(SceneError::at(line, column(operands, index), message));
    let within = |value: u8, first: u8, last: u8| (first..=last).contains(&value);
    match (op.keyword, bytes) {
        (INTERLUDE, &[scene, trigger, a, b]) => {
            if scene < FIRST_SCENE {
                return fail(
                    0,
                    format!("`{INTERLUDE}` plays a scene of the pack, {FIRST_SCENE} to 255"),
                );
            }
            let word = TRIGGERS[usize::from(trigger)];
            let (a_range, a_what, b_range, b_what) = match trigger {
                ENEMY => ((1, 99), "percent", (0, LAST_ENEMY), "as the enemy slot"),
                ENEMIES => ((1, 99), "percent", (0, 0), "(nothing: write 0)"),
                FIGHTER => ((1, 99), "percent", (0, LAST_CHARACTER as u8), "as the character"),
                ROUND => ((1, 255), "as the round", (0, 0), "(nothing: write 0)"),
                _ => ((0, LAST_CHARACTER as u8), "as the character", (0, 255), "as the attack"),
            };
            if !within(a, a_range.0, a_range.1) {
                return fail(2, format!("`{word}` takes {} to {} {a_what}", a_range.0, a_range.1));
            }
            if !within(b, b_range.0, b_range.1) {
                return fail(3, format!("`{word}` takes {} to {} {b_what}", b_range.0, b_range.1));
            }
        }
        (HP | KI, &[side, who, percent]) => {
            let last = if side == 0 { LAST_ENEMY } else { LAST_CHARACTER as u8 };
            if who > last {
                let what = if side == 0 { "an enemy slot" } else { "a character" };
                return fail(1, format!("`{}` takes {what}, 0 to {last}", op.keyword));
            }
            // An HP of 0 would knock the fighter out outside the game's own road.
            let first = u8::from(op.keyword == HP);
            if !within(percent, first, 100) {
                return fail(2, format!("`{}` takes {first} to 100 percent", op.keyword));
            }
        }
        _ => {}
    }
    Ok(())
}

/// Checks that no battle has more than [`MAX_INTERLUDES`] interludes before it.
pub(crate) fn check_count(source: &Source) -> Result<(), SceneError> {
    let mut count = 0;
    for item in &source.items {
        let Item::Command { op, line, column, .. } = item else {
            count = 0;
            continue;
        };
        if op.keyword != INTERLUDE {
            if !op.keyword.starts_with("battle.") || op.keyword.contains("lose") {
                count = 0;
            }
            continue;
        }
        count += 1;
        if count > MAX_INTERLUDES {
            return Err(SceneError::at(
                *line,
                *column,
                format!("a battle takes at most {MAX_INTERLUDES} interludes"),
            ));
        }
    }
    Ok(())
}
