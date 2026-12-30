//! The widths of the game's own arithmetic, kept for the numbers the data packs make larger (`docs/mods/free-progression.md`,
//! "HP and KI of 16 bits"): HP and KI go up to 65,535 and a BP past 24 bits is kept in the mod state (`state`), and the
//! original's code was written for neither. All are `Patch` hooks, and each leaves the original alone until a number is past
//! what the original's own code holds, so a game without a pack runs as it did.
//!
//! - **16-bit additions** of the healing objects, the stat objects and the level-ups saturate at 65,535 instead of wrapping.
//! - **The enemy's HP bar** (`01:AFE4`) multiplies the maximum by eight in 16 bits: from a maximum of 8,192 on it is
//!   computed here.
//! - **The form changes and the power-up** (`05:A54A`, `05:A622`, `05:A727`) compute a wide BP in 40 bits.
//! - **The battle's BP tests** read the low 24 bits only: with a high part they are made on the whole BP. Two go wrong
//!   before that: the pick of the strongest member judges by the sign of a 24-bit difference (wrong from a difference of
//!   8,388,608 on), and the escape test doubles the enemies' sum twice in 24 bits.
//! - **The BP objects and the level wish** add on the low 24 bits (`01:DF13`, which also stops at 9,999,999; `01:E49F` and
//!   `01:E4AE`): the boost of King Kai's and Guru's objects is made on the whole BP (with a level cap `party_boosts` does it,
//!   at `01:DF8A`), the wish's two sums carry into the high
//!   parts, and the count-up `01:E547` ends at its target when its next step would pass 24 bits.
//! - **The scouter's reading** counts up to a 24-bit BP and breaks the scouter past 21,999 or 299,999 (by the scouter),
//!   a limit of the story's own enemies, which is left to them. An enemy of a data pack, or one with a wide BP, is read
//!   whole: the scouter does not break on it (`01:E709`), and a wide BP counts up with its high byte in the mod state
//!   (`01:E6BD`), in no longer than the original's largest reading takes. The HD writes the count over the original's six
//!   digits ([`scouter_reading`]).

use super::levels::{make_block_live, set_wide_bp, wide_bp};
use super::progression::level_cap;
use super::redirect::overlay;
use super::state::{
    BLOCK, ENEMY_HIGH, ENEMY_SLOTS, MARKER, MARKER_AT, PARTY_SLOTS, SCOUTER_HIGH, enemy_record,
    party_record, record_high, side_record, snapshot_high, split,
};
use super::wide_numbers::record_bp;
use ssd_mod::Family;
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind, RoutineFn};

/// The instruction after each 16-bit `ADC` on HP or KI: carry set is a sum past 65,535.
pub(super) const ADD_KEYS: [u32; 10] = [
    0x01_DD3D, 0x01_DE32, 0x01_DE68, 0x01_DEB9, 0x01_DEEF, 0x01_E4E7, 0x01_E502, 0x01_E46D,
    0x00_89F4, 0x03_857C,
];
/// The store of the high byte of an 8-bit two-step addition to the first member's maximum KI.
pub(super) const ADD_BYTES_KEY: u32 = 0x05_9345;
const FIRST_MAX_KI: u32 = 0x7E_0B0C;
/// `01:AFE4`: the pixels of an enemy's HP bar; `01:B03C`: where its four tiles are drawn from `$00`.
pub(super) const BAR_KEY: u32 = 0x01_AFE4;
const BAR_DRAW: u32 = 0x01_B03C;
const BAR_PIXELS: u32 = 32;
/// The smallest maximum whose eightfold does not fit 16 bits.
const BAR_OVERFLOW: u16 = 8_192;
/// The form changes (a tenth, and ten times) and the power-up, and where each has written the BP.
pub(super) const TENTH: (u32, u32) = (0x05_A548, 0x05_A57D);
pub(super) const TENFOLD: (u32, u32) = (0x05_A620, 0x05_A64C);
pub(super) const POWER_UP: (u32, u32) = (0x05_A725, 0x05_A768);
/// The unit whose power-up adds a quarter in place of a half.
const QUARTER_UNIT: u8 = 0x2F;
/// The largest 24-bit BP, and the largest the mod state keeps.
pub(super) const BP24: u64 = 0xFF_FFFF;
pub(super) const BP40: u64 = (1 << 40) - 1;

