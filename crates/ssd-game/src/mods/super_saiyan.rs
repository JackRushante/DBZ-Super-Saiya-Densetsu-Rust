//! **`super_saiyan_card`** (`docs/mods/features.md`): a command with which the player turns a fighter into a Super Saiyan.
//! The original has no such command: Goku's transformation is a step of the last fight (`docs/re/data/kaioken-bp.md`,
//! section 6), and Vegeta's Super Saiyan is a unit only an enemy has. A pack puts an attack in the character's command list
//! and names it here, with the characters that may turn ([`FIGHTERS`]), each always or from an extended flag on.
//!
//! **The turn** is the original's own transformation. When the party's fighter whose turn it is has chosen the card
//! ([`TRIGGER_KEY`], where the game looks for the story's Super Saiyan), the game's phase for it runs (`$AB = $1A`, battle
//! animation [`ANIMATION`]: the flashes, the close-up of the hair turning gold and the aura): no attack, no damage. The
//! story's lines of that animation are left out but the last, "I have become a Super Saiyan!" ([`LINE_KEY`]), and for
//! Vegeta the units the animation draws are his own ([`DRAW_KEY`], [`FORM_KEY`], [`POSE_KEY`]). The story's animation
//! goes back to its cry for the party's fallen friends while one is left to name ([`FALLEN_KEY`]): the card's turn, which
//! has no cry, goes on past it. When the animation ends
//! ([`DONE_KEY`]) the fighter's record takes the Super Saiyan's unit, full HP and KI (less `ki_cost`), and the BP times
//! `bp_percent` (40 bits where the mod state block is live); his turn is over.
//!
//! **The end of the battle** ([`battle_end`]). The party's Super Saiyans turn back into the units they had. One who falls
//! turns back when the round is over ([`super::fallen`]).
//!
//! **The KI cost** ([`KI_KEY`]). `05:9C57` ends every move: it takes the move's cost, a word in `$00` (plus the Kaioken's
//! surcharge in `$08`), from the acting side record's KI, which stops at 0. While the party's fighter is a Super Saiyan,
//! `ki_cost` is added to `$00`. `$08` is left alone: a nonzero `$08` is what stops the Kaioken when the KI runs out.
//!
//! The slot of the feature is `[attack, bp_percent (2)]`, or `[SAIYAN_CHARACTERS, attack, bp_percent (2), ki_cost,
//! goku (2), vegeta (2)]` (`ssd_mod::feature`).

use super::androids::has_rule;
use super::redirect::overlay;
use super::scene_ext::{self, Bus, Cpu};
use super::state::{self, BLOCK, PARTY_SLOTS, party_record, side_record};
use ssd_mod::Family;
use ssd_mod::feature::{SAIYAN_CHARACTERS, SUPER_SAIYAN_CARD, UNLOCK_ALWAYS, UNLOCK_NEVER};
use ssd_mod::tables::UNIT_ENDLESS_KI;
use ssd_oracle::Ctx;

/// `05:8772`: the action under way has its side records, and the game looks whether the story's Super Saiyan comes
/// (`LDA $0EA3`).
pub(super) const TRIGGER_KEY: u32 = 0x05_8772;
/// `05:879D`: the original's start of the transformation: animation [`ANIMATION`], then the phase `$1A`.
const TRANSFORM: u32 = 0x05_879D;
/// `05:87A8`: the original's start clears Goku's Kaioken and Spirit Bomb; `05:87B1` goes on after that.
pub(super) const CLEAR_KEY: u32 = 0x05_87A8;
const CLEARED: u32 = 0x05_87B1;
/// `05:92E0`: the phase `$1A` has played its animation; `05:92ED` goes on after the game's mark of Goku's turn.
pub(super) const DONE_KEY: u32 = 0x05_92E0;
const MARKED: u32 = 0x05_92ED;
/// `05:D140`: the battle animation's instruction that starts the message in Y; `05:D144` is after the call.
pub(super) const LINE_KEY: u32 = 0x05_D140;
const LINE_DONE: u32 = 0x05_D144;
/// `05:D444`: the battle animation's instruction that goes back to the cry for the fallen (`$14D2`, a bit a friend of the
/// party who fell in the battle, which the cry clears as it names them) while one is left to name; `05:D449` is its way
/// on when none is.
pub(super) const FALLEN_KEY: u32 = 0x05_D444;
const NONE_FALLEN: u32 = 0x05_D449;
/// `$14D2`: the fallen friends' bits.
#[cfg(test)]
const FALLEN: u32 = 0x7E_14D2;
/// `05:D7CE` and `05:D408`: the battle animation's instructions that draw a side as the unit in `$04`, `$05`.
pub(super) const FORM_KEY: u32 = 0x05_D7CE;
pub(super) const DRAW_KEY: u32 = 0x05_D408;
/// `05:D531`: the battle animation's instruction that holds a side in the pose in `$05`.
pub(super) const POSE_KEY: u32 = 0x05_D531;
/// The battle animation of the story's Super Saiyan.
#[cfg(test)]
const ANIMATION: u8 = 0x68;
/// The battle's messages 285 to 288 are the story's: Goku's cry for Krillin and at Frieza.
const STORY_LINES: std::ops::RangeInclusive<u16> = 285..=288;
/// Goku's units in the animation: plain and Super Saiyan.
const DRAWN: [u8; 2] = [0x00, 0x3B];
/// Goku's poses in the animation that Vegeta's graphics have elsewhere: the two close-ups of the eyes and the stance in the
/// aura, each with Vegeta's pose of the same.
const VEGETA_POSES: [(u8, u8); 3] = [(37, 34), (39, 34), (33, 5)];
/// `05:9CFE` (M8): in the routine that ends every move, the move's KI cost is in `$00` and is about to be taken from the
/// acting side record's KI.
pub(super) const KI_KEY: u32 = 0x05_9CFE;
/// `01:9EE3` (the party member's commands menu): the move's cost is in `$00`, and is about to be compared with the KI
/// (`$0B05`) of the party record at offset Y.
pub(super) const MENU_KEY: u32 = 0x01_9EE3;
/// The transformation under way: two bytes of the mod state block, [`TURNING`] and the fighter's index in [`FIGHTERS`]
/// plus one, until the animation ends.
const TURNING_AT: u32 = BLOCK + state::SSJ_TURNING as u32;
const TURNING: u8 = b'J';
/// A fighter who starts the next battle transformed (the scene command `saiyan.next`): two bytes of the mod state block,
/// [`ARRIVING`] and the character's id, until that battle's start.
const ARRIVING_AT: u32 = BLOCK + state::SSJ_ARRIVING as u32;
const ARRIVING: u8 = b'N';
/// `$14C3`: the offset of the party record whose action is under way.
const ACTOR: u32 = 0x7E_14C3;
/// `$AB`: the battle's phase; `$13` ends a battle and starts by restoring the party's BP.
const PHASE: u32 = 0x7E_00AB;
const END_PHASE: u8 = 0x13;
const NEXT_FORM: u8 = 0x16;
/// The mark of a turn that is over, in a record's `+18`.
const REC_ACTED: u32 = 0x18;
const ACTED: u8 = 0x70;
/// `$14C2`: bit 0 says that the enemy side attacks.
const ACTIVE_SIDE: u32 = 0x7E_14C2;
/// `$00`: the move's KI cost, a word.
const MOVE_COST: u32 = 0x7E_0000;

