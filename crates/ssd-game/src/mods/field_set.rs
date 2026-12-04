//! The field sets of the pack maps (`ssd_mod::field_set`, `docs/mods/maps.md` "Field sets", the measured design in
//! `docs/re/data/field-tiles.md`): new field tiles, colours and collision for a map that names a set. Every hook declines
//! (`resume_at` its own key, nothing written) for a map without a set, so an original map runs the original's code.
//!
//! The keys, and what each does for a map with a set:
//!
//! - the header lookup (`00:8E26`, hooked by [`super::maps`]) calls [`point_table`], which points the metatile table
//!   (`$0707-$0709`, a 24-bit pointer the game writes from constants at `00:8C28` each time it loads a field map) at the
//!   set's table. The next load of an original map writes the constant again.
//! - `00:8C84`, the line after the upload of the field's tile set to VRAM `$3000` (the screen is blanked): the set's tiles
//!   are written over it through `$2115-$2119`. The upload runs again at each load of the field (a battle's return, a menu
//!   that reloads, `gomap`), so the tiles are restored each time.
//! - `01:84BE`, the walk attribute of a metatile's quarter, just after the game has loaded it from `06:E035` (the index
//!   is `X`, the quarter, not the cell word): the byte comes from the set's walk table at `X`.
//! - `01:8464`, the ground byte of a metatile, just after the load from `01:86D8` (`X` is the metatile number).
//! - `00:88D4`, the end of the background palette copy (`00:88AE`): the set's 128 bytes replace the rows 2 to 5 in the
//!   shadow `$0240-$02BF`. A battle's background colours end there too (they enter at `00:88C5`) and are left alone: `X`
//!   tells the two copies apart.
//!
//! - `06:EBC1`, the game's row-4 palette animation (called every frame from the field and the scenes): on a map whose music
//!   byte has bit 7 clear (the outdoor maps `0, 1, 5, 7, 9, 11, 16, ...`) it copies a whole row of 16 colours, one of four
//!   frames, over `$0280-$029F` every 8th frame. Colours 1, 11 and 12 are the ones that differ between its frames. A map with a
//!   set takes the palette's row 4 from the set, so the routine returns at once for it: the cycle is off and all 15 colours of
//!   row 4 belong to the set. A map without a set keeps it.

use super::maps::{is_pack, slot};
use super::redirect::overlay;
use ssd_mod::Family;
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind, RoutineFn};

/// `00:8C84`: the `JSL $008DAC` after the field's tile set has gone to VRAM (any accumulator width: the hook leaves the
/// registers alone).
pub(super) const TILES_KEY: u32 = 0x00_8C84;
/// `01:84BE`: the `STA $0D88` that stores the walk attribute just loaded (8-bit accumulator, `X` the quarter).
pub(super) const WALK_KEY: u32 = 0x01_84BE;
/// `01:8464`: the `STA $0736` that stores the ground byte just loaded (8-bit accumulator, `X` the metatile number).
pub(super) const GROUND_KEY: u32 = 0x01_8464;
/// `00:88D4`: the `INC $0715` that ends the background palette copy of `00:88AE` (8-bit accumulator).
pub(super) const PALETTE_KEY: u32 = 0x00_88D4;

/// `06:EBC1`, the entry of the row-4 palette animation (a whole routine that returns with RTL).
pub(super) const CYCLE_KEY: u32 = 0x06_EBC1;

/// Work RAM: the map id, the town flag (bit 7 a town screen), the metatile table's 24-bit pointer, the shadow of the
/// palette rows 2 to 5 and the length of the field's tile upload (a direct page word, `$89`).
const MAP_ID: u32 = 0x7E_01A0;
const TOWN_FLAGS: u32 = 0x7E_01A1;
const TABLE_POINTER: u32 = 0x7E_0707;
const PALETTE_SHADOW: u32 = 0x7E_0240;
const UPLOAD_LENGTH: u16 = 0x89;
/// The metatile table the game writes at each load (`09:EFB0`).
const ORIGINAL_TABLE: u32 = 0x09_EFB0;
/// The PPU's VRAM port (`$2115` the increment mode, `$2116` the word address, `$2118` and `$2119` the data) and where the
/// field's tile set starts: word `$3000`.
const VRAM_MODE: u32 = 0x00_2115;
const VRAM_ADDRESS: u32 = 0x00_2116;
const VRAM_DATA: u32 = 0x00_2118;
const TILES_AT: u16 = 0x3000;
/// A set's tiles are at most 512 (`$3000-$4FFF`): the count the data may hold.
const MAX_TILES: u32 = ssd_mod::field_set::MAX_TILES as u32;
/// The bytes of the palette rows 2 to 5.
const PALETTE_LEN: u32 = 128;
/// `X` where the field's copy ends (it starts at `$00BE`, the rows 2 to 5). The loop of `00:88C5` is shared: a battle
/// copies its background's colours with it, to the rows 4 and 5 (`X` from `$00FE`).
const FIELD_COPY_END: u16 = 0x003E;

/// The data of the set the current map names, `None` for an original map, a map without a set, and a town screen.
fn set_data(ctx: &Ctx<'_>, family: Family) -> Option<u32> {
    let map = ctx.peek8(MAP_ID);
    if !is_pack(map) || ctx.peek8(TOWN_FLAGS) & 0x80 != 0 {
        return None;
    }
    let number = overlay(ctx, Family::MapFieldSet, slot(map)).map(|at| ctx.peek8(at))?;
    overlay(ctx, family, u16::from(number))
}