/// The ends of the party's and the enemies' BP sums (`03:8050`, `03:8084`): the sum is at `$00`.
pub(super) const PARTY_SUM_KEY: u32 = 0x03_807F;
pub(super) const ENEMY_SUM_KEY: u32 = 0x03_80B4;
/// The pick of the member with the largest BP, the Auto choice, Gohan's rage (the party's product and each enemy), the
/// counter-attack's chance, the test of both sides from 10,000 on and the copy of a member into an enemy's slot.
pub(super) const LARGEST: (u32, u32) = (0x03_82C9, 0x03_82DA);
pub(super) const AUTO: (u32, u32) = (0x03_8D01, 0x03_8D10);
/// The same test before the Spirit Bomb.
pub(super) const AUTO_BOMB: (u32, u32) = (0x03_8D75, 0x03_8D84);
/// `03:80CA`: the threshold of the escape test from the two sides' sums, and where the threshold (in A) is used.
pub(super) const ESCAPE: (u32, u32) = (0x03_80CA, 0x03_8101);
/// From this BP on a difference of two does not keep its sign in 24 bits.
const SIGNED24: u64 = 1 << 23;
pub(super) const RAGE: (u32, u32) = (0x05_AC4D, 0x05_ACA0);
pub(super) const RAGE_ENEMY: (u32, u32) = (0x05_AC7B, 0x05_AC8C);
pub(super) const COUNTER: (u32, u32) = (0x05_BCF2, 0x05_BD05);
pub(super) const BOTH_SIDES: (u32, u32) = (0x05_DDD1, 0x05_DDF3);
pub(super) const COPY: (u32, u32) = (0x05_D389, 0x05_D3B6);

/// `01:DF87`: the end of the BP objects' first step (the member's offset in Y, what the BP grows by from `$00`, the target
/// of the count-up at `$0744`), and the member's flags that say which object it is.
pub(super) const BOOST_KEY: u32 = 0x01_DF87;
const GURU_FLAG: u8 = 0x04;
const BOOST_TARGET: u32 = 0x7E_0744;
/// The original's largest BP, where its boost stops.
const GAME_BP: u64 = 9_999_999;
/// `01:E4AB`: after the level wish's sum into the BP snapshot (X is three times the character), and `01:E4BE`: before the
/// store of the sum's high byte into the record (X the member's offset). Carry set is a sum past 24 bits.
pub(super) const WISH_SNAPSHOT_KEY: u32 = 0x01_E4AB;
pub(super) const WISH_BP_KEY: u32 = 0x01_E4BE;
/// `01:E568`: a step of the boost's count-up (the step at `$00`, the member in Y), and where it stores its target.
pub(super) const COUNT_UP: (u32, u32) = (0x01_E568, 0x01_E58E);
/// The scouter's count-up to an enemy's BP (the enemy's offset in Y, the count at `$0740`): `01:E6BD` adds a frame's step
/// to the count, after its beep, and `01:E709` breaks the scouter past its limit; `01:E70D` draws the reading.
pub(super) const SCOUTER_ADD: u32 = 0x01_E6BD;
pub(super) const SCOUTER_LIMIT: u32 = 0x01_E709;
const SCOUTER_DRAW: u32 = 0x01_E70D;
const SCOUTER_COUNT: u32 = 0x7E_0740;
const SCOUTER_HIGH_AT: u32 = BLOCK + SCOUTER_HIGH as u32;
const EFFECT_STEP: u32 = 0x7E_073C;
const SCOUTER_SOUND: u32 = 0x7E_0051;
/// The original's largest step a frame, and the frames its largest 24-bit reading takes.
const SCOUTER_STEP: u64 = 44_444;
const SCOUTER_FRAMES: u64 = 377;

fn bank7e(offset: u16) -> u32 {
    0x7E_0000 | u32::from(offset)
}

/// Whether the record's BP has a high part in the mod state.
fn wide(ctx: &Ctx<'_>, record: u32) -> bool {
    record_high(record).is_some() && record_bp(ctx, record) > BP24
}

/// Writes a BP of up to 40 bits to a party, enemy or side record.
pub(super) fn set_record_bp(ctx: &mut Ctx<'_>, record: u32, bp: u64) {
    let Some(offset) = record_high(record) else { return };
    let (low, high) = split(bp);
    ctx.write16(record + 7, (low & 0xFFFF) as u16);
    ctx.write8(record + 9, (low >> 16) as u8);
    if high != 0 {
        make_block_live(ctx);
    }
    if (0..4).all(|k| ctx.peek8(MARKER_AT + k) == MARKER[k as usize]) {
        ctx.write16(BLOCK + offset as u32, high);
    }
}