/// What a transformed fighter was: his own unit, and the hundredths his BP was raised to, in their order (a form over a
/// form has two).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Before {
    pub(super) unit: u8,
    pub(super) percents: [u16; 2],
}

/// A character the card can name.
struct Fighter {
    /// The party's units of the character before he is a Super Saiyan.
    units: &'static [u8],
    /// The unit he turns into.
    super_saiyan: u8,
    /// The unit he turns back into when his KI runs out: the one a Kaioken's end gives Goku.
    normal: u8,
}

/// The characters, in the order of the slot's unlocks: Goku (plain, with the Kaioken learned, and with the Kaioken on;
/// unit 59 is his Super Saiyan) and Vegeta (the party's unit 80; unit 75 is his Super Saiyan, with the same command
/// list).
const FIGHTERS: [Fighter; 2] = [
    Fighter { units: &[0x00, 0x39, 0x3A], super_saiyan: 0x3B, normal: 0x39 },
    Fighter { units: &[80], super_saiyan: 75, normal: 80 },
];

/// A record's unit, HP, KI, BP (24 bits), maximum HP, chosen command and that command's slot.
const REC_UNIT: u32 = 0x01;
const REC_HP: u32 = 0x03;
const REC_BP: u32 = 0x07;
const REC_KI: u32 = 0x05;
const REC_MAXIMA: u32 = 0x0A;
const REC_COMMAND: u32 = 0x12;
const REC_SLOT: u32 = 0x1F;
/// A record's character id.
const REC_CHARACTER: u32 = 0x1C;
/// The largest BP a record alone holds.
const NARROW_BP: u64 = 0xFF_FFFF;

/// What the feature's slot says.
struct Card {
    attack: u8,
    bp_percent: u16,
    ki_cost: u8,
    /// For each of [`FIGHTERS`], `UNLOCK_ALWAYS`, `UNLOCK_NEVER` or an extended flag.
    unlocks: [u16; FIGHTERS.len()],
}

fn word(bus: &impl Bus, at: u32) -> u16 {
    u16::from_le_bytes([bus.read(at), bus.read(at + 1)])
}

fn set_word(bus: &mut impl Bus, at: u32, value: u16) {
    let [low, high] = value.to_le_bytes();
    bus.write(at, low);
    bus.write(at + 1, high);
}

impl Card {
    /// The card in the slot at `at`. A slot of the first set is Goku's alone, always and at no KI cost.
    fn read(bus: &impl Bus, at: u32) -> Self {
        if bus.read(at) == SAIYAN_CHARACTERS {
            Self {
                attack: bus.read(at + 1),
                bp_percent: word(bus, at + 2),
                ki_cost: bus.read(at + 4),
                unlocks: std::array::from_fn(|k| word(bus, at + 5 + 2 * k as u32)),
            }
        } else {
            Self {
                attack: bus.read(at),
                bp_percent: word(bus, at + 1),
                ki_cost: 0,
                unlocks: [UNLOCK_ALWAYS, UNLOCK_NEVER],
            }
        }
    }
}

/// The BP of the Super Saiyan: `percent` hundredths of `bp`, at most what the record holds, with the high part when
/// `wide`.
#[must_use]
pub(super) fn super_saiyan_bp(bp: u64, percent: u16, wide: bool) -> u64 {
    let boosted = bp.saturating_mul(u64::from(percent)) / 100;
    if wide { boosted } else { boosted.min(NARROW_BP) }
}

/// Whether the character whose unlock is `unlock` may turn: always, never, or from an extended flag on.
fn unlocked(bus: &impl Bus, unlock: u16) -> bool {
    match unlock {
        UNLOCK_ALWAYS => true,
        UNLOCK_NEVER => false,
        flag => scene_ext::is_set(bus, flag),
    }
}

/// The party record at `offset` and the fighter it can turn as: he has chosen the card, and his Super Saiyan is unlocked.
fn candidate(bus: &impl Bus, card: &Card, offset: u32) -> Option<(u32, usize)> {
    if offset >= 0x20 * PARTY_SLOTS {
        return None;
    }
    let record = party_record(0) + offset;
    if bus.read(record + REC_COMMAND) != card.attack {
        return None;
    }
    let unit = bus.read(record + REC_UNIT);
    let (index, (_, &unlock)) = FIGHTERS
        .iter()
        .zip(&card.unlocks)
        .enumerate()
        .find(|(_, (fighter, _))| fighter.units.contains(&unit))?;
    unlocked(bus, unlock).then_some((record, index))
}

/// [`TRIGGER_KEY`] on a bus: whether the party's action under way is a transformation, which it then marks.
fn trigger(bus: &mut impl Bus, params: u32) -> bool {
    if bus.read(ACTIVE_SIDE) & 1 != 0 {
        return false;
    }
    let card = Card::read(bus, params);
    let Some((_, index)) = candidate(bus, &card, u32::from(word(bus, ACTOR))) else { return false };
    bus.write(TURNING_AT, TURNING);
    bus.write(TURNING_AT + 1, index as u8 + 1);
    true
}

/// The index in [`FIGHTERS`] of the fighter whose transformation is under way.
fn turning(read: impl Fn(u32) -> u8) -> Option<usize> {
    let index = usize::from(read(TURNING_AT + 1)).checked_sub(1)?;
    (read(TURNING_AT) == TURNING && index < FIGHTERS.len()).then_some(index)
}

/// The unit the animation draws in place of `unit`, for the fighter `index`: Goku's units become the fighter's own.
fn drawn_as(index: usize, unit: u8) -> u8 {
    let fighter = &FIGHTERS[index];
    match unit {
        _ if index == 0 => unit,
        u if u == DRAWN[0] => fighter.normal,
        u if u == DRAWN[1] => fighter.super_saiyan,
        u => u,
    }
}

/// The pose the animation holds in place of Goku's `pose`, for the fighter `index`.
fn posed_as(index: usize, pose: u8) -> u8 {
    if index == 0 { pose } else { vegeta_pose(pose) }
}

/// Vegeta's pose in place of Goku's `pose` in the animation (`forms` too).
pub(super) fn vegeta_pose(pose: u8) -> u8 {
    VEGETA_POSES.iter().find(|(goku, _)| *goku == pose).map_or(pose, |&(_, vegeta)| vegeta)
}

/// [`DONE_KEY`] on a bus: the fighter whose animation has ended is the Super Saiyan, and his turn is over. Whether a
/// transformation was under way.
fn turn(bus: &mut impl Bus, params: u32) -> bool {
    if turning(|at| bus.read(at)).is_none() {
        return false;
    }
    bus.write(TURNING_AT, 0);
    bus.write(TURNING_AT + 1, 0);
    let card = Card::read(bus, params);
    let offset = u32::from(word(bus, ACTOR));
    let Some((record, index)) = candidate(bus, &card, offset) else { return false };
    take_form(bus, &card, record, offset / 0x20, &FIGHTERS[index]);
    let ki = word(bus, record + REC_KI).saturating_sub(u16::from(card.ki_cost));
    set_word(bus, record + REC_KI, ki);
    bus.write(record + REC_COMMAND, 0);
    bus.write(record + REC_SLOT, 0);
    let acted = bus.read(record + REC_ACTED) | ACTED;
    bus.write(record + REC_ACTED, acted);
    true
}

