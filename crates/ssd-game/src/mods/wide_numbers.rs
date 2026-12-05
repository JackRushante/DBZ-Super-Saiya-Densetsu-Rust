//! Wide numbers in the original's screens (`docs/mods/state.md`, "Wide numbers on the battle screens"): the game's printers
//! draw the low 24 bits of a BP in seven cells whose first holds the millions, a level in two digits and HP and KI in four,
//! so a larger number comes out as letters or garbage. These hooks draw the whole number in their place: the HUD of an
//! attack, the command window, the lists, the messages, the EXP screen and the level-up message.
//!
//! All are `Patch` hooks. They write nothing for a number the original draws by itself, so every such screen is the
//! original's, tile for tile (with the pack's level cap a BP from 1,000 on is theirs, for its separators). A number longer
//! than its field keeps its last characters on the original's line and puts the leading ones on the line above ([`lay_out`]),
//! except in the battle's party list, where the BP stays on its member's line, shortened when it must ([`list_row_bp`]).

use super::levels::{effective_level, wide_bp};
use super::progression::level_cap;
use super::state::{
    BLOCK, CHARACTERS, LEVELS_MARK, LEVELS_MARKER_AT, MARKER, MARKER_AT, PARTY_SLOTS, enemy_record,
    exp_high_at, party_record, record_high, side_record,
};
use ssd_menus::levels::RECORD_LEVEL_MAX;
use ssd_menus::numbers::{bp_short_text, bp_text};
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
/// The routine is also entered past its load of the level (`01:BF98`), for other two-digit numbers: the return
/// addresses (bank and address less one) of those calls.
const NOT_LEVEL_CALLERS: [u32; 3] = [0x01_A86F, 0x01_B1EF, 0x01_B4FB];
/// `01:91C8`: the `RTL` of the block of one member on the original's Status screens (the grid and the member's own
/// page), with the record offset in `$22` and the start of the block's BP line in `$18`.
pub(super) const MEMBER_BLOCK_KEY: u32 = 0x01_91C8;
const BLOCK_AT: u16 = 0x18;
/// The cells of a value in the block; the cell after them is the one between two blocks of the grid.
const BLOCK_CELLS: u16 = 7;
/// `05:8FA0`, `05:8E5E`: the `JSL $1C8044` that turns the number in `$00` into the digits of the level-up message, after a
/// fight's award and after a won gravity trial.
pub(super) const MESSAGE_KEY: u32 = 0x05_8FA0;
pub(super) const TRIAL_MESSAGE_KEY: u32 = 0x05_8E5E;
/// `1C:8044`: the converter of a message's number into its digit tiles (damage, EXP and the other numbers of the battle).
pub(super) const NUMBER_KEY: u32 = 0x1C_8044;
/// The converter's `RTL`.
const NUMBER_DONE: u32 = 0x1C_806B;
/// `01:9A8E`: the command window, after the member's level and before the HP, the KI and their maxima.
pub(super) const COMMAND_KEY: u32 = 0x01_9A8E;
/// Where the command window goes on with the BP.
const COMMAND_BP_PRINT: u32 = 0x01_9AB4;
/// The `JSL $06E9DB` of the four-digit printers (the shared one of the windows, the HP of the party list and the one of
/// the item's effect), each followed by the split into cells and the drawing, and the bytes of those calls.
pub(super) const FOUR_DIGIT_KEYS: [(u32, u32); 3] =
    [(0x01_BFBA, 14), (0x01_AA72, 12), (0x01_EE80, 12)];
/// `01:AA85`: the party list, before the KI of a member (record offset in Y, start of its line in `$20`), and the routine's
/// `RTL`.
pub(super) const PARTY_KI_KEY: u32 = 0x01_AA85;
const PARTY_KI_DONE: u32 = 0x01_AAA9;
/// The bytes, from the start of a line of the party list, of the KI of a line with a five-digit number (one cell past the
/// original's) and of the original's BP.
const LIST_ROW_KI: u16 = 0x1A;
const LIST_ROW_BP_AT: u16 = 0x22;
/// The cells from the original's BP to the last column inside the party list's window.
const LIST_ROW_BP: u16 = 8;
/// The `JSL` of the 24-bit converter in the two other windows that print a member's BP, and where each is done.
pub(super) const OTHER_BP_KEYS: [(u32, u32); 2] = [(0x01_AC35, 0x01_AC46), (0x01_EEFF, 0x01_EF0B)];
/// `01:8DA5`: the panel of one member (the item's effect), after the maximum HP and before the "/", the KI and its maximum
/// (one line); `01:8DBF`: where it goes on with the BP.
pub(super) const PANEL_KI_KEY: u32 = 0x01_8DA5;
const PANEL_KI_DONE: u32 = 0x01_8DBF;
/// The panel's KI and BP cells, the KI's cell beside its label, and the characters a line of the panel holds.
const PANEL_KI: u16 = 0x02AC;
const PANEL_KI_ABOVE: u16 = 0x026E;
/// The panel's current HP: the card's picture, drawn over the line, starts right after the original's four digits.
const PANEL_HP: u16 = 0x01EC;
const PANEL_HP_CELLS: u16 = 5;
/// The first line of the card of the member's symbol in the panel.
const PANEL_CARD: u16 = 0x01B4;
/// `01:8D87`: the panel before its current HP; `01:8DD6`: after its card (record offset in Y).
pub(super) const PANEL_START_KEY: u32 = 0x01_8D87;
pub(super) const PANEL_CARD_KEY: u32 = 0x01_8DD6;
/// The party list behind the panel: the lines of its top frame and of its first member, the columns of its two frames,
/// of the first cell this rewrites and of the labels, its frame tiles and the labels' tiles.
const BEHIND_TOP: u16 = 2;
const BEHIND_FIRST: u16 = 4;
const BEHIND_LEFT: u16 = 2;
const BEHIND_RIGHT: u16 = 19;
const BEHIND_VALUES: u16 = 11;
const BEHIND_LABEL: u16 = 12;
const BEHIND_CORNERS: [u16; 2] = [0x2832, 0x2834];
const BEHIND_FRAME: u16 = 0x2836;
const HP_LABEL: [u16; 2] = [0x248A, 0x248B];
const KI_LABEL: [u16; 2] = [0x248D, 0x248E];
/// The panel leaves three cells of the list's KI showing.
const BEHIND_KI_CUT_FROM: u16 = 1_000;
const PANEL_BP: u16 = 0x032C;
const PANEL_CELLS: usize = 8;
const PANEL_BP_CELLS: usize = 7;
/// `01:A898`: the same converter for the EXP of the EXP screen, and where its drawing is done.
pub(super) const EXP_KEY: u32 = 0x01_A898;
const EXP_DONE: u32 = 0x01_A8A4;