fn add_wrapper<const SITE: usize>(ctx: &mut Ctx<'_>) {
    if ctx.c() {
        ctx.set_a(0xFFFF);
    }
    ctx.resume_at(ADD_KEYS[SITE]);
}

fn add_bytes_wrapper(ctx: &mut Ctx<'_>) {
    if ctx.c() {
        ctx.set_al(0xFF);
        ctx.write8(FIRST_MAX_KI, 0xFF);
    }
    ctx.resume_at(ADD_BYTES_KEY);
}

/// The pixels of a HP bar: the original's `HP * 32 / maximum`, at least 1 and at most 31 below the maximum.
fn bar_pixels(hp: u16, maximum: u16) -> u16 {
    let pixels = u32::from(hp) * BAR_PIXELS / u32::from(maximum.max(1));
    let pixels = if hp < maximum { pixels.clamp(1, BAR_PIXELS - 1) } else { pixels };
    pixels.min(u32::from(u16::MAX)) as u16
}

fn bar_wrapper(ctx: &mut Ctx<'_>) {
    let offset = ctx.peek_dp16(0x22);
    let record = enemy_record(0) + u32::from(offset);
    let (hp, maximum) = (ctx.peek16(record + 3), ctx.peek16(record + 0x0A));
    if maximum < BAR_OVERFLOW {
        ctx.resume_at(BAR_KEY);
        return;
    }
    ctx.write_dp16(0, bar_pixels(hp, maximum));
    ctx.set_y(offset);
    ctx.resume_at(BAR_DRAW);
}

/// A form change or the power-up on the side record in Y, when its BP or the result is wide.
fn change_bp(ctx: &mut Ctx<'_>, (key, done): (u32, u32), change: fn(u64, u8) -> u64) {
    let record = bank7e(ctx.y());
    if record_high(record).is_none() {
        ctx.resume_at(key);
        return;
    }
    let old = record_bp(ctx, record);
    let new = change(old, ctx.peek8(record + 1)).min(BP40);
    if old <= BP24 && new <= BP24 {
        ctx.resume_at(key);
        return;
    }
    set_record_bp(ctx, record, new);
    ctx.resume_at(done);
}

fn tenth_wrapper(ctx: &mut Ctx<'_>) {
    change_bp(ctx, TENTH, |bp, _| bp / 10);
}

fn tenfold_wrapper(ctx: &mut Ctx<'_>) {
    change_bp(ctx, TENFOLD, |bp, _| bp.saturating_mul(10));
}

fn powered_up(bp: u64, unit: u8) -> u64 {
    bp + (bp >> if unit == QUARTER_UNIT { 2 } else { 1 })
}

fn power_up_wrapper(ctx: &mut Ctx<'_>) {
    change_bp(ctx, POWER_UP, powered_up);
}

/// The sum of the BP of the records that `counted` takes, saturated at 24 bits, when one of them is wide: what the
/// original added up holds their low parts only.
fn saturate_sum(ctx: &mut Ctx<'_>, record: fn(u32) -> u32, slots: u32, counted: fn(u8) -> bool) {
    let mut any = false;
    let mut sum = 0_u64;
    for at in (0..slots).map(record) {
        if counted(ctx.peek8(at)) {
            any |= wide(ctx, at);
            sum += record_bp(ctx, at);
        }
    }
    if any {
        let sum = sum.min(BP24) as u32;
        ctx.write_dp16(0, (sum & 0xFFFF) as u16);
        ctx.write_dp8(2, (sum >> 16) as u8);
    }
}

fn party_sum_wrapper(ctx: &mut Ctx<'_>) {
    saturate_sum(ctx, party_record, PARTY_SLOTS, |flags| flags & 0xC0 == 0xC0);
    ctx.resume_at(PARTY_SUM_KEY);
}

fn enemy_sum_wrapper(ctx: &mut Ctx<'_>) {
    saturate_sum(ctx, enemy_record, ENEMY_SLOTS, |flags| flags & 0x40 != 0);
    ctx.resume_at(ENEMY_SUM_KEY);
}