/// The record of party `slot` takes the Super Saiyan's form: the unit (the one he had is remembered), full HP and KI and
/// the BP times `bp_percent`.
fn take_form(bus: &mut impl Bus, card: &Card, record: u32, slot: u32, fighter: &Fighter) {
    take_unit(bus, card.bp_percent, record, slot, fighter.super_saiyan);
}

/// The record of party `slot` takes the form of `form`: that unit (the one he had is remembered), full HP and KI and the
/// BP times `bp_percent` (`forms` too).
pub(super) fn take_unit(bus: &mut impl Bus, bp_percent: u16, record: u32, slot: u32, form: u8) {
    let unit = bus.read(record + REC_UNIT);
    let wide = (0..4).all(|k| bus.read(state::MARKER_AT + k) == state::MARKER[k as usize]);
    let high_at = BLOCK + state::PARTY_HIGH as u32 + 2 * slot;
    let low =
        u32::from(word(bus, record + REC_BP)) | u32::from(bus.read(record + REC_BP + 2)) << 16;
    let high = if wide { word(bus, high_at) } else { 0 };
    let boosted = super_saiyan_bp(state::wide(low, high), bp_percent, wide);
    let (low, high) = state::split(boosted);
    set_word(bus, record + REC_BP, low as u16);
    bus.write(record + REC_BP + 2, (low >> 16) as u8);
    if wide {
        set_word(bus, high_at, high);
    }
    remember_unit(bus, record, unit);
    bus.write(record + REC_UNIT, form);
    // Full HP and KI, as the original's transformation gives: the maxima (`+0A`, `+0C`) over `+03`, `+05`.
    for k in 0..4 {
        let byte = bus.read(record + REC_MAXIMA + k);
        bus.write(record + REC_HP + k, byte);
    }
}

/// The scene command `saiyan.next`: `character` starts the next battle as a Super Saiyan.
pub(super) fn arrive_next(bus: &mut impl Bus, character: u8) {
    // A character with an open form of the packs arrives in that form (`forms`).
    if super::forms::arrive_next(bus, character) {
        return;
    }
    bus.write(ARRIVING_AT, ARRIVING);
    bus.write(ARRIVING_AT + 1, character);
}

/// The start of a battle, once the game has kept the party's BP for its end (so that the boost goes with the form): the
/// character marked by [`arrive_next`] takes his Super Saiyan's form, when the card names him and he is unlocked.
fn arrive(bus: &mut impl Bus, params: u32) {
    if bus.read(ARRIVING_AT) != ARRIVING {
        return;
    }
    let character = bus.read(ARRIVING_AT + 1);
    bus.write(ARRIVING_AT, 0);
    bus.write(ARRIVING_AT + 1, 0);
    let card = Card::read(bus, params);
    for slot in 0..PARTY_SLOTS {
        let record = party_record(slot);
        // A slot out of use holds what an earlier party left.
        if bus.read(record) < 0xC0 || bus.read(record + REC_CHARACTER) != character {
            continue;
        }
        let unit = bus.read(record + REC_UNIT);
        let found = FIGHTERS
            .iter()
            .zip(card.unlocks)
            .find(|(fighter, unlock)| fighter.units.contains(&unit) && unlocked(bus, *unlock));
        if let Some((fighter, _)) = found {
            take_form(bus, &card, record, slot, fighter);
            return;
        }
    }
}

/// [`arrive`], with the feature on: the snapshot's save calls it.
pub(super) fn battle_start(ctx: &mut Ctx<'_>) {
    super::forms::battle_start(ctx);
    if let Some(at) = overlay(ctx, Family::Feature, SUPER_SAIYAN_CARD) {
        arrive(&mut Cpu(&mut *ctx), at);
    }
}

/// The end of a battle on a bus ([`crate::mods::scene_ext`]'s hook): every Super Saiyan of the party, of a character the
/// card names, is himself again; not when the battle only goes on in the enemy's next form ([`NEXT_FORM`]). A battle that
/// ended through the phase [`END_PHASE`] has had its BP restored, by the game for those who stood and by `fallen` for the
/// others (and may have raised it since); one that left otherwise (a flight) takes the BP of the snapshot.
fn end(bus: &mut impl Bus, params: u32) {
    if bus.read(PHASE) == NEXT_FORM {
        return;
    }
    bus.write(TURNING_AT, 0);
    bus.write(TURNING_AT + 1, 0);
    let card = Card::read(bus, params);
    let restored = bus.read(PHASE) == END_PHASE;
    for slot in 0..PARTY_SLOTS {
        let record = party_record(slot);
        let Some(fighter) = transformed(&card, bus.read(record + REC_UNIT)) else { continue };
        if restored {
            let unit = unit_before(bus, record, fighter);
            bus.write(record + REC_UNIT, unit);
        } else {
            turn_back_record(bus, record, fighter, BLOCK + state::PARTY_HIGH as u32 + 2 * slot);
        }
    }
}

/// The end of a battle, with the feature on.
pub(super) fn battle_end(ctx: &mut Ctx<'_>) {
    super::forms::battle_end(ctx);
    if let Some(at) = overlay(ctx, Family::Feature, SUPER_SAIYAN_CARD) {
        end(&mut Cpu(&mut *ctx), at);
    }
}

/// Remembers the unit the record's character had before the transformation (the marker's first write clears the bytes).
pub(super) fn remember_unit(bus: &mut impl Bus, record: u32, unit: u8) {
    let id = bus.read(record + REC_CHARACTER);
    if id >= state::CHARACTERS {
        return;
    }
    let marked = (0..4)
        .all(|k| bus.read(state::BEFORE_UNIT_MARKER_AT + k) == state::BEFORE_UNIT_MARK[k as usize]);
    if !marked {
        for k in 0..u32::from(state::CHARACTERS) {
            bus.write(state::before_unit_at(0) + k, 0);
        }
        for (k, &byte) in state::BEFORE_UNIT_MARK.iter().enumerate() {
            bus.write(state::BEFORE_UNIT_MARKER_AT + k as u32, byte);
        }
    }
    bus.write(state::before_unit_at(id), unit.wrapping_add(1));
}

/// The unit the record's character turns back into: the one he had before the transformation, when it is one of the
/// fighter's own and was remembered, else the fighter's normal unit.
fn unit_before(bus: &impl Bus, record: u32, fighter: &Fighter) -> u8 {
    remembered(bus, record, fighter.units, fighter.normal)
}

/// The unit the record's character had before a form, when it is one of `units` and was remembered, else `normal`.
pub(super) fn remembered(bus: &impl Bus, record: u32, units: &[u8], normal: u8) -> u8 {
    let id = bus.read(record + REC_CHARACTER);
    let marked = (0..4)
        .all(|k| bus.read(state::BEFORE_UNIT_MARKER_AT + k) == state::BEFORE_UNIT_MARK[k as usize]);
    if id >= state::CHARACTERS || !marked {
        return normal;
    }
    match bus.read(state::before_unit_at(id)).checked_sub(1) {
        Some(unit) if units.contains(&unit) => unit,
        _ => normal,
    }
}

