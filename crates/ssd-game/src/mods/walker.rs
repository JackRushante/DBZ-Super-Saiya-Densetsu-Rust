//! The walking figure of a pack with `leader_walks` (`ssd_mod::feature`): the first fighter of the party, in place of the
//! figure the map names (`docs/mods/features.md`).
//!
//! The game has three walking figures, so the feature names for each character which of them stands for him; a pack's art
//! then redraws that figure while the character leads (the pose condition `leader N`). The choice is made at every map
//! load, with the byte the original's own scenes use for it (`$01D4`, `docs/re/data/scenes.md`), and again on the free
//! field when the first fighter has changed since (the Order screen, a scene's `join` or `leave`): the figure's tiles go
//! to VRAM through the original's own VBlank queue, and its colours with the next NMI. A map load writes the tiles with
//! the screen off; the field's `VBlank` is too short for a large figure (Goku's `$C00` bytes, Piccolo's `$11A0`: what is
//! over is dropped, the flight's tiles among it), so they go a part a `VBlank`.

use super::redirect::overlay;
use super::scene_ext::Cpu;
use super::state::WALKER_PART_AT;
use super::triggers::party_free;
use ssd_mod::Family;
use ssd_mod::feature::LEADER_WALKS;
use ssd_oracle::{Ctx, ReturnKind};

/// The characters the feature names.
const CHARACTERS: usize = 10;
/// The party's first record: its flags (`$C0` and up: in use) and its character.
const LEADER_FLAGS: u32 = 0x7E_0B00;
const LEADER_CHARACTER: u32 = 0x7E_0B1C;
const IN_USE: u8 = 0xC0;
/// The walking figure's set and its mirror (`00:877E`), and the byte that holds a figure for every map load.
const WALKER_SET: u32 = 0x7E_01D2;
const WALKER_SET_MIRROR: u32 = 0x7E_01E2;
const WALKER_HOLD: u32 = 0x7E_01D4;
const HOLD: u8 = 0x80;
/// The game's walking figures.
const FIGURES: u8 = 3;
/// A tile set's list of pieces (`02:8302`, in bank 2, ended by `$FF`), the pieces' table (`02:83C4`) and the bank of
/// their compressed tiles; the original's decoder and bitplane regroup (`$83..$85` the source, `$89` the size they give).
const SET_LISTS: u32 = 0x02_8302;
const PIECE_BANK: u32 = 0x02_0000;
const PIECES: u32 = 0x02_83C4;
const LIST_END: u8 = 0xFF;
const TILE_BANK: u8 = 0x0F;
const DECODE: u32 = 0x00_C559;
const REGROUP: u32 = 0x00_C68C;
/// The direct page the two routines and their callers use as scratch.
const SCRATCH: [std::ops::Range<u32>; 2] = [0x00..0x24, 0x83..0xA4];
const WORK_RAM: u32 = 0x7E_0000;
/// The VBlank queue (`00:8370` drains it): records of 8 bytes, a first byte with bit 7 set is a DMA to do.
const QUEUE: u32 = 0x7E_0800;
const QUEUE_RECORDS: u32 = 32;
const VMAIN_BY_WORD: u8 = 0x80;
/// Where the decompression leaves the tiles, and the bank of it.
const BUFFER: u16 = 0x9000;
const BUFFER_BANK: u8 = 0x7E;
/// The bytes of a figure's tiles one `VBlank` of the field takes with room to spare.
const PART: u16 = 0x600;
/// Says the byte after it is a half loaded figure's (the power-on fill of work RAM is random): the figure in its low
/// bits, the parts already queued in its high ones.
const PART_TAG: u8 = 0x5A;
/// The palette sets' pointers, the sprite half of the CGRAM shadow, and the byte that has the NMI copy it.
const PALETTE_POINTERS: u32 = 0x06_F945;
const SPRITE_PALETTES: u32 = 0x7E_0300;
const PALETTES_CHANGED: u32 = 0x7E_0715;

/// What `$01D4` takes for the character of the first record: `$80` and the figure. `None` for a record not in use, a
/// character the feature does not name, or a byte that is no figure: the map's choice stays.
fn figure_of(sets: &[u8; CHARACTERS], flags: u8, character: u8) -> Option<u8> {
    let figure = *sets.get(usize::from(character))?;
    (flags >= IN_USE && figure < 3).then_some(HOLD | figure)
}

