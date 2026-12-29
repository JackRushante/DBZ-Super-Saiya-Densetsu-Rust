//! The androids' battle rules: `absorbs_ki`, `absorb_bp_percent` and `endless_ki` of a pack's `[[unit]]` (the item of
//! `Family::UnitRules`; `docs/mods/tables.md`). Every hook declines for a unit without the slot, so a run without such a
//! unit is the original's. Addresses are from the listing of `xtask disasm`.
//!
//! **A ki move** is a command whose KI cost is above 0 (a pack attack's own cost, else the table `03:884B`), the Kaioken
//! (`$33`) apart: its strike is a blow. The command is the one of the acting side record (`+12`), which the game clears
//! for its special attack (`05:8B60`), a blow too. A counter-attack (`active_side` bit 1) strikes with the plain attack,
//! whatever command its fighter has chosen.
//!
//! **`absorbs_ki`.** The hit step `05:A435` has settled the dodge, the miss and the graze when it calls the HP
//! subtraction (`JSR $BDDC` at [`ABSORB_KEY`], its only call). For a ki move on an absorbing defender the hook takes its
//! place: the defender gains the damage as HP, up to its maximum, and the step returns past the subtraction, the
//! knock-out and the HP floors. The damage never goes negative into the game's own path. The damage word becomes the HP
//! gained, which the game prints, and the step returns the message of the game's draining move, "{name:1} drained
//! {num:1} HP from {name:2}!" (battle message 84), in place of "{name:2} took {num:1} damage!". The battle's message
//! start names the actor first, so [`NAMES_KEY`] exchanges the two names (the absorber drains the attacker) and writes
//! the number, for the callers that do not write it themselves. A side the story protects (`$1700`) gains nothing.
//!
//! **`absorb_bp_percent`.** With each ki move it absorbs, also at full HP, the defender's BP in its side record rises by the
//! percent of what it is ([`raised`]): up to 40 bits while the mod state block is live, else up to the record's 24, and the
//! block is not made live for it. The game copies the side record back to the fighter's after the move, the high part with
//! it (`bp_copies`). `enemy_scaling` and the enemy power cheat have written an enemy's BP when its record was built, so the
//! gain is on what they made.
//!
//! The gain is for that battle only. An enemy's record is built anew for each. A fighter of the party who stands has the BP
//! of the game's snapshot back from the game itself, when a battle is won or lost (`05:8DDA`, before the EXP is paid and
//! before an enemy of the original goes on in its next form) and when the party runs (`01:98DA`). It passes over the
//! fallen, who have it back from [`restore_fallen`].
//!
//! **`endless_ki`.** A move's payment (`05:9C57`) subtracts the cost from the acting side record at [`PAY_KEY`]: skipped
//! for such a unit, so its KI stays what the battle began with; the extra cost of a Super Saiyan, added to the cost just
//! before ([`super::super_saiyan::KI_KEY`]), is not paid either. The choice of a move by itself (an enemy's, `03:8EC8`; a
//! party member's, `03:8E7B`) passes over a move whose cost is above the fighter's KI ([`AFFORD_KEYS`]): such a unit
//! takes it. The commands menu of a party member still compares the cost with the KI (`01:9ECB`).

use super::levels::block_live_ctx;
use super::limits::{BP24, BP40, set_record_bp};
use super::redirect::overlay;
use super::scene_ext::Bus;
use super::state::{BLOCK, PARTY_HIGH, PARTY_SLOTS, party_record, side_record};
use super::super_saiyan::turn_back_to;
use super::wide_numbers::record_bp;
use crate::data as d;
use ssd_mod::Family;
use ssd_mod::tables::{UNIT_ABSORBS_BP, UNIT_ABSORBS_BP_AT, UNIT_ABSORBS_KI, UNIT_ENDLESS_KI};
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind, RoutineFn};

