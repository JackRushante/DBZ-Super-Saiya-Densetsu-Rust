//! The cast of a chapter (`docs/mods/chapters.md`, "The cast"): who a character slot is in the chapter of the session. The
//! image of that session holds, for each slot of the cast, a cast item ([`Family::Cast`]: the slot's unit id and its name)
//! and the face of that unit ([`Family::CastFace`]), beside its level rows and cap, which the redirectors of
//! [`super::tables`] give the game like any character's. Every key is a `Patch` that gives the original's next instruction
//! another value and declines without a slot, so a run without a cast (the main story, a chapter without one) is the
//! original's.
//!
//! **Keys and the state each reads.** All from the listing (`xtask disasm`); D is `0000`.
//! - `01:BC1E` (M16 X16): the string routine `01:BC09`/`01:BC0B` has loaded the pointer of string `Y / 2` of `02:AB66` in A,
//!   which it is about to store at `$00`; `$02` is the bank. The strings 0 to 11 are the characters' names.
//! - `00:8AE1` (M8 X16): `00:8AD6` has loaded the unit id of the record's character in A (`party_unit_ids`), which it is
//!   about to store in the record at `Y`.
//! - `00:8A75` (M8 X16): `00:8A69`, the override of the characters 8 and up by unit row `id + 26`, has loaded the record's
//!   character id in A and is about to compare it with 11, the character it leaves alone. A cast slot is given 11, so its
//!   record keeps what its level rows made.
//! - `00:8A22` (M8 X16): `00:8A07`, a level's gains in the level-up check, has added the row's BP to the 24 bits of the
//!   record at `X`. A member's BP may cross 24 bits (`state`, the wide BP): the carry goes to its high part, for any
//!   record. (A member `levels` levels itself does not come here.)
//! - `03:8429` (M8 X16): the level-up check `03:841E` has loaded the record's character id in A and is about to leave out
//!   the characters 8, 9, 10 and 12. A cast slot is given 0, so it is checked like any character; A is loaded anew after.
//! - `01:C99B` (M8 X16): the portrait routine has loaded the face index of a request in A, which it is about to keep in
//!   `$12` and to take the picture's row and half by. A unit of the cast is drawn with its slot's face. The routine serves
//!   the objects too: only a request whose `$0D75` has bit 6 or 5 set is a face (`01:C9BF`). Here too, a new unit that
//!   borrows a sprite and has no face of its own is given its `sprite_like`'s face, cast or not: the face tables hold the
//!   original's 105 units only, and a battle shows the face of the fighters by their unit id. A request of a battle (one
//!   of the kind `$Ax`, and any made while a battle runs (`CONTEXT`): the command window asks with the menus' kind `$Cx`) for
//!   an index with a face of the pack's own shows that face, even when the index is a unit of the cast: the cast's face
//!   is the one of the menus and the talk outside a battle.
//! - `01:C785` (M8 X16): `01:C75B`, the tiles of a party member's portrait, has in A the character id of the record at
//!   `Y` (or `$0F`, the greyed member of a battle) and is about to take the tiles' attribute by it from `01:C865`: the
//!   palette row, 6 or the green 7 of the Namekians' slots (2 and 8 to 12). A member whose portrait is a face of the pack
//!   is given character 0, row 6, the row the face's tiles are derived in. Else a cast slot is given the row of its face:
//!   Piccolo's for a face with Piccolo's palette, row 6 for any other.
//! - `01:C7DC` and `00:8DB5` (M8 X16): the loaders of the party's portrait pictures, one picture at a time (`01:C7CE`:
//!   the field menu's, and a battle's command window) and all at once (`00:8DAC`), have the unit id of the record in A,
//!   which they are about to keep in `$12` and take the picture by. They get the face a request of that unit is drawn
//!   with: outside a battle a cast slot's face, in a battle the unit's own face when the pack has one. Neither
//!   reads past the original's table for a new unit.
//! - `01:C7AD` (M16 X16): `01:C796` has loaded in A the palette pointer of the record's unit (`Y` twice the unit), which
//!   it is about to keep in `$00`. It is given the palette of the face the battle shows, as [`FACE_PALETTE_KEYS`] are.
//! - `1D:85C1` (M8 X16): the two portraits of a battle's action (`1D:8583` for side A, `Y` 0, and `1D:859B` for side B,
//!   `Y` 4) have loaded the unit the side is drawn as (`+20`) in A, which for a new unit is its `sprite_like`
//!   ([`super::tables`]). When the side's own unit (`+01`) is a new one with a face of its own and it is drawn as its
//!   `sprite_like` (not as another form), the request is for its own id: A is that id and the routine goes on at its store
//!   `1D:85D3`, past the 7-bit mask of the original.
//! - `01:C8C3` and `01:C8E0` (M8 X16): the two kinds of face request have put at `$00` the palette pointer of face
//!   `$7E:0004`, from the 105 words of `02:A284`, and are about to load it. Past face 104 the words are the objects'
//!   pointers and then other data. The face a request is drawn with (above) is given its own palette: a pack's face the
//!   row its tiles are derived in ([`ssd_mod::derive::FACE_PALETTE_OBJECT`]'s), another face its word of the table.

