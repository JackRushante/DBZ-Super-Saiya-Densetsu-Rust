//! Wide numbers on the battle screens (`docs/mods/state.md`, "Wide numbers on the battle screens"): the game draws the low 24
//! bits of a BP and a record's level byte, which saturates at 99. These hooks draw the wide BP and the wide level of the mod
//! state in their place, on the battle's screens: the HUD of an attack (`1D:8453`, `1D:84E8`), the command window's level and
//! BP, the BP of the enemy list, and the number of the level-up message.
//!
//! All are `Patch` hooks. They write nothing for a number the original draws or holds by itself, so every such screen is the
//! original's, tile for tile. A number longer than its field keeps its last digits on the original's line and puts the leading
//! ones on the line above ([`lay_out`]).

use super::levels::{effective_level, wide_bp};
use super::progression::level_cap;
use super::state::{
    BLOCK, MARKER, MARKER_AT, enemy_record, party_record, record_high, side_record,
};
use ssd_menus::levels::RECORD_LEVEL_MAX;
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind, RoutineFn};

/// `1D:848F`, `1D:852C`: after the HUD's digit routine has drawn the BP of side A and of side B.
pub(super) const HUD_KEYS: [u32; 2] = [0x1D_848F, 0x1D_852C];
/// `01:C03F`, `01:C064`: where the window printer of a party member's BP and of an enemy's has read the record's 24 bits (`A`
/// the top byte, `Y` the record's offset), before the conversion to digits.
pub(super) const PARTY_BP_KEY: u32 = 0x01_C03F;
pub(super) const ENEMY_BP_KEY: u32 = 0x01_C064;
/// `01:C051`: the printer's `RTL`.
const BP_DONE: u32 = 0x01_C051;
/// `01:BFA8`: the `RTL` of the printer of a party member's level, two digits of the record's byte.
pub(super) const LEVEL_KEY: u32 = 0x01_BFA8;
/// `05:8FA0`, `05:8E5E`: the `JSL $1C8044` that turns the number in `$00` into the digits of the level-up message, after a
/// fight's award and after a won gravity trial.
pub(super) const MESSAGE_KEY: u32 = 0x05_8FA0;
pub(super) const TRIAL_MESSAGE_KEY: u32 = 0x05_8E5E;

/// The command window's offsets in the tile map: the level and the BP of the chosen member.
const COMMAND_LEVEL: u16 = 0x0196;
const COMMAND_BP: u16 = 0x0228;
/// The columns of the BP of the enemy list (one line an enemy).
const LIST_BP_COLUMN: u16 = 21;

/// The tile map in work RAM, 64 bytes a line and 2 a cell, and the byte offset of the line above.
const TILEMAP: u32 = 0x7E_3000;
const LINE: u16 = 0x40;
/// The tile word of the digit 0 in the HUD and in a window (the digits follow), and the HUD's blank cell.
const HUD_DIGIT: u16 = 0x0480;
const WINDOW_DIGIT: u16 = 0x2480;
const HUD_BLANK: u16 = 0x0001;
const WINDOW_BLANK: u16 = 0x2801;
/// `$20`: the printer's place in the tile map; `$22`: the offset of its record; `$1F`: the digits it printed.
const PRINT_AT: u16 = 0x20;
const PRINT_RECORD: u16 = 0x22;
const PRINTED: u16 = 0x1F;
/// `$14F9`: the offset of the record the award loop takes next, one record past the one that gained a level.
const AWARD_NEXT: u32 = 0x7E_14F9;

/// The largest BP that the original's fields hold, seven digits.
const FIELD_MAX: u64 = 9_999_999;
/// The largest BP the HUD's two lines hold, twelve digits.
const HUD_MAX: u64 = 999_999_999_999;

/// A place for a number: the tile map offset of the first cell of its line, the cells the line holds, and the cell (counted
/// from the first) that the leading digits on the line above end before.
#[derive(Clone, Copy, Debug)]
struct Field {
    at: u16,
    cells: usize,
    top_end: usize,
}

/// The HUD's two BPs: seven cells (the card in the middle and the face on the right are drawn after the numbers, over
/// the eighth). Above, the leading digits end at the same cell, and five of them clear the "BP" label.
const HUD_FIELDS: [Field; 2] =
    [Field { at: 0x018C, cells: 7, top_end: 7 }, Field { at: 0x01A6, cells: 7, top_end: 7 }];

