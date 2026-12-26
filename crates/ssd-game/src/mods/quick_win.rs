//! The quick win over weak enemies (Options > Difficulty, "Quick win", `super::choices`): a random battle whose enemies have
//! together less than half the BP of the party is won at once, with everything a win gives.
//!
//! **How.** The battle is built as any other and then ended through the original's own victory. Deciding on the map would be
//! shorter, but there the enemies' numbers do not exist yet: the records are what the party's level, a data pack and the
//! cheats have made of them. And the EXP, the levels, the objects, the zeni and their messages are all the work of the
//! state that ends a battle (`battle_phase` `$13`), so nothing here has to give them a second time. The original can end a
//! battle from any state in this way: its debug switch (`$1700`, bit 7) does it with a button of the second pad (`05:8235`).
//!
//! 1. [`DECIDE_KEY`], when a new battle's records are complete and the EXP award has been cleared, before anything has
//!    been drawn: the rule is judged once ([`is_weak`]). A battle that passes goes to the action view straight away, as the end of the
//!    commands takes it there (`01:9E75`), so the commands are never shown, and is marked ([`QUICK_HELD`]).
//! 2. [`ROUND_KEY`], when the action view would choose the first attack: each enemy is beaten as a blow does it
//!    (`05:A9AA`: its EXP added with the game's award, its standing bit and HP cleared, the count lowered), the two side records get a
//!    fighter and an enemy, which the victory names, and nobody attacks: the view goes on to load its picture.
//! 3. [`LOADED_KEY`], when the sky, the message box and the letters are in place, which the victory needs and does not
//!    load: the battle's state becomes the one a last blow leaves (`05:9FD1`).
//!
//! **Which battles.** Only one whose group the game's own random pick gave (`scaling::random_battle`: a script's battle, a
//! story branch, a change of form and a trial have none), outside a scene, with no story battle in progress, no enemy with a next
//! form, and no Scouter worn (its reading of an enemy belongs to the commands' view). Anything else is fought.

use super::choices::{self, QUICK_HELD, QUICK_WIN};
use super::scene_ext::Cpu;
use super::state::{
    self, BLOCK, ENEMY_SLOTS, MARKER, MARKER_AT, PARTY_SLOTS, enemy_record, party_record,
};
use super::{scaling, story_battle, unit_form};
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind, RoutineFn};

/// `00:907E`: the `JSL $008324` after a new battle's records (`01:F4A2`) and its battle start (`05:9701`) are done.
pub(super) const DECIDE_KEY: u32 = 0x00_907E;
/// `05:844E`: the action view's `battle_phase` 1, the choice of the next attack; and its end, which sets the two sides' picture
/// up and goes on to phase 2.
pub(super) const ROUND_KEY: u32 = 0x05_844E;
const ROUND_END: u32 = 0x05_86DE;
/// `05:8887`: the last step of phase 2, which has loaded the view's picture; and an `RTL` of that phase.
pub(super) const LOADED_KEY: u32 = 0x05_8887;
const LOADED_DONE: u32 = 0x05_8886;

/// `game_mode` and `field_state`, and the values the end of the commands gives them for the action view (`01:9E75`).
const GAME_MODE: u32 = 0x7E_0024;
const FIELD_STATE: u32 = 0x7E_0025;
const TO_ACTION: (u8, u8) = (0x84, 2);
/// `$0C3E`, `$1126` and `$0D63`, which it sets and clears as it goes.
const COMMANDS_OVER: u32 = 0x7E_0C3E;
const COMMANDS_LEFT: [u32; 2] = [0x7E_1126, 0x7E_0D63];

/// The fade in the commands' screen has just asked for: its request, its two counters and its step. At its end it would set
/// `field_state`, by then the action view's; cleared as its own end does (`00:8451`).
const FADE: [u32; 4] = [0x7E_0D8C, 0x7E_0719, 0x7E_0716, 0x7E_071A];

/// The PPU's mosaic, which the map's way into the battle has left at its widest and that fade would have undone, and its value then.
const MOSAIC: u32 = 0x00_2106;
const NO_MOSAIC: u8 = 0x0F;

/// The story's own states: a scene under way (`$1648`, bit 7), the flags of a scripted fight (`$01D6`) and of one that ends
/// another way (`$01E7`, bit 1).
const SCENE_STATE: u32 = 0x7E_1648;
const SCRIPTED: u32 = 0x7E_01D6;
const SCRIPTED_BITS: u8 = 0xE0;
const OTHER_END: u32 = 0x7E_01E7;
const OTHER_END_BIT: u8 = 0x02;
/// The Scouter is worn (bit 7).
const SCOUTER: u32 = 0x7E_01AE;