/// `05:A46B`: the `JSR $BDDC` of the hit step, which takes the damage off the defender's HP.
pub(super) const ABSORB_KEY: u32 = 0x05_A46B;
/// `05:A483`: an `RTS` of the hit step, which returns the message in `Y`.
const HIT_DONE: u32 = 0x05_A483;
/// `05:947B`: the end of the battle message's start (`05:93A9`), after the name slots are filled.
pub(super) const NAMES_KEY: u32 = 0x05_947B;
/// `05:9D01`: the `REP #$20` before the move's cost is taken from the KI of the side record `Y`; `$00` holds the cost.
pub(super) const PAY_KEY: u32 = 0x05_9D01;
/// `05:9D4A`: past the payment.
const PAID: u32 = 0x05_9D4A;
/// The `BCS` of the two choices of a move that takes the move the fighter's KI pays (A 16-bit): the key, the branch's
/// target and the records (`+01` the unit) that `Y` is an offset in. The party member's, then the enemy's.
pub(super) const AFFORD_KEYS: [(u32, u32, u32); 2] =
    [(0x03_8EA5, 0x03_8EB8, 0x7E_0B00), (0x03_8EF2, 0x03_8F05, 0x7E_0E00)];

/// The battle message "{name:1} drained {num:1} HP from {name:2}!".
const DRAINED: u16 = 84;
/// The Kaioken's command: it costs KI, and its strike is a blow.
const KAIOKEN: u8 = 0x33;
/// The commands the game's KI costs cover (`03:884B`, 69 bytes); past them only a pack's attack has a cost.
const ORIGINAL_ATTACKS: u8 = 69;
const KI_COSTS: u32 = 0x03_884B;

/// A record's flags: in use (bits 7 and 6), and bit 6 for one who stands.
const IN_USE: u8 = 0xC0;
const STANDING: u8 = 0x40;

/// A record's unit, HP, maximum HP and command.
const UNIT: u32 = 0x01;
const HP: u32 = 0x03;
const MAX_HP: u32 = 0x0A;
const COMMAND: u32 = 0x12;

const ACTIVE_SIDE: u32 = d::ACTIVE_SIDE;
/// The bits of `active_side`: the enemy acts; the counter-attack.
const ENEMY_ACTS: u8 = 0x01;
const COUNTER: u8 = 0x02;
const DAMAGE: u32 = d::BATTLE_DAMAGE;
/// `$1700`: the sides the story protects from damage (1 side A, 2 side B, 3 both; `05:BDDF`).
const PROTECTION: u32 = 0x7E_1700;
/// `$14E4`: the number of the battle message under way.
const MESSAGE: u32 = 0x7E_14E4;
/// The message's first and second name slots (2 bytes each) and its first number's tiles, `$FF` ended.
const NAME_1: u32 = 0x7E_1640;
const NAME_2: u32 = 0x7E_1642;
const NUMBER: u32 = 0x7E_1610;
/// The tile of the digit 0; the others follow it.
const DIGIT_0: u8 = 0x80;
const END_OF_NUMBER: u8 = 0xFF;

/// The HP an absorber at `hp` of `maximum` gains from a hit of `damage` (24 bits): the damage, up to its maximum.
#[must_use]
fn healed(hp: u16, maximum: u16, damage: u32) -> u16 {
    u32::from(maximum.saturating_sub(hp)).min(damage) as u16
}

/// The BP of an absorber at `bp` after a ki move: `percent` hundredths of it more, the remainder dropped, at most what the
/// record holds, with the high part when `wide`.
#[must_use]
fn raised(bp: u64, percent: u8, wide: bool) -> u64 {
    (bp + bp * u64::from(percent) / 100).min(if wide { BP40 } else { BP24 })
}

/// The tiles of `value` as a message's number slot holds them: its decimal digits, then the end.
#[must_use]
pub(super) fn number_tiles(value: u32) -> Vec<u8> {
    let mut tiles: Vec<u8> =
        value.to_string().bytes().map(|digit| DIGIT_0 + (digit - b'0')).collect();
    tiles.push(END_OF_NUMBER);
    tiles
}

/// Whether `unit` has the rule of `bit`.
pub(super) fn has_rule(ctx: &Ctx<'_>, unit: u8, bit: u8) -> bool {
    overlay(ctx, Family::UnitRules, u16::from(unit)).is_some_and(|at| ctx.peek8(at) & bit != 0)
}