fn largest_wrapper(ctx: &mut Ctx<'_>) {
    let best = party_record(0) + u32::from(ctx.x());
    let next = party_record(0) + u32::from(ctx.y());
    if record_bp(ctx, best) < SIGNED24 && record_bp(ctx, next) < SIGNED24 {
        ctx.resume_at(LARGEST.0);
        return;
    }
    let smaller = record_bp(ctx, best) < record_bp(ctx, next);
    ctx.set_n(smaller);
    ctx.set_m8(true);
    ctx.resume_at(LARGEST.1);
}

/// A compare of two BPs that ends with the carry: set when `left` is at least `right`.
fn compare(ctx: &mut Ctx<'_>, (key, done): (u32, u32), left: u32, right: u32) {
    if !wide(ctx, left) && !wide(ctx, right) {
        ctx.resume_at(key);
        return;
    }
    let at_least = record_bp(ctx, left) >= record_bp(ctx, right);
    ctx.set_c(at_least);
    ctx.set_m8(true);
    ctx.resume_at(done);
}

fn auto_wrapper(ctx: &mut Ctx<'_>) {
    let party = party_record(0) + u32::from(ctx.y());
    let enemy = enemy_record(0) + u32::from(ctx.x());
    compare(ctx, AUTO, party, enemy);
}

fn auto_bomb_wrapper(ctx: &mut Ctx<'_>) {
    let party = party_record(0) + u32::from(ctx.y());
    let enemy = enemy_record(0) + u32::from(ctx.x());
    compare(ctx, AUTO_BOMB, party, enemy);
}

/// The original's escape threshold: by whether the party's BP is below the enemies', below twice theirs or below four
/// times theirs.
fn escape_threshold(party: u64, enemies: u64) -> u16 {
    if party < enemies {
        25
    } else if party < 2 * enemies {
        40
    } else if party < 4 * enemies {
        50
    } else {
        77
    }
}

fn escape_wrapper(ctx: &mut Ctx<'_>) {
    let sum = |ctx: &Ctx<'_>, record: fn(u32) -> u32, slots, counted: fn(u8) -> bool| -> u64 {
        (0..slots)
            .map(record)
            .filter(|&at| counted(ctx.peek8(at)))
            .map(|at| record_bp(ctx, at))
            .sum()
    };
    let party = sum(ctx, party_record, PARTY_SLOTS, |flags| flags & 0xC0 == 0xC0);
    let enemies = sum(ctx, enemy_record, ENEMY_SLOTS, |flags| flags & 0x40 != 0);
    if party <= BP24 && 4 * enemies <= BP24 {
        ctx.resume_at(ESCAPE.0);
        return;
    }
    ctx.set_a(escape_threshold(party, enemies));
    ctx.resume_at(ESCAPE.1);
}

fn counter_wrapper(ctx: &mut Ctx<'_>) {
    let party = party_record(0) + u32::from(ctx.x());
    let side = bank7e(ctx.y());
    compare(ctx, COUNTER, party, side);
}

/// A wide member is past what the rage test compares (ten times its BP does not fit 24 bits), as the original takes a
/// product that does not.
fn rage_wrapper(ctx: &mut Ctx<'_>) {
    let party = party_record(0) + u32::from(ctx.x());
    let to = if wide(ctx, party) { RAGE.1 } else { RAGE.0 };
    ctx.resume_at(to);
}

/// A wide enemy is above ten times a member that is not.
fn rage_enemy_wrapper(ctx: &mut Ctx<'_>) {
    let enemy = enemy_record(0) + u32::from(ctx.y());
    if !wide(ctx, enemy) {
        ctx.resume_at(RAGE_ENEMY.0);
        return;
    }
    ctx.set_c(true);
    ctx.resume_at(RAGE_ENEMY.1);
}

fn both_sides_wrapper(ctx: &mut Ctx<'_>) {
    let sides = [side_record(false), side_record(true)];
    if sides.iter().all(|&side| !wide(ctx, side)) {
        ctx.resume_at(BOTH_SIDES.0);
        return;
    }
    let both = sides.iter().all(|&side| record_bp(ctx, side) >= 10_000);
    ctx.set_c(both);
    ctx.set_m8(true);
    ctx.resume_at(BOTH_SIDES.1);
}

/// The copy of a wide member into an enemy's slot, with its BP less a quarter.
fn copy_wrapper(ctx: &mut Ctx<'_>) {
    let from = party_record(0) + u32::from(ctx.x());
    let to = bank7e(ctx.y());
    if !wide(ctx, from) || record_high(to).is_none() {
        ctx.resume_at(COPY.0);
        return;
    }
    let bp = record_bp(ctx, from);
    set_record_bp(ctx, to, bp - bp / 4);
    ctx.set_m8(true);
    ctx.resume_at(COPY.1);
}