use super::redirect::overlay;
use super::scene_ext::moment::GUEST_CHARACTER;
use super::shops;
use ssd_mod::Family;
use ssd_mod::tables::{NO_SPRITE, UNIT_SPRITE_AT};
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind, RoutineFn};

/// `01:BC1E`: the `STA $00` after a string's pointer is loaded (`LDA [$00],Y` at `01:BC1C`).
pub(super) const NAME_KEY: u32 = 0x01_BC1E;
/// `00:8AE1`: the `STA $0B01,Y` after a character's unit id is loaded (`LDA $008AE5,X` at `00:8ADD`).
pub(super) const UNIT_KEY: u32 = 0x00_8AE1;
/// `00:8A75`: the `CMP #$0B` of the override of the characters 8 and up, after the character id is loaded.
pub(super) const OVERRIDE_KEY: u32 = 0x00_8A75;
/// `03:8429`: the first `CMP` of the characters the level-up check leaves out, after the character id is loaded.
pub(super) const LEVEL_UP_KEY: u32 = 0x03_8429;
/// `00:8A22`: the `INY` after the 24-bit BP add of a level's gains, the carry still the add's.
pub(super) const BP_CARRY_KEY: u32 = 0x00_8A22;
/// `01:C99B`: the `STA $12` after a portrait request's face index is loaded (`LDA $0D01,X` at `01:C998`).
pub(super) const FACE_KEY: u32 = 0x01_C99B;
/// `01:C8C3` and `01:C8E0`: the `JSL load_palette_from_pointer` of the two kinds of face request: `$Cx` and `$Ax` (the
/// battle's and the dialogue's).
pub(super) const FACE_PALETTE_KEYS: [u32; 2] = [0x01_C8C3, 0x01_C8E0];
/// `01:C785`: the `ASL A` of the character id the portrait's palette row is taken by.
pub(super) const PARTY_ROW_KEY: u32 = 0x01_C785;
/// `01:C7DC` and `00:8DB5`: the `STA $12` after the unit whose portrait picture is loaded, by the two loaders.
pub(super) const PARTY_PICTURE_KEYS: [u32; 2] = [0x01_C7DC, 0x00_8DB5];
/// `01:C7AD`: the `STA $00` of the palette pointer of a party member's unit.
pub(super) const PARTY_PALETTE_KEY: u32 = 0x01_C7AD;
/// `$7E:0061`: 0 on the map, 1 in a battle, 2 in the second battle kind, a value the title's "Load game?" screen has
/// too; and the main loop's state `$7E:0024` with the states of a battle (bit 7 aside), which that screen is not in.
const CONTEXT: u16 = 0x0061;
const STATE: u16 = 0x0024;
const BATTLE_STATES: [u8; 3] = [0x02, 0x04, 0x0C];
/// The characters whose rows are asked for a member: the first (row 6) and Piccolo (the green row 7); and `$0F`, the
/// greyed row, which is left alone.
const SKIN_CHARACTER: u8 = 0;
const GREEN_CHARACTER: u8 = 2;
/// Piccolo's face, whose palette is the green one.
const GREEN_FACE: u16 = 1;
/// The face and the name the original's shop window shows (the greeting's `{portrait:74}` and the name `01:D5DE` draws).
const SHOP_PORTRAIT: u16 = 0x74;
const SHOP_KEEPER_NAME: u16 = 0x0F;
/// `1D:85C1`: the `CMP #$FF` of the unit a battle's portrait is asked for, loaded from a side record's `+20`; and
/// `1D:85D3`, the routine's own store of the face index.
pub(super) const BATTLE_FACE_KEY: u32 = 0x1D_85C1;
const BATTLE_FACE_STORE: u32 = 0x1D_85D3;
/// The side records, `$40` apart: `+01` is the unit.
const SIDE_UNIT: u16 = 0x1401;
const SIDE_LEN: u16 = 0x40;
/// The ROM's palette pointers, a word each in bank `$02`: the faces', and the objects' after them.
const FACE_PALETTES: u32 = 0x02_A284;
const OBJECT_PALETTES: u32 =
    (ssd_mod::derive::OBJECT_PALETTES.0 as u32) << 16 | ssd_mod::derive::OBJECT_PALETTES.1 as u32;