/// The command window's field for `bp`: the original's cell for up to nine digits, one cell earlier (the space after the
/// label) for more. It ends at the window's last inner column.
fn command_field(bp: u64) -> Field {
    if bp <= 999_999_999 {
        Field { at: COMMAND_BP, cells: 9, top_end: 9 }
    } else {
        Field { at: COMMAND_BP - 2, cells: 10, top_end: 10 }
    }
}

/// The field of a line of the enemy list that the original prints at `at`.
fn list_field(at: u16) -> Field {
    Field { at, cells: 8, top_end: 8 }
}

/// The cells of `value` in `field`, each a tile map offset and a digit: the last `cells` digits from the field's first cell,
/// and the rest on the line above, ending before its `top_end` cell.
fn lay_out(value: u64, field: Field) -> Vec<(u16, u8)> {
    let digits: Vec<u8> = value.to_string().bytes().map(|d| d - b'0').collect();
    let (top, line) = digits.split_at(digits.len().saturating_sub(field.cells));
    let top_at = field.at - LINE + 2 * (field.top_end - top.len()) as u16;
    let cells = |from: u16, digits: &[u8]| -> Vec<(u16, u8)> {
        (0..).zip(digits).map(|(k, &d)| (from + 2 * k, d)).collect()
    };
    let mut placed = cells(top_at, top);
    placed.extend(cells(field.at, line));
    placed
}

/// Whether a BP is the hooks': one past the seven digits of the original's fields, that the mod state holds (past 24
/// bits) or that the pack's level cap has let grow. Without either it is left as the original draws it.
fn outgrown(bp: u64, capped: bool) -> bool {
    bp > 0xFF_FFFF || (bp > FIELD_MAX && capped)
}

/// The number the HUD shows for `bp`: itself up to twelve digits. No battle builds a longer one.
fn hud_number(bp: u64) -> u64 {
    bp.min(HUD_MAX)
}

/// Writes `value` into `field` with the digit tiles that start at `zero`.
fn draw(ctx: &mut Ctx<'_>, value: u64, field: Field, zero: u16) {
    for (at, digit) in lay_out(value, field) {
        ctx.write16(TILEMAP + u32::from(at), zero + u16::from(digit));
    }
}

/// The 40-bit BP of the enemy or side record at `record`: its 24 bits and the block's high part, while the block is live.
fn record_bp(ctx: &Ctx<'_>, record: u32) -> u64 {
    let low = u64::from(ctx.peek16(record + 7)) | u64::from(ctx.peek8(record + 9)) << 16;
    let live = (0..4).all(|k| ctx.peek8(MARKER_AT + k) == MARKER[k as usize]);
    match record_high(record) {
        Some(offset) if live => low | u64::from(ctx.peek16(BLOCK + offset as u32)) << 24,
        _ => low,
    }
}

/// [`HUD_KEYS`]: the BP of a side past 24 bits, over the digits of its low 24 bits. For one within them, the leading digits a
/// longer BP left on the line above are blanked (the original never puts a digit there).
fn hud_wrapper<const SIDE: usize>(ctx: &mut Ctx<'_>) {
    let field = HUD_FIELDS[SIDE];
    // The five cells above the number that a twelve-digit BP reaches.
    for cell in field.top_end - 5..field.top_end {
        let at = TILEMAP + u32::from(field.at - LINE) + 2 * cell as u32;
        if (HUD_DIGIT..HUD_DIGIT + 10).contains(&ctx.peek16(at)) {
            ctx.write16(at, HUD_BLANK);
        }
    }
    let bp = record_bp(ctx, side_record(SIDE == 1));
    if outgrown(bp, level_cap(ctx).is_some()) {
        // The line's seven cells are written whole: such a BP has at least eight digits.
        draw(ctx, hud_number(bp), field, HUD_DIGIT);
    }
    ctx.resume_at(HUD_KEYS[SIDE]);
}

/// Prints `bp` for the window printer when it is the hooks' and the printer is at the command window or the enemy list, and
/// leaves its place and count as the printer does. `false`: the original prints.
fn print_bp(ctx: &mut Ctx<'_>, bp: u64) -> bool {
    if !outgrown(bp, level_cap(ctx).is_some()) {
        return false;
    }
    let at = ctx.peek_dp16(PRINT_AT);
    let field = if at == COMMAND_BP {
        command_field(bp)
    } else if at % LINE == 2 * LIST_BP_COLUMN {
        list_field(at)
    } else {
        return false;
    };
    draw(ctx, bp, field, WINDOW_DIGIT);
    let printed = lay_out(bp, field).len();
    ctx.write_dp8(PRINTED, printed as u8);
    ctx.set_x(field.at + 2 * printed.min(field.cells) as u16);
    true
}

