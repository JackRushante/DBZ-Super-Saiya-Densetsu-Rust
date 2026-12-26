//! The money a won battle pays (`battle_money`, `docs/mods/tables.md`, "Money after battles"). The original pays none: its only
//! gifts of zeni are the story's event `01:D7F9` and the shop. A pack's feature has the victory pay in the same way as that
//! event: the amount is added to the zeni, capped at 999, with the money multipliers of the cheats ([`crate::cheats::pay_zeni`]).
//! The victory's own message "N XP gained!" gets a second line, "Got N Zeni!".
//!
//! **Where.** [`PAY_KEY`] is the call that starts the victory's message (`05:8F21`, the state `05:8F10`, run once a won
//! battle): the amount is paid there, its digits are put in the message's second number slot, and a mark says the message is to be
//! given its second line. The string reader then sends the engine to a copy of the string with that line ([`redirect`]). A lost
//! story battle shows another message and pays nothing; a gravity trial pays nothing either.
//!
//! **The player's option** (Options > Difficulty, "Zeni from battles", `super::choices`) has a won random battle pay without a
//! pack: a few zeni by the enemies beaten ([`option_pay`]), with the same message. Where a pack's feature pays, it alone does.

use super::redirect::overlay;
use super::state::enemy_record;
use super::{choices, drops, scaling, wrap};
use crate::data as d;
use ssd_mod::Family;
use ssd_mod::feature::BATTLE_MONEY;
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind};

/// `05:8F21`: the `JSL $0593A9` that starts the message in `Y` of a won battle.
pub(super) const PAY_KEY: u32 = 0x05_8F21;
/// The victory's message "N XP gained!" (the battle's table), as `Y` and the string reader know it.
const XP_MESSAGE: u16 = 0x0061;

/// The range of a random battle's pay and of any other battle's.
const RANDOM_PAY: (u32, u32) = (10, 150);
const STORY_PAY: (u32, u32) = (50, 200);

/// `$17C1`: the unit of each of the five enemies the battle began with (`$FF`: none), written at its start (`05:973E`).
const STARTED_WITH: u32 = 0x7E_17C1;
const ENEMIES: u32 = 5;

/// `$0EA3`: the encounter group of the battle.
const GROUP: u32 = 0x7E_0EA3;
/// The level and the class of an enemy record.
const RECORD_LEVEL: u32 = 0x02;
const RECORD_CLASS: u32 = 0x1B;
/// The message's second number slot: tiles, ended by `$FF`.
const NUMBER_2: u32 = 0x7E_1620;
const TABLE: u32 = 0x7E_0733;
const STRING: u32 = 0x7E_0723;
const BATTLE_TABLE: u8 = 1;
/// The mark that the victory's message has a second line, and the copy of the string after it: upper work RAM past the
/// wrap's scratch (`$7F:F700..F77F`), below the party `scene_ext` keeps at `$7F:F800`.
const MARK_AT: u32 = 0x7F_F780;
const MARK: [u8; 4] = *b"SSDm";
const SCRATCH: u32 = MARK_AT + 4;
const SPACE: u8 = 0x01;
const END: u8 = 0xFF;
/// The code of the message's second number.
const SECOND_NUMBER: u8 = 0xF7;

/// How hard an enemy team is, 0 to 100: 15 a head past the first (up to five), 3 a level of the enemies' mean level over
/// the party's from -5 to +5 (30), and the mean class (0 to 6) as up to 10.
#[must_use]
fn hardness(count: u32, levels_over: i32, class: u32) -> u32 {
    let heads = 15 * (count.clamp(1, 5) - 1);
    let levels = 3 * (levels_over.clamp(-5, 5) + 5) as u32;
    heads + levels + class.min(6) * 10 / 6
}

/// The zeni a battle pays: its range at the hardness.
#[must_use]
fn pay(random: bool, hardness: u32) -> u32 {
    let (low, high) = if random { RANDOM_PAY } else { STORY_PAY };
    low + (high - low) * hardness.min(100) / 100
}