/// With `D = 0`: the pointer the palette is loaded from, and the face index of the request.
const PALETTE_POINTER: u32 = 0x7E_0000;
const PALETTE_FACE: u32 = 0x7E_0004;

/// The character ids a cast may change: 0 to 11.
const CHARACTERS: u16 = 12;
/// `$7E:0B00`: the party records; `+1C` is the character id.
const PARTY_RECORDS: u16 = 0x0B00;
const RECORD_CHARACTER: u16 = 0x1C;
/// The bytes of the nine party records.
const PARTY_LEN: u16 = 0x120;
/// `$7E:0D75`: the kind of a portrait request, and its bits that make it a face's.
const REQUEST: u16 = 0x0D75;
const FACE_REQUEST: u8 = 0x60;
/// Of those bits, the one alone that makes it a battle's or a dialogue's request (`$Ax`).
const BATTLE_REQUEST: u8 = 0x20;
/// The character the override of `00:8A69` leaves alone, and one the level-up check's compares let through.
const OWN_TABLE: u8 = 11;
const LEVELLING: u8 = 0;
/// A character id the level-up check leaves out (`03:8435`).
const LEFT_OUT: u8 = 0x0C;

/// The hook entries of the cast: all `Patch`.
pub(super) fn hook_entries() -> Vec<HookEntry> {
    let patch = |name: &str, key: u32, func: RoutineFn| HookEntry {
        name: name.to_owned(),
        key,
        mode: HookMode::Patch,
        action: HookAction::Routine { func, ret: ReturnKind::Rtl },
        entry_m8: None,
        entry_x8: None,
        flags_mask: 0,
        verify_sample: 1,
        cycles: Some(0),
        bound: None,
        budget_frames: None,
    };
    vec![
        patch("mod_cast_name", NAME_KEY, name_wrapper),
        patch("mod_cast_unit", UNIT_KEY, unit_wrapper),
        patch("mod_cast_override", OVERRIDE_KEY, override_wrapper),
        patch("mod_cast_level_up", LEVEL_UP_KEY, level_up_wrapper),
        patch("mod_cast_bp_carry", BP_CARRY_KEY, bp_carry_wrapper),
        patch("mod_cast_face", FACE_KEY, face_wrapper),
        patch("mod_battle_face", BATTLE_FACE_KEY, battle_face_wrapper),
        patch("mod_party_face_row", PARTY_ROW_KEY, party_row_wrapper),
        patch("mod_party_face_window", PARTY_PICTURE_KEYS[0], |ctx| {
            party_picture_wrapper(ctx, PARTY_PICTURE_KEYS[0]);
        }),
        patch("mod_party_face_battle", PARTY_PICTURE_KEYS[1], |ctx| {
            party_picture_wrapper(ctx, PARTY_PICTURE_KEYS[1]);
        }),
        patch("mod_party_face_palette", PARTY_PALETTE_KEY, party_palette_wrapper),
        patch("mod_face_palette_c0", FACE_PALETTE_KEYS[0], |ctx| {
            face_palette_wrapper(ctx, FACE_PALETTE_KEYS[0]);
        }),
        patch("mod_face_palette_a0", FACE_PALETTE_KEYS[1], |ctx| {
            face_palette_wrapper(ctx, FACE_PALETTE_KEYS[1]);
        }),
    ]
}