/// The command window's offsets in the tile map: the level and the BP of the chosen member.
const COMMAND_LEVEL: u16 = 0x0196;
const COMMAND_BP: u16 = 0x0228;
/// The columns of the HP, the KI and the BP of the enemy list (one line an enemy, a blank line between two).
const LIST_HP_COLUMN: u16 = 12;
const LIST_KI_COLUMN: u16 = 17;
const LIST_BP_COLUMN: u16 = 21;
/// The command window's HP and KI lines, and the label of the BP: its two cells and where they go for a long BP.
const COMMAND_HP: u16 = 0x0128;
const COMMAND_KI: u16 = 0x01A8;
const COMMAND_BP_LABEL: u16 = 0x0222;
const COMMAND_BP_LABEL_MOVED: u16 = 0x021E;
/// The last column inside the command window and the cells of its value fields.
const COMMAND_LAST: u16 = 28;
const COMMAND_CELLS: usize = 9;
/// `$7E:01AE` bit 7: the list shows numbers.
const LIST_NUMBERS: u32 = 0x7E_01AE;
/// The member whose EXP screen is up: the offset of its record.
const EXP_MEMBER: u32 = 0x7E_0C20;
const EXP: u32 = 0x0F;
/// The largest number the four cells of a HP or a KI hold.
const FOUR_DIGITS: u16 = 9_999;
/// Where a message keeps its number.
const NUMBER_SLOT: u32 = 0x7E_1610;

/// The tile map in work RAM, 64 bytes a line and 2 a cell, and the byte offset of the line above.
const TILEMAP: u32 = 0x7E_3000;
const LINE: u16 = 0x40;
/// The attribute of the text's tile words in the HUD and in a window, above the character's code, and the blank cells.
const HUD_TEXT: u16 = 0x0400;
const WINDOW_TEXT: u16 = 0x2400;
const HUD_BLANK: u16 = 0x0001;
const WINDOW_BLANK: u16 = 0x2801;
/// The digit 0 of a message's number slot, and its end.
const SLOT_DIGIT: u8 = 0x80;
const SLOT_END: u8 = 0xFF;
/// `$20`: the printer's place in the tile map; `$22`: the offset of its record; `$1F`: the digits it printed.
const PRINT_AT: u16 = 0x20;
const PRINT_RECORD: u16 = 0x22;
const PRINTED: u16 = 0x1F;
/// `$14F9`: the offset of the record the award loop takes next, one record past the one that gained a level.
const AWARD_NEXT: u32 = 0x7E_14F9;

/// The largest number that the original's fields of a BP, an EXP or a message hold, seven digits.
const FIELD_MAX: u64 = 9_999_999;

/// A place for a text: the tile map offset of the first cell of its line, the cells the line holds, and the cell (counted
/// from the first) that the leading characters on the line above end before.
#[derive(Clone, Copy, Debug)]
struct Field {
    at: u16,
    cells: usize,
    top_end: usize,
}

impl Field {
    /// A field that holds `text` whole on its line, from `at`.
    fn whole(at: u16, text: &str) -> Self {
        Self { at, cells: text.len(), top_end: text.len() }
    }
}

/// The HUD's two BPs: seven cells (the card in the middle and the face on the right are drawn after the numbers, over
/// the eighth). Above, the leading characters end at the same cell, and five of them clear the "BP" label.
const HUD_FIELDS: [Field; 2] =
    [Field { at: 0x018C, cells: 7, top_end: 7 }, Field { at: 0x01A6, cells: 7, top_end: 7 }];

/// The command window's field for a BP of `length` characters: the original's cell for up to nine, else ending at the
/// window's last inner column (the label then moves left, [`move_label`]).
fn command_field(length: usize) -> Field {
    let cells = length.max(COMMAND_CELLS);
    let at = COMMAND_BP - 2 * (cells - COMMAND_CELLS) as u16;
    Field { at, cells, top_end: cells }
}

/// The field of a line of the enemy list that the original prints at `at`, for a text of `length` characters: its eight
/// cells, or seven and the leading group above.
fn list_field(at: u16, length: usize) -> Field {
    Field { at, cells: if length <= 8 { 8 } else { 7 }, top_end: 8 }
}

