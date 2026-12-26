//! Battle drops and the weighted object (`[[unit]]` `drop`, `drop_chance`; `[[object]]` `exp_bonus`, `slow`, `wearer`;
//! `docs/mods/tables.md`). Every hook declines for a run without such data: a unit without a drop leaves the original's pick
//! alone, and an object without weights adds nothing. Addresses are from the listing of `xtask disasm`.
//!
//! **Drops.** The game picks the objects a won battle leaves (`05:B131`, called by the victory state `05:8F25`) into the
//! three bytes `$14F6` (`$FF`: none) from a table of the original's groups (`1D:934E`); a later state (`05:8F4D`) gives each
//! to the party with the message "Got X!", and refuses it when the item list is full (24). A pack unit's drop is added to the
//! same three bytes, so the game gives it and refuses it as it does the others: for an original group at [`DROP_KEY`], where
//! the table's pick is done ([`pick`]); for a new group, whose table pick `tables` skips, from [`add_unit_drops`]. The units
//! are the group's (`$0EA3`), each rolled once. The roll is the game's two random bytes (`$2F`, `$31`, stepped hundreds of
//! times a frame, so the draw follows the player's timing as the original's table does) moved by the unit's place in the
//! group, so two units of a group do not share a roll.
//!
//! **The cheat "Always drop"** (`super::choices`). With it on every roll of a won battle succeeds: an original group leaves
//! each object of its row that has a chance at all ([`always_row`]), a pack unit its drop and a group its loot. What has no
//! chance still leaves nothing, and the game gives and refuses the objects as it does without the cheat.
//!
//! **Loot.** A pack group with `loot` may also leave one object of the loot pool (`ssd_mod::loot`: every object but the
//! story's and the debug ones), picked by the same random bytes ([`add_loot`]).
//!
//! **The weighted object.** An object with an EXP bonus or a slowing ([`Family::Object`], the three bytes after its name) acts
//! while it is in the item list, for the character it names or for every member. A member's EXP award ([`EXP_KEY`], before
//! `05:8FC8` adds the battle's EXP to the record) is raised by the sum of the bonuses, in percent of the award; the battle's
//! message still prints the award. The turn order's tie-break byte (record `+0E`, read at [`TIE_KEYS`] when the next fighter
//! is picked among equal cards) is lowered by the sum of the slowings, in percent.

use super::choices::{self, ALWAYS_DROP};
use super::levels::carry_exp;
use super::redirect::overlay;
use super::state::party_record;
use crate::data as d;
use ssd_mod::Family;
use ssd_mod::loot::{GAME_OBJECTS, in_pool, original_pool};
use ssd_mod::tables::{
    GROUP_LOOT_AT, NO_DROP, NO_WEARER, OBJECT_NAME_AT, UNIT_DROP_AT, UNIT_DROP_CHANCE_AT,
};
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind, RoutineFn};

/// `05:B17F`: the `LDA $0EA3` after the table's pick of an original group's drops (M8, X16).
pub(super) const DROP_KEY: u32 = 0x05_B17F;
/// `05:8FC6`: the `REP #$20` before a member's EXP is added the battle's award (`Y` the party record's offset).
pub(super) const EXP_KEY: u32 = 0x05_8FC6;
/// `05:B239` and `05:B254`: the `LDA $0B0E,X` of the next fighter's pick, which compares the tie-break byte and then keeps the
/// best one's (`X` the record's offset, M8); each continues at the instruction after it.
pub(super) const TIE_KEYS: [u32; 2] = [0x05_B239, 0x05_B254];
const TIE_NEXT: [u32; 2] = [0x05_B23C, 0x05_B257];

/// `$14F6`: the three drops; `$FF` is none.
const DROPS: u32 = 0x7E_14F6;
const DROP_SLOTS: u32 = 3;
/// `1D:934E`: the original groups' drops, a row of four bytes each: two pairs of a threshold (the chance in sixteenths; 0
/// is never) and an object.
const DROP_TABLE: u32 = 0x1D_934E;
/// `$14F3`: the battle's EXP award, 24 bits.
const AWARD: u32 = 0x7E_14F3;
/// `$0EA3`: the encounter group of the battle.
const GROUP: u32 = 0x7E_0EA3;
/// The game's two random bytes.
const SEED_A: u32 = 0x7E_002F;
const SEED_B: u32 = 0x7E_0031;
/// The item list: `$01B2` entries of two bytes (the object, its attribute byte) from `$0100`, and the most the game holds.
const ITEM_COUNT: u32 = 0x7E_01B2;
const ITEM_LIST: u32 = 0x7E_0100;
const ITEMS: u8 = 24;
/// A party record's EXP (24 bits), tie-break byte and character id.
const RECORD_EXP: u32 = 0x0F;
const RECORD_TIE: u32 = 0x0E;
const RECORD_CHARACTER: u32 = 0x1C;
/// The empty slot of a group.
const EMPTY: u8 = 0xFF;
/// The highest object id.
const MAX_OBJECT: u8 = 127;
/// The place of the group's loot in the roll (the units have 0 to 4).
const LOOT_PLACE: u32 = 7;