/// [`PARTY_BP_KEY`].
fn party_bp_wrapper(ctx: &mut Ctx<'_>) {
    let record = party_record(0) + u32::from(ctx.y());
    // The windows print party records only; anything else is left to the original.
    let done = record_high(record).is_some() && {
        let bp = wide_bp(ctx, record);
        print_bp(ctx, bp)
    };
    ctx.resume_at(if done { BP_DONE } else { PARTY_BP_KEY });
}

/// [`ENEMY_BP_KEY`].
fn enemy_bp_wrapper(ctx: &mut Ctx<'_>) {
    let record = enemy_record(0) + u32::from(ctx.y());
    let done = record_high(record).is_some() && {
        let bp = record_bp(ctx, record);
        print_bp(ctx, bp)
    };
    ctx.resume_at(if done { BP_DONE } else { ENEMY_BP_KEY });
}

/// The level of the party record at offset `offset` when it is a wide one (past the byte's 99), under the pack's level cap.
fn wide_level(ctx: &Ctx<'_>, offset: u16) -> Option<u16> {
    let record = party_record(0) + u32::from(offset);
    record_high(record)?;
    level_cap(ctx)?;
    Some(effective_level(ctx, record)).filter(|&level| level > u16::from(RECORD_LEVEL_MAX))
}

/// [`LEVEL_KEY`]: in the command window, a wide level takes the line under the level's, three digits from the same
/// column, and the two cells of the byte's digits are blanked. A third digit beside them would lie under the frame of the
/// card's picture, which is drawn after the number. The window is drawn whole for each member.
fn level_wrapper(ctx: &mut Ctx<'_>) {
    if ctx.peek_dp16(PRINT_AT) == COMMAND_LEVEL
        && let Some(level) = wide_level(ctx, ctx.peek_dp16(PRINT_RECORD))
    {
        for cell in 0..2 {
            ctx.write16(TILEMAP + u32::from(COMMAND_LEVEL + 2 * cell), WINDOW_BLANK);
        }
        let field = Field { at: COMMAND_LEVEL + 2 * LINE, cells: 3, top_end: 3 };
        draw(ctx, u64::from(level), field, WINDOW_DIGIT);
    }
    ctx.resume_at(LEVEL_KEY);
}

/// Puts the wide level of the party record at offset `offset` where the message's number is converted from (`$00`, 24 bits).
fn message_level(ctx: &mut Ctx<'_>, offset: Option<u16>) {
    if let Some(level) = offset.and_then(|offset| wide_level(ctx, offset)) {
        ctx.write_dp16(0, level);
        ctx.write_dp8(2, 0);
    }
}

/// [`MESSAGE_KEY`]: the record that gained the level is the one before the award loop's next.
fn message_wrapper(ctx: &mut Ctx<'_>) {
    let offset = ctx.peek16(AWARD_NEXT).checked_sub(0x20);
    message_level(ctx, offset);
    ctx.resume_at(MESSAGE_KEY);
}

/// [`TRIAL_MESSAGE_KEY`]: a gravity trial's levels are the first record's.
fn trial_message_wrapper(ctx: &mut Ctx<'_>) {
    message_level(ctx, Some(0));
    ctx.resume_at(TRIAL_MESSAGE_KEY);
}

fn patch(name: &str, key: u32, func: RoutineFn) -> HookEntry {
    HookEntry {
        name: name.to_owned(),
        key,
        mode: HookMode::Patch,
        action: HookAction::Routine { func, ret: ReturnKind::Rtl },
        // Every key is reached with an 8-bit accumulator and 16-bit indexes.
        entry_m8: Some(true),
        entry_x8: Some(false),
        flags_mask: 0,
        verify_sample: 1,
        cycles: Some(0),
        bound: None,
        budget_frames: None,
    }
}