/// The cells of `text` in `field`, each a tile map offset and a character: the last `cells` from the field's first cell, and
/// the rest on the line above, ending before its `top_end` cell. In a field of seven cells a text with separators splits
/// after one ("52," above "482,334").
fn lay_out(text: &str, field: Field) -> Vec<(u16, char)> {
    let chars: Vec<char> = text.chars().collect();
    let (top, line) = chars.split_at(chars.len().saturating_sub(field.cells));
    let top_at = field.at - LINE + 2 * field.top_end.saturating_sub(top.len()) as u16;
    let cells = |from: u16, chars: &[char]| -> Vec<(u16, char)> {
        (0..).zip(chars).map(|(k, &c)| (from + 2 * k, c)).collect()
    };
    let mut placed = cells(top_at, top);
    placed.extend(cells(field.at, line));
    placed
}

/// The tile code of a character of a number.
fn code(c: char) -> u16 {
    match c {
        '0'..='9' => 0x80 + (c as u16 - '0' as u16),
        ',' => 0x7B,
        '.' => 0x7C,
        '/' => 0x8F,
        'B' => 0x8C,
        'T' => 0x47,
        'M' => 0x0F,
        'Q' => 0x12,
        _ => 0x01,
    }
}

/// Whether a BP is the hooks': one past the seven digits of the original's fields, or one the pack's level cap writes with
/// separators.
fn outgrown(bp: u64, capped: bool) -> bool {
    bp > FIELD_MAX || (capped && bp >= 1_000)
}

/// Writes `text` into `field` with the tiles of the attribute `attribute`.
fn draw(ctx: &mut Ctx<'_>, text: &str, field: Field, attribute: u16) {
    for (at, c) in lay_out(text, field) {
        ctx.write16(TILEMAP + u32::from(at), attribute | code(c));
    }
}

/// Writes `cells` blank cells from `at`.
fn blank(ctx: &mut Ctx<'_>, at: u16, cells: u16, tile: u16) {
    for cell in 0..cells {
        ctx.write16(TILEMAP + u32::from(at + 2 * cell), tile);
    }
}

/// The 40-bit BP of the enemy or side record at `record`: its 24 bits and the block's high part, while the block is live.
pub(super) fn record_bp(ctx: &Ctx<'_>, record: u32) -> u64 {
    let low = u64::from(ctx.peek16(record + 7)) | u64::from(ctx.peek8(record + 9)) << 16;
    let live = (0..4).all(|k| ctx.peek8(MARKER_AT + k) == MARKER[k as usize]);
    match record_high(record) {
        Some(offset) if live => low | u64::from(ctx.peek16(BLOCK + offset as u32)) << 24,
        _ => low,
    }
}

/// [`HUD_KEYS`]: the BP of a side that is the hooks', over the digits of its low 24 bits. For one that is not, the leading
/// characters a longer BP left on the line above are blanked (the original never puts one there).
fn hud_wrapper<const SIDE: usize>(ctx: &mut Ctx<'_>) {
    let field = HUD_FIELDS[SIDE];
    // The five cells above the number that a long BP reaches.
    for cell in field.top_end - 5..field.top_end {
        let at = TILEMAP + u32::from(field.at - LINE) + 2 * cell as u32;
        let tile = ctx.peek16(at);
        if "0123456789,.".chars().any(|c| tile == HUD_TEXT | code(c)) {
            ctx.write16(at, HUD_BLANK);
        }
    }
    let bp = record_bp(ctx, side_record(SIDE == 1));
    if outgrown(bp, level_cap(ctx).is_some()) {
        blank(ctx, field.at, field.cells as u16, HUD_BLANK);
        draw(ctx, &bp_text(bp), field, HUD_TEXT);
    }
    ctx.resume_at(HUD_KEYS[SIDE]);
}

/// Moves the command window's "BP" label two cells left, clear of a BP longer than nine characters.
fn move_label(ctx: &mut Ctx<'_>) {
    let tiles = [0, 2].map(|k| ctx.peek16(TILEMAP + u32::from(COMMAND_BP_LABEL + k)));
    blank(ctx, COMMAND_BP_LABEL, 2, WINDOW_BLANK);
    for (k, tile) in (0..).zip(tiles) {
        ctx.write16(TILEMAP + u32::from(COMMAND_BP_LABEL_MOVED + 2 * k), tile);
    }
}

/// Prints `bp` for a window printer when it is the hooks', at the printer's place, and leaves its place and count as the
/// printer does. `false`: the original prints.
///
/// `at` is the cell the original prints it from.
fn print_bp(ctx: &mut Ctx<'_>, bp: u64, at: u16) -> bool {
    if !outgrown(bp, level_cap(ctx).is_some()) {
        return false;
    }
    let text = bp_text(bp);
    let field = if at == COMMAND_BP {
        if text.len() > COMMAND_CELLS {
            move_label(ctx);
        }
        command_field(text.len())
    } else if at % LINE == 2 * LIST_BP_COLUMN {
        list_field(at, text.len())
    } else {
        // Another window: the whole text from its cell. The panel of one member has seven cells and the rest above.
        if at == PANEL_BP {
            Field { at, cells: PANEL_BP_CELLS, top_end: PANEL_BP_CELLS }
        } else {
            Field::whole(at, &text)
        }
    };
    draw(ctx, &text, field, WINDOW_TEXT);
    ctx.write_dp8(PRINTED, text.len() as u8);
    ctx.set_x(field.at + 2 * text.len().min(field.cells) as u16);
    true
}