/// The weights of an object: the EXP bonus and the slowing (percents) and who they are for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Weight {
    exp_bonus: u8,
    slow: u8,
    wearer: u8,
}

/// The weights of object `id`; `None` for an object the pack does not give, or one that weighs nothing.
fn weight(ctx: &Ctx<'_>, id: u8) -> Option<Weight> {
    let at = overlay(ctx, Family::Object, u16::from(id))?;
    let name_len = u32::from(ctx.peek8(at + OBJECT_NAME_AT));
    let at = at + OBJECT_NAME_AT + 1 + name_len;
    let weight =
        Weight { exp_bonus: ctx.peek8(at), slow: ctx.peek8(at + 1), wearer: ctx.peek8(at + 2) };
    (weight.exp_bonus != 0 || weight.slow != 0).then_some(weight)
}

/// The sums of the EXP bonuses and the slowings of the weighted objects in the item list that weigh on `character`.
fn carried(ctx: &Ctx<'_>, character: u8) -> (u32, u32) {
    let count = ctx.peek8(ITEM_COUNT).min(ITEMS);
    (0..u32::from(count))
        .filter_map(|entry| weight(ctx, ctx.peek8(ITEM_LIST + 2 * entry)))
        .filter(|weight| weight.wearer == NO_WEARER || weight.wearer == character)
        .fold((0, 0), |(bonus, slow), w| (bonus + u32::from(w.exp_bonus), slow + u32::from(w.slow)))
}

/// `value` raised by `percent`.
#[must_use]
fn raised(value: u32, percent: u32) -> u32 {
    value + value * percent / 100
}

/// `value` lowered by `percent` (at most 100).
#[must_use]
fn lowered(value: u32, percent: u32) -> u32 {
    value * 100_u32.saturating_sub(percent) / 100
}

/// Whether the roll of the unit in `place` of its group is under `chance` percent, for the random bytes `a` and `b`.
#[must_use]
fn rolled(a: u8, b: u8, place: u32, chance: u8) -> bool {
    (u32::from(a) << 8 | u32::from(b)).wrapping_add(place * 37) % 100 < u32::from(chance)
}

/// The units of the encounter group `group`, five slots, `$FF` empty: the pack's row, else the original's.
pub(super) fn group_units(ctx: &Ctx<'_>, group: u8) -> [u8; 5] {
    let row = overlay(ctx, Family::Group, u16::from(group))
        .unwrap_or(d::ENCOUNTER_GROUPS + u32::from(group) * 5);
    std::array::from_fn(|slot| ctx.peek8(row + slot as u32))
}

/// A pack unit's drop: its object and chance, for a unit that has one.
fn unit_drop(ctx: &Ctx<'_>, unit: u8) -> Option<(u8, u8)> {
    let at = overlay(ctx, Family::UnitRules, u16::from(unit))?;
    let object = ctx.peek8(at + UNIT_DROP_AT);
    (object != NO_DROP).then(|| (object, ctx.peek8(at + UNIT_DROP_CHANCE_AT)))
}

/// Adds the drops of the battle's group's pack units to the free places of `$14F6`; with `always` no roll fails.
fn add_unit_drops(ctx: &mut Ctx<'_>, always: bool) {
    let (a, b) = (ctx.peek8(SEED_A), ctx.peek8(SEED_B));
    for (place, unit) in (0..).zip(group_units(ctx, ctx.peek8(GROUP))) {
        if unit == EMPTY {
            continue;
        }
        let Some((object, chance)) = unit_drop(ctx, unit) else { continue };
        if !(always && chance != 0 || rolled(a, b, place, chance)) {
            continue;
        }
        let Some(free) = (0..DROP_SLOTS).map(|k| DROPS + k).find(|&at| ctx.peek8(at) == NO_DROP)
        else {
            return;
        };
        ctx.write8(free, object);
    }
}