/// `$0EA3`: the group of the battle; `$0EA0`: the enemies standing.
const GROUP: u32 = 0x7E_0EA3;
const ENEMY_COUNT: u32 = 0x7E_0EA0;
/// A record's flags (bit 6: it stands), unit, HP and BP (24 bits), and its length.
const FLAGS: u32 = 0x00;
const STANDING: u8 = 0x40;
const UNIT: u32 = 0x01;
const HP: u32 = 0x03;
const BP: u32 = 0x07;
const RECORD: u32 = 0x20;

/// The copy of the party record at `Y` to side A, and of the enemy record at `Y` to side B (both `RTL`).
const PARTY_TO_SIDE_A: u32 = 0x05_AE81;
const ENEMY_TO_SIDE_B: u32 = 0x05_AE16;
/// `$14C2`: the side that acts (0: the party); `$14E4`, `$14E0`: the message shown and the one to show; and the turn's flags.
const NO_TURN: [u32; 6] =
    [0x7E_14C2, 0x7E_14E0, 0x7E_14E0 + 1, 0x7E_14E4, 0x7E_14E4 + 1, 0x7E_14C7];
/// The state of the battle: the result, the phase, its step, and `$B6`, as the last blow leaves them (`05:9FD1`); and the two
/// fighters' picture (`+20` of their side records, `$80`: none) and its drawing (`+21`), off as in every victory.
const RESULT: u32 = 0x7E_15FA;
const PHASE: u32 = 0x7E_00AB;
const PHASE_STATE: u32 = 0x7E_00AC;
const WON: [(u32, u8); 8] = [
    (0x7E_00B6, 3),
    (RESULT, 0x80),
    (PHASE, 0x13),
    (PHASE_STATE, 0),
    (0x7E_1420, 0x80),
    (0x7E_1421, 0x80),
    (0x7E_1460, 0x80),
    (0x7E_1461, 0x80),
];

/// Whether enemies of `enemies` BP in all are weak for a party of `party` BP in all: less than half.
#[must_use]
fn is_weak(enemies: u64, party: u64) -> bool {
    enemies != 0 && enemies.saturating_mul(2) < party
}

/// The BP of a record, with its high part where the mod state block holds one.
fn bp(ctx: &Ctx<'_>, record: u32) -> u64 {
    let low = u32::from(ctx.peek16(record + BP)) | u32::from(ctx.peek8(record + BP + 2)) << 16;
    let live = (MARKER_AT..).zip(MARKER).all(|(at, byte)| ctx.peek8(at) == byte);
    let high = state::record_high(record).filter(|_| live);
    state::wide(low, high.map_or(0, |offset| ctx.peek16(BLOCK + offset as u32)))
}

/// The BP of the records in `records` that stand, in all.
fn standing_bp(ctx: &Ctx<'_>, records: impl Iterator<Item = u32>) -> u64 {
    records
        .filter(|&record| ctx.peek8(record + FLAGS) & STANDING != 0)
        .map(|record| bp(ctx, record))
        .sum()
}

/// Whether the battle just built is an ordinary random one, and nothing else.
fn ordinary(ctx: &mut Ctx<'_>) -> bool {
    scaling::random_battle(ctx)
        && !crate::cheats::SCRIPTED_LOSS.contains(&ctx.peek8(GROUP))
        && super::gravity::trial(|address| ctx.peek8(address)).is_none()
        && ctx.peek8(SCENE_STATE) & 0x80 == 0
        && ctx.peek8(SCRIPTED) & SCRIPTED_BITS == 0
        && ctx.peek8(OTHER_END) & OTHER_END_BIT == 0
        && ctx.peek8(SCOUTER) & 0x80 == 0
        && !story_battle::is_story(&Cpu(&mut *ctx))
        && (0..ENEMY_SLOTS).all(|slot| {
            let unit = ctx.peek8(enemy_record(slot) + UNIT);
            ctx.peek8(enemy_record(slot) + FLAGS) & STANDING == 0
                || unit_form::form(&Cpu(&mut *ctx), unit).is_none()
        })
}