/// The percent of its BP `unit` gains with a ki move it absorbs, 0 for a unit without the rule.
fn absorbs_bp(ctx: &Ctx<'_>, unit: u8) -> u8 {
    overlay(ctx, Family::UnitRules, u16::from(unit))
        .filter(|&at| ctx.peek8(at) & UNIT_ABSORBS_BP != 0)
        .map_or(0, |at| ctx.peek8(at + UNIT_ABSORBS_BP_AT))
}

/// The KI cost of `command`, 0 for a command without one.
pub(super) fn ki_cost(ctx: &Ctx<'_>, command: u8) -> u8 {
    match overlay(ctx, Family::Attack, u16::from(command)) {
        Some(item) => ctx.peek8(item),
        None if command < ORIGINAL_ATTACKS => ctx.peek8(KI_COSTS + u32::from(command)),
        None => 0,
    }
}

/// The record of the side that is hit.
fn defender(ctx: &Ctx<'_>) -> u32 {
    side_record(ctx.peek8(ACTIVE_SIDE) & ENEMY_ACTS == 0)
}

/// Whether the hit under way is a ki move on a unit that absorbs it.
fn absorbs_this_hit(ctx: &Ctx<'_>) -> bool {
    let active = ctx.peek8(ACTIVE_SIDE);
    if active & COUNTER != 0 || !has_rule(ctx, ctx.peek8(defender(ctx) + UNIT), UNIT_ABSORBS_KI) {
        return false;
    }
    let attacker = side_record(active & ENEMY_ACTS != 0);
    let command = ctx.peek8(attacker + COMMAND);
    command != KAIOKEN && ki_cost(ctx, command) != 0
}

/// Whether the story protects the defender, so that no hit changes its HP: the test of `05:BDDF` on `$1700`.
fn protected(ctx: &Ctx<'_>) -> bool {
    let sides = ctx.peek8(PROTECTION) & 0x03;
    let hit = if ctx.peek8(ACTIVE_SIDE) & ENEMY_ACTS == 0 { 0x02 } else { 0x01 };
    sides == 0x03 || sides == hit
}

/// [`ABSORB_KEY`]: the heal in place of the damage, and the BP gained with it.
fn absorb_wrapper(ctx: &mut Ctx<'_>) {
    if !absorbs_this_hit(ctx) || protected(ctx) {
        ctx.resume_at(ABSORB_KEY);
        return;
    }
    let record = defender(ctx);
    let damage = u32::from(ctx.peek16(DAMAGE)) | u32::from(ctx.peek8(DAMAGE + 2)) << 16;
    let hp = ctx.peek16(record + HP);
    let gained = healed(hp, ctx.peek16(record + MAX_HP), damage);
    ctx.write16(record + HP, hp.saturating_add(gained));
    ctx.write16(DAMAGE, gained);
    ctx.write8(DAMAGE + 2, 0);
    let percent = absorbs_bp(ctx, ctx.peek8(record + UNIT));
    if percent != 0 {
        let bp = raised(record_bp(ctx, record), percent, block_live_ctx(ctx));
        set_record_bp(ctx, record, bp);
    }
    ctx.set_y(DRAINED);
    ctx.resume_at(HIT_DONE);
}

/// A round is over, or the battle is: the fallen of the party who gain BP by absorbing have the BP of the game's snapshot,
/// as it gives it to those who stand; before the game sends them to the roster, and before a lost story battle stands them
/// up.
pub(super) fn restore_fallen(bus: &mut impl Bus) {
    for slot in 0..PARTY_SLOTS {
        let record = party_record(slot);
        let flags = bus.read(record) & IN_USE;
        if flags == 0 || flags & STANDING != 0 {
            continue;
        }
        let unit = bus.read(record + UNIT);
        if ssd_mod::find(|at| bus.read(at), Family::UnitRules, u16::from(unit))
            .is_some_and(|at| bus.read(at) & UNIT_ABSORBS_BP != 0)
        {
            turn_back_to(bus, record, unit, BLOCK + PARTY_HIGH as u32 + 2 * slot);
        }
    }
}