/// [`PARTY_BP_KEY`].
fn party_bp_wrapper(ctx: &mut Ctx<'_>) {
    let record = party_record(0) + u32::from(ctx.y());
    // The windows print party records only; anything else is left to the original.
    let done = record_high(record).is_some() && {
        let bp = wide_bp(ctx, record);
        let at = ctx.peek_dp16(PRINT_AT);
        print_bp(ctx, bp, at)
    };
    ctx.resume_at(if done { BP_DONE } else { PARTY_BP_KEY });
}

/// [`ENEMY_BP_KEY`].
fn enemy_bp_wrapper(ctx: &mut Ctx<'_>) {
    let record = enemy_record(0) + u32::from(ctx.y());
    let done = record_high(record).is_some() && {
        let bp = record_bp(ctx, record);
        let at = ctx.peek_dp16(PRINT_AT);
        print_bp(ctx, bp, at)
    };
    ctx.resume_at(if done { BP_DONE } else { ENEMY_BP_KEY });
}

/// The level of the party record at offset `offset` when it is past the two digits of the original's fields: a wide level,
/// or one a slot of a chapter's cast reaches with a cap over 99.
fn wide_level(ctx: &Ctx<'_>, offset: u16) -> Option<u16> {
    let record = party_record(0) + u32::from(offset);
    record_high(record)?;
    Some(effective_level(ctx, record)).filter(|&level| level > u16::from(RECORD_LEVEL_MAX))
}

/// [`LEVEL_KEY`]: in the command window, a wide level takes the line under the level's, three digits from the same
/// column, and the two cells of the byte's digits are blanked. A third digit beside them would lie under the frame of the
/// card's picture, which is drawn after the number. The window is drawn whole for each member. The other windows have the
/// room: the three digits go where the original's two start.
fn level_wrapper(ctx: &mut Ctx<'_>) {
    let stack = u32::from(ctx.s());
    let caller = (1..=3).rev().fold(0, |sum, k| sum << 8 | u32::from(ctx.peek8(stack + k)));
    if !NOT_LEVEL_CALLERS.contains(&caller)
        && let Some(level) = wide_level(ctx, ctx.peek_dp16(PRINT_RECORD))
    {
        let mut at = ctx.peek_dp16(PRINT_AT);
        if at == COMMAND_LEVEL {
            blank(ctx, COMMAND_LEVEL, 2, WINDOW_BLANK);
            at += 2 * LINE;
        }
        let text = level.to_string();
        draw(ctx, &text, Field::whole(at, &text), WINDOW_TEXT);
    }
    ctx.resume_at(LEVEL_KEY);
}

/// The panel covers the end of the list behind it: a KI of four digits (the original cuts it too) or of five, and a
/// five-digit HP, would show as smaller numbers. With such a member the list's columns are written again on two lines a
/// member, left of the panel: the HP on the blank line above the name's, the KI on the name's, each after its label and
/// ending at the list's last column. The header goes, and the list's frame is put back where a digit had run over it.
fn rewrite_list_behind(ctx: &mut Ctx<'_>) {
    let cell = |line: u16, column: u16| TILEMAP + u32::from(line * LINE + 2 * column);
    if ctx.peek16(cell(BEHIND_TOP, BEHIND_LEFT)) != BEHIND_CORNERS[0]
        || ctx.peek16(cell(BEHIND_TOP, BEHIND_RIGHT)) != BEHIND_CORNERS[1]
    {
        return;
    }
    let members: Vec<u32> = (0..PARTY_SLOTS)
        .map(party_record)
        .filter(|&record| ctx.peek8(record) & 0xC0 != 0)
        .collect();
    if !members.iter().any(|&record| {
        ctx.peek16(record + 3) > FOUR_DIGITS || ctx.peek16(record + 5) >= BEHIND_KI_CUT_FROM
    }) {
        return;
    }
    for column in BEHIND_VALUES..BEHIND_RIGHT {
        ctx.write16(cell(BEHIND_TOP + 1, column), WINDOW_BLANK);
    }
    ctx.write16(cell(BEHIND_TOP + 1, BEHIND_RIGHT), BEHIND_FRAME);
    for (line, record) in (BEHIND_FIRST..).step_by(2).zip(members) {
        for (line, value, label) in [(line - 1, 3, HP_LABEL), (line, 5, KI_LABEL)] {
            let text = ctx.peek16(record + value).to_string();
            // The original's HP starts at the first of these columns, so no name reaches them.
            for column in BEHIND_VALUES..BEHIND_RIGHT {
                ctx.write16(cell(line, column), WINDOW_BLANK);
            }
            ctx.write16(cell(line, BEHIND_RIGHT), BEHIND_FRAME);
            for (column, tile) in (BEHIND_LABEL..).zip(label) {
                ctx.write16(cell(line, column), tile);
            }
            let at = (line * LINE) + 2 * (BEHIND_RIGHT - text.len() as u16);
            draw(ctx, &text, Field::whole(at, &text), WINDOW_TEXT);
        }
    }
}

/// [`PANEL_START_KEY`]: the panel is written over itself and its printers skip the leading zeros without clearing their
/// cells, so a number shorter than the one before keeps its tail ("0000" for a HP of 0): the current HP's cells are
/// blanked first.
fn panel_start_wrapper(ctx: &mut Ctx<'_>) {
    if record_high(party_record(0) + u32::from(ctx.peek_dp16(PRINT_RECORD))).is_some() {
        blank(ctx, PANEL_HP - 2, PANEL_HP_CELLS, WINDOW_BLANK);
    }
    ctx.resume_at(PANEL_START_KEY);
}