/// The object of `pool` (not empty) that the random bytes `a` and `b` pick.
#[must_use]
fn loot_pick(a: u8, b: u8, pool: &[u8]) -> u8 {
    let draw = (u32::from(b) << 8 | u32::from(a)) * 31 + 11;
    pool[draw as usize % pool.len()]
}

/// The loot pool of the session (`ssd_mod::loot`): the game's own objects of the pool, then those of the packs'.
fn pool(ctx: &Ctx<'_>) -> Vec<u8> {
    let packs = (GAME_OBJECTS..=MAX_OBJECT).filter(|&id| {
        overlay(ctx, Family::Object, u16::from(id))
            .is_some_and(|at| in_pool(id, Some(ctx.peek8(at))))
    });
    original_pool().chain(packs).collect()
}

/// A group with `loot` ([`Family::GroupRules`]) may leave one object of the loot pool, in a free place of `$14F6`. A gravity
/// trial, which can be repeated at will, leaves none. With `always` the roll does not fail.
fn add_loot(ctx: &mut Ctx<'_>, always: bool) {
    if super::gravity::trial(|address| ctx.peek8(address)).is_some() {
        return;
    }
    let group = ctx.peek8(GROUP);
    let Some(rules) = overlay(ctx, Family::GroupRules, u16::from(group)) else { return };
    let chance = ctx.peek8(rules + GROUP_LOOT_AT);
    let (a, b) = (ctx.peek8(SEED_A), ctx.peek8(SEED_B));
    // A place of its own in the roll, after the five of the units.
    if chance == 0 || !(always || rolled(a, b, LOOT_PLACE, chance)) {
        return;
    }
    let Some(free) = (0..DROP_SLOTS).map(|k| DROPS + k).find(|&at| ctx.peek8(at) == NO_DROP) else {
        return;
    };
    ctx.write8(free, loot_pick(a, b, &pool(ctx)));
}

/// What a pack adds to a won battle's drops: its units', then its group's loot.
pub(super) fn add_pack_drops(ctx: &mut Ctx<'_>) {
    let always = choices::on(ctx, ALWAYS_DROP);
    add_unit_drops(ctx, always);
    add_loot(ctx, always);
}

/// The three drops of an original group whose row is `row` when every roll succeeds.
#[must_use]
fn always_row(row: [u8; 4]) -> [u8; DROP_SLOTS as usize] {
    let mut drops = [NO_DROP; DROP_SLOTS as usize];
    let objects = row.as_chunks::<2>().0.iter().filter(|pair| pair[0] != 0).map(|pair| pair[1]);
    for (slot, object) in drops.iter_mut().zip(objects) {
        *slot = object;
    }
    drops
}

/// [`DROP_KEY`]: the packs' drops after the table's pick of an original group, which the cheat makes a full one.
fn pick(ctx: &mut Ctx<'_>) {
    if choices::on(ctx, ALWAYS_DROP) {
        let row = DROP_TABLE + 4 * u32::from(ctx.peek8(GROUP));
        let drops = always_row(std::array::from_fn(|k| ctx.peek8(row + k as u32)));
        for (at, object) in (DROPS..).zip(drops) {
            ctx.write8(at, object);
        }
    }
    add_pack_drops(ctx);
    ctx.resume_at(DROP_KEY);
}

/// [`EXP_KEY`]: the carriers of a weighted object get more of the award.
fn exp_wrapper(ctx: &mut Ctx<'_>) {
    let offset = u32::from(ctx.y());
    let record = party_record(0) + offset;
    let (bonus, _) = carried(ctx, ctx.peek8(record + RECORD_CHARACTER));
    if bonus != 0 {
        let award = u32::from(ctx.peek16(AWARD)) | u32::from(ctx.peek8(AWARD + 2)) << 16;
        let extra = raised(award, bonus) - award;
        let exp = u32::from(ctx.peek16(record + RECORD_EXP))
            | u32::from(ctx.peek8(record + RECORD_EXP + 2)) << 16;
        let sum = exp + extra;
        ctx.write16(record + RECORD_EXP, sum as u16);
        ctx.write8(record + RECORD_EXP + 2, (sum >> 16) as u8);
        if sum > 0xFF_FFFF {
            carry_exp(ctx, offset as u16);
        }
    }
    ctx.resume_at(EXP_KEY);
}