/// [`NAMES_KEY`]: the message of an absorbed hit names the absorber first.
fn names_wrapper(ctx: &mut Ctx<'_>) {
    if ctx.peek16(MESSAGE) == DRAINED && absorbs_this_hit(ctx) {
        let (first, second) = (ctx.peek16(NAME_1), ctx.peek16(NAME_2));
        ctx.write16(NAME_1, second);
        ctx.write16(NAME_2, first);
        for (k, tile) in (0..).zip(number_tiles(u32::from(ctx.peek16(DAMAGE)))) {
            ctx.write8(NUMBER + k, tile);
        }
    } else {
        // The same message for a pack's attack that drains, which names the actor first.
        super::cell::names(&mut super::scene_ext::Cpu(&mut *ctx));
    }
    ctx.resume_at(NAMES_KEY);
}

/// [`PAY_KEY`]: a unit with endless KI does not pay its move.
fn pay_wrapper(ctx: &mut Ctx<'_>) {
    let record = side_record(ctx.y() == 0x1440);
    let endless = has_rule(ctx, ctx.peek8(record + UNIT), UNIT_ENDLESS_KI);
    if !endless {
        // The blow of a charged move was paid when it was gathered (`moves`), a special attack's too.
        let mut bus = super::scene_ext::Cpu(&mut *ctx);
        let command = super::moves::paid_command(&bus, record != side_record(false));
        super::moves::discount(&mut bus, command);
    }
    ctx.resume_at(if endless { PAID } else { PAY_KEY });
}

/// One of the [`AFFORD_KEYS`]: a unit with endless KI takes the move, whatever its cost.
fn afford_wrapper<const SIDE: usize>(ctx: &mut Ctx<'_>) {
    let (key, taken, records) = AFFORD_KEYS[SIDE];
    let unit = ctx.peek8(records + u32::from(ctx.y()) + UNIT);
    ctx.resume_at(if has_rule(ctx, unit, UNIT_ENDLESS_KI) { taken } else { key });
}