/// [`DECIDE_KEY`]: a new battle is complete; an ordinary one of weak enemies goes to its end.
fn decide(ctx: &mut Ctx<'_>) {
    let flags = choices::flags(ctx);
    if flags & QUICK_HELD != 0 {
        // A mark no battle took (a state loaded in between).
        choices::set_flags(ctx, flags & !QUICK_HELD);
    }
    if flags & QUICK_WIN != 0 && ordinary(ctx) {
        let enemies = standing_bp(ctx, (0..ENEMY_SLOTS).map(enemy_record));
        let party = standing_bp(ctx, (0..PARTY_SLOTS).map(party_record));
        if is_weak(enemies, party) {
            log::info!("quick win: enemies of {enemies} BP against {party}");
            choices::set_flags(ctx, flags | QUICK_HELD);
            ctx.write8(COMMANDS_OVER, 0x80);
            for at in COMMANDS_LEFT.into_iter().chain(FADE) {
                ctx.write8(at, 0);
            }
            ctx.write8(MOSAIC, NO_MOSAIC);
            let (mode, state) = TO_ACTION;
            ctx.write8(FIELD_STATE, state);
            ctx.write8(GAME_MODE, mode);
        }
    }
    ctx.resume_at(DECIDE_KEY);
}

/// [`ROUND_KEY`]: the enemies of a battle marked by [`decide`] are beaten in place of the first attack.
fn round(ctx: &mut Ctx<'_>) {
    let flags = choices::flags(ctx);
    if flags & QUICK_HELD == 0 {
        ctx.resume_at(ROUND_KEY);
        return;
    }
    let standing = |ctx: &Ctx<'_>, record: u32| ctx.peek8(record + FLAGS) & STANDING != 0;
    let fighter = (0..PARTY_SLOTS).find(|&slot| standing(ctx, party_record(slot)));
    let beaten: Vec<u32> =
        (0..ENEMY_SLOTS).filter(|&slot| standing(ctx, enemy_record(slot))).collect();
    let (Some(fighter), Some(&last)) = (fighter, beaten.last()) else {
        // Nobody to win or to beat: the round goes on as it would have.
        choices::set_flags(ctx, flags & !QUICK_HELD);
        ctx.resume_at(ROUND_KEY);
        return;
    };
    for &slot in &beaten {
        unit_form::award(ctx, slot);
        let record = enemy_record(slot);
        ctx.write8(record + FLAGS, ctx.peek8(record + FLAGS) & !STANDING);
        ctx.write16(record + HP, 0);
        ctx.write8(ENEMY_COUNT, ctx.peek8(ENEMY_COUNT).saturating_sub(1));
    }
    for (copy, slot) in [(PARTY_TO_SIDE_A, fighter), (ENEMY_TO_SIDE_B, last)] {
        ctx.set_y((slot * RECORD) as u16);
        unit_form::call(ctx, copy);
    }
    for at in NO_TURN {
        ctx.write8(at, 0);
    }
    ctx.resume_at(ROUND_END);
}

/// [`LOADED_KEY`]: the view of that battle has its picture, and opens on the victory.
fn loaded(ctx: &mut Ctx<'_>) {
    let flags = choices::flags(ctx);
    if flags & QUICK_HELD == 0 {
        ctx.resume_at(LOADED_KEY);
        return;
    }
    choices::set_flags(ctx, flags & !QUICK_HELD);
    for (at, value) in WON {
        ctx.write8(at, value);
    }
    ctx.resume_at(LOADED_DONE);
}

/// The hooks of the rule, all `Patch`.
pub(super) fn hooks() -> Vec<HookEntry> {
    [
        ("mod_quick_win_decide", DECIDE_KEY, decide as RoutineFn),
        ("mod_quick_win_round", ROUND_KEY, round),
        ("mod_quick_win_loaded", LOADED_KEY, loaded),
    ]
    .into_iter()
    .map(|(name, key, func)| HookEntry {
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
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enemies_are_weak_under_half_the_partys_bp_and_not_at_half() {
        assert!(is_weak(499, 1_000));
        assert!(!is_weak(500, 1_000), "exactly half is fought");
        assert!(!is_weak(501, 1_000));
        assert!(is_weak(1, 3) && !is_weak(1, 2));
        assert!(!is_weak(0, 1_000), "enemies without a BP are not judged");
        let widest = (1_u64 << 40) - 1;
        assert!(is_weak(5 * widest, 11 * widest) && !is_weak(5 * widest, 9 * widest));
    }

    #[test]
    fn the_hooks_are_at_their_addresses_and_none_is_a_cheat_key() {
        let keys: Vec<u32> = hooks().iter().map(|entry| entry.key).collect();
        assert_eq!(keys, [0x00_907E, 0x05_844E, 0x05_8887]);
        let cheats = crate::cheats::entry_points();
        assert!(keys.iter().all(|key| !cheats.contains(key)));
    }
}