/// The cast item of `character` in the image, when the session's chapter casts the slot.
fn slot_of(ctx: &Ctx<'_>, character: u16) -> Option<u32> {
    (character < CHARACTERS).then(|| overlay(ctx, Family::Cast, character)).flatten()
}

/// Whether the session's chapter casts the slot of `character`.
pub(super) fn is_cast(ctx: &Ctx<'_>, character: u8) -> bool {
    slot_of(ctx, u16::from(character)).is_some()
}

/// [`NAME_KEY`]: the name of a cast slot, from its cast item (past the unit id): its pointer at `$00..$02` and in A.
fn name_wrapper(ctx: &mut Ctx<'_>) {
    let character = ctx.y() / 2;
    let shop =
        (character == SHOP_KEEPER_NAME && !in_battle(ctx)).then(|| shops::name_at(ctx)).flatten();
    if let Some(name) = shop.or_else(|| slot_of(ctx, character).map(|item| item + 1)) {
        ctx.write_dp16(0x00, name as u16);
        ctx.write_dp8(0x02, (name >> 16) as u8);
        ctx.set_a(name as u16);
    }
    ctx.resume_at(NAME_KEY);
}

/// The character id of the party record at `Y`.
fn record_character(ctx: &Ctx<'_>) -> u8 {
    ctx.peek_db8(PARTY_RECORDS.wrapping_add(ctx.y()).wrapping_add(RECORD_CHARACTER))
}

/// [`UNIT_KEY`]: the unit id of a cast slot.
fn unit_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(item) = slot_of(ctx, u16::from(record_character(ctx))) {
        let unit = ctx.peek8(item);
        ctx.set_al(unit);
    }
    ctx.resume_at(UNIT_KEY);
}

/// [`OVERRIDE_KEY`]: a cast slot is not given the stats of unit row `id + 26`.
fn override_wrapper(ctx: &mut Ctx<'_>) {
    if is_cast(ctx, record_character(ctx)) {
        ctx.set_al(OWN_TABLE);
    }
    ctx.resume_at(OVERRIDE_KEY);
}

/// [`LEVEL_UP_KEY`]: a cast slot is not left out of the level-up check, and a guest of a battle (`battle.guest`) is.
fn level_up_wrapper(ctx: &mut Ctx<'_>) {
    let character = record_character(ctx);
    if let Some(id) = level_up_id(character, is_cast(ctx, character)) {
        ctx.set_al(id);
    }
    ctx.resume_at(LEVEL_UP_KEY);
}

/// The character id the level-up check compares in place of `character`'s: one it levels for a cast slot, one it leaves
/// out ([`LEFT_OUT`], as the original's 12) for a guest, whose id is past every table; `None` keeps the id.
fn level_up_id(character: u8, cast: bool) -> Option<u8> {
    if character == GUEST_CHARACTER { Some(LEFT_OUT) } else { cast.then_some(LEVELLING) }
}

/// [`BATTLE_FACE_KEY`]: the portrait of a new unit with a face of its own is asked for by its own id.
fn battle_face_wrapper(ctx: &mut Ctx<'_>) {
    let side = if ctx.y() == 0 { 0 } else { SIDE_LEN };
    let unit = u16::from(ctx.peek_db8(SIDE_UNIT + side));
    if i64::from(unit) >= ssd_mod::tables::ORIGINAL_UNITS
        && overlay(ctx, Family::Face, unit).is_some()
        && let Some(item) = overlay(ctx, Family::Unit, unit)
        && ctx.peek8(item + UNIT_SPRITE_AT) == ctx.al()
    {
        ctx.set_al(unit as u8);
        ctx.resume_at(BATTLE_FACE_STORE);
    } else {
        ctx.resume_at(BATTLE_FACE_KEY);
    }
}