/// The header lookup of pack map `map` (`00:8E26`): a map with a set has the metatile table pointer at the set's table, a pack
/// map without one at the original's (the game writes it at each load, so this only makes it certain).
pub(super) fn point_table(ctx: &mut Ctx<'_>, map: u8) {
    let table = overlay(ctx, Family::MapFieldSet, slot(map))
        .map(|at| ctx.peek8(at))
        .and_then(|number| overlay(ctx, Family::FieldSetMetatiles, u16::from(number)))
        .unwrap_or(ORIGINAL_TABLE);
    for (k, byte) in pointer_bytes(table).into_iter().enumerate() {
        ctx.write8(TABLE_POINTER + k as u32, byte);
    }
}

/// The three bytes of a 24-bit bus address, low byte first.
fn pointer_bytes(address: u32) -> [u8; 3] {
    [address as u8, (address >> 8) as u8, (address >> 16) as u8]
}

/// `00:8C84`: the set's tiles go to VRAM over the original's.
fn tiles_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(data) = set_data(ctx, Family::FieldSetTiles) {
        upload(ctx, data);
    }
    ctx.resume_at(TILES_KEY);
}

/// Writes the tiles at `data` (a 16-bit count, then 32 bytes a tile) to VRAM `$3000`, and leaves the VRAM address where the
/// original upload left it (after the field's whole tile set).
fn upload(ctx: &mut Ctx<'_>, data: u32) {
    let count = u32::from(ctx.peek16(data)).min(MAX_TILES);
    ctx.write8(VRAM_MODE, 0x80);
    ctx.write16(VRAM_ADDRESS, TILES_AT);
    for word in 0..count * 16 {
        let at = data + 2 + 2 * word;
        // Low byte to `$2118`, high byte to `$2119`, which steps the address (mode `$80`).
        ctx.write8(VRAM_DATA, ctx.peek8(at));
        ctx.write8(VRAM_DATA + 1, ctx.peek8(at + 1));
    }
    let after = TILES_AT.wrapping_add(ctx.peek_dp16(UPLOAD_LENGTH) / 2);
    ctx.write16(VRAM_ADDRESS, after);
}

/// `01:84BE`: the walk attribute of the quarter `X` from the set's table.
fn walk_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(table) = set_data(ctx, Family::FieldSetWalk) {
        let value = ctx.peek8(table + u32::from(ctx.x()));
        ctx.set_al(value);
        // The branch after the store tests the flags of the load.
        ctx.set_nz8(value);
    }
    ctx.resume_at(WALK_KEY);
}

/// `01:8464`: the ground byte of metatile `X` from the set's table.
fn ground_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(table) = set_data(ctx, Family::FieldSetGround) {
        let value = ctx.peek8(table + u32::from(ctx.x()));
        ctx.set_al(value);
    }
    ctx.resume_at(GROUND_KEY);
}

/// `00:88D4`: the set's palette rows over the ones the field's copy just wrote.
fn palette_wrapper(ctx: &mut Ctx<'_>) {
    if ctx.x() == FIELD_COPY_END
        && let Some(palette) = set_data(ctx, Family::FieldSetPalette)
    {
        for k in 0..PALETTE_LEN {
            let byte = ctx.peek8(palette + k);
            ctx.write8(PALETTE_SHADOW + k, byte);
        }
    }
    ctx.resume_at(PALETTE_KEY);
}

/// `06:EBC1`: a map with a set has no palette animation; any other map runs the original's.
fn cycle_wrapper(ctx: &mut Ctx<'_>) {
    if set_data(ctx, Family::FieldSetPalette).is_some() {
        return;
    }
    ctx.resume_at(CYCLE_KEY);
}

/// The hook entries of the sets. `entry_m8` is the width the key is reached with, for the ones that use the accumulator.
#[must_use]
pub(super) fn hook_entries() -> Vec<HookEntry> {
    let entry = |name: &str, key: u32, func: RoutineFn, m8: Option<bool>| HookEntry {
        name: name.to_owned(),
        key,
        mode: HookMode::Patch,
        action: HookAction::Routine { func, ret: ReturnKind::Rtl },
        entry_m8: m8,
        entry_x8: None,
        flags_mask: 0,
        verify_sample: 1,
        cycles: Some(0),
        bound: None,
        budget_frames: None,
    };
    vec![
        entry("mod_field_set_tiles", TILES_KEY, tiles_wrapper, None),
        entry("mod_field_set_walk", WALK_KEY, walk_wrapper, Some(true)),
        entry("mod_field_set_ground", GROUND_KEY, ground_wrapper, Some(true)),
        entry("mod_field_set_palette", PALETTE_KEY, palette_wrapper, Some(true)),
        entry("mod_field_set_cycle", CYCLE_KEY, cycle_wrapper, None),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pointer_is_low_byte_first_and_the_bank_last() {
        assert_eq!(pointer_bytes(ORIGINAL_TABLE), [0xB0, 0xEF, 0x09]);
    }

    #[test]
    fn the_keys_are_the_addresses_the_disassembly_gave_and_distinct() {
        assert_eq!(
            [TILES_KEY, WALK_KEY, GROUND_KEY, PALETTE_KEY],
            [0x00_8C84, 0x01_84BE, 0x01_8464, 0x00_88D4]
        );
        let names: Vec<_> = hook_entries().into_iter().map(|entry| entry.key).collect();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len());
    }
}