/// [`PANEL_CARD_KEY`]: a five-digit current HP reaches the card of the member's symbol: its side brackets go, which
/// leaves the symbol with a cell's room to the number, and the window's frame comes back on the right.
fn panel_card_wrapper(ctx: &mut Ctx<'_>) {
    let record = party_record(0) + u32::from(ctx.y());
    if record_high(record).is_some() && ctx.peek16(record + 3) > FOUR_DIGITS {
        for line in [PANEL_CARD, PANEL_CARD + LINE] {
            ctx.write16(TILEMAP + u32::from(line), WINDOW_BLANK);
            ctx.write16(TILEMAP + u32::from(line + 6), BEHIND_FRAME);
        }
    }
    ctx.resume_at(PANEL_CARD_KEY);
}

/// A BP in the seven cells of a member's block: the number when it fits them without separators, then in millions with one
/// decimal ("25.7M"), then as [`bp_text`] shortens it.
fn block_bp(bp: u64) -> String {
    if bp <= FIELD_MAX { bp.to_string() } else { bp_short_text(bp) }
}

/// [`MEMBER_BLOCK_KEY`]: a member whose numbers do not fit the block's seven cells has the block written again: the HP and
/// its maximum below the line of the label (the grid's pictures cover its end), the KI without its maximum, which has no
/// room, and the BP short enough for its cells ([`block_bp`]).
fn member_block_wrapper(ctx: &mut Ctx<'_>) {
    let record = party_record(0) + u32::from(ctx.peek_dp16(PRINT_RECORD));
    if record_high(record).is_none() {
        ctx.resume_at(MEMBER_BLOCK_KEY);
        return;
    }
    let [hp, max_hp, ki, max_ki] = [3, 0x0A, 5, 0x0C].map(|at| ctx.peek16(record + at));
    let bp = wide_bp(ctx, record);
    let capped = level_cap(ctx).is_some();
    let bp_long = outgrown(bp, capped) && bp_text(bp).len() > usize::from(BLOCK_CELLS);
    if !bp_long && [hp, max_hp, ki, max_ki].iter().all(|&value| value <= FOUR_DIGITS) {
        ctx.resume_at(MEMBER_BLOCK_KEY);
        return;
    }
    let bottom = ctx.peek_dp16(BLOCK_AT);
    let line = |up: u16| bottom - up * LINE;
    // The cell between two blocks, from a line that none of the values reaches into.
    let between = ctx.peek16(TILEMAP + u32::from(line(2) + 2 * BLOCK_CELLS));
    // How far the original's KI maximum and BP ran past their cells.
    let old_bp = if outgrown(bp, capped) { bp_text(bp) } else { bp.to_string() };
    for (up, cells) in [
        (4, BLOCK_CELLS),
        (3, BLOCK_CELLS),
        (2, BLOCK_CELLS),
        (1, BLOCK_CELLS - 1 + max_ki.to_string().len() as u16),
        (0, old_bp.len() as u16),
    ] {
        blank(ctx, line(up), cells.max(BLOCK_CELLS), WINDOW_BLANK);
        if cells > BLOCK_CELLS {
            ctx.write16(TILEMAP + u32::from(line(up) + 2 * BLOCK_CELLS), between);
        }
    }
    for (up, text) in [(3, hp.to_string()), (2, format!("/{max_hp}")), (1, ki.to_string())] {
        draw(ctx, &text, Field::whole(line(up), &text), WINDOW_TEXT);
    }
    let text = block_bp(bp);
    draw(ctx, &text, Field::whole(bottom, &text), WINDOW_TEXT);
    ctx.resume_at(MEMBER_BLOCK_KEY);
}

