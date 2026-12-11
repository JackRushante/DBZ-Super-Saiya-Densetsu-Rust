//! Which level rules a party member follows, when they are not the original's (`docs/mods/chapters.md`, "From level 48 on";
//! `docs/mods/free-progression.md`, "The level cap"). The hooks of [`super::levels`] ask here:
//!
//! - the game's rows and their extension, for a character with a table of the game's while the level cap is on;
//! - a pack's rows, and past their 100th the law of the extension anchored there, for a slot whose cap is past 100
//!   ([`Family::LevelCapWide`]) and for a cast slot on a chapter's one EXP curve.
//!
//! Anyone else is the original's.

use super::cast::is_cast;
use super::levels::{GAME_CAPS, Row, row_at, table_row};
use super::progression::{chapter_levels_in, level_cap};
use super::redirect::overlay;
use ssd_menus::levels::{Anchor, CHAPTER_LEVEL, ChapterLevels, curve_exp};
use ssd_mod::Family;
use ssd_mod::chapter::MAX_LEVEL;
use ssd_oracle::Ctx;

/// The characters with a level table of the game's: Goku to Vegeta.
const WITH_TABLE: u8 = 8;
/// The one character past them that the original's level-up check serves.
const OTHER_LEVELLING: u8 = 11;
/// The level a chapter's curve begins to bind the Porunga card and wish from: the next one is level 48.
const BEFORE_CURVE: u16 = CHAPTER_LEVEL - 1;

/// The rows a member levels on, and its cap.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Sheet {
    /// The game's rows and the extension.
    Game { cap: u16 },
    /// A pack's rows, at the bus address `rows`.
    Pack { rows: u32, cap: u16 },
}

impl Sheet {
    pub(super) fn cap(self) -> u16 {
        match self {
            Self::Game { cap } | Self::Pack { cap, .. } => cap,
        }
    }

    /// The row of `level` for character `id`.
    pub(super) fn row(self, ctx: &Ctx<'_>, id: u8, level: u16) -> Row {
        match self {
            Self::Game { .. } => row_at(ctx, id, level),
            Self::Pack { rows, .. } => pack_row(ctx, rows, level),
        }
    }
}

/// The rules of the session's chapter from level 48 on, if it has them.
pub(super) fn chapter_levels(ctx: &Ctx<'_>) -> Option<ChapterLevels> {
    chapter_levels_in(|address| ctx.peek8(address))
}

/// The row of `level` of the pack's table at `rows`: its own up to the 100th, the law anchored there past it, and from 48
/// the EXP of the chapter's curve when there is one.
fn pack_row(ctx: &Ctx<'_>, rows: u32, level: u16) -> Row {
    let last = u16::from(MAX_LEVEL);
    let mut row = if level <= last {
        table_row(ctx, rows, level)
    } else {
        let anchor = Anchor::of_rows((1..=last).map(|level| {
            let row = table_row(ctx, rows, level);
            (row.bp_gain, row.exp_start, row.max_hp, u64::from(row.ki_gain), row.byte_0e)
        }));
        match anchor {
            Some(anchor) => {
                let point = anchor.at(level);
                Row {
                    bp_gain: anchor.bp_gain(level),
                    exp_start: point.exp,
                    max_hp: point.max_hp,
                    ki_gain: anchor.ki_gain(level) as u32,
                    byte_0e: point.byte_0e,
                }
            }
            None => table_row(ctx, rows, last),
        }
    };
    if let Some(rules) = chapter_levels(ctx)
        && level >= CHAPTER_LEVEL
    {
        row.exp_start = curve_exp(rules.exp_at_48, level);
    }
    row
}

/// Whether the hooks level the slot of `id` on the pack's rows it has: a slot the level-up check serves, with a cap past 100
/// (`wide`), or one the pack alone describes (a cast, or the character past the game's tables) on a chapter's curve.
fn takes_pack_rows(id: u8, cast: bool, wide: bool, curve: bool) -> bool {
    let served = cast || id < WITH_TABLE || id == OTHER_LEVELLING;
    served && (wide || (curve && (cast || id == OTHER_LEVELLING)))
}