/// The boosted BP: half again with Guru's object, a quarter more with King Kai's.
fn boosted(bp: u64, guru: bool) -> u64 {
    (bp + (bp >> if guru { 1 } else { 2 })).min(BP40)
}

/// The BP objects on a wide BP in a run without a level cap (with one, `party_boosts` gives the whole boost after this
/// step, and a second one here would be added on top). The count-up that follows moves the low 24 bits to the target: a
/// high part that changes is written here, with the low part.
fn boost_wrapper(ctx: &mut Ctx<'_>) {
    let record = party_record(0) + u32::from(ctx.y());
    let bp = wide_bp(ctx, record);
    if bp > GAME_BP && level_cap(ctx).is_none() {
        let new = boosted(bp, ctx.peek8(record) & GURU_FLAG != 0);
        let (low, high) = split(new);
        if u64::from(high) != bp >> 24 {
            set_wide_bp(ctx, record, new);
        }
        ctx.write16(BOOST_TARGET, (low & 0xFFFF) as u16);
        ctx.write8(BOOST_TARGET + 2, (low >> 16) as u8);
    }
    ctx.resume_at(BOOST_KEY);
}

fn wish_snapshot_wrapper(ctx: &mut Ctx<'_>) {
    if ctx.c()
        && let Ok(id) = u8::try_from(ctx.x() / 3)
        && let Some(at) = snapshot_high(id)
    {
        make_block_live(ctx);
        let high = ctx.peek16(BLOCK + at as u32);
        ctx.write16(BLOCK + at as u32, high.saturating_add(1));
    }
    ctx.resume_at(WISH_SNAPSHOT_KEY);
}

fn wish_bp_wrapper(ctx: &mut Ctx<'_>) {
    if ctx.c() {
        let record = party_record(0) + u32::from(ctx.x());
        let bp = wide_bp(ctx, record);
        set_wide_bp(ctx, record, (bp + (1 << 24)).min(BP40));
    }
    ctx.resume_at(WISH_BP_KEY);
}

fn count_up_wrapper(ctx: &mut Ctx<'_>) {
    let record = party_record(0) + u32::from(ctx.y());
    let low = u64::from(ctx.peek16(record + 7)) | u64::from(ctx.peek8(record + 9)) << 16;
    let past = low + u64::from(ctx.peek_dp16(0)) > BP24;
    ctx.resume_at(if past { COUNT_UP.1 } else { COUNT_UP.0 });
}

/// A frame's step of the count-up to a wide BP: no longer than the original's largest reading, and odd, so that a count
/// on its way never has a low part of 0, which says a reading begins.
fn scouter_step(bp: u64) -> u64 {
    bp.div_ceil(SCOUTER_FRAMES).max(SCOUTER_STEP) | 1
}

fn scouter_add_wrapper(ctx: &mut Ctx<'_>) {
    let enemy = enemy_record(0) + u32::from(ctx.y());
    if !wide(ctx, enemy) {
        ctx.resume_at(SCOUTER_ADD);
        return;
    }
    let bp = record_bp(ctx, enemy);
    let low = u64::from(ctx.peek16(SCOUTER_COUNT)) | u64::from(ctx.peek8(SCOUTER_COUNT + 2)) << 16;
    let count = if low == 0 { 0 } else { low | u64::from(ctx.peek8(SCOUTER_HIGH_AT)) << 24 };
    let next = (count + scouter_step(bp)).min(bp);
    ctx.write16(SCOUTER_COUNT, (next & 0xFFFF) as u16);
    ctx.write8(SCOUTER_COUNT + 2, (next >> 16) as u8);
    ctx.write8(SCOUTER_HIGH_AT, (next >> 24) as u8);
    if next == bp {
        let step = ctx.peek8(EFFECT_STEP);
        ctx.write8(EFFECT_STEP, step.wrapping_add(1));
        ctx.write8(SCOUTER_SOUND, 0);
    }
    ctx.resume_at(SCOUTER_DRAW);
}

fn scouter_limit_wrapper(ctx: &mut Ctx<'_>) {
    let enemy = enemy_record(0) + u32::from(ctx.y());
    let unit = u16::from(ctx.peek8(enemy + 1));
    let whole = wide(ctx, enemy) || overlay(ctx, Family::Unit, unit).is_some();
    ctx.resume_at(if whole { SCOUTER_DRAW } else { SCOUTER_LIMIT });
}