/// The figure of the first record when the feature is on and names one.
fn wanted(ctx: &mut Ctx<'_>) -> Option<u8> {
    let at = overlay(ctx, Family::Feature, LEADER_WALKS)?;
    let sets = std::array::from_fn(|character| ctx.peek8(at + character as u32));
    figure_of(&sets, ctx.peek8(LEADER_FLAGS), ctx.peek8(LEADER_CHARACTER))
}

/// Makes `held` the figure the game draws: the set, its mirror and the byte the next map load reads.
fn hold(ctx: &mut Ctx<'_>, held: u8) {
    ctx.write8(WALKER_SET, held & !HOLD);
    ctx.write8(WALKER_SET_MIRROR, held & !HOLD);
    ctx.write8(WALKER_HOLD, held);
}

/// At the sprite sets of a map load (`00:87AE`): with the feature on, the first fighter's figure walks. The original reads
/// `$01D4` next and puts its figure over the map's, so the byte is written too.
pub(super) fn choose(ctx: &mut Ctx<'_>) {
    if let Some(held) = wanted(ctx) {
        hold(ctx, held);
    }
    // The load writes a figure whole: a half loaded one is forgotten.
    if ctx.peek8(WALKER_PART_AT) == PART_TAG {
        ctx.write8(WALKER_PART_AT, 0);
    }
}

/// Once a frame of the field, with the party free: a first fighter whose figure is not the one loaded (the party's order
/// changed without a map load) has it loaded now, a part a `VBlank`: the figure is held with its last part. While a part is
/// still queued, or the original's `VBlank` queue is full, the next frame tries again.
pub(super) fn follow(ctx: &mut Ctx<'_>) {
    if !ctx.m8() || !party_free(&Cpu(&mut *ctx)) {
        return;
    }
    let Some(held) = wanted(ctx) else {
        return;
    };
    let (old, new) = (ctx.peek8(WALKER_SET), held & !HOLD);
    let half = ctx.peek8(WALKER_PART_AT) == PART_TAG;
    if (old == new && !half) || old >= FIGURES {
        return;
    }
    if queued(ctx) {
        return;
    }
    let Some(record) = free_record(ctx) else {
        return;
    };
    let piece = own_piece(ctx, new);
    let Some(size) = decompress(ctx, piece) else {
        return;
    };
    let done = parts_done(ctx.peek8(WALKER_PART_AT), ctx.peek8(WALKER_PART_AT + 1), new);
    let (from, len) = part(size, done);
    queue(ctx, record, piece, from, len);
    if from + len < size {
        ctx.write8(WALKER_PART_AT, PART_TAG);
        ctx.write8(WALKER_PART_AT + 1, new | (done + 1) << 4);
        return;
    }
    ctx.write8(WALKER_PART_AT, 0);
    colours(ctx, new);
    hold(ctx, held);
}

/// The parts of figure `new` already queued, from the two bytes kept; none for another figure's.
fn parts_done(tag: u8, kept: u8, new: u8) -> u8 {
    if tag == PART_TAG && kept & 0x0F == new { kept >> 4 } else { 0 }
}

/// The part of `size` bytes of tiles after `done` of them: where it starts and its length.
fn part(size: u16, done: u8) -> (u16, u16) {
    let from = (u16::from(done) * PART).min(size);
    (from, (size - from).min(PART))
}

/// Whether a record of the `VBlank` queue still has to copy from the decompression's buffer: a part not yet in VRAM, which
/// a new decompression would write over.
fn queued(ctx: &Ctx<'_>) -> bool {
    (0..QUEUE_RECORDS).map(|i| QUEUE + 8 * i).any(|at| {
        ctx.peek8(at) >= 0x80
            && ctx.peek8(at + 5) == BUFFER_BANK
            && ctx.peek8(at + 4) & 0xF0 == BUFFER.to_le_bytes()[1]
    })
}

/// The word at a ROM or work RAM address, without the bus's side effects.
fn peek16(ctx: &Ctx<'_>, at: u32) -> u16 {
    u16::from_le_bytes([ctx.peek8(at), ctx.peek8(at + 1)])
}

/// The piece of a figure's tile set that is its own: the last of its list (the one before it, which all three share, is
/// in VRAM already). Gives its row of `02:83C4`: the source in bank `$0F` and the VRAM word address.
fn own_piece(ctx: &Ctx<'_>, set: u8) -> u32 {
    let mut at = PIECE_BANK | u32::from(peek16(ctx, SET_LISTS + 2 * u32::from(set)));
    while ctx.peek8(at + 1) != LIST_END {
        at += 1;
    }
    PIECES + 4 * u32::from(ctx.peek8(at))
}