/// The hook entries of the androids' rules, all `Patch`.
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
        patch("mod_absorb_ki", ABSORB_KEY, absorb_wrapper),
        patch("mod_absorb_names", NAMES_KEY, names_wrapper),
        patch("mod_endless_ki_pay", PAY_KEY, pay_wrapper),
        patch("mod_endless_ki_party_move", AFFORD_KEYS[0].0, afford_wrapper::<0>),
        patch("mod_endless_ki_enemy_move", AFFORD_KEYS[1].0, afford_wrapper::<1>),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::state::{self, MARKER, MARKER_AT};
    use std::collections::BTreeMap;

    #[test]
    fn a_heal_is_the_damage_up_to_the_maximum_and_never_wraps() {
        assert_eq!(healed(1000, 1000, 300), 0, "at full HP");
        assert_eq!(healed(990, 1000, 500), 10, "near the maximum");
        assert_eq!(healed(100, 1000, 300), 300);
        assert_eq!(healed(1, 65535, 0xFF_FFFF), 65534, "the widest damage");
        assert_eq!(healed(10, 60_000, 0x01_0005), 59_990, "not the damage's low word alone");
        assert_eq!(healed(1001, 1000, 300), 0, "an HP above its maximum stays as it is");
    }

    #[test]
    fn an_absorbed_moves_bp_is_a_percent_of_what_it_is_with_the_remainder_dropped() {
        assert_eq!((raised(1000, 20, false), raised(1200, 20, false)), (1200, 1440));
        assert_eq!(
            (raised(4, 20, false), raised(5, 20, false), raised(101, 20, false)),
            (4, 6, 121)
        );
        assert_eq!(
            (raised(1000, 0, true), raised(1000, 100, true), raised(0, 100, true)),
            (1000, 2000, 0)
        );
    }

    #[test]
    fn an_absorbed_moves_bp_stops_at_24_bits_or_with_the_wide_bp_at_40() {
        assert_eq!(raised(13_981_013, 20, false), BP24, "exactly");
        assert_eq!(raised(13_981_014, 20, false), BP24, "stopped");
        assert_eq!(raised(13_981_014, 20, true), 0x100_0000, "past 24 bits");
        assert_eq!(raised(BP24, 100, false), BP24);
        assert_eq!(raised(BP24, 100, true), 2 * BP24);
        assert_eq!(raised(BP40 - 1, 100, true), BP40);
        assert_eq!(raised(BP40, 1, true), BP40);
    }

    /// A bus of sparse bytes: an unwritten address reads zero.
    #[derive(Default)]
    struct Memory(BTreeMap<u32, u8>);

    impl Bus for Memory {
        fn read(&self, address: u32) -> u8 {
            self.0.get(&address).copied().unwrap_or(0)
        }

        fn write(&mut self, address: u32, value: u8) {
            self.0.insert(address, value);
        }
    }

    impl Memory {
        fn put(&mut self, address: u32, bytes: &[u8]) {
            for (k, &byte) in bytes.iter().enumerate() {
                self.write(address + k as u32, byte);
            }
        }

        fn bp(&self, slot: u32) -> u64 {
            let value = |at: u32, width: u32| {
                (0..width).map(|k| u64::from(self.read(at + k)) << (8 * k)).sum::<u64>()
            };
            value(party_record(slot) + 7, 3) | value(BLOCK + PARTY_HIGH as u32 + 2 * slot, 2) << 24
        }
    }

    const GAINS: u8 = 105;
    const ABSORBS: u8 = 106;
    /// A BP with a high part, and the one the snapshots hold.
    const NOW: u64 = 0x3_123456;
    const OWN: u64 = 0x2_654321;

    /// A party of three at [`NOW`]: one who gains BP and stands, one who has fallen, and a fallen one who absorbs
    /// without the key. The snapshots of the characters 1 to 3 hold [`OWN`].
    fn party() -> Memory {
        let mut memory = Memory::default();
        memory.put(0x20_8000, b"SSDP");
        memory.put(0x20_8004, &[1, 1, 0, 0]);
        memory.put(0x20_8008, &[Family::UnitRules as u8, 0, 2, 0, 0x00, 0x81, 0x20, 0]);
        memory.put(0x20_8100, &[GAINS, 0, 0x00, 0x84, 0x20, 0, ABSORBS, 0, 0x10, 0x84, 0x20, 0]);
        memory.put(0x20_8400, &[UNIT_ABSORBS_KI | UNIT_ABSORBS_BP, 0xFF, 0, 0, 20]);
        memory.put(0x20_8410, &[UNIT_ABSORBS_KI, 0xFF, 0]);
        memory.put(MARKER_AT, &MARKER);
        for (slot, (flags, unit)) in
            [(0xC0, GAINS), (0x80, GAINS), (0x80, ABSORBS)].iter().enumerate()
        {
            let (slot, id) = (slot as u32, slot as u8 + 1);
            let record = party_record(slot);
            memory.put(record, &[*flags, *unit]);
            memory.put(record + 0x1C, &[id]);
            memory.put(record + 7, &NOW.to_le_bytes()[..3]);
            memory.put(BLOCK + PARTY_HIGH as u32 + 2 * slot, &NOW.to_le_bytes()[3..5]);
            memory.put(state::snapshot_at(id), &OWN.to_le_bytes()[..3]);
            let high = BLOCK + state::snapshot_high(id).unwrap() as u32;
            memory.put(high, &OWN.to_le_bytes()[3..5]);
        }
        memory
    }

    #[test]
    fn the_fallen_who_gain_bp_have_the_bp_of_the_snapshot_back_and_no_one_else() {
        let mut memory = party();
        restore_fallen(&mut memory);
        assert_eq!([0, 1, 2].map(|slot| memory.bp(slot)), [NOW, OWN, NOW]);
    }

    #[test]
    fn a_number_is_its_digit_tiles_and_the_end() {
        assert_eq!(number_tiles(0), [0x80, 0xFF]);
        assert_eq!(number_tiles(5535), [0x85, 0x85, 0x83, 0x85, 0xFF]);
        assert_eq!(number_tiles(65535).len(), 6);
    }

    #[test]
    fn the_hooks_are_at_their_addresses_and_none_is_a_cheat_key() {
        let keys: Vec<u32> = hook_entries().iter().map(|entry| entry.key).collect();
        assert_eq!(keys, [0x05_A46B, 0x05_947B, 0x05_9D01, 0x03_8EA5, 0x03_8EF2]);
        let cheats = crate::cheats::entry_points();
        assert!(keys.iter().all(|key| !cheats.contains(key)));
    }
}