/// What the scouter shows in a battle: the tile of its "BP" label in the picture, and the count under it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScouterReading {
    pub column: u8,
    pub row: u8,
    pub bp: u64,
}

/// The scouter's screen of a battle, its steps that count and hold a reading, and the byte that says one is worn.
const SCOUTER_SCREEN: u8 = 16;
const READING_STEPS: [u8; 2] = [4, 5];
const SCOUTER_WORN: u32 = 0x7E_01AE;
/// The tile map the reading is drawn in, and the two words of its "BP" label.
const SCOUTER_MAP: u32 = 0x7E_3000;
const SCOUTER_LABEL: [u16; 2] = [0x3133, 0x3134];

/// The scouter's reading on screen, from work RAM (`None` when none shows).
#[must_use]
pub fn scouter_reading(wram: &[u8]) -> Option<ScouterReading> {
    let byte = |address: u32| wram.get((address - 0x7E_0000) as usize).copied();
    let word = |address: u32| Some(u16::from_le_bytes([byte(address)?, byte(address + 1)?]));
    let shows = byte(0x7E_0D5F)? == SCOUTER_SCREEN
        && byte(0x7E_0061)? != 0
        && byte(SCOUTER_WORN)? & 0x80 != 0
        && READING_STEPS.contains(&byte(EFFECT_STEP)?);
    if !shows {
        return None;
    }
    // 32 x 32 tiles of two bytes
    let tile = (0..0x3FF_u32).find(|tile| {
        let at = SCOUTER_MAP + 2 * tile;
        [word(at), word(at + 2)] == SCOUTER_LABEL.map(Some)
    })?;
    let low = u64::from(word(SCOUTER_COUNT)?) | u64::from(byte(SCOUTER_COUNT + 2)?) << 16;
    // The enemy read is wide when its record has a high part; the count's own high byte is then in the mod state.
    let slot = u32::from(word(0x7E_0748)?) / 0x20;
    let live = (0..4).all(|k| byte(MARKER_AT + k) == Some(MARKER[k as usize]));
    let wide = live && slot < ENEMY_SLOTS && word(BLOCK + ENEMY_HIGH as u32 + 2 * slot)? != 0;
    let high = if wide && low != 0 { u64::from(byte(SCOUTER_HIGH_AT)?) } else { 0 };
    Some(ScouterReading { column: (tile % 32) as u8, row: (tile / 32) as u8, bp: low | high << 24 })
}

fn patch(name: &str, key: u32, func: RoutineFn) -> HookEntry {
    HookEntry {
        name: name.to_owned(),
        key,
        mode: HookMode::Patch,
        action: HookAction::Routine { func, ret: ReturnKind::Rtl },
        // The widths differ from key to key; each wrapper reads and writes by whole addresses and registers.
        entry_m8: None,
        entry_x8: None,
        flags_mask: 0,
        verify_sample: 1,
        cycles: Some(0),
        bound: None,
        budget_frames: None,
    }
}