/// The zeni the player's option pays for a random battle of `count` enemies: 1, and 1 more for every two enemies past the
/// first. The cheapest healing object costs 3 in every shop of the game, on Earth and on Namek, and the one that heals all
/// the HP 10 (`docs/re/data/battle.md`, "The rules a player adds"), so 1 is the closest whole amount to a tenth of it.
#[must_use]
fn option_pay(count: u32) -> u32 {
    count.div_ceil(2)
}

/// The victory's string with its second line: `string` up to its end (`FF FF`), a line end, "Got ", the second number and
/// " Zeni!". `None` for a string that does not end so.
#[must_use]
fn with_money(string: &[u8]) -> Option<Vec<u8>> {
    let body = string.strip_suffix(&[END, END])?;
    let word = |text| ssd_mod::tables::plain_tiles(text).ok();
    let mut out = body.to_vec();
    out.push(END);
    out.extend(word("Got")?);
    out.extend([SPACE, SECOND_NUMBER, SPACE]);
    out.extend(word("Zeni!")?);
    out.extend([END, END]);
    Some(out)
}

/// Whether the session's pack pays money for battles.
pub(super) fn on(ctx: &Ctx<'_>) -> bool {
    overlay(ctx, Family::Feature, BATTLE_MONEY).is_some_and(|at| ctx.peek8(at) != 0)
}

fn marked(ctx: &Ctx<'_>) -> bool {
    MARK.iter().enumerate().all(|(k, &byte)| ctx.peek8(MARK_AT + k as u32) == byte)
}

/// The zeni of the battle that has just been won: the enemies of its group against the party's level.
fn amount(ctx: &Ctx<'_>) -> Option<u32> {
    let party = scaling::party_level(ctx)?;
    let units = drops::group_units(ctx, ctx.peek8(GROUP));
    let (mut count, mut levels, mut classes) = (0_u32, 0_u32, 0_u32);
    for (slot, _) in (0..).zip(units).filter(|&(_, unit)| unit != END) {
        let record = enemy_record(slot);
        count += 1;
        levels += u32::from(ctx.peek8(record + RECORD_LEVEL));
        classes += u32::from(ctx.peek8(record + RECORD_CLASS));
    }
    // The forms an enemy left behind in the battle count as enemies beaten (`forms`).
    let (left, left_levels, left_classes) =
        super::unit_form::left_behind(|address| ctx.peek8(address));
    (count, levels, classes) = (count + left, levels + left_levels, classes + left_classes);
    if count == 0 {
        return None;
    }
    let over = (levels / count) as i32 - i32::from(party);
    Some(pay(scaling::random_battle(ctx), hardness(count, over, classes / count)))
}

/// The zeni of the player's option for the battle that has just been won, a random one: by the enemies it began with and
/// the forms they left behind.
fn option_amount(ctx: &Ctx<'_>) -> Option<u32> {
    if !choices::on(ctx, choices::BATTLE_ZENI) || !scaling::random_battle(ctx) {
        return None;
    }
    let units = (0..ENEMIES).filter(|&slot| ctx.peek8(STARTED_WITH + slot) != END).count() as u32;
    let (left, _, _) = super::unit_form::left_behind(|address| ctx.peek8(address));
    Some(option_pay(units + left)).filter(|&zeni| zeni != 0)
}

/// [`PAY_KEY`]: the won battle pays, once, before its message starts.
fn pay_wrapper(ctx: &mut Ctx<'_>) {
    if marked(ctx) {
        ctx.write8(MARK_AT, 0);
    }
    let pays =
        ctx.y() == XP_MESSAGE && super::gravity::trial(|address| ctx.peek8(address)).is_none();
    let paid = match (pays, on(ctx)) {
        (false, _) => None,
        (true, true) => amount(ctx).map(|zeni| crate::cheats::pay_zeni(ctx, zeni)),
        // What the option gives is what the message tells: a full purse takes no more, and there is no line then.
        (true, false) => option_amount(ctx).and_then(|zeni| {
            let before = ctx.peek16(d::ZENI);
            crate::cheats::pay_zeni(ctx, zeni);
            Some(u32::from(ctx.peek16(d::ZENI) - before)).filter(|&given| given != 0)
        }),
    };
    if let Some(given) = paid {
        for (k, tile) in (0..).zip(super::androids::number_tiles(given)) {
            ctx.write8(NUMBER_2 + k, tile);
        }
        for (k, &byte) in (0..).zip(&MARK) {
            ctx.write8(MARK_AT + k, byte);
        }
        log::info!("battle money: {given} zeni");
    }
    ctx.resume_at(PAY_KEY);
}