/// The first free record of the VBlank queue.
fn free_record(ctx: &Ctx<'_>) -> Option<u32> {
    (0..QUEUE_RECORDS).map(|i| QUEUE + 8 * i).find(|&at| ctx.peek8(at) < 0x80)
}

/// Decompresses a piece to `$7E:9000` with the original's own two routines (`00:87F9` calls them the same way), the
/// direct page's bytes they use and the registers put back as they were. Gives the size, `None` when a call failed.
fn decompress(ctx: &mut Ctx<'_>, piece: u32) -> Option<u16> {
    let registers = ctx.registers();
    let page = u32::from(ctx.d());
    let saved: Vec<(u32, u8)> = SCRATCH
        .into_iter()
        .flatten()
        .map(|at| (page + at, ctx.peek8(WORK_RAM + page + at)))
        .collect();
    let source = peek16(ctx, piece);
    ctx.write8(WORK_RAM + page + 0x83, source.to_le_bytes()[0]);
    ctx.write8(WORK_RAM + page + 0x84, source.to_le_bytes()[1]);
    ctx.write8(WORK_RAM + page + 0x85, TILE_BANK);
    let done = ctx.call_original(DECODE, ReturnKind::Rtl).is_ok()
        && ctx.call_original(REGROUP, ReturnKind::Rtl).is_ok();
    let size = peek16(ctx, WORK_RAM + page + 0x89);
    for (at, value) in saved {
        ctx.write8(WORK_RAM + at, value);
    }
    ctx.set_registers(registers);
    done.then_some(size)
}

/// Queues the DMA of `len` bytes of the decompressed piece from byte `from` to their place in VRAM; the byte that makes
/// the record live is written last.
fn queue(ctx: &mut Ctx<'_>, record: u32, piece: u32, from: u16, len: u16) {
    let vram = (peek16(ctx, piece + 2) + from / 2).to_le_bytes();
    let source = (BUFFER + from).to_le_bytes();
    let size = len.to_le_bytes();
    let bytes = [vram[0], vram[1], source[0], source[1], BUFFER_BANK, size[0], size[1]];
    for (at, byte) in (record + 1..).zip(bytes) {
        ctx.write8(at, byte);
    }
    ctx.write8(record, VMAIN_BY_WORD);
}

/// The figure's own colours, the second half of its palette set (`06:F945`), into the sprite palettes `00:8921` fills,
/// for the NMI to upload.
fn colours(ctx: &mut Ctx<'_>, set: u8) {
    let at = PALETTE_POINTERS + 3 * u32::from(set);
    let row = u32::from(peek16(ctx, at)) | u32::from(ctx.peek8(at + 2)) << 16;
    for i in 0x80..0x100 {
        let byte = ctx.peek8(row + i);
        ctx.write8(SPRITE_PALETTES + i, byte);
    }
    ctx.write8(PALETTES_CHANGED, 1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_figure_larger_than_a_part_goes_in_several() {
        assert_eq!(part(0xC00, 0), (0, 0x600));
        assert_eq!(part(0xC00, 1), (0x600, 0x600));
        assert_eq!(part(0x11A0, 2), (0xC00, 0x5A0));
        assert_eq!(part(0x500, 0), (0, 0x500));
    }

    #[test]
    fn another_figures_parts_do_not_count() {
        assert_eq!(parts_done(PART_TAG, 0x12, 2), 1);
        assert_eq!(parts_done(PART_TAG, 0x12, 0), 0);
        assert_eq!(parts_done(0, 0x12, 2), 0);
    }

    /// Goku, Gohan and Piccolo walk as themselves; Vegeta (7) as Piccolo's figure.
    const SETS: [u8; CHARACTERS] = [0, 1, 2, 1, 0, 1, 0, 2, 2, 0];

    #[test]
    fn the_first_member_in_use_names_the_figure() {
        assert_eq!(figure_of(&SETS, 0xC0, 1), Some(0x81));
        assert_eq!(figure_of(&SETS, 0xC0, 7), Some(0x82));
        assert_eq!(figure_of(&SETS, 0xC0, 0), Some(0x80));
    }

    #[test]
    fn an_empty_record_or_an_unknown_character_leaves_the_maps_figure() {
        assert_eq!(figure_of(&SETS, 0x00, 1), None);
        assert_eq!(figure_of(&SETS, 0xC0, 10), None);
    }

    #[test]
    fn a_byte_that_is_no_figure_is_refused() {
        let mut sets = SETS;
        sets[1] = 3;
        assert_eq!(figure_of(&sets, 0xC0, 1), None);
    }
}