/// [`TIE_KEYS`]`[K]`: the load of the tie-break byte takes the carrier's slowed one.
fn tie_wrapper<const K: usize>(ctx: &mut Ctx<'_>) {
    let record = party_record(0) + u32::from(ctx.x());
    let (_, slow) = carried(ctx, ctx.peek8(record + RECORD_CHARACTER));
    if slow == 0 {
        ctx.resume_at(TIE_KEYS[K]);
        return;
    }
    let tie = lowered(u32::from(ctx.peek8(record + RECORD_TIE)), slow);
    ctx.set_al(tie as u8);
    ctx.resume_at(TIE_NEXT[K]);
}

/// The tie-break byte of the party record at `offset` as the pick of who acts next reads it (`order`): the slowed one of a
/// carrier.
pub(super) fn tie_of(ctx: &Ctx<'_>, offset: u32) -> u8 {
    let record = party_record(0) + offset;
    let tie = ctx.peek8(record + RECORD_TIE);
    match carried(ctx, ctx.peek8(record + RECORD_CHARACTER)) {
        (_, 0) => tie,
        (_, slow) => lowered(u32::from(tie), slow) as u8,
    }
}

/// The hook entries, all `Patch`.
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
        patch("mod_unit_drops", DROP_KEY, pick),
        patch("mod_weighted_exp", EXP_KEY, exp_wrapper),
        patch("mod_weighted_tie_best", TIE_KEYS[0], tie_wrapper::<0>),
        patch("mod_weighted_tie_keep", TIE_KEYS[1], tie_wrapper::<1>),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_percent_raises_and_lowers_a_whole_number() {
        assert_eq!(raised(1000, 50), 1500);
        assert_eq!(raised(1999, 50), 2998, "rounded down");
        assert_eq!(raised(0xFF_FFFF, 255), 0xFF_FFFF + 0xFF_FFFF * 255 / 100);
        assert_eq!(
            (lowered(7, 40), lowered(7, 100), lowered(7, 150), lowered(0, 10)),
            (4, 0, 0, 0)
        );
    }

    #[test]
    fn a_roll_is_the_chance_in_a_hundred_and_moves_with_the_place() {
        let under = |chance| (0..=u8::MAX).filter(|&a| rolled(a, 77, 0, chance)).count();
        assert_eq!((under(0), under(100)), (0, 256), "never, always");
        assert!((70..=90).contains(&under(30)), "about 30 percent of 256 draws: {}", under(30));
        let places: Vec<bool> = (0..5).map(|place| rolled(0, 0, place, 50)).collect();
        assert_eq!(places, [true, true, false, true, true], "the places do not share one answer");
    }

    #[test]
    fn with_always_drop_a_row_leaves_each_object_that_has_a_chance_and_no_other() {
        assert_eq!(always_row([1, 40, 0, 0]), [40, NO_DROP, NO_DROP]);
        assert_eq!(always_row([5, 40, 1, 41]), [40, 41, NO_DROP], "both");
        assert_eq!(always_row([0, 40, 3, 41]), [41, NO_DROP, NO_DROP], "a chance of 0 is never");
        assert_eq!(always_row([0, 0, 0, 0]), [NO_DROP; 3]);
    }

    #[test]
    fn a_loot_pick_goes_through_the_whole_pool() {
        let pool = [1, 5, 9, 40];
        let picked: std::collections::BTreeSet<u8> =
            (0..=u8::MAX).map(|a| loot_pick(a, 91, &pool)).collect();
        assert_eq!(
            picked.into_iter().collect::<Vec<_>>(),
            pool,
            "every object of the pool, and no other"
        );
        assert_eq!(
            loot_pick(3, 4, &pool),
            loot_pick(3, 4, &pool),
            "the same seeds, the same object"
        );
    }

    #[test]
    fn the_hooks_are_at_their_addresses_and_none_is_a_cheat_key() {
        let keys: Vec<u32> = hook_entries().iter().map(|entry| entry.key).collect();
        assert_eq!(keys, [0x05_B17F, 0x05_8FC6, 0x05_B239, 0x05_B254]);
        assert_eq!(TIE_NEXT, [0x05_B23C, 0x05_B257], "the CMP and the STA after the loads");
        let cheats = crate::cheats::entry_points();
        assert!(keys.iter().all(|key| !cheats.contains(key)));
    }
}