/// The string pointer the engine has just stored, sent to the copy with the money's line when the message is the victory's
/// and a battle has paid. Called by the string reader's hook before the wrap.
pub(super) fn redirect(ctx: &mut Ctx<'_>, pointer: u32) -> Option<u32> {
    if ctx.peek8(TABLE) != BATTLE_TABLE || ctx.peek16(STRING) != XP_MESSAGE || !marked(ctx) {
        return None;
    }
    let string = with_money(&wrap::read_string(|k| ctx.peek8(pointer + k)))?;
    for (k, byte) in (0..).zip(string) {
        ctx.write8(SCRATCH + k, byte);
    }
    Some(SCRATCH)
}

/// The hook of the feature, a `Patch`.
pub(super) fn hooks() -> Vec<HookEntry> {
    vec![HookEntry {
        name: "mod_battle_money".to_owned(),
        key: PAY_KEY,
        mode: HookMode::Patch,
        action: HookAction::Routine { func: pay_wrapper, ret: ReturnKind::Rtl },
        entry_m8: None,
        entry_x8: None,
        flags_mask: 0,
        verify_sample: 1,
        cycles: Some(0),
        bound: None,
        budget_frames: None,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_random_battle_pays_10_to_150_and_any_other_50_to_200() {
        // The easiest team: one enemy five levels or more under the party, of class 0. The hardest: five enemies five levels
        // or more over it, of class 6.
        assert_eq!((hardness(1, -5, 0), hardness(1, -40, 0)), (0, 0));
        assert_eq!((hardness(5, 5, 6), hardness(5, 40, 6)), (100, 100));
        assert_eq!((pay(true, 0), pay(true, 100)), (10, 150));
        assert_eq!((pay(false, 0), pay(false, 100)), (50, 200));
        assert_eq!(pay(true, 250), 150, "never past the range");
    }

    #[test]
    fn more_enemies_a_higher_level_and_a_higher_class_pay_more() {
        assert!(hardness(2, -3, 3) > hardness(1, -3, 3));
        assert!(hardness(2, 3, 3) > hardness(2, -3, 3));
        assert!(hardness(2, -3, 6) > hardness(2, -3, 0));
        // The chapters' random battles (enemies three levels under the party, class 3): one to five of them.
        let random: Vec<u32> = (1..=5).map(|count| pay(true, hardness(count, -3, 3))).collect();
        assert_eq!(random, [25, 46, 67, 88, 109]);
        // Their story battles (three levels over): one boss, then two.
        assert_eq!((pay(false, hardness(1, 3, 3)), pay(false, hardness(2, 3, 3))), (93, 116));
    }

    #[test]
    fn the_players_option_pays_1_to_3_by_the_enemies_beaten() {
        let paid: Vec<u32> = (0..=5).map(option_pay).collect();
        assert_eq!(paid, [0, 1, 1, 2, 2, 3]);
    }

    #[test]
    fn the_victorys_message_gets_a_second_line() {
        let string = with_money(&[0xF8, 0x01, 0x20, END, END]).expect("a whole string");
        let got = ssd_mod::tables::plain_tiles("Got").unwrap();
        let zeni = ssd_mod::tables::plain_tiles("Zeni!").unwrap();
        let expected: Vec<u8> = [
            vec![0xF8, 0x01, 0x20, END],
            got,
            vec![SPACE, SECOND_NUMBER, SPACE],
            zeni,
            vec![END, END],
        ]
        .concat();
        assert_eq!(string, expected);
        assert_eq!(with_money(&[0xF8]), None);
    }
}