/// The hooks of this module.
pub(super) fn hook_entries() -> Vec<HookEntry> {
    vec![
        patch("mod_wide_hud_a", HUD_KEYS[0], hud_wrapper::<0>),
        patch("mod_wide_hud_b", HUD_KEYS[1], hud_wrapper::<1>),
        patch("mod_wide_party_bp", PARTY_BP_KEY, party_bp_wrapper),
        patch("mod_wide_enemy_bp", ENEMY_BP_KEY, enemy_bp_wrapper),
        patch("mod_wide_level", LEVEL_KEY, level_wrapper),
        patch("mod_wide_message", MESSAGE_KEY, message_wrapper),
        patch("mod_wide_trial_message", TRIAL_MESSAGE_KEY, trial_message_wrapper),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The digits of `cells` as `(row, column, digit)` of the tilemap (64 bytes a row, 2 a cell).
    fn placed(cells: &[(u16, u8)]) -> Vec<(u16, u16, u8)> {
        cells.iter().map(|&(at, digit)| (at / 64, at % 64 / 2, digit)).collect()
    }

    fn line(row: u16, from: u16, digits: &str) -> Vec<(u16, u16, u8)> {
        (from..).zip(digits.bytes()).map(|(column, d)| (row, column, d - b'0')).collect()
    }

    #[test]
    fn the_hud_keeps_seven_cells_and_puts_the_leading_digits_beside_its_label() {
        // The card in the middle and the face on the right are drawn after the numbers: the eighth cell is theirs.
        let mut expected = line(5, 12, "2");
        expected.extend(line(6, 6, "0000000"));
        assert_eq!(placed(&lay_out(20_000_000, HUD_FIELDS[0])), expected);
        let mut expected = line(5, 23, "187");
        expected.extend(line(6, 19, "2038440"));
        assert_eq!(placed(&lay_out(1_872_038_440, HUD_FIELDS[1])), expected);
        // Twelve digits fill both lines, past the two cells of the label.
        let mut expected = line(5, 8, "68012");
        expected.extend(line(6, 6, "3456789"));
        assert_eq!(placed(&lay_out(hud_number(680_123_456_789), HUD_FIELDS[0])), expected);
        // A BP of thirteen digits, past anything a battle builds, reads as the largest of twelve.
        assert_eq!(hud_number((1 << 40) - 1), 999_999_999_999);
    }

    #[test]
    fn the_command_window_starts_one_cell_earlier_for_ten_digits() {
        // Up to nine digits from the original's own cell (row 8, column 20).
        assert_eq!(
            placed(&lay_out(20_000_000, command_field(20_000_000))),
            line(8, 20, "20000000")
        );
        assert_eq!(
            placed(&lay_out(999_999_999, command_field(999_999_999))),
            line(8, 20, "999999999")
        );
        assert_eq!(
            placed(&lay_out(1_872_038_440, command_field(1_872_038_440))),
            line(8, 19, "1872038440")
        );
        // Past ten, the leading digits go on the blank line above, ending at the same right edge (column 28).
        let mut expected = line(7, 26, "109");
        expected.extend(line(8, 19, "9511627775"));
        let largest = (1 << 40) - 1;
        assert_eq!(placed(&lay_out(largest, command_field(largest))), expected);
    }

    #[test]
    fn the_enemy_list_keeps_eight_cells_and_wraps_above() {
        // The list's BP of the first enemy is at row 8, column 21.
        let field = list_field(8 * 64 + 21 * 2);
        assert_eq!(placed(&lay_out(20_000_000, field)), line(8, 21, "20000000"));
        let mut expected = line(7, 26, "680");
        expected.extend(line(8, 21, "12345678"));
        assert_eq!(placed(&lay_out(68_012_345_678, field)), expected);
    }

    #[test]
    fn a_bp_is_drawn_by_the_hooks_only_past_the_seven_digits_of_the_originals_fields() {
        // A longer BP is the hooks' with a high part, or with the pack's level cap; without either it is the
        // original's, as it draws it.
        assert!(!outgrown(9_999_999, true));
        assert!(outgrown(10_000_000, true));
        assert!(!outgrown(10_000_000, false));
        assert!(outgrown(16_777_216, false), "past 24 bits only the state can hold it");
    }

    #[test]
    fn the_hooks_are_free_patches_at_keys_of_their_own() {
        let entries = hook_entries();
        let keys: Vec<u32> = entries.iter().map(|entry| entry.key).collect();
        assert_eq!(
            keys,
            [0x1D_848F, 0x1D_852C, 0x01_C03F, 0x01_C064, 0x01_BFA8, 0x05_8FA0, 0x05_8E5E]
        );
        let cheats = crate::cheats::entry_points();
        let redirectors = crate::mods::entry_points();
        for entry in &entries {
            assert_eq!(entry.mode, HookMode::Patch, "{}", entry.name);
            assert_eq!(entry.cycles, Some(0), "{}", entry.name);
            assert!(!cheats.contains(&entry.key), "{} is a cheat's key", entry.name);
            let times = redirectors.iter().filter(|&&key| key == entry.key).count();
            assert_eq!(times, 1, "{} is registered once", entry.name);
        }
    }
}