/// What the record at `record` was before he became the card's Super Saiyan; `None` when he is not, or without the card.
pub(super) fn before(bus: &impl Bus, record: u32) -> Option<Before> {
    let at = ssd_mod::find(|at| bus.read(at), Family::Feature, SUPER_SAIYAN_CARD)?;
    let card = Card::read(bus, at);
    let fighter = transformed(&card, bus.read(record + REC_UNIT))?;
    Some(Before { unit: unit_before(bus, record, fighter), percents: [card.bp_percent, 100] })
}

/// The hundredths the card raises the battle power of the fighter with the own unit `unit` to, when it names him.
pub(super) fn raises(bus: &impl Bus, unit: u8) -> Option<[u16; 2]> {
    let at = ssd_mod::find(|at| bus.read(at), Family::Feature, SUPER_SAIYAN_CARD)?;
    let card = Card::read(bus, at);
    let named = |(fighter, unlock): (&Fighter, u16)| {
        unlock != UNLOCK_NEVER && fighter.units.contains(&unit)
    };
    FIGHTERS.iter().zip(card.unlocks).any(named).then_some([card.bp_percent, 100])
}

/// The fighter whose Super Saiyan form `unit` is, when the card names the character and does not set it to "never".
fn transformed<'a>(card: &Card, unit: u8) -> Option<&'a Fighter> {
    FIGHTERS
        .iter()
        .zip(card.unlocks)
        .find(|(fighter, unlock)| *unlock != UNLOCK_NEVER && fighter.super_saiyan == unit)
        .map(|(fighter, _)| fighter)
}

/// Gives the record at `record` its normal unit and the BP the snapshot holds for its character. The BP's high part follows
/// where the mod state block is live: `high_at` is where the record's own is.
fn turn_back_record(bus: &mut impl Bus, record: u32, fighter: &Fighter, high_at: u32) {
    let unit = unit_before(bus, record, fighter);
    turn_back_to(bus, record, unit, high_at);
}

/// Gives the record at `record` the unit `unit` and the BP the snapshot holds for its character, with the high part at
/// `high_at` where the mod state block is live (`forms` too).
pub(super) fn turn_back_to(bus: &mut impl Bus, record: u32, unit: u8, high_at: u32) {
    bus.write(record + REC_UNIT, unit);
    let id = bus.read(record + REC_CHARACTER);
    if id >= state::CHARACTERS {
        return;
    }
    let snapshot = state::snapshot_at(id);
    for k in 0..3 {
        let byte = bus.read(snapshot + k);
        bus.write(record + REC_BP + k, byte);
    }
    if (0..4).all(|k| bus.read(state::MARKER_AT + k) == state::MARKER[k as usize]) {
        let snapshot_high = BLOCK + state::snapshot_high(id).unwrap_or(0) as u32;
        let high = word(bus, snapshot_high);
        set_word(bus, high_at, high);
    }
}

/// The Super Saiyan in side record A turns back to normal: the side record and every party record that holds the form of
/// the same character.
fn turn_back(bus: &mut impl Bus, fighter: &Fighter) {
    let side = side_record(false);
    let id = bus.read(side + REC_CHARACTER);
    turn_back_record(bus, side, fighter, BLOCK + state::SIDE_HIGH as u32);
    for slot in 0..PARTY_SLOTS {
        let record = party_record(slot);
        if bus.read(record + REC_UNIT) == fighter.super_saiyan
            && bus.read(record + REC_CHARACTER) == id
        {
            let high_at = BLOCK + state::PARTY_HIGH as u32 + 2 * slot;
            turn_back_record(bus, record, fighter, high_at);
        }
    }
}

/// [`KI_KEY`] on a bus: a move of the party's Super Saiyan, of a character the card names, costs `ki_cost` KI more; when
/// the KI is not above the cost with it (and the unit does not have endless KI), the form ends, as the Kaioken's does.
fn charge(bus: &mut impl Bus, params: u32, endless: bool) {
    let card = Card::read(bus, params);
    if card.ki_cost == 0 || bus.read(ACTIVE_SIDE) & 1 != 0 {
        return;
    }
    let side = side_record(false);
    let Some(fighter) = transformed(&card, bus.read(side + REC_UNIT)) else { return };
    let cost = word(bus, MOVE_COST).saturating_add(u16::from(card.ki_cost));
    set_word(bus, MOVE_COST, cost);
    if !endless && word(bus, side + REC_KI) <= cost {
        turn_back(bus, fighter);
    }
}

/// [`MENU_KEY`] on a bus: the cost the commands menu compares with the KI of the party record at `offset` counts the extra
/// KI. `endless`: the unit has endless KI, which the menu leaves as it is.
fn menu_cost(bus: &mut impl Bus, params: u32, offset: u32, endless: bool) {
    if offset >= 0x20 * PARTY_SLOTS || endless {
        return;
    }
    let card = Card::read(bus, params);
    if card.ki_cost == 0 {
        return;
    }
    let record = party_record(0) + offset;
    let unit = bus.read(record + REC_UNIT);
    let cost = word(bus, MOVE_COST);
    let extra = u16::from(card.ki_cost);
    if transformed(&card, unit).is_some() {
        set_word(bus, MOVE_COST, cost.saturating_add(extra));
    } else if bus.read(record + REC_COMMAND) == card.attack
        && FIGHTERS
            .iter()
            .zip(&card.unlocks)
            .any(|(fighter, &unlock)| fighter.units.contains(&unit) && unlocked(bus, unlock))
    {
        // The turn that transforms asks for the extra, never less than the attack's own cost.
        set_word(bus, MOVE_COST, cost.max(extra));
    }
}

/// [`TRIGGER_KEY`]: [`trigger`], with the feature on.
pub(super) fn trigger_wrapper(ctx: &mut Ctx<'_>) {
    let turns = super::forms::trigger(&mut Cpu(&mut *ctx))
        || overlay(ctx, Family::Feature, SUPER_SAIYAN_CARD)
            .is_some_and(|at| trigger(&mut Cpu(&mut *ctx), at));
    ctx.resume_at(if turns { TRANSFORM } else { TRIGGER_KEY });
}

/// [`CLEAR_KEY`]: Vegeta's transformation leaves Goku's Kaioken as it is.
pub(super) fn clear_wrapper(ctx: &mut Ctx<'_>) {
    let keep = turning(|at| ctx.peek8(at)).is_some_and(|index| index != 0)
        || super::forms::keeps_kaioken(&Cpu(&mut *ctx));
    ctx.resume_at(if keep { CLEARED } else { CLEAR_KEY });
}

/// [`DONE_KEY`]: [`turn`], with the feature on.
pub(super) fn done_wrapper(ctx: &mut Ctx<'_>) {
    let turned = super::forms::turn(&mut Cpu(&mut *ctx))
        || overlay(ctx, Family::Feature, SUPER_SAIYAN_CARD)
            .is_some_and(|at| turn(&mut Cpu(&mut *ctx), at));
    ctx.resume_at(if turned { MARKED } else { DONE_KEY });
}