/// The hooks of this module.
pub(super) fn hook_entries() -> Vec<HookEntry> {
    const ADDS: [RoutineFn; ADD_KEYS.len()] = [
        add_wrapper::<0>,
        add_wrapper::<1>,
        add_wrapper::<2>,
        add_wrapper::<3>,
        add_wrapper::<4>,
        add_wrapper::<5>,
        add_wrapper::<6>,
        add_wrapper::<7>,
        add_wrapper::<8>,
        add_wrapper::<9>,
    ];
    let mut entries: Vec<HookEntry> = ADD_KEYS
        .iter()
        .zip(ADDS)
        .map(|(&key, func)| patch(&format!("mod_add_saturates_{key:06x}"), key, func))
        .collect();
    entries.extend([
        patch("mod_add_saturates_max_ki", ADD_BYTES_KEY, add_bytes_wrapper),
        patch("mod_wide_hp_bar", BAR_KEY, bar_wrapper),
        patch("mod_wide_form_tenth", TENTH.0, tenth_wrapper),
        patch("mod_wide_form_tenfold", TENFOLD.0, tenfold_wrapper),
        patch("mod_wide_power_up", POWER_UP.0, power_up_wrapper),
        patch("mod_wide_party_sum", PARTY_SUM_KEY, party_sum_wrapper),
        patch("mod_wide_enemy_sum", ENEMY_SUM_KEY, enemy_sum_wrapper),
        patch("mod_wide_largest", LARGEST.0, largest_wrapper),
        patch("mod_wide_auto", AUTO.0, auto_wrapper),
        patch("mod_wide_auto_bomb", AUTO_BOMB.0, auto_bomb_wrapper),
        patch("mod_wide_escape", ESCAPE.0, escape_wrapper),
        patch("mod_wide_rage", RAGE.0, rage_wrapper),
        patch("mod_wide_rage_enemy", RAGE_ENEMY.0, rage_enemy_wrapper),
        patch("mod_wide_counter", COUNTER.0, counter_wrapper),
        patch("mod_wide_both_sides", BOTH_SIDES.0, both_sides_wrapper),
        patch("mod_wide_copy", COPY.0, copy_wrapper),
        patch("mod_wide_boost", BOOST_KEY, boost_wrapper),
        patch("mod_wide_wish_snapshot", WISH_SNAPSHOT_KEY, wish_snapshot_wrapper),
        patch("mod_wide_wish_bp", WISH_BP_KEY, wish_bp_wrapper),
        patch("mod_wide_count_up", COUNT_UP.0, count_up_wrapper),
        patch("mod_wide_scouter", SCOUTER_ADD, scouter_add_wrapper),
        patch("mod_scouter_reads_whole", SCOUTER_LIMIT, scouter_limit_wrapper),
    ]);
    entries
}

/// The video memory of the tile map the reading is drawn in (its word address).
const SCOUTER_MAP_VRAM: usize = 0x2C00;

/// Follows the scouter's readings on screen. The picture is behind work RAM: the original clears a reading from its tile
/// map a few frames before the picture loses it, between two enemies and at the end. So a reading stays while its label is
/// in the video memory, and for one picture more, which was drawn from the video memory of the frame before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ScouterWatch {
    /// What the last two pictures showed, the newest first.
    shown: [Option<ScouterReading>; 2],
}