/// [`BP_CARRY_KEY`]: the carry of a level's BP goes to the high part of the member's wide BP.
fn bp_carry_wrapper(ctx: &mut Ctx<'_>) {
    let offset = ctx.x();
    if ctx.c() && offset < PARTY_LEN {
        let record = 0x7E_0000 | u32::from(PARTY_RECORDS.wrapping_add(offset));
        let bp = super::levels::wide_bp(ctx, record) + (1 << 24);
        super::levels::set_wide_bp(ctx, record, bp);
    }
    ctx.resume_at(BP_CARRY_KEY);
}

/// The face a request of face `index` is drawn with, when it is not `index` itself: a cast unit's slot's face, or the
/// face a new unit borrows ([`borrowed_face`]). A battle's request (`battle`) of an index the pack has a face for is
/// drawn with that face.
fn drawn_face(ctx: &Ctx<'_>, index: u16, battle: bool) -> Option<u8> {
    if battle && overlay(ctx, Family::Face, index).is_some() {
        return None;
    }
    match overlay(ctx, Family::CastFace, index) {
        Some(item) => Some(ctx.peek8(item)),
        None => borrowed_face(ctx, index),
    }
}

/// The face a pack shop draws instead of the portrait of the original's shop window.
fn keeper_portrait(ctx: &Ctx<'_>, index: u16, battle: bool) -> Option<u8> {
    if index != SHOP_PORTRAIT || battle {
        return None;
    }
    shops::portrait(ctx)
}

/// [`FACE_KEY`]: a unit of the cast is portrayed by its slot's face, and a new unit without a picture for its index by the
/// face of the unit it borrows its sprite from. A is the face index.
fn face_wrapper(ctx: &mut Ctx<'_>) {
    let kind = ctx.peek_db8(REQUEST) & FACE_REQUEST;
    let battle = kind == BATTLE_REQUEST || in_battle(ctx);
    if kind != 0 {
        let index = u16::from(ctx.a() as u8);
        if let Some(face) = keeper_portrait(ctx, index, in_battle(ctx)) {
            ctx.set_al(face);
        } else if let Some(face) = drawn_face(ctx, index, battle) {
            ctx.set_al(face);
        }
    }
    ctx.resume_at(FACE_KEY);
}

/// The pointer of the palette face `index` is drawn in, when `drawn` is the face it is drawn with ([`drawn_face`]) and
/// the ROM's word for `index` is not it: the row a pack face's tiles are derived in, or another face's word.
fn palette_of(ctx: &Ctx<'_>, index: u16, drawn: Option<u8>) -> Option<u16> {
    let face = drawn.map_or(index, u16::from);
    let at = if overlay(ctx, Family::Face, face).is_some() {
        OBJECT_PALETTES + 2 * ssd_mod::derive::FACE_PALETTE_OBJECT as u32
    } else {
        FACE_PALETTES + 2 * u32::from(drawn?)
    };
    Some(u16::from_le_bytes([ctx.peek8(at), ctx.peek8(at + 1)]))
}

/// [`FACE_PALETTE_KEYS`]: the palette of the face a request is drawn with, where the original's pointer is another
/// face's or past its table.
fn face_palette_wrapper(ctx: &mut Ctx<'_>, key: u32) {
    let battle = key == FACE_PALETTE_KEYS[1] || in_battle(ctx);
    let index = u16::from(ctx.peek8(PALETTE_FACE));
    let index = keeper_portrait(ctx, index, in_battle(ctx)).map_or(index, u16::from);
    let drawn = drawn_face(ctx, index, battle);
    if let Some(pointer) = palette_of(ctx, index, drawn) {
        let bytes = pointer.to_le_bytes();
        ctx.write8(PALETTE_POINTER, bytes[0]);
        ctx.write8(PALETTE_POINTER + 1, bytes[1]);
    }
    ctx.resume_at(key);
}