/// Whether the transformation under way is a card's (`super_saiyan_card`'s or a form's), not the story's.
fn card_turn(bus: &impl Bus) -> bool {
    turning(|at| bus.read(at)).is_some() || super::forms::turning(bus).is_some()
}

/// [`LINE_KEY`]: the story's lines are not said in the card's transformation.
pub(super) fn line_wrapper(ctx: &mut Ctx<'_>) {
    let skip = card_turn(&Cpu(&mut *ctx)) && STORY_LINES.contains(&ctx.y());
    ctx.resume_at(if skip { LINE_DONE } else { LINE_KEY });
}

/// [`FALLEN_KEY`]: the card's transformation says no cry, so it does not wait for the cry to name the fallen; their bits
/// stay for the story's own transformation.
pub(super) fn fallen_wrapper(ctx: &mut Ctx<'_>) {
    let on = card_turn(&Cpu(&mut *ctx));
    ctx.resume_at(if on { NONE_FALLEN } else { FALLEN_KEY });
}

/// The unit in the direct page's byte `at` is drawn as the fighter's own while his transformation is under way.
fn redraw(ctx: &mut Ctx<'_>, at: u32) {
    if let Some(index) = turning(|a| ctx.peek8(a)) {
        let unit = ctx.peek8(at);
        Cpu(&mut *ctx).write(at, drawn_as(index, unit));
    } else {
        super::forms::redraw(&mut Cpu(&mut *ctx), at);
    }
}

/// [`POSE_KEY`]: the pose is in `$05`.
pub(super) fn pose_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(index) = turning(|a| ctx.peek8(a)) {
        let pose = ctx.peek8(0x7E_0005);
        Cpu(&mut *ctx).write(0x7E_0005, posed_as(index, pose));
    } else {
        super::forms::repose(&mut Cpu(&mut *ctx), 0x7E_0005);
    }
    ctx.resume_at(POSE_KEY);
}

/// [`FORM_KEY`]: the unit is in `$04`.
pub(super) fn form_wrapper(ctx: &mut Ctx<'_>) {
    redraw(ctx, 0x7E_0004);
    ctx.resume_at(FORM_KEY);
}

/// [`DRAW_KEY`]: the unit is in `$05`.
pub(super) fn draw_wrapper(ctx: &mut Ctx<'_>) {
    redraw(ctx, 0x7E_0005);
    ctx.resume_at(DRAW_KEY);
}

/// What a form of the packs or the Super Saiyan adds to the KI cost in `$00` of the party's move under way ([`charge`],
/// with the feature on); the form ends when the KI does not cover it. Nothing at the blow of a charged move, which paid
/// all of it when it gathered (`moves`).
pub(super) fn form_cost(bus: &mut impl Bus) {
    if super::moves::releasing(bus) {
        return;
    }
    let unit = u16::from(bus.read(side_record(false) + REC_UNIT));
    let endless = ssd_mod::find(|at| bus.read(at), Family::UnitRules, unit)
        .is_some_and(|at| bus.read(at) & UNIT_ENDLESS_KI != 0);
    if super::forms::charge(bus, endless) {
        return;
    }
    if let Some(at) = ssd_mod::find(|at| bus.read(at), Family::Feature, SUPER_SAIYAN_CARD) {
        charge(bus, at, endless);
    }
}

/// [`KI_KEY`]: [`form_cost`].
pub(super) fn ki_wrapper(ctx: &mut Ctx<'_>) {
    form_cost(&mut Cpu(&mut *ctx));
    ctx.resume_at(KI_KEY);
}

/// [`MENU_KEY`]: [`menu_cost`], with the feature on.
pub(super) fn menu_wrapper(ctx: &mut Ctx<'_>) {
    let offset = u32::from(ctx.y());
    let unit = ctx.peek8(party_record(0) + offset + REC_UNIT);
    let endless = has_rule(ctx, unit, UNIT_ENDLESS_KI);
    if super::forms::menu_cost(&mut Cpu(&mut *ctx), offset, endless) {
        ctx.resume_at(MENU_KEY);
        return;
    }
    if let Some(at) = overlay(ctx, Family::Feature, SUPER_SAIYAN_CARD) {
        menu_cost(&mut Cpu(&mut *ctx), at, offset, endless);
    }
    ctx.resume_at(MENU_KEY);
}

#[cfg(test)]
mod tests {
    use super::*;
    use ssd_mod::{FeatureEntry, ParamValue};
    use std::collections::BTreeMap;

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

        fn bytes<const N: usize>(&self, address: u32) -> [u8; N] {
            std::array::from_fn(|k| self.read(address + k as u32))
        }