impl ScouterWatch {
    /// The readings to draw over the picture of a frame, from its work RAM and video memory.
    pub fn see(&mut self, wram: &[u8], vram: &[u16]) -> impl Iterator<Item = ScouterReading> {
        let in_picture = |r: &ScouterReading| {
            let at = SCOUTER_MAP_VRAM + usize::from(r.row) * 32 + usize::from(r.column);
            vram.get(at..at + 2) == Some(&SCOUTER_LABEL[..])
        };
        let battle =
            wram.get(0xD5F).is_some_and(|&s| s == SCOUTER_SCREEN || s == SCOUTER_SCREEN + 1);
        let [last, _] = self.shown;
        let now = scouter_reading(wram)
            .filter(in_picture)
            .or_else(|| last.filter(|r| battle && in_picture(r)));
        self.shown = [now, last];
        let [now, before] = self.shown;
        let before =
            before.filter(|b| battle && now.is_none_or(|n| (n.column, n.row) != (b.column, b.row)));
        before.into_iter().chain(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_is_the_share_of_the_hp_however_large_the_maximum() {
        assert_eq!(bar_pixels(65_535, 65_535), 32);
        assert_eq!(bar_pixels(65_534, 65_535), 31, "below the maximum the bar is never full");
        assert_eq!(bar_pixels(32_768, 65_535), 16);
        assert_eq!(bar_pixels(1, 65_535), 1, "alive is never empty");
        assert_eq!(bar_pixels(5_000, 10_000), 16);
    }

    #[test]
    fn the_escape_threshold_is_the_originals_rule() {
        assert_eq!(escape_threshold(9, 10), 25);
        assert_eq!(escape_threshold(10, 10), 40);
        assert_eq!(escape_threshold(20, 10), 50);
        assert_eq!(escape_threshold(40, 10), 77);
        assert_eq!(escape_threshold(12_000_000, 9_000_000), 40);
    }

    #[test]
    fn the_bp_objects_add_a_half_or_a_quarter_of_the_whole_bp() {
        assert_eq!(boosted(17_000_000, true), 25_500_000);
        assert_eq!(boosted(17_000_000, false), 21_250_000);
        assert_eq!(boosted(8_000_000, true), 12_000_000);
        assert_eq!(boosted(BP40, true), BP40);
    }

    #[test]
    fn the_power_up_adds_a_half_or_a_quarter() {
        assert_eq!(powered_up(20_000_000, 0), 30_000_000);
        assert_eq!(powered_up(20_000_000, QUARTER_UNIT), 25_000_000);
    }

    #[test]
    fn a_wide_reading_takes_no_longer_than_the_originals_largest() {
        for bp in [17_000_000, 19_000_000, 1_800_000_000, BP40] {
            let step = scouter_step(bp);
            assert!(bp.div_ceil(step) <= SCOUTER_FRAMES, "{bp}");
            assert_eq!(step % 2, 1, "{bp}");
        }
    }

    #[test]
    fn the_reading_is_found_by_its_label_and_takes_the_high_byte_of_a_wide_enemy() {
        let mut wram = vec![0_u8; 0x2_0000];
        let mut set = |address: u32, bytes: &[u8]| {
            let at = (address - 0x7E_0000) as usize;
            wram[at..at + bytes.len()].copy_from_slice(bytes);
        };
        set(0x7E_0D5F, &[SCOUTER_SCREEN]);
        set(0x7E_0061, &[1]);
        set(SCOUTER_WORN, &[0x80]);
        set(EFFECT_STEP, &[4]);
        set(SCOUTER_MAP + 2 * (7 * 32 + 9), &[0x33, 0x31, 0x34, 0x31]);
        set(SCOUTER_COUNT, &[0x40, 0xE7, 0x00]);
        set(0x7E_0748, &[0x20, 0]);
        set(MARKER_AT, &MARKER);
        set(SCOUTER_HIGH_AT, &[1]);
        let reading = |wram: &[u8]| scouter_reading(wram);
        let narrow = ScouterReading { column: 9, row: 7, bp: 0xE740 };
        assert_eq!(reading(&wram), Some(narrow), "a narrow enemy has no high byte");
        let at = (BLOCK + ENEMY_HIGH as u32 + 2 - 0x7E_0000) as usize;
        wram[at] = 1;
        assert_eq!(reading(&wram).map(|r| r.bp), Some(0x0100_E740));
        wram[0x73C] = 8;
        assert_eq!(reading(&wram), None, "broken");
    }

    #[test]
    fn a_reading_stays_while_the_picture_still_shows_it() {
        let mut wram = vec![0_u8; 0x2_0000];
        let mut vram = vec![0_u16; 0x8000];
        let tile = 7 * 32 + 9;
        wram[0xD5F] = SCOUTER_SCREEN;
        wram[0x61] = 1;
        wram[0x1AE] = 0x80;
        wram[0x73C] = 5;
        wram[0x740] = 100;
        wram[0x3000 + 2 * tile..0x3000 + 2 * tile + 4].copy_from_slice(&[0x33, 0x31, 0x34, 0x31]);
        let mut watch = ScouterWatch::default();
        let shown = |watch: &mut ScouterWatch, wram: &[u8], vram: &[u16]| {
            watch.see(wram, vram).map(|r| r.bp).collect::<Vec<u64>>()
        };
        assert_eq!(shown(&mut watch, &wram, &vram), Vec::<u64>::new(), "not yet in the picture");
        vram[SCOUTER_MAP_VRAM + tile..SCOUTER_MAP_VRAM + tile + 2].copy_from_slice(&SCOUTER_LABEL);
        assert_eq!(shown(&mut watch, &wram, &vram), [100]);
        wram[0x73C] = 7;
        wram[0x740] = 0;
        wram[0x3000 + 2 * tile] = 0;
        assert_eq!(shown(&mut watch, &wram, &vram), [100], "cleared in work RAM only");
        vram[SCOUTER_MAP_VRAM + tile] = 0;
        assert_eq!(shown(&mut watch, &wram, &vram), [100], "the picture before the clearing");
        assert_eq!(shown(&mut watch, &wram, &vram), Vec::<u64>::new());
    }

    #[test]
    fn the_hooks_are_free_patches_at_keys_of_their_own() {
        let entries = hook_entries();
        let redirectors = crate::mods::entry_points();
        let cheats = crate::cheats::entry_points();
        for entry in &entries {
            assert_eq!(entry.mode, HookMode::Patch, "{}", entry.name);
            assert_eq!(entry.cycles, Some(0), "{}", entry.name);
            assert!(!cheats.contains(&entry.key), "{} is a cheat's key", entry.name);
            let times = redirectors.iter().filter(|&&key| key == entry.key).count();
            assert_eq!(times, 1, "{} is registered once", entry.name);
        }
    }
}