/// The cap of the pack's rows of `id`: the one past 100, else the byte.
fn pack_cap(ctx: &Ctx<'_>, id: u8) -> Option<u16> {
    let id = u16::from(id);
    match overlay(ctx, Family::LevelCapWide, id) {
        Some(at) => Some(ctx.peek16(at)),
        None => overlay(ctx, Family::LevelCap, id).map(|at| u16::from(ctx.peek8(at))),
    }
}

/// The sheet the level-up of character `id` follows; `None` for the original's.
pub(super) fn sheet(ctx: &Ctx<'_>, id: u8) -> Option<Sheet> {
    let cast = is_cast(ctx, id);
    if let Some(rows) = overlay(ctx, Family::LevelRows, u16::from(id)) {
        let wide = overlay(ctx, Family::LevelCapWide, u16::from(id)).is_some();
        if takes_pack_rows(id, cast, wide, chapter_levels(ctx).is_some()) {
            return pack_cap(ctx, id).map(|cap| Sheet::Pack { rows, cap });
        }
    }
    if id < WITH_TABLE && !cast { level_cap(ctx).map(|cap| Sheet::Game { cap }) } else { None }
}

/// The rows a `join` or a ladder's training raises character `id` on, whoever levels it afterwards: a pack's, else the
/// game's and the level cap's. `None` for a character without rows (a unit's stats).
pub(super) fn raising_sheet(ctx: &Ctx<'_>, id: u8) -> Option<Sheet> {
    match overlay(ctx, Family::LevelRows, u16::from(id)) {
        Some(rows) => pack_cap(ctx, id).map(|cap| Sheet::Pack { rows, cap }),
        None if id < WITH_TABLE => {
            let own = || u16::from(ctx.peek8(GAME_CAPS + u32::from(id)));
            Some(Sheet::Game { cap: level_cap(ctx).unwrap_or_else(own) })
        }
        None => None,
    }
}

/// The level from which the hooks give the Porunga card's level in place of the original, whose own cap for the target is
/// `own` (47 or 48): on a chapter's curve level 48 is already theirs.
pub(super) fn card_threshold(own: u16, curve: bool) -> u16 {
    if curve { own.min(BEFORE_CURVE) } else { own }
}

/// The level from which Porunga's level wish on character `id` is the hooks': the game's cap of the character (a pack's
/// rows: the byte of their cap), or 47 on a chapter's curve.
pub(super) fn wish_threshold(ctx: &Ctx<'_>, id: u8, sheet: Sheet) -> u16 {
    let own = match sheet {
        Sheet::Game { .. } => u16::from(ctx.peek8(GAME_CAPS + u32::from(id))),
        Sheet::Pack { .. } => overlay(ctx, Family::LevelCap, u16::from(id))
            .map_or(BEFORE_CURVE, |at| u16::from(ctx.peek8(at))),
    };
    card_threshold(own, chapter_levels(ctx).is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_packs_rows_serve_a_slot_with_a_cap_past_100_or_a_cast_on_the_chapters_curve() {
        // (character, cast, cap past 100, the chapter's curve)
        assert!(takes_pack_rows(9, true, true, false), "a cast's cap past 100");
        assert!(takes_pack_rows(9, true, false, true), "a cast on the one curve");
        assert!(takes_pack_rows(1, false, true, false), "a [[character]]'s cap past 100");
        assert!(takes_pack_rows(11, false, false, true), "the other slot the level-up serves");
        assert!(!takes_pack_rows(9, true, false, false), "a cast up to 100 stays the original's");
        assert!(!takes_pack_rows(1, false, false, true), "a game character has the level cap");
        assert!(!takes_pack_rows(9, false, true, true), "a slot the level-up leaves out");
    }

    #[test]
    fn the_porunga_card_gives_way_below_the_game_cap_only_for_the_chapters_curve() {
        assert_eq!(card_threshold(47, false), 47);
        assert_eq!(card_threshold(48, false), 48);
        assert_eq!(card_threshold(48, true), 47, "level 48 begins on the curve");
        assert_eq!(card_threshold(47, true), 47);
    }
}