/// [`PANEL_KI_KEY`]: a KI and maximum too long for the panel's line: the KI beside its label, the maximum below it, as the
/// panel has its HP.
fn panel_ki_wrapper(ctx: &mut Ctx<'_>) {
    let record = party_record(0) + u32::from(ctx.peek_dp16(PRINT_RECORD));
    let (ki, maximum) = (ctx.peek16(record + 5), ctx.peek16(record + 0x0C));
    if record_high(record).is_none() {
        ctx.resume_at(PANEL_KI_KEY);
        return;
    }
    rewrite_list_behind(ctx);
    // Written over itself, as the HP: the KI's cells of both layouts are blanked first.
    blank(ctx, PANEL_KI_ABOVE, 6, WINDOW_BLANK);
    blank(ctx, PANEL_KI, 7, WINDOW_BLANK);
    if format!("{ki}/{maximum}").len() <= PANEL_CELLS {
        ctx.resume_at(PANEL_KI_KEY);
        return;
    }
    for (at, text) in [(PANEL_KI_ABOVE, ki.to_string()), (PANEL_KI, format!("/{maximum}"))] {
        draw(ctx, &text, Field::whole(at, &text), WINDOW_TEXT);
    }
    ctx.resume_at(PANEL_KI_DONE);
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

/// The lines of a HP or KI and its maximum in the command window, whose line starts at `at`: "current/maximum" while it
/// fits the nine cells, else the maximum on the blank line below.
fn command_pair(at: u16, current: u16, maximum: u16) -> Vec<(u16, String)> {
    let whole = format!("{current}/{maximum}");
    if whole.len() <= COMMAND_CELLS {
        vec![(at, whole)]
    } else {
        vec![(at, current.to_string()), (at + LINE, format!("/{maximum}"))]
    }
}

/// [`COMMAND_KEY`]: the HP and KI of the member in the command window when one of the four is past four digits.
fn command_wrapper(ctx: &mut Ctx<'_>) {
    let record = party_record(0) + u32::from(ctx.peek_dp16(PRINT_RECORD));
    // HP, maximum HP, KI, maximum KI.
    let [hp, max_hp, ki, max_ki] = [3, 0x0A, 5, 0x0C].map(|at| ctx.peek16(record + at));
    if [hp, max_hp, ki, max_ki].iter().all(|&value| value <= FOUR_DIGITS) {
        ctx.resume_at(COMMAND_KEY);
        return;
    }
    let lines = command_pair(COMMAND_HP, hp, max_hp);
    for (at, text) in lines.into_iter().chain(command_pair(COMMAND_KI, ki, max_ki)) {
        // Never past the window's last column.
        let cells = text.len().min(usize::from(COMMAND_LAST + 1 - at % LINE / 2));
        draw(ctx, &text, Field { at, cells, top_end: cells }, WINDOW_TEXT);
    }
    ctx.resume_at(COMMAND_BP_PRINT);
}

/// Where a five-digit HP or KI that the original prints at `at` starts. In the enemy list (`list`) the HP takes the cell to
/// its left and the KI the blank line above, so that neither runs into the next column.
fn five_digit_place(at: u16, list: bool) -> u16 {
    if at == PANEL_HP {
        return at - 2;
    }
    match at % LINE / 2 {
        LIST_HP_COLUMN if list => at - 2,
        LIST_KI_COLUMN if list => at - LINE - 2,
        _ => at,
    }
}

/// [`FOUR_DIGIT_KEYS`]: a HP or a KI past four digits, drawn whole.
fn four_digit_wrapper<const SITE: usize>(ctx: &mut Ctx<'_>) {
    let (key, length) = FOUR_DIGIT_KEYS[SITE];
    let value = ctx.peek_dp16(0);
    if value <= FOUR_DIGITS {
        ctx.resume_at(key);
        return;
    }
    let list = ctx.peek8(LIST_NUMBERS) & 0x80 != 0;
    let at = five_digit_place(ctx.x(), list);
    let text = value.to_string();
    draw(ctx, &text, Field::whole(at, &text), WINDOW_TEXT);
    ctx.write_dp8(PRINTED, text.len() as u8);
    ctx.set_x(at + 2 * text.len() as u16);
    ctx.resume_at(key + length);
}

/// Whether a line of the party list has a number past four digits: its KI then moves a cell.
fn wide_row(ctx: &Ctx<'_>, record: u32) -> bool {
    [3, 5].into_iter().any(|at| ctx.peek16(record + at) > FOUR_DIGITS)
}

/// [`PARTY_KI_KEY`]: the KI of a wide line of the party list.
fn party_ki_wrapper(ctx: &mut Ctx<'_>) {
    let record = party_record(0) + u32::from(ctx.y());
    if record_high(record).is_none() || !wide_row(ctx, record) {
        ctx.resume_at(PARTY_KI_KEY);
        return;
    }
    let text = ctx.peek16(record + 5).to_string();
    let at = ctx.peek_dp16(PRINT_AT) + LIST_ROW_KI;
    draw(ctx, &text, Field::whole(at, &text), WINDOW_TEXT);
    ctx.resume_at(PARTY_KI_DONE);
}

/// The BP of a line of the party list: the cells of the line it may use, from `from` to the window's last inner column,
/// and the text with its place.
#[derive(Debug, PartialEq, Eq)]
struct ListBp {
    from: u16,
    cells: u16,
    at: u16,
    text: String,
}

/// The party list's BP, which the original prints at `at`, always on that line and inside the window. `wide_ki` is the
/// length of the KI of a wide line, which leaves the cells after it and one blank; another line has the cells from `at`.
/// It ends at the last inner column: whole when it fits those cells, else in the short form ([`bp_short_text`]). Under a million the short form is the digits without separators.
fn list_row_bp(at: u16, bp: u64, capped: bool, wide_ki: Option<u16>) -> ListBp {
    let end = at + 2 * LIST_ROW_BP;
    let from = wide_ki.map_or(at, |ki| at - (LIST_ROW_BP_AT - LIST_ROW_KI) + 2 * (ki + 1));
    let cells = (end - from) / 2;
    let mut text = if outgrown(bp, capped) { bp_text(bp) } else { bp.to_string() };
    if text.len() > usize::from(cells) {
        text = if bp < 1_000_000 { bp.to_string() } else { bp_short_text(bp) };
    }
    let at = end - 2 * text.len() as u16;
    ListBp { from, cells, at, text }
}

/// [`OTHER_BP_KEYS`], the first: the BP of a line of the party list (record offset in Y, its cell in X).
fn list_bp_wrapper(ctx: &mut Ctx<'_>) {
    let (key, done) = OTHER_BP_KEYS[0];
    let record = party_record(0) + u32::from(ctx.y());
    if record_high(record).is_some() {
        let bp = wide_bp(ctx, record);
        let capped = level_cap(ctx).is_some();
        let wide = wide_row(ctx, record);
        if outgrown(bp, capped) || wide {
            let wide_ki = wide.then(|| ctx.peek16(record + 5).to_string().len() as u16);
            let ListBp { from, cells, at, text } = list_row_bp(ctx.x(), bp, capped, wide_ki);
            blank(ctx, from, cells, WINDOW_BLANK);
            draw(ctx, &text, Field::whole(at, &text), WINDOW_TEXT);
            ctx.resume_at(done);
            return;
        }
    }
    ctx.resume_at(key);
}

/// [`OTHER_BP_KEYS`]: the BP of the member whose record offset is in Y.
fn other_bp_wrapper<const SITE: usize>(ctx: &mut Ctx<'_>) {
    let (key, done) = OTHER_BP_KEYS[SITE];
    let record = party_record(0) + u32::from(ctx.y());
    let printed = record_high(record).is_some() && {
        let bp = wide_bp(ctx, record);
        let at = ctx.x();
        print_bp(ctx, bp, at)
    };
    ctx.resume_at(if printed { done } else { key });
}

/// [`EXP_KEY`]: an EXP past the seven cells (24 bits in the record and the high byte of the state), whole and ending where
/// the original's does.
fn exp_wrapper(ctx: &mut Ctx<'_>) {
    let record = party_record(0) + u32::from(ctx.peek16(EXP_MEMBER));
    let mut exp = 0;
    if record_high(record).is_some() {
        exp = u64::from(ctx.peek16(record + EXP)) | u64::from(ctx.peek8(record + EXP + 2)) << 16;
        let id = ctx.peek8(record + 0x1C);
        let live = (0..4).all(|k| ctx.peek8(LEVELS_MARKER_AT + k) == LEVELS_MARK[k as usize]);
        if live && id < CHARACTERS {
            exp |= u64::from(ctx.peek8(exp_high_at(id))) << 24;
        }
    }
    if exp <= FIELD_MAX {
        ctx.resume_at(EXP_KEY);
        return;
    }
    let text = exp.to_string();
    // The original's seven cells start at X.
    let at = (ctx.x() + 2 * 7).saturating_sub(2 * text.len() as u16);
    draw(ctx, &text, Field::whole(at, &text), WINDOW_TEXT);
    ctx.set_x(at + 2 * text.len() as u16);
    ctx.resume_at(EXP_DONE);
}

/// [`NUMBER_KEY`]: a message's number past seven digits, as the slot's digit tiles.
fn number_wrapper(ctx: &mut Ctx<'_>) {
    let value = u64::from(ctx.peek_dp16(0)) | u64::from(ctx.peek_dp8(2)) << 16;
    if value <= FIELD_MAX {
        ctx.resume_at(NUMBER_KEY);
        return;
    }
    let text = value.to_string();
    for (k, digit) in (0..).zip(text.bytes()) {
        ctx.write8(NUMBER_SLOT + k, SLOT_DIGIT + (digit - b'0'));
    }
    ctx.write8(NUMBER_SLOT + text.len() as u32, SLOT_END);
    ctx.resume_at(NUMBER_DONE);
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
        patch("mod_wide_member_block", MEMBER_BLOCK_KEY, member_block_wrapper),
        patch("mod_wide_level", LEVEL_KEY, level_wrapper),
        patch("mod_wide_message", MESSAGE_KEY, message_wrapper),
        patch("mod_wide_trial_message", TRIAL_MESSAGE_KEY, trial_message_wrapper),
        patch("mod_wide_number", NUMBER_KEY, number_wrapper),
        patch("mod_wide_command", COMMAND_KEY, command_wrapper),
        patch("mod_wide_hp_ki", FOUR_DIGIT_KEYS[0].0, four_digit_wrapper::<0>),
        patch("mod_wide_item_hp", FOUR_DIGIT_KEYS[1].0, four_digit_wrapper::<1>),
        patch("mod_wide_list_ki", PARTY_KI_KEY, party_ki_wrapper),
        patch("mod_wide_effect_ki", FOUR_DIGIT_KEYS[2].0, four_digit_wrapper::<2>),
        patch("mod_wide_item_bp", OTHER_BP_KEYS[0].0, list_bp_wrapper),
        patch("mod_wide_effect_bp", OTHER_BP_KEYS[1].0, other_bp_wrapper::<1>),
        patch("mod_wide_exp", EXP_KEY, exp_wrapper),
        patch("mod_wide_panel_ki", PANEL_KI_KEY, panel_ki_wrapper),
        patch("mod_wide_panel_start", PANEL_START_KEY, panel_start_wrapper),
        patch("mod_wide_panel_card", PANEL_CARD_KEY, panel_card_wrapper),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The characters of `cells` as `(row, column, character)` of the tilemap (64 bytes a row, 2 a cell).
    fn placed(cells: &[(u16, char)]) -> Vec<(u16, u16, char)> {
        cells.iter().map(|&(at, c)| (at / 64, at % 64 / 2, c)).collect()
    }

    fn line(row: u16, from: u16, text: &str) -> Vec<(u16, u16, char)> {
        (from..).zip(text.chars()).map(|(column, c)| (row, column, c)).collect()
    }

    #[test]
    fn a_members_block_shortens_a_long_bp() {
        for (bp, text) in [
            (408, "408"),
            (9_999_999, "9999999"),
            (25_781_892, "25.7M"),
            (999_999_999, "999.9M"),
            (1_872_038_440, "1.8B"),
        ] {
            assert_eq!(block_bp(bp), text);
            assert!(block_bp(bp).len() <= usize::from(BLOCK_CELLS));
        }
    }

    #[test]
    fn the_hud_keeps_seven_cells_and_splits_after_a_separator() {
        // The card in the middle and the face on the right are drawn after the numbers: the eighth cell is theirs.
        let mut expected = line(5, 10, "20,");
        expected.extend(line(6, 6, "000,000"));
        assert_eq!(placed(&lay_out(&bp_text(20_000_000), HUD_FIELDS[0])), expected);
        let mut expected = line(5, 22, "999,");
        expected.extend(line(6, 19, "999,999"));
        assert_eq!(placed(&lay_out(&bp_text(999_999_999), HUD_FIELDS[1])), expected);
        assert_eq!(placed(&lay_out(&bp_text(1_872_038_440), HUD_FIELDS[0])), line(6, 6, "1.8B"));
    }

    #[test]
    fn the_command_window_takes_cells_to_the_left_past_nine_characters() {
        // Up to nine from the original's own cell (row 8, column 20), ending at column 28 at most.
        assert_eq!(placed(&lay_out("1,000,000", command_field(9))), line(8, 20, "1,000,000"));
        assert_eq!(placed(&lay_out("52,482,334", command_field(10))), line(8, 19, "52,482,334"));
        assert_eq!(placed(&lay_out("999,999,999", command_field(11))), line(8, 18, "999,999,999"));
    }

    #[test]
    fn the_enemy_list_keeps_eight_cells_and_wraps_above() {
        // The list's BP of the first enemy is at row 8, column 21.
        let at = 8 * 64 + 21 * 2;
        assert_eq!(placed(&lay_out("999,999", list_field(at, 7))), line(8, 21, "999,999"));
        let mut expected = line(7, 25, "999,");
        expected.extend(line(8, 21, "999,999"));
        assert_eq!(placed(&lay_out("999,999,999", list_field(at, 11))), expected);
    }

    #[test]
    fn a_long_hp_takes_the_line_below_in_the_command_window_and_a_free_place_in_the_list() {
        assert_eq!(command_pair(COMMAND_HP, 80, 9_999), [(COMMAND_HP, "80/9999".to_owned())]);
        assert_eq!(command_pair(COMMAND_HP, 12, 65_535), [(COMMAND_HP, "12/65535".to_owned())]);
        assert_eq!(
            command_pair(COMMAND_HP, 65_535, 65_535),
            [(COMMAND_HP, "65535".to_owned()), (COMMAND_HP + LINE, "/65535".to_owned())]
        );
        let row = 8 * LINE;
        assert_eq!(five_digit_place(row + 2 * LIST_HP_COLUMN, true), row + 2 * 11);
        assert_eq!(five_digit_place(row + 2 * LIST_KI_COLUMN, true), row - LINE + 2 * 16);
        assert_eq!(five_digit_place(row + 2 * LIST_HP_COLUMN, false), row + 2 * LIST_HP_COLUMN);
    }

    #[test]
    fn the_party_lists_bp_stays_on_its_line_inside_the_window() {
        // The original's BP of the last member is at row 8, column 21; the window's last inner column is 28.
        let at = 8 * LINE + 2 * 21;
        let drawn = |bp, capped, wide_ki| {
            let place = list_row_bp(at, bp, capped, wide_ki);
            assert_eq!(place.from + 2 * place.cells, 8 * LINE + 2 * 29, "{bp}");
            assert!(place.at >= place.from, "{bp}");
            assert!(place.at / LINE == 8 && place.at % LINE / 2 + place.text.len() as u16 <= 29);
            (place.at % LINE / 2, place.text)
        };
        let is = |column, text: &str| (column, text.to_owned());
        // A BP that fits the eight cells is whole.
        assert_eq!(drawn(416_000, true, None), is(22, "416,000"));
        assert_eq!(drawn(9_999_999, false, None), is(22, "9999999"));
        // One that does not is shortened. All end at the last inner column.
        assert_eq!(drawn(164_556_445, true, None), is(23, "164.5M"));
        assert_eq!(drawn(15_232_775, true, None), is(24, "15.2M"));
        assert_eq!(drawn(27_546_439, false, None), is(24, "27.5M"));
        assert_eq!(drawn(1_872_038_440, true, None), is(25, "1.8B"));
        assert_eq!(drawn(12_400_000_000_000, true, None), is(24, "12.4T"));
        // A wide line: the BP has the cells after the KI and a blank, and ends at the last inner column.
        assert_eq!(drawn(416, true, Some(5)), is(26, "416"));
        assert_eq!(drawn(9_999, true, Some(5)), is(24, "9,999"));
        assert_eq!(drawn(999_999, true, Some(5)), is(23, "999999"));
        assert_eq!(drawn(1_000_000, true, Some(5)), is(25, "1.0M"));
        assert_eq!(drawn(164_556_445, true, Some(5)), is(23, "164.5M"));
        assert_eq!(drawn(999_999, true, Some(2)), is(22, "999,999"));
    }

    #[test]
    fn a_bp_is_drawn_by_the_hooks_past_the_originals_fields_or_with_separators() {
        assert!(!outgrown(9_999_999, false));
        assert!(outgrown(10_000_000, false), "the original would draw a letter");
        assert!(!outgrown(999, true));
        assert!(outgrown(1_000, true), "with the level cap a BP has separators");
    }

    #[test]
    fn every_character_of_a_number_has_its_tile() {
        for value in [1_234_567, 52_000_000_000, 7_000_000_000_000, 3 << 52] {
            for c in bp_text(value).chars() {
                assert_ne!(code(c), 0x01, "{c}");
            }
        }
    }

    #[test]
    fn the_hooks_are_free_patches_at_keys_of_their_own() {
        let entries = hook_entries();
        let keys: Vec<u32> = entries.iter().map(|entry| entry.key).collect();
        assert_eq!(
            keys,
            [
                0x1D_848F, 0x1D_852C, 0x01_C03F, 0x01_C064, 0x01_91C8, 0x01_BFA8, 0x05_8FA0,
                0x05_8E5E, 0x1C_8044, 0x01_9A8E, 0x01_BFBA, 0x01_AA72, 0x01_AA85, 0x01_EE80,
                0x01_AC35, 0x01_EEFF, 0x01_A898, 0x01_8DA5, 0x01_8D87, 0x01_8DD6
            ]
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