        fn value(&self, address: u32, width: u32) -> u64 {
            (0..width).map(|k| u64::from(self.read(address + k)) << (8 * k)).sum()
        }
    }

    const PARAMS: u32 = 0x70_0000;
    const CARD: u8 = 74;
    const VEGETA_FLAG: u16 = 300;

    /// A memory with the feature's slot as a manifest with these parameters compiles it.
    fn with_feature(params: &[(&str, ParamValue)]) -> Memory {
        let entry = FeatureEntry {
            name: "super_saiyan_card".to_owned(),
            params: params.iter().map(|(k, v)| ((*k).to_owned(), v.clone())).collect(),
            chapters: Vec::new(),
        };
        let slot = ssd_mod::feature::compile(&[entry]).unwrap().remove(0);
        assert_eq!(slot.id, SUPER_SAIYAN_CARD);
        let mut memory = Memory::default();
        memory.put(PARAMS, &slot.bytes);
        memory
    }

    fn old_data() -> Memory {
        with_feature(&[("attack", i64::from(CARD).into()), ("bp_percent", 150.into())])
    }

    fn new_data(ki_cost: i64, goku: ParamValue, vegeta: ParamValue) -> Memory {
        with_feature(&[
            ("attack", i64::from(CARD).into()),
            ("bp_percent", 200.into()),
            ("ki_cost", ki_cost.into()),
            ("goku", goku),
            ("vegeta", vegeta),
        ])
    }

    fn vegeta_by_flag(ki_cost: i64) -> Memory {
        new_data(ki_cost, "always".into(), i64::from(VEGETA_FLAG).into())
    }

    fn unlock(memory: &mut Memory, flag: u16) {
        memory.put(state::FLAGS_MARKER_AT, &state::FLAGS_MARKER);
        let at = state::FLAGS + u32::from(flag / 8);
        let byte = memory.read(at) | 1 << (flag % 8);
        memory.write(at, byte);
    }

    /// Party record `slot` of unit `unit` with the command `command` chosen: HP 100 of 800, KI 50 of 189, BP 1 000 000.
    fn fighter(memory: &mut Memory, slot: u32, unit: u8, command: u8) -> u32 {
        let record = state::party_record(slot);
        memory.put(record + 1, &[unit]);
        memory.put(record + 3, &[100, 0, 50, 0]);
        memory.put(record + 7, &1_000_000_u32.to_le_bytes()[..3]);
        memory.put(record + 0x0A, &[0x20, 0x03, 189, 0]);
        memory.put(record + 0x12, &[command]);
        memory.put(record + 0x1F, &[4]);
        record
    }

    /// The action of party slot `slot` from the trigger to the end of its animation: whether he transformed.
    fn act(memory: &mut Memory, slot: u32) -> bool {
        set_word(memory, ACTOR, 0x20 * slot as u16);
        let started = trigger(memory, PARAMS);
        assert_eq!(turn(memory, PARAMS), started);
        started
    }

    fn unchanged_by_a_turn(mut memory: Memory, slot: u32) {
        set_word(&mut memory, ACTOR, 0x20 * slot as u16);
        let before = memory.0.clone();
        assert!(!trigger(&mut memory, PARAMS), "no transformation");
        assert!(!turn(&mut memory, PARAMS));
        assert_eq!(memory.0, before);
    }

    #[test]
    fn the_card_transforms_after_its_animation_and_takes_the_turn_without_a_blow() {
        for (unit, index, form) in [(0x00, 0, 0x3B), (80, 1, 75)] {
            let mut memory = vegeta_by_flag(10);
            unlock(&mut memory, VEGETA_FLAG);
            let record = fighter(&mut memory, 0, unit, CARD);
            memory.put(record + REC_ACTED, &[0x80]);
            set_word(&mut memory, ACTOR, 0);
            assert!(trigger(&mut memory, PARAMS));
            assert_eq!(turning(|at| memory.read(at)), Some(index));
            assert_eq!(memory.read(record + 1), unit, "himself while the animation plays");
            assert!(turn(&mut memory, PARAMS));
            assert_eq!(memory.read(record + 1), form);
            assert_eq!(memory.read(record + REC_ACTED), 0xF0, "his turn is over");
            assert_eq!(memory.value(record + 5, 2), 189 - 10, "the form's KI");
            assert_eq!(turning(|at| memory.read(at)), None);
            assert!(!turn(&mut memory, PARAMS), "once");
        }
    }

    #[test]
    fn a_cards_turn_goes_on_past_the_cry_for_the_fallen_and_keeps_their_names() {
        let mut memory = vegeta_by_flag(10);
        fighter(&mut memory, 0, 0x00, CARD);
        memory.write(FALLEN, 0x04);
        assert!(!card_turn(&memory), "the story's transformation cries for its fallen");
        set_word(&mut memory, ACTOR, 0);
        assert!(trigger(&mut memory, PARAMS));
        assert!(card_turn(&memory), "the card's turn has no cry to wait for");
        assert!(turn(&mut memory, PARAMS));
        assert!(!card_turn(&memory));
        assert_eq!(memory.read(FALLEN), 0x04, "the names stay for the story's own turn");
    }

    #[test]
    fn the_character_marked_starts_the_next_battle_transformed_once() {
        let mut memory = vegeta_by_flag(10);
        unlock(&mut memory, VEGETA_FLAG);
        let record = fighter(&mut memory, 0, 80, 0);
        memory.put(record, &[0xC0]);
        memory.put(record + REC_CHARACTER, &[7]);
        arrive_next(&mut memory, 7);
        arrive(&mut memory, PARAMS);
        assert_eq!(memory.read(record + 1), 75, "Super Saiyan Vegeta");
        assert_eq!(memory.value(record + 7, 3), 2_000_000, "the form's BP");
        assert_eq!(memory.bytes::<4>(record + 3), [0x20, 0x03, 189, 0], "full HP and KI");
        assert_eq!(memory.read(record + REC_ACTED), 0, "his turn is not used up");
        // The end of the battle gives him his own unit back, and the next battle starts without the form.
        memory.put(PHASE, &[END_PHASE]);
        end(&mut memory, PARAMS);
        assert_eq!(memory.read(record + 1), 80);
        arrive(&mut memory, PARAMS);
        assert_eq!(memory.read(record + 1), 80, "once");
    }

    #[test]
    fn a_character_still_locked_does_not_arrive_transformed() {
        let mut memory = vegeta_by_flag(10);
        let record = fighter(&mut memory, 0, 80, 0);
        memory.put(record, &[0xC0]);
        memory.put(record + REC_CHARACTER, &[7]);
        arrive_next(&mut memory, 7);
        arrive(&mut memory, PARAMS);
        assert_eq!((memory.read(record + 1), memory.value(record + 7, 3)), (80, 1_000_000));
    }

    #[test]
    fn an_enemys_action_transforms_no_one() {
        let mut memory = old_data();
        fighter(&mut memory, 0, 0x00, CARD);
        memory.put(ACTIVE_SIDE, &[1]);
        assert!(!trigger(&mut memory, PARAMS));
    }

    #[test]
    fn vegetas_animation_draws_vegeta() {
        assert_eq!((drawn_as(1, 0x00), drawn_as(1, 0x3B)), (80, 75));
        assert_eq!((drawn_as(0, 0x00), drawn_as(0, 0x3B)), (0x00, 0x3B));
        assert_eq!([37, 39, 33, 23].map(|pose| posed_as(1, pose)), [34, 34, 5, 23]);
        assert_eq!([37, 39, 33].map(|pose| posed_as(0, pose)), [37, 39, 33]);
    }

    #[test]
    fn a_super_saiyan_is_himself_after_the_battle() {
        for (phase, bp) in [(END_PHASE, 1_500_000), (0x02, 1_000_000)] {
            let mut memory = old_data();
            let record = fighter(&mut memory, 0, 0x00, CARD);
            assert!(act(&mut memory, 0));
            memory.put(state::snapshot_at(0), &1_000_000_u32.to_le_bytes()[..3]);
            memory.put(PHASE, &[phase]);
            end(&mut memory, PARAMS);
            assert_eq!(memory.read(record + 1), 0x00, "phase {phase}");
            // Through the end phase the game has restored the BP itself, and may have raised it since.
            assert_eq!(memory.value(record + 7, 3), bp, "phase {phase}");
        }
        // Without the memory of the unit he had (a saved game): the normal unit. Another unit is left alone.
        let mut memory = vegeta_by_flag(0);
        let goku = fighter(&mut memory, 0, 0x3B, 0);
        let vegeta = fighter(&mut memory, 1, 75, 0);
        let other = fighter(&mut memory, 2, 9, 0);
        memory.put(vegeta + REC_CHARACTER, &[7]);
        memory.put(PHASE, &[END_PHASE]);
        end(&mut memory, PARAMS);
        assert_eq!(
            (memory.read(goku + 1), memory.read(vegeta + 1), memory.read(other + 1)),
            (0x39, 80, 9)
        );
    }

    #[test]
    fn the_next_form_of_an_enemy_does_not_end_the_battle() {
        let mut memory = old_data();
        let record = fighter(&mut memory, 0, 0x3B, 0);
        memory.put(PHASE, &[NEXT_FORM]);
        end(&mut memory, PARAMS);
        assert_eq!(memory.read(record + 1), 0x3B);
    }

    #[test]
    fn goku_turns_as_before_with_the_old_data() {
        for unit in [0x00, 0x39, 0x3A] {
            let mut memory = old_data();
            let record = fighter(&mut memory, 2, unit, CARD);
            assert!(act(&mut memory, 2));
            assert_eq!(memory.read(record + 1), 0x3B, "unit {unit}");
            assert_eq!(memory.value(record + 7, 3), 1_500_000);
            assert_eq!(memory.bytes::<4>(record + 3), [0x20, 0x03, 189, 0], "full HP and KI");
            assert_eq!((memory.read(record + 0x12), memory.read(record + 0x1F)), (0, 0));
        }
    }

    #[test]
    fn the_old_data_turns_goku_alone() {
        let mut memory = old_data();
        unlock(&mut memory, VEGETA_FLAG);
        fighter(&mut memory, 0, 80, CARD);
        unchanged_by_a_turn(memory, 0);
    }

    #[test]
    fn vegeta_turns_when_his_flag_is_set_and_not_before() {
        let mut memory = vegeta_by_flag(10);
        fighter(&mut memory, 1, 80, CARD);
        unchanged_by_a_turn(memory, 1);

        let mut memory = vegeta_by_flag(10);
        let record = fighter(&mut memory, 1, 80, CARD);
        unlock(&mut memory, VEGETA_FLAG + 1);
        assert!(!act(&mut memory, 1));
        assert_eq!(memory.read(record + 1), 80, "another flag does not unlock him");
        unlock(&mut memory, VEGETA_FLAG);
        assert!(act(&mut memory, 1));
        assert_eq!(memory.read(record + 1), 75, "Super Saiyan Vegeta");
        assert_eq!(memory.value(record + 7, 3), 2_000_000);
        assert_eq!(memory.bytes::<4>(record + 3), [0x20, 0x03, 179, 0]);
        assert_eq!(memory.read(record + 0x12), 0);
    }

    #[test]
    fn a_character_named_never_does_not_turn_and_one_named_always_needs_no_flag() {
        let mut memory = new_data(0, "never".into(), "always".into());
        let goku = fighter(&mut memory, 0, 0, CARD);
        let vegeta = fighter(&mut memory, 1, 80, CARD);
        assert!(!act(&mut memory, 0));
        assert!(act(&mut memory, 1));
        assert_eq!((memory.read(goku + 1), memory.read(vegeta + 1)), (0, 75));
    }

    #[test]
    fn another_command_another_fighter_or_a_super_saiyan_does_not_turn() {
        for (unit, command) in [(80, 4), (9, CARD), (75, CARD), (0x3B, CARD)] {
            let mut memory = new_data(0, "always".into(), "always".into());
            fighter(&mut memory, 0, unit, command);
            unchanged_by_a_turn(memory, 0);
        }
        let mut memory = old_data();
        fighter(&mut memory, 9, 0, CARD);
        unchanged_by_a_turn(memory, 9);
    }

    #[test]
    fn a_wide_bp_is_boosted_in_forty_bits() {
        let mut memory = vegeta_by_flag(0);
        unlock(&mut memory, VEGETA_FLAG);
        memory.put(state::MARKER_AT, &state::MARKER);
        let record = fighter(&mut memory, 1, 80, CARD);
        let high_at = state::BLOCK + state::PARTY_HIGH as u32 + 2;
        memory.put(record + 7, &[0x00, 0x00, 0x00]);
        memory.put(high_at, &[2, 0]);
        assert!(act(&mut memory, 1));
        assert_eq!(memory.value(record + 7, 3) | memory.value(high_at, 2) << 24, 4 << 24);
    }

    /// The end of a move: the acting side (`0` is the party's), the unit of side record A and the move's own cost.
    fn cost_after(mut memory: Memory, side: u8, unit: u8, cost: u16) -> u16 {
        memory.put(ACTIVE_SIDE, &[side]);
        memory.put(state::side_record(false) + 1, &[unit]);
        memory.put(MOVE_COST, &cost.to_le_bytes());
        charge(&mut memory, PARAMS, false);
        memory.value(MOVE_COST, 2) as u16
    }

    #[test]
    fn each_move_of_a_super_saiyan_costs_the_ki_cost_more() {
        for unit in [0x3B, 75] {
            assert_eq!(cost_after(vegeta_by_flag(10), 0, unit, 0), 10, "the plain attack");
            assert_eq!(cost_after(vegeta_by_flag(10), 8, unit, 20), 30, "a special strike");
            assert_eq!(cost_after(vegeta_by_flag(255), 0, unit, 255), 510, "a word");
        }
        assert_eq!(cost_after(vegeta_by_flag(10), 0, 80, 8), 8, "not transformed");
        assert_eq!(cost_after(vegeta_by_flag(10), 0, 0, 8), 8);
        assert_eq!(cost_after(vegeta_by_flag(10), 1, 75, 8), 8, "the enemy's move");
    }

    /// A fight of a Super Saiyan Vegeta (unit 75, character 3) in party slot 1, with side record A a copy of his record and
    /// the snapshot holding the BP he had before the turn.
    fn super_vegeta(ki: u16, wide: bool) -> Memory {
        let mut memory = vegeta_by_flag(10);
        let party = fighter(&mut memory, 1, 75, 0);
        let side = state::side_record(false);
        for (record, bp) in [(party, 2_000_000_u32), (side, 2_000_000)] {
            memory.put(record + 0x1C, &[3]);
            memory.put(record + 7, &bp.to_le_bytes()[..3]);
        }
        memory.put(side + 1, &[75]);
        memory.put(side + 5, &ki.to_le_bytes());
        memory.put(state::snapshot_at(3), &1_000_000_u32.to_le_bytes()[..3]);
        memory.put(ACTIVE_SIDE, &[0]);
        if wide {
            memory.put(state::MARKER_AT, &state::MARKER);
            memory.put(BLOCK + state::PARTY_HIGH as u32 + 2, &[9, 0]);
            memory.put(BLOCK + state::SIDE_HIGH as u32, &[9, 0]);
            memory.put(BLOCK + state::snapshot_high(3).unwrap() as u32, &[4, 0]);
        }
        memory
    }

    #[test]
    fn a_super_saiyan_who_cannot_pay_the_extra_ki_turns_back_as_the_kaioken_ends() {
        let mut memory = super_vegeta(10, false);
        memory.put(MOVE_COST, &[0, 0]);
        charge(&mut memory, PARAMS, false);
        let side = state::side_record(false);
        assert_eq!(memory.value(MOVE_COST, 2), 10, "the move still costs its KI");
        assert_eq!(memory.read(side + 1), 80, "Vegeta's normal unit");
        assert_eq!(memory.value(side + 7, 3), 1_000_000, "the BP before the turn");
        let party = state::party_record(1);
        assert_eq!((memory.read(party + 1), memory.value(party + 7, 3)), (80, 1_000_000));
    }

    #[test]
    fn a_super_saiyan_who_can_pay_stays_and_so_does_one_with_endless_ki() {
        let mut memory = super_vegeta(11, false);
        charge(&mut memory, PARAMS, false);
        assert_eq!(memory.read(state::side_record(false) + 1), 75, "KI above the cost");
        let mut memory = super_vegeta(0, false);
        charge(&mut memory, PARAMS, true);
        assert_eq!(memory.read(state::side_record(false) + 1), 75, "endless KI");
        assert_eq!(memory.value(MOVE_COST, 2), 10);
        // The enemy's move and a plain unit do not turn anything back.
        let mut memory = super_vegeta(0, false);
        memory.put(ACTIVE_SIDE, &[1]);
        charge(&mut memory, PARAMS, false);
        assert_eq!(memory.read(state::side_record(false) + 1), 75);
    }

    #[test]
    fn the_wide_part_of_the_bp_goes_back_with_the_form() {
        let mut memory = super_vegeta(0, true);
        charge(&mut memory, PARAMS, false);
        assert_eq!(memory.bytes::<2>(BLOCK + state::SIDE_HIGH as u32), [4, 0]);
        assert_eq!(memory.bytes::<2>(BLOCK + state::PARTY_HIGH as u32 + 2), [4, 0]);
    }

    #[test]
    fn goku_turns_back_into_the_unit_he_had_before_the_transformation() {
        for unit in [0x00, 0x39, 0x3A] {
            let mut memory = old_data();
            let record = fighter(&mut memory, 0, unit, CARD);
            assert!(act(&mut memory, 0));
            assert_eq!(memory.read(record + 1), 0x3B);
            // Side record A is the party's copy for the turn.
            let side = state::side_record(false);
            memory.put(side + 1, &[0x3B]);
            memory.put(side + 5, &[0, 0]);
            memory.put(side + 0x1C, &[0]);
            turn_back(&mut memory, &FIGHTERS[0]);
            assert_eq!(memory.read(side + 1), unit, "unit {unit}");
            assert_eq!(memory.read(record + 1), unit, "the party record, unit {unit}");
        }
    }

    #[test]
    fn goku_turns_back_into_the_unit_the_kaioken_leaves() {
        let mut memory = new_data(10, "always".into(), "never".into());
        let side = state::side_record(false);
        memory.put(side + 1, &[0x3B]);
        memory.put(side + 5, &[0, 0]);
        memory.put(side + 0x1C, &[0]);
        charge(&mut memory, PARAMS, false);
        assert_eq!(memory.read(side + 1), 0x39);
    }

    /// The menu's cost word for the party record at slot 0, unit `unit` choosing `command`.
    fn menu_after(mut memory: Memory, unit: u8, command: u8, cost: u16, endless: bool) -> u16 {
        let record = fighter(&mut memory, 0, unit, command);
        memory.put(record + 0x12, &[command]);
        memory.put(MOVE_COST, &cost.to_le_bytes());
        menu_cost(&mut memory, PARAMS, 0, endless);
        memory.value(MOVE_COST, 2) as u16
    }

    #[test]
    fn the_menus_check_counts_the_extra_ki() {
        assert_eq!(menu_after(vegeta_by_flag(10), 75, 4, 8, false), 18, "a Super Saiyan's move");
        assert_eq!(menu_after(vegeta_by_flag(10), 0x3B, 0, 0, false), 10, "Goku's too");
        assert_eq!(
            menu_after(vegeta_by_flag(10), 80, 4, 8, false),
            8,
            "not transformed, another move"
        );
        assert_eq!(
            menu_after(vegeta_by_flag(10), 0, CARD, 6, false),
            10,
            "the card costs the extra"
        );
        assert_eq!(
            menu_after(vegeta_by_flag(10), 0, CARD, 30, false),
            30,
            "never less than its own"
        );
        assert_eq!(
            menu_after(vegeta_by_flag(10), 80, CARD, 6, false),
            6,
            "Vegeta's flag is not set"
        );
        assert_eq!(menu_after(vegeta_by_flag(10), 75, 4, 8, true), 8, "endless KI");
        assert_eq!(menu_after(old_data(), 0x3B, 4, 8, false), 8, "the old data");
    }

    #[test]
    fn no_ki_is_charged_for_a_character_the_pack_does_not_name_or_by_the_old_data() {
        assert_eq!(cost_after(new_data(10, "never".into(), "always".into()), 0, 0x3B, 8), 8);
        assert_eq!(cost_after(new_data(10, "always".into(), "never".into()), 0, 75, 8), 8);
        assert_eq!(cost_after(old_data(), 0, 0x3B, 8), 8);
    }

    #[test]
    fn the_super_saiyans_bp_is_a_percentage_and_stops_at_the_record_without_the_wide_part() {
        assert_eq!(super_saiyan_bp(5_000_000, 150, false), 7_500_000);
        assert_eq!(super_saiyan_bp(15_000_000, 200, false), 0xFF_FFFF);
        assert_eq!(super_saiyan_bp(15_000_000, 200, true), 30_000_000);
    }

    /// The facts of the ROM the module stands on: Vegeta's two units are the same character with the same command list,
    /// and each hook is at the start of the instruction it is written for.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn the_roms_units_and_instructions_are_the_ones_the_card_is_written_for() {
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").unwrap()).unwrap();
        // LoROM without a copier header.
        let at = |address: u32| ((address >> 16 & 0x7F) * 0x8000 + (address & 0x7FFF)) as usize;
        let category = |unit: u8| rom[at(0x0D_8200) + usize::from(unit)] & 0x7F;
        let commands = |unit: u8| {
            let pointer = at(0x02_B7D2) + 2 * usize::from(unit);
            let list = u16::from_le_bytes([rom[pointer], rom[pointer + 1]]);
            let list = at(0x02_0000 | u32::from(list));
            &rom[list..=list + usize::from(rom[list])]
        };
        for fighter in &FIGHTERS {
            for &unit in fighter.units {
                assert_eq!(category(unit), category(fighter.super_saiyan), "unit {unit}");
            }
        }
        assert_eq!(commands(80), commands(75), "Super Saiyan Vegeta keeps Vegeta's commands");
        // The original's check for its Super Saiyan, and the start of its transformation (`LDA #ANIMATION`); the `JSL` of
        // a message; the `JSR` after the KI cost's `JSL`.
        assert_eq!(rom[at(TRIGGER_KEY)], 0xAD);
        assert_eq!(rom[at(TRANSFORM)..at(TRANSFORM) + 2], [0xA9, ANIMATION]);
        assert_eq!(rom[at(CLEAR_KEY)], 0x9C);
        assert_eq!(rom[at(DONE_KEY)], 0xA9);
        assert_eq!(rom[at(LINE_KEY)..at(LINE_KEY) + 4], [0x22, 0xA9, 0x93, 0x05]);
        // The animation's test of the fallen (`LDA $14D2`), and the step past it (`LDA #`).
        assert_eq!(rom[at(FALLEN_KEY)..at(FALLEN_KEY) + 3], [0xAD, 0xD2, 0x14]);
        assert_eq!(rom[at(NONE_FALLEN)], 0xA9);
        assert_eq!(rom[at(FORM_KEY)], 0xA4);
        assert_eq!(rom[at(DRAW_KEY)], 0xA5);
        assert_eq!(rom[at(POSE_KEY)], 0xA4);
        assert_eq!(rom[at(KI_KEY)], 0x20);
        assert_eq!(rom[at(KI_KEY - 4)], 0x22);
    }
}