/// [`PARTY_ROW_KEY`]: the palette row of a party member's portrait is its face's, not its character slot's. A is the
/// character id, `Y` the record.
fn party_row_wrapper(ctx: &mut Ctx<'_>) {
    let character = ctx.al();
    if u16::from(character) < CHARACTERS {
        let record = PARTY_RECORDS.wrapping_add(ctx.y());
        let unit = u16::from(ctx.peek_db8(record + 1));
        let battle = in_battle(ctx);
        let face = drawn_face(ctx, unit, battle).map_or(unit, u16::from);
        if overlay(ctx, Family::Face, face).is_some() {
            ctx.set_al(SKIN_CHARACTER);
        } else if is_cast(ctx, character) {
            let word = |face: u16| ctx.peek8(FACE_PALETTES + 2 * u32::from(face));
            let green = word(face) == word(GREEN_FACE);
            ctx.set_al(if green { GREEN_CHARACTER } else { SKIN_CHARACTER });
        }
    }
    ctx.resume_at(PARTY_ROW_KEY);
}

/// Whether the game is in a battle ([`CONTEXT`]).
fn in_battle(ctx: &Ctx<'_>) -> bool {
    match ctx.peek_db8(CONTEXT) {
        0 => false,
        1 => true,
        _ => BATTLE_STATES.contains(&(ctx.peek_db8(STATE) & 0x7F)),
    }
}

/// [`PARTY_PICTURE_KEYS`]: the face whose picture is loaded for a party member. A is the record's unit.
fn party_picture_wrapper(ctx: &mut Ctx<'_>, key: u32) {
    let battle = in_battle(ctx);
    if let Some(face) = drawn_face(ctx, u16::from(ctx.al()), battle) {
        ctx.set_al(face);
    }
    ctx.resume_at(key);
}

/// [`PARTY_PALETTE_KEY`]: the palette of a party member's face in a battle. `Y` is twice the unit.
fn party_palette_wrapper(ctx: &mut Ctx<'_>) {
    let unit = ctx.y() / 2;
    let drawn = drawn_face(ctx, unit, true);
    if let Some(pointer) = palette_of(ctx, unit, drawn) {
        ctx.set_a(pointer);
    }
    ctx.resume_at(PARTY_PALETTE_KEY);
}

/// The face of a new unit that has none of its own: its `sprite_like`'s. `None` for an index the original's table holds,
/// one with a pack face, or one that is no pack unit.
fn borrowed_face(ctx: &Ctx<'_>, index: u16) -> Option<u8> {
    if i64::from(index) < ssd_mod::tables::ORIGINAL_UNITS
        || overlay(ctx, Family::Face, index).is_some()
    {
        return None;
    }
    let sprite = ctx.peek8(overlay(ctx, Family::Unit, index)? + UNIT_SPRITE_AT);
    (sprite != NO_SPRITE).then_some(sprite)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_guest_is_left_out_of_the_level_up_and_a_cast_slot_is_not() {
        assert_eq!(level_up_id(GUEST_CHARACTER, false), Some(LEFT_OUT));
        assert_eq!(level_up_id(9, true), Some(LEVELLING));
        assert_eq!(level_up_id(9, false), None);
        assert_eq!(level_up_id(0, false), None);
    }

    #[test]
    fn the_keys_are_the_instructions_named_in_the_documentation() {
        assert_eq!(NAME_KEY, 0x01_BC1E);
        assert_eq!(UNIT_KEY, 0x00_8AE1);
        assert_eq!(OVERRIDE_KEY, 0x00_8A75);
        assert_eq!(LEVEL_UP_KEY, 0x03_8429);
        assert_eq!(BP_CARRY_KEY, 0x00_8A22);
        assert_eq!(FACE_KEY, 0x01_C99B);
        assert_eq!(FACE_PALETTE_KEYS, [0x01_C8C3, 0x01_C8E0]);
        assert_eq!(BATTLE_FACE_KEY, 0x1D_85C1);
        assert_eq!(PARTY_ROW_KEY, 0x01_C785);
        assert_eq!(PARTY_PICTURE_KEYS, [0x01_C7DC, 0x00_8DB5]);
        assert_eq!(PARTY_PALETTE_KEY, 0x01_C7AD);
    }
}
