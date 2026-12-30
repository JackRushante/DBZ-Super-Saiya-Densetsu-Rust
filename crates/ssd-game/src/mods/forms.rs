//! The forms of the packs (`docs/mods/forms.md`; the table is `ssd_mod::forms`'): a fighter's card turns him into another
//! unit, as `super_saiyan_card` turns Goku and Vegeta, with the numbers and the drawbacks of its row. Every hook declines
//! for a run without the table, so an image without `[[form]]` rows is the one it was.
//!
//! **The card in the list.** The game finds a unit's command list at `03:8769` (`tables`). For a unit of a fighter with
//! rows, the list there is the one the image build made for the card that is his ([`command_list`]): of the rows taken
//! from that unit that are open (always, or while their extended flag is set), the last in the table; none, and the list
//! without the rows' cards. The rows taken from a unit are the fighter's (from his own units) or, for a form's unit, the
//! forms over that form ([`OVER`]).
//!
//! **The turn** is `super_saiyan`'s, on the same keys: the card chosen ([`trigger`]) plays the original's transformation;
//! the units it draws are the fighter's and the form's pictures ([`redraw`], [`repose`]), the line is the row's
//! ([`line`]); at its end ([`turn`]) the record takes the form's unit, full HP and KI less the row's `ki_cost`, and the BP
//! times `bp_percent`. The form's KI cost is paid with each move and the form ends when the KI runs out ([`charge`],
//! [`menu_cost`]), and with the battle ([`battle_end`]); a form over a form ends whole, into the fighter's own unit.
//! `saiyan.next` gives the form that is open at that moment, and the open form over it ([`arrive_next`],
//! [`battle_start`]).
//!
//! **Accuracy** ([`ACCURACY_KEYS`]): after the game has settled whether a blow lands (`05:B5E3`, `$10`), a blow of a form
//! with an accuracy below 100 lands only on a roll of the second random byte under it; else it is the game's miss. A
//! counter-attack has no roll of its own ([`COUNTER_KEY`]): such a form strikes back only on the same roll.
//!
//! **Acts last**: a fighter of such a form acts when no other fighter of either side may. The pick of who acts next is
//! `order`'s, which takes these fighters from [`last`].
//!
//! The mod state block holds the turn under way (`+88`, `+89`) and the form a `saiyan.next` asked for (`+8A`, `+8B`),
//! neither saved.

use super::scene_ext::{self, Bus, Cpu};
use super::state::{BLOCK, PARTY_SLOTS, party_record, side_record};
use super::super_saiyan as ssj;
use ssd_mod::Family;
use ssd_mod::forms::{
    ACTS_LAST, BASES, NO_LINE, NO_UNIT, OPEN_ALWAYS, OVER, ROW_ACCURACY, ROW_ATTACK, ROW_BASES,
    ROW_BP_PERCENT, ROW_CHARACTER, ROW_FLAGS, ROW_KI_COST, ROW_LEN, ROW_LINE, ROW_NORMAL, ROW_OPEN,
    ROW_UNIT, list_slot,
};
use ssd_mod::tables::{NO_SPRITE, UNIT_SPRITE_AT};
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind, RoutineFn};

/// The turn of a form under way: [`TURNING_MARK`] and the row's place in the table plus one.
pub(super) const TURNING: usize = 0x88;
const TURNING_AT: u32 = BLOCK + TURNING as u32;
const TURNING_MARK: u8 = b'F';
/// The form a character starts the next battle in (`saiyan.next`): [`ARRIVING_MARK`] and the row's place plus one.
pub(super) const ARRIVING: usize = 0x8A;
const ARRIVING_AT: u32 = BLOCK + ARRIVING as u32;
const ARRIVING_MARK: u8 = b'A';

/// `05:89A0`, `05:8D7C`: the `LDA $10` after the hit roll (`05:B5E3`) of a blow and of a second strike; `05:8B44`: the same
/// after the roll of a special attack (`05:BA8B`). `$10` is 0 for a miss.
pub(super) const ACCURACY_KEYS: [u32; 3] = [0x05_89A0, 0x05_8D7C, 0x05_8B44];

/// `$10`: the result of a hit roll.
const HIT: u32 = 0x7E_0010;
/// `05:BC48`: the game has granted the defender a counter-attack (`05:BC10`) and is about to turn the sides; `05:BC5A` is
/// the routine's return without one.
pub(super) const COUNTER_KEY: u32 = 0x05_BC48;
const NO_COUNTER: u32 = 0x05_BC5A;

/// The low byte of the game's second random seed, `rng_seed_b` (the accuracy's roll).
const SEED_B: u32 = 0x7E_0031;
/// `$14C3`: the offset of the party record whose action is under way; `$14C2` bit 0: the enemy side attacks.
const ACTOR: u32 = 0x7E_14C3;
const ACTIVE_SIDE: u32 = 0x7E_14C2;
/// `$AB`: the battle's phase; `$13` ends a battle, `$16` goes on to an enemy's next form.
const PHASE: u32 = 0x7E_00AB;
const END_PHASE: u8 = 0x13;
const NEXT_FORM: u8 = 0x16;
/// `$00`: the move's KI cost, a word.
const MOVE_COST: u32 = 0x7E_0000;
/// A record's flags (bit 6: in the battle), unit, KI, round mark (`+18`), command and slot, and character.
const REC_IN_BATTLE: u8 = 0x40;
const REC_UNIT: u32 = 0x01;
const REC_KI: u32 = 0x05;
const REC_ROUND: u32 = 0x18;
const REC_COMMAND: u32 = 0x12;
const REC_SLOT: u32 = 0x1F;
const REC_CHARACTER: u32 = 0x1C;
/// The mark of a turn that is over, in a record's `+18`.
const ACTED: u8 = 0x70;
/// The battle's string table and the index of the original's line "I have become a Super Saiyan!".
const BATTLE_TABLE: u8 = 1;
const SUPER_SAIYAN_LINE: u16 = 289;
/// Goku's units in the animation: plain and Super Saiyan; Goku's character.
const DRAWN: [u8; 2] = [0x00, 0x3B];
const GOKU: u8 = 0;
/// Vegeta's battle pictures: the party's unit and his Super Saiyan's.
const VEGETA_PICTURES: [u8; 2] = [80, 75];
/// The new units' first id.
const NEW_UNITS: u8 = 105;

/// A row of the table.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Form {
    /// The row's place in the table.
    index: u8,
    character: u8,
    attack: u8,
    unit: u8,
    bp_percent: u16,
    ki_cost: u8,
    open: u16,
    accuracy: u8,
    flags: u8,
    line: u16,
    normal: u8,
    bases: [u8; BASES],
}

fn word(bus: &impl Bus, at: u32) -> u16 {
    u16::from_le_bytes([bus.read(at), bus.read(at + 1)])
}

fn set_word(bus: &mut impl Bus, at: u32, value: u16) {
    let [low, high] = value.to_le_bytes();
    bus.write(at, low);
    bus.write(at + 1, high);
}

fn find(bus: &impl Bus, family: Family, id: u16) -> Option<u32> {
    ssd_mod::find(|address| bus.read(address), family, id)
}

impl Form {
    /// Whether `unit` is one the row turns him from: one of the fighter's own units, or for a form over a form that
    /// form's unit.
    fn has_base(&self, unit: u8) -> bool {
        unit != NO_UNIT && self.bases.contains(&unit)
    }

    fn is_over(&self) -> bool {
        self.flags & OVER != 0
    }
}

/// The form `form` is over: the row of the same fighter whose unit it is taken from; `None` for a form of his own units.
fn below(all: &[Form], form: &Form) -> Option<Form> {
    if !form.is_over() {
        return None;
    }
    all.iter()
        .find(|other| other.character == form.character && other.unit == form.bases[0])
        .copied()
}

/// The rows of the table, in its order; none without the table.
fn rows(bus: &impl Bus) -> Vec<Form> {
    let Some(at) = find(bus, Family::Form, 0) else { return Vec::new() };
    (0..bus.read(at))
        .map(|index| {
            let row = at + 1 + u32::from(index) * ROW_LEN as u32;
            Form {
                index,
                character: bus.read(row + ROW_CHARACTER),
                attack: bus.read(row + ROW_ATTACK),
                unit: bus.read(row + ROW_UNIT),
                bp_percent: word(bus, row + ROW_BP_PERCENT),
                ki_cost: bus.read(row + ROW_KI_COST),
                open: word(bus, row + ROW_OPEN),
                accuracy: bus.read(row + ROW_ACCURACY),
                flags: bus.read(row + ROW_FLAGS),
                line: word(bus, row + ROW_LINE),
                normal: bus.read(row + ROW_NORMAL),
                bases: std::array::from_fn(|k| bus.read(row + ROW_BASES + k as u32)),
            }
        })
        .collect()
}

/// Whether the row is open: always, or while its extended flag is set.
fn is_open(bus: &impl Bus, form: &Form) -> bool {
    form.open == OPEN_ALWAYS || scene_ext::is_set(bus, form.open)
}

/// The card of the fighter who is unit `unit`: of the open rows taken from that unit, the last; `None` when none is open,
/// or no row is taken from it.
fn card(bus: &impl Bus, all: &[Form], unit: u8) -> Option<Form> {
    all.iter().rev().find(|form| form.has_base(unit) && is_open(bus, form)).copied()
}

/// The form the record at `record` is in: a row of its character whose unit it has.
fn form_of(bus: &impl Bus, all: &[Form], record: u32) -> Option<Form> {
    let (character, unit) = (bus.read(record + REC_CHARACTER), bus.read(record + REC_UNIT));
    all.iter().find(|form| form.character == character && form.unit == unit).copied()
}

/// [`super::tables`]' command list key: the list of `unit` while its fighter's card is the one the flags give, when the
/// image has one.
pub(super) fn command_list(bus: &impl Bus, unit: u8) -> Option<u32> {
    let all = rows(bus);
    if !all.iter().any(|form| form.has_base(unit)) {
        return None;
    }
    let k = card(bus, &all, unit).map_or(0, |form| u16::from(form.index) + 1);
    find(bus, Family::FormList, list_slot(k, unit))
}

/// The form whose turn is under way.
pub(super) fn turning(bus: &impl Bus) -> Option<Form> {
    if bus.read(TURNING_AT) != TURNING_MARK {
        return None;
    }
    let index = bus.read(TURNING_AT + 1).checked_sub(1)?;
    rows(bus).get(usize::from(index)).copied()
}

fn clear_turning(bus: &mut impl Bus) {
    bus.write(TURNING_AT, 0);
    bus.write(TURNING_AT + 1, 0);
}

/// The party record whose action is under way, when the party acts.
fn actor(bus: &impl Bus) -> Option<(u32, u32)> {
    let offset = u32::from(word(bus, ACTOR));
    (bus.read(ACTIVE_SIDE) & 1 == 0 && offset < 0x20 * PARTY_SLOTS)
        .then(|| (party_record(0) + offset, offset / 0x20))
}

/// `super_saiyan`'s trigger key: whether the party's action under way is a form's card, which it then marks.
pub(super) fn trigger(bus: &mut impl Bus) -> bool {
    let Some((record, _)) = actor(bus) else { return false };
    let all = rows(bus);
    let Some(form) = card(bus, &all, bus.read(record + REC_UNIT)) else { return false };
    if bus.read(record + REC_COMMAND) != form.attack
        || bus.read(record + REC_CHARACTER) != form.character
    {
        return false;
    }
    bus.write(TURNING_AT, TURNING_MARK);
    bus.write(TURNING_AT + 1, form.index + 1);
    true
}

/// `super_saiyan`'s key at the end of the animation: the fighter whose form's turn it was is in the form, and his turn is
/// over. Whether such a turn was under way.
pub(super) fn turn(bus: &mut impl Bus) -> bool {
    let Some(form) = turning(bus) else { return false };
    clear_turning(bus);
    let Some((record, slot)) = actor(bus) else { return false };
    // The side record held the unit drawn ([`redraw`]): it is the fighter's own again, as the game had it.
    bus.write(side_record(false) + REC_UNIT, bus.read(record + REC_UNIT));
    if !form.has_base(bus.read(record + REC_UNIT)) {
        return false;
    }
    take(bus, &form, record, slot);
    let ki = word(bus, record + REC_KI).saturating_sub(u16::from(form.ki_cost));
    set_word(bus, record + REC_KI, ki);
    bus.write(record + REC_COMMAND, 0);
    bus.write(record + REC_SLOT, 0);
    let acted = bus.read(record + REC_ROUND) | ACTED;
    bus.write(record + REC_ROUND, acted);
    true
}

/// The record of party `slot` takes `form` (`super_saiyan`'s numbers). A form over a form keeps the unit remembered
/// before the first, the fighter's own, to turn back into.
fn take(bus: &mut impl Bus, form: &Form, record: u32, slot: u32) {
    let character = bus.read(record + REC_CHARACTER);
    let kept = (form.is_over() && character < super::state::CHARACTERS)
        .then(|| bus.read(super::state::before_unit_at(character)));
    ssj::take_unit(bus, form.bp_percent, record, slot, form.unit);
    if let Some(unit) = kept {
        bus.write(super::state::before_unit_at(character), unit);
    }
}

/// Whether the turn under way leaves Goku's Kaioken as it is: a form of another fighter.
pub(super) fn keeps_kaioken(bus: &impl Bus) -> bool {
    turning(bus).is_some_and(|form| form.character != GOKU)
}

/// The original unit whose pictures `unit` is drawn with.
fn pictures(bus: &impl Bus, unit: u8) -> u8 {
    if unit < NEW_UNITS {
        return unit;
    }
    match find(bus, Family::Unit, u16::from(unit)).map(|at| bus.read(at + UNIT_SPRITE_AT)) {
        Some(sprite) if sprite != NO_SPRITE => sprite,
        _ => unit,
    }
}

/// The pictures of the fighter whose form's turn is under way, before the form: his record's unit's.
fn own_pictures(bus: &impl Bus) -> Option<u8> {
    let (record, _) = actor(bus)?;
    Some(pictures(bus, bus.read(record + REC_UNIT)))
}

/// `super_saiyan`'s draw keys: the unit in `at` is drawn, while a form's turn is under way, with the fighter's own pictures
/// in place of Goku's and with the form's in place of the Super Saiyan's. The side record's unit says which of the two is
/// drawn: a form that borrows the same pictures as the fighter has its own art and face by that unit, and shows them from
/// the moment the animation draws the form. The turn's end ([`turn`]) puts the side record's unit back.
pub(super) fn redraw(bus: &mut impl Bus, at: u32) {
    let Some(form) = turning(bus) else { return };
    let Some((record, _)) = actor(bus) else { return };
    let unit = match bus.read(at) {
        unit if unit == DRAWN[0] => bus.read(record + REC_UNIT),
        unit if unit == DRAWN[1] => form.unit,
        _ => return,
    };
    bus.write(side_record(false) + REC_UNIT, unit);
    let drawn = pictures(bus, unit);
    bus.write(at, drawn);
}

/// `super_saiyan`'s pose key: a fighter drawn with Vegeta's pictures holds Vegeta's poses in place of Goku's.
pub(super) fn repose(bus: &mut impl Bus, at: u32) {
    if turning(bus).is_none()
        || !own_pictures(bus).is_some_and(|unit| VEGETA_PICTURES.contains(&unit))
    {
        return;
    }
    let pose = bus.read(at);
    bus.write(at, ssj::vegeta_pose(pose));
}

/// The string the battle reads for `string` of `table` while a form's turn is under way: the row's line in place of the
/// original's "I have become a Super Saiyan!".
pub(super) fn line(bus: &impl Bus, table: u8, string: u16) -> Option<u32> {
    if table != BATTLE_TABLE || string != SUPER_SAIYAN_LINE {
        return None;
    }
    let form = turning(bus).filter(|form| form.line != NO_LINE)?;
    let list = find(bus, Family::Message, form.line)?;
    let index = word(bus, list + 2);
    let family = if bus.read(list) == 3 { Family::String3 } else { Family::String2 };
    find(bus, family, index)
}

/// `super_saiyan`'s KI key: a move of the party's fighter in a form costs its `ki_cost` more; when the KI is not above the
/// cost with it (and the unit does not have endless KI) the form ends. Whether the fighter is in a form, so that
/// `super_saiyan_card` leaves him alone.
pub(super) fn charge(bus: &mut impl Bus, endless: bool) -> bool {
    if bus.read(ACTIVE_SIDE) & 1 != 0 {
        return false;
    }
    let side = side_record(false);
    let all = rows(bus);
    let Some(form) = form_of(bus, &all, side) else { return false };
    if form.ki_cost == 0 {
        return true;
    }
    let cost = word(bus, MOVE_COST).saturating_add(u16::from(form.ki_cost));
    set_word(bus, MOVE_COST, cost);
    if !endless && word(bus, side + REC_KI) <= cost {
        turn_back(bus, &all, &form);
    }
    true
}

/// The unit the record at `record`, in `form`, turns back into: one of the fighter's own (from a form over a form too).
fn unit_back(bus: &impl Bus, all: &[Form], record: u32, form: &Form) -> u8 {
    let own = below(all, form).unwrap_or(*form);
    let units: Vec<u8> = own.bases.iter().copied().filter(|&unit| unit != NO_UNIT).collect();
    ssj::remembered(bus, record, &units, form.normal)
}

/// What the record at `record` was before his form; `None` when he is in none.
pub(super) fn before(bus: &impl Bus, record: u32) -> Option<ssj::Before> {
    let all = rows(bus);
    let form = form_of(bus, &all, record)?;
    Some(ssj::Before { unit: unit_back(bus, &all, record, &form), percents: percents(&all, &form) })
}

/// The hundredths `form` raises a fighter's own battle power to, in their order.
fn percents(all: &[Form], form: &Form) -> [u16; 2] {
    match below(all, form) {
        Some(own) => [own.bp_percent, form.bp_percent],
        None => [form.bp_percent, 100],
    }
}

/// [`percents`] of each form `character` can take from his own unit `unit`.
pub(super) fn raises(bus: &impl Bus, character: u8, unit: u8) -> Vec<[u16; 2]> {
    let all = rows(bus);
    all.iter()
        .filter(|form| form.character == character)
        .filter(|form| below(&all, form).unwrap_or(**form).has_base(unit))
        .map(|form| percents(&all, form))
        .collect()
}

/// The fighter in side record A, in `form`, is himself again: the side record and the party records of his character in
/// the form.
fn turn_back(bus: &mut impl Bus, all: &[Form], form: &Form) {
    let side = side_record(false);
    let unit = unit_back(bus, all, side, form);
    ssj::turn_back_to(bus, side, unit, BLOCK + super::state::SIDE_HIGH as u32);
    for slot in 0..PARTY_SLOTS {
        let record = party_record(slot);
        if bus.read(record + REC_UNIT) == form.unit
            && bus.read(record + REC_CHARACTER) == form.character
        {
            let high_at = BLOCK + super::state::PARTY_HIGH as u32 + 2 * slot;
            ssj::turn_back_to(bus, record, unit, high_at);
        }
    }
}

/// `super_saiyan`'s menu key: the cost the commands menu compares with the KI of the party record at `offset` counts a
/// form's `ki_cost`, and the card of a form asks for it (never less than the attack's own cost). Whether the fighter is
/// in a form or chose a form's card, so that `super_saiyan_card` leaves him alone.
pub(super) fn menu_cost(bus: &mut impl Bus, offset: u32, endless: bool) -> bool {
    if offset >= 0x20 * PARTY_SLOTS || endless {
        return false;
    }
    let record = party_record(0) + offset;
    let all = rows(bus);
    let cost = word(bus, MOVE_COST);
    // The card asks for its form's cost (a form's card too: a form over a form takes nothing of the form it is over).
    if let Some(form) = card(bus, &all, bus.read(record + REC_UNIT))
        && bus.read(record + REC_COMMAND) == form.attack
    {
        set_word(bus, MOVE_COST, cost.max(u16::from(form.ki_cost)));
        return true;
    }
    match form_of(bus, &all, record) {
        Some(form) => {
            set_word(bus, MOVE_COST, cost.saturating_add(u16::from(form.ki_cost)));
            true
        }
        None => false,
    }
}

/// The end of a battle: every fighter of the party in a form is himself again (a battle that ended through [`END_PHASE`]
/// has had its BP restored, by the game or by `fallen`; one that left otherwise takes the BP of the snapshot); not when
/// the battle only goes on in the enemy's next form.
fn end(bus: &mut impl Bus) {
    if bus.read(PHASE) == NEXT_FORM {
        return;
    }
    clear_turning(bus);
    let all = rows(bus);
    let restored = bus.read(PHASE) == END_PHASE;
    for slot in 0..PARTY_SLOTS {
        let record = party_record(slot);
        let Some(form) = form_of(bus, &all, record) else { continue };
        let unit = unit_back(bus, &all, record, &form);
        if restored {
            bus.write(record + REC_UNIT, unit);
        } else {
            let high_at = BLOCK + super::state::PARTY_HIGH as u32 + 2 * slot;
            ssj::turn_back_to(bus, record, unit, high_at);
        }
    }
}

/// [`end`], with the table in the image.
pub(super) fn battle_end(ctx: &mut Ctx<'_>) {
    if find(&Cpu(&mut *ctx), Family::Form, 0).is_some() {
        end(&mut Cpu(&mut *ctx));
    }
}

/// The scene command `saiyan.next`: `character` starts the next battle in the form his flags open now, when one is: the card
/// of his own units, and over it the card of that form's unit when one is open. Whether there is one (else
/// `super_saiyan_card`'s Super Saiyan is asked for).
pub(super) fn arrive_next(bus: &mut impl Bus, character: u8) -> bool {
    let all = rows(bus);
    let Some(mut form) = all
        .iter()
        .rev()
        .find(|form| form.character == character && !form.is_over() && is_open(bus, form))
        .copied()
    else {
        return false;
    };
    if let Some(over) = card(bus, &all, form.unit).filter(|over| over.character == character) {
        form = over;
    }
    bus.write(ARRIVING_AT, ARRIVING_MARK);
    bus.write(ARRIVING_AT + 1, form.index + 1);
    true
}

/// The start of a battle, once the game has kept the party's BP for its end: the fighter [`arrive_next`] marked takes his
/// form.
fn arrive(bus: &mut impl Bus) {
    if bus.read(ARRIVING_AT) != ARRIVING_MARK {
        return;
    }
    let index = bus.read(ARRIVING_AT + 1).checked_sub(1);
    bus.write(ARRIVING_AT, 0);
    bus.write(ARRIVING_AT + 1, 0);
    let all = rows(bus);
    let Some(form) = index.and_then(|index| all.get(usize::from(index)).copied()) else {
        return;
    };
    // A form over a form is taken after the form it is over.
    let path: Vec<Form> = below(&all, &form).into_iter().chain([form]).collect();
    for slot in 0..PARTY_SLOTS {
        let record = party_record(slot);
        // A slot out of use holds what an earlier party left.
        if bus.read(record) < 0xC0 || bus.read(record + REC_CHARACTER) != form.character {
            continue;
        }
        if path[0].has_base(bus.read(record + REC_UNIT)) {
            for step in &path {
                take(bus, step, record, slot);
            }
            return;
        }
    }
}

/// [`arrive`], with the table in the image: `super_saiyan`'s start of a battle calls it.
pub(super) fn battle_start(ctx: &mut Ctx<'_>) {
    if find(&Cpu(&mut *ctx), Family::Form, 0).is_some() {
        arrive(&mut Cpu(&mut *ctx));
    }
}

/// Whether a blow of `accuracy` percent lands on the random byte `roll`: `roll` is under `accuracy` percent of 256.
#[must_use]
fn lands(roll: u8, accuracy: u8) -> bool {
    (u32::from(roll) * 100) >> 8 < u32::from(accuracy)
}

/// [`ACCURACY_KEYS`] on a bus: a blow that the game lets land, of the party's fighter in a form with an accuracy below 100,
/// misses unless the second random byte rolls under it.
fn aim(bus: &mut impl Bus) {
    if bus.read(HIT) == 0 || bus.read(ACTIVE_SIDE) & 1 != 0 {
        return;
    }
    let Some(form) = form_of(bus, &rows(bus), side_record(false)) else { return };
    if form.accuracy < 100 && !lands(bus.read(SEED_B), form.accuracy) {
        bus.write(HIT, 0);
    }
}

/// [`COUNTER_KEY`] on a bus: whether the counter-attack the game grants is made. The party's fighter in a form with an
/// accuracy below 100, who is about to strike back at an enemy, does so only when the second random byte rolls under it.
fn may_counter(bus: &impl Bus) -> bool {
    if bus.read(ACTIVE_SIDE) & 1 == 0 {
        return true;
    }
    form_of(bus, &rows(bus), side_record(false))
        .is_none_or(|form| form.accuracy >= 100 || lands(bus.read(SEED_B), form.accuracy))
}

/// [`COUNTER_KEY`]: [`may_counter`], else the routine returns without one.
fn counter_wrapper(ctx: &mut Ctx<'_>) {
    let made = may_counter(&Cpu(&mut *ctx));
    ctx.resume_at(if made { COUNTER_KEY } else { NO_COUNTER });
}

/// [`ACCURACY_KEYS`]`[K]`.
fn aim_wrapper<const K: usize>(ctx: &mut Ctx<'_>) {
    aim(&mut Cpu(&mut *ctx));
    ctx.resume_at(ACCURACY_KEYS[K]);
}

/// The party records in the battle in a form that acts last, by offset.
pub(super) fn last(bus: &impl Bus) -> Vec<u32> {
    let all = rows(bus);
    (0..PARTY_SLOTS)
        .map(|slot| slot * 0x20)
        .filter(|&offset| {
            let record = party_record(0) + offset;
            bus.read(record) & REC_IN_BATTLE != 0
                && form_of(bus, &all, record).is_some_and(|form| form.flags & ACTS_LAST != 0)
        })
        .collect()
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
        patch("mod_form_aim_blow", ACCURACY_KEYS[0], aim_wrapper::<0>),
        patch("mod_form_aim_strike", ACCURACY_KEYS[1], aim_wrapper::<1>),
        patch("mod_form_aim_special", ACCURACY_KEYS[2], aim_wrapper::<2>),
        patch("mod_form_aim_counter", COUNTER_KEY, counter_wrapper),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mods::{order, state};
    use ssd_mod::forms::FILE_ROW_LEN;
    use std::collections::BTreeMap;

    /// A bus of sparse bytes: an unwritten address reads zero.
    #[derive(Default, Clone)]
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

        fn value(&self, address: u32, width: u32) -> u64 {
            (0..width).map(|k| u64::from(self.read(address + k)) << (8 * k)).sum()
        }

        /// A directory of the packs' items, as the image has it.
        fn directory(&mut self, items: &[(Family, u16, Vec<u8>)]) {
            let bus =
                |address: u32| [address as u8, (address >> 8) as u8, (address >> 16) as u8, 0];
            let mut families: Vec<Family> = items.iter().map(|item| item.0).collect();
            families.sort_unstable();
            families.dedup();
            self.put(0x20_8000, b"SSDP");
            self.put(0x20_8004, &[1, families.len() as u8, 0, 0]);
            let (mut array, mut data) = (0x20_8100_u32, 0x20_8400_u32);
            for (index, &family) in families.iter().enumerate() {
                let mut of: Vec<_> = items.iter().filter(|item| item.0 == family).collect();
                of.sort_unstable_by_key(|item| item.1);
                let descriptor = 0x20_8008 + 8 * index as u32;
                self.put(descriptor, &[family as u8, 0, of.len() as u8, 0]);
                self.put(descriptor + 4, &bus(array));
                for (_, id, bytes) in of {
                    self.put(array, &id.to_le_bytes());
                    self.put(array + 2, &bus(data));
                    self.put(data, bytes);
                    array += 6;
                    data += bytes.len() as u32;
                }
            }
        }
    }

    const SUPER_VEGETA: u8 = 132;
    const ULTRA_TRUNKS: u8 = 133;
    const TRUNKS: u8 = 105;
    const VEGETA_FLAG: u16 = 220;
    const TRUNKS_FLAG: u16 = 221;
    const ENEMIES: u32 = 0x7E_0E00;
    const REC_CARD: u32 = 0x14;
    /// `$00` to `$05` as the pick leaves them.
    const PICKED: u32 = 0x7E_0000;

    /// A row of the table: the file's bytes, then the normal unit and the bases.
    #[allow(clippy::too_many_arguments)]
    fn row(
        character: u8,
        attack: u8,
        unit: u8,
        bp: u16,
        ki: u8,
        open: u16,
        accuracy: u8,
        flags: u8,
        bases: u8,
    ) -> Vec<u8> {
        let mut bytes = vec![character, attack, unit];
        bytes.extend(bp.to_le_bytes());
        bytes.push(ki);
        bytes.extend(open.to_le_bytes());
        bytes.extend([accuracy, flags]);
        bytes.extend(NO_LINE.to_le_bytes());
        assert_eq!(bytes.len(), FILE_ROW_LEN);
        bytes.extend([bases, bases, NO_UNIT, NO_UNIT]);
        bytes
    }

    /// The story pack's two forms: Super Vegeta (row 0) and Ultra Trunks (row 1, cast slot 9), with the lists of their cards.
    fn forms() -> Memory {
        let mut table = vec![2];
        table.extend(row(7, 110, SUPER_VEGETA, 250, 20, VEGETA_FLAG, 100, 0, 80));
        table.extend(row(9, 111, ULTRA_TRUNKS, 400, 25, TRUNKS_FLAG, 15, ACTS_LAST, TRUNKS));
        let mut memory = Memory::default();
        memory.directory(&[
            (Family::Form, 0, table),
            (Family::FormList, list_slot(1, 80), vec![0xAA]),
            (Family::FormList, list_slot(2, TRUNKS), vec![0xBB]),
            (Family::Unit, u16::from(SUPER_VEGETA), [vec![0; 14], vec![80]].concat()),
        ]);
        memory
    }

    fn unlock(memory: &mut Memory, flag: u16) {
        memory.put(state::FLAGS_MARKER_AT, &state::FLAGS_MARKER);
        let at = state::FLAGS + u32::from(flag / 8);
        let byte = memory.read(at) | 1 << (flag % 8);
        memory.write(at, byte);
    }

    /// Party record `slot`, character `character`, unit `unit`, command `command`: in the battle, HP 100 of 800, KI 50 of
    /// 189, BP 1 000 000.
    fn fighter(memory: &mut Memory, slot: u32, character: u8, unit: u8, command: u8) -> u32 {
        let record = party_record(slot);
        memory.put(record, &[0xC0, unit]);
        memory.put(record + 3, &[100, 0, 50, 0]);
        memory.put(record + 7, &1_000_000_u32.to_le_bytes()[..3]);
        memory.put(record + 0x0A, &[0x20, 0x03, 189, 0]);
        memory.put(record + REC_COMMAND, &[command]);
        memory.put(record + REC_CHARACTER, &[character]);
        record
    }

    fn list_of(memory: &Memory, unit: u8) -> Option<u8> {
        command_list(memory, unit).map(|at| memory.read(at))
    }

    #[test]
    fn the_card_in_a_fighters_list_follows_his_flags() {
        let mut memory = forms();
        assert_eq!(list_of(&memory, 80), None, "before the flag Vegeta's list is his own");
        assert_eq!(
            list_of(&memory, TRUNKS),
            None,
            "and Trunks' (the image has no list without a card)"
        );
        assert_eq!(list_of(&memory, 0), None, "a unit with no form");
        unlock(&mut memory, VEGETA_FLAG);
        assert_eq!(list_of(&memory, 80), Some(0xAA), "Super Vegeta's card");
        assert_eq!(list_of(&memory, TRUNKS), None, "another fighter's flag");
        unlock(&mut memory, TRUNKS_FLAG);
        assert_eq!(list_of(&memory, TRUNKS), Some(0xBB), "the Ultra card");
        assert_eq!(list_of(&memory, SUPER_VEGETA), None, "the form's unit has its own list");
        assert_eq!(command_list(&Memory::default(), 80), None, "no table, no list");
    }

    #[test]
    fn of_two_open_rows_of_a_fighter_the_last_is_his_card() {
        let mut table = vec![2];
        table.extend(row(7, 110, SUPER_VEGETA, 250, 20, OPEN_ALWAYS, 100, 0, 80));
        table.extend(row(7, 112, 134, 300, 30, 230, 100, 0, 80));
        let mut memory = Memory::default();
        memory.directory(&[
            (Family::Form, 0, table),
            (Family::FormList, list_slot(1, 80), vec![1]),
            (Family::FormList, list_slot(2, 80), vec![2]),
        ]);
        assert_eq!(list_of(&memory, 80), Some(1));
        unlock(&mut memory, 230);
        assert_eq!(list_of(&memory, 80), Some(2));
    }

    /// The action of party slot `slot` from the trigger to the end of its animation: whether he took a form.
    fn act(memory: &mut Memory, slot: u32) -> bool {
        set_word(memory, ACTOR, 0x20 * slot as u16);
        let started = trigger(memory);
        assert_eq!(turn(memory), started);
        started
    }

    #[test]
    fn the_card_of_an_open_form_turns_the_fighter_with_the_rows_numbers() {
        let mut memory = forms();
        let record = fighter(&mut memory, 1, 7, 80, 110);
        assert!(!act(&mut memory, 1), "the card is not his before the flag");
        unlock(&mut memory, VEGETA_FLAG);
        set_word(&mut memory, ACTOR, 0x20);
        assert!(trigger(&mut memory));
        assert_eq!(turning(&memory).map(|form| form.unit), Some(SUPER_VEGETA));
        assert!(keeps_kaioken(&memory), "Vegeta's turn leaves Goku's Kaioken");
        // The animation draws Vegeta and the form's pictures (unit 132 borrows 80's).
        memory.put(0x7E_0005, &[0x3B]);
        redraw(&mut memory, 0x7E_0005);
        assert_eq!(memory.read(0x7E_0005), 80);
        let side = side_record(false) + REC_UNIT;
        assert_eq!(memory.read(side), SUPER_VEGETA, "the form's art and face from its drawing");
        memory.put(0x7E_0005, &[0x00]);
        redraw(&mut memory, 0x7E_0005);
        assert_eq!(memory.read(0x7E_0005), 80);
        assert_eq!(memory.read(side), 80, "and his own when he is drawn as before");
        assert_eq!(memory.read(record + REC_UNIT), 80, "the party record waits for the turn's end");
        memory.put(0x7E_0005, &[37]);
        repose(&mut memory, 0x7E_0005);
        assert_eq!(memory.read(0x7E_0005), 34, "Vegeta's close-up");
        assert!(turn(&mut memory));
        assert_eq!(memory.read(record + REC_UNIT), SUPER_VEGETA);
        assert_eq!(memory.value(record + 7, 3), 2_500_000, "250 percent");
        assert_eq!(memory.value(record + REC_KI, 2), 189 - 20, "full KI less the form's cost");
        assert_eq!(memory.read(record + REC_ROUND), ACTED, "his turn is over");
        assert!(turning(&memory).is_none());
        assert!(!turn(&mut memory), "once");
        // Another command, or the enemy's action, does not transform.
        let other = fighter(&mut memory, 2, 7, 80, 4);
        assert!(!act(&mut memory, 2));
        assert_eq!(memory.read(other + REC_UNIT), 80);
        memory.put(other + REC_COMMAND, &[110]);
        memory.put(ACTIVE_SIDE, &[1]);
        assert!(!act(&mut memory, 2));
    }

    #[test]
    fn a_move_of_a_form_costs_its_ki_and_the_form_ends_when_the_ki_runs_out() {
        let mut memory = forms();
        let side = side_record(false);
        fighter(&mut memory, 0, 7, SUPER_VEGETA, 4);
        memory.put(side, &[0xC0, SUPER_VEGETA, 0, 0, 0, 100, 0]);
        memory.put(side + REC_CHARACTER, &[7]);
        set_word(&mut memory, MOVE_COST, 10);
        assert!(charge(&mut memory, false));
        assert_eq!(word(&memory, MOVE_COST), 30, "its own and the form's 20");
        assert_eq!(memory.read(side + REC_UNIT), SUPER_VEGETA, "100 KI pays 30");
        set_word(&mut memory, MOVE_COST, 10);
        set_word(&mut memory, side + REC_KI, 30);
        assert!(charge(&mut memory, false));
        assert_eq!(memory.read(side + REC_UNIT), 80, "himself again");
        assert_eq!(memory.read(party_record(0) + REC_UNIT), 80, "his party record too");
        // Endless KI pays and stays; a fighter in no form is left to `super_saiyan_card`.
        memory.put(side + REC_UNIT, &[SUPER_VEGETA]);
        set_word(&mut memory, side + REC_KI, 5);
        assert!(charge(&mut memory, true));
        assert_eq!(memory.read(side + REC_UNIT), SUPER_VEGETA);
        memory.put(side + REC_UNIT, &[75]);
        set_word(&mut memory, MOVE_COST, 10);
        assert!(!charge(&mut memory, false));
        assert_eq!(word(&memory, MOVE_COST), 10);
    }

    #[test]
    fn the_menu_counts_the_forms_cost_and_the_card_asks_for_it() {
        let mut memory = forms();
        unlock(&mut memory, VEGETA_FLAG);
        fighter(&mut memory, 0, 7, SUPER_VEGETA, 4);
        set_word(&mut memory, MOVE_COST, 10);
        assert!(menu_cost(&mut memory, 0, false));
        assert_eq!(word(&memory, MOVE_COST), 30);
        fighter(&mut memory, 1, 7, 80, 110);
        set_word(&mut memory, MOVE_COST, 5);
        assert!(menu_cost(&mut memory, 0x20, false));
        assert_eq!(word(&memory, MOVE_COST), 20, "the card asks for the form's cost");
        fighter(&mut memory, 2, 7, 80, 4);
        set_word(&mut memory, MOVE_COST, 5);
        assert!(!menu_cost(&mut memory, 0x40, false), "another move of his");
        assert!(!menu_cost(&mut memory, 0, true), "endless KI");
    }

    #[test]
    fn every_form_ends_with_the_battle_and_saiyan_next_gives_the_open_one() {
        let mut memory = forms();
        let vegeta = fighter(&mut memory, 0, 7, SUPER_VEGETA, 0);
        let trunks = fighter(&mut memory, 1, 9, ULTRA_TRUNKS, 0);
        memory.put(PHASE, &[NEXT_FORM]);
        end(&mut memory);
        assert_eq!(
            memory.read(vegeta + REC_UNIT),
            SUPER_VEGETA,
            "the enemy's next form ends nothing"
        );
        memory.put(PHASE, &[END_PHASE]);
        end(&mut memory);
        assert_eq!((memory.read(vegeta + REC_UNIT), memory.read(trunks + REC_UNIT)), (80, TRUNKS));
        // `saiyan.next`: no form open, `super_saiyan_card` is asked; open, the form at the battle's start.
        assert!(!arrive_next(&mut memory, 7));
        unlock(&mut memory, VEGETA_FLAG);
        assert!(arrive_next(&mut memory, 7));
        arrive(&mut memory);
        assert_eq!(memory.read(vegeta + REC_UNIT), SUPER_VEGETA);
        assert_eq!(memory.value(vegeta + 7, 3), 2_500_000);
        assert_eq!(memory.read(vegeta + REC_ROUND), 0, "his turn is not used up");
        arrive(&mut memory);
        memory.put(PHASE, &[0x0B]);
        memory.put(vegeta + 7, &[0, 0, 0]);
        end(&mut memory);
        assert_eq!(memory.read(vegeta + REC_UNIT), 80, "a battle left otherwise ends the form too");
    }

    const SUPER_TRUNKS: u8 = 145;

    /// Trunks' two forms: Ultra over the Super Saiyan (row 0, from flag 221) and the Super Saiyan (row 1, always, KI 12),
    /// with the lists of their cards: the Super Saiyan's card in his own unit's list, the Ultra card in the Super
    /// Saiyan's.
    fn over_forms() -> Memory {
        let mut table = vec![2];
        let over = ACTS_LAST | OVER | 2 << ssd_mod::forms::OVER_SHIFT;
        let mut ultra = row(9, 111, ULTRA_TRUNKS, 400, 25, TRUNKS_FLAG, 15, over, SUPER_TRUNKS);
        ultra[FILE_ROW_LEN] = TRUNKS;
        table.extend(ultra);
        table.extend(row(9, 75, SUPER_TRUNKS, 150, 12, OPEN_ALWAYS, 100, 0, TRUNKS));
        let mut memory = Memory::default();
        memory.directory(&[
            (Family::Form, 0, table),
            (Family::FormList, list_slot(2, TRUNKS), vec![0xCC]),
            (Family::FormList, list_slot(1, SUPER_TRUNKS), vec![0xDD]),
        ]);
        memory
    }

    #[test]
    fn a_form_over_a_form_is_the_card_of_the_forms_unit() {
        let mut memory = over_forms();
        assert_eq!(list_of(&memory, TRUNKS), Some(0xCC), "the Super Saiyan's card, always");
        assert_eq!(list_of(&memory, SUPER_TRUNKS), None, "the Super Saiyan's own list");
        unlock(&mut memory, TRUNKS_FLAG);
        assert_eq!(list_of(&memory, TRUNKS), Some(0xCC), "his own units' card stays");
        assert_eq!(list_of(&memory, SUPER_TRUNKS), Some(0xDD), "the Ultra card");
    }

    #[test]
    fn a_form_over_a_form_is_taken_from_the_form_and_ends_whole() {
        let mut memory = over_forms();
        unlock(&mut memory, TRUNKS_FLAG);
        let record = fighter(&mut memory, 1, 9, TRUNKS, 111);
        assert!(!act(&mut memory, 1), "the Ultra card is not his own units'");
        memory.put(record + REC_COMMAND, &[75]);
        assert!(act(&mut memory, 1));
        assert_eq!(memory.read(record + REC_UNIT), SUPER_TRUNKS);
        assert_eq!(memory.value(record + 7, 3), 1_500_000);
        assert_eq!(memory.value(record + REC_KI, 2), 189 - 12);
        // The menu: the Ultra card asks for its own form's cost, a move of the Super Saiyan for his.
        memory.put(record + REC_COMMAND, &[111]);
        set_word(&mut memory, MOVE_COST, 5);
        assert!(menu_cost(&mut memory, 0x20, false));
        assert_eq!(word(&memory, MOVE_COST), 25);
        memory.put(record + REC_COMMAND, &[4]);
        set_word(&mut memory, MOVE_COST, 5);
        assert!(menu_cost(&mut memory, 0x20, false));
        assert_eq!(word(&memory, MOVE_COST), 17);
        memory.put(record + REC_COMMAND, &[111]);
        memory.put(record + REC_ROUND, &[0]);
        assert!(act(&mut memory, 1));
        assert_eq!(memory.read(record + REC_UNIT), ULTRA_TRUNKS);
        assert_eq!(memory.value(record + 7, 3), 6_000_000, "400 percent of the Super Saiyan's");
        assert_eq!(memory.value(record + REC_KI, 2), 189 - 25);
        // The KI runs out: he is himself, not the Super Saiyan.
        let side = side_record(false);
        memory.put(side, &[0xC0, ULTRA_TRUNKS, 0, 0, 0, 30, 0]);
        memory.put(side + REC_CHARACTER, &[9]);
        set_word(&mut memory, MOVE_COST, 10);
        assert!(charge(&mut memory, false));
        assert_eq!(memory.read(side + REC_UNIT), TRUNKS);
        assert_eq!(memory.read(record + REC_UNIT), TRUNKS);
        // The battle's end, from either form.
        memory.put(record + REC_UNIT, &[ULTRA_TRUNKS]);
        memory.put(PHASE, &[END_PHASE]);
        end(&mut memory);
        assert_eq!(memory.read(record + REC_UNIT), TRUNKS);
        memory.put(record + REC_UNIT, &[SUPER_TRUNKS]);
        end(&mut memory);
        assert_eq!(memory.read(record + REC_UNIT), TRUNKS);
    }

    #[test]
    fn saiyan_next_gives_the_open_form_over_the_open_form() {
        let mut memory = over_forms();
        let record = fighter(&mut memory, 0, 9, TRUNKS, 0);
        assert!(arrive_next(&mut memory, 9));
        arrive(&mut memory);
        assert_eq!(memory.read(record + REC_UNIT), SUPER_TRUNKS, "the Super Saiyan alone");
        assert_eq!(memory.value(record + 7, 3), 1_500_000);
        memory.put(PHASE, &[END_PHASE]);
        end(&mut memory);
        memory.put(record + 7, &1_000_000_u32.to_le_bytes()[..3]);
        unlock(&mut memory, TRUNKS_FLAG);
        assert!(arrive_next(&mut memory, 9));
        arrive(&mut memory);
        assert_eq!(memory.read(record + REC_UNIT), ULTRA_TRUNKS, "Ultra, over the Super Saiyan");
        assert_eq!(memory.value(record + 7, 3), 6_000_000, "both shares");
        assert_eq!(memory.value(record + REC_KI, 2), 189, "full KI, nothing paid");
        assert_eq!(memory.read(record + REC_ROUND), 0);
        end(&mut memory);
        assert_eq!(memory.read(record + REC_UNIT), TRUNKS, "the battle ends both");
    }

    #[test]
    fn accuracy_lets_its_share_of_the_random_bytes_land() {
        let landed = |accuracy: u8| (0..=255_u8).filter(|&roll| lands(roll, accuracy)).count();
        assert_eq!(landed(0), 0, "never");
        assert_eq!(landed(100), 256, "always");
        assert_eq!(landed(15), 39, "15 percent of 256, rounded up");
        assert_eq!(landed(50), 128);
        // On the bus: Ultra Trunks' blow on a fixed sequence of the second seed.
        let mut memory = forms();
        let side = side_record(false);
        memory.put(side, &[0xC0, ULTRA_TRUNKS]);
        memory.put(side + REC_CHARACTER, &[9]);
        let hits: Vec<bool> = [0_u8, 38, 39, 200, 255]
            .iter()
            .map(|&roll| {
                memory.put(SEED_B, &[roll]);
                memory.put(HIT, &[2]);
                aim(&mut memory);
                memory.read(HIT) != 0
            })
            .collect();
        assert_eq!(hits, [true, true, false, false, false]);
        // A miss stays a miss; the enemy's blows and a fighter in no form are the game's.
        memory.put((SEED_B, HIT).0, &[0]);
        memory.put(HIT, &[0]);
        aim(&mut memory);
        assert_eq!(memory.read(HIT), 0);
        memory.put(SEED_B, &[255]);
        memory.put(HIT, &[2]);
        memory.put(ACTIVE_SIDE, &[1]);
        aim(&mut memory);
        assert_eq!(memory.read(HIT), 2, "the enemy attacks");
        memory.put(ACTIVE_SIDE, &[0]);
        memory.put(side + REC_UNIT, &[TRUNKS]);
        aim(&mut memory);
        assert_eq!(memory.read(HIT), 2, "plain Trunks");
    }

    #[test]
    fn a_form_with_an_accuracy_counters_only_when_it_would_hit() {
        let mut memory = forms();
        let side = side_record(false);
        memory.put(side, &[0xC0, ULTRA_TRUNKS]);
        memory.put(side + REC_CHARACTER, &[9]);
        // The enemy attacks and Trunks has dodged: his counter is a blow of his, 15 in 100.
        memory.put(ACTIVE_SIDE, &[1]);
        for (roll, counters_back) in [(38, true), (39, false), (255, false)] {
            memory.put(SEED_B, &[roll]);
            assert_eq!(may_counter(&memory), counters_back, "roll {roll}");
        }
        // The enemy's counter of a blow of his, and the counter of a fighter in no form, are the game's.
        memory.put(ACTIVE_SIDE, &[0]);
        assert!(may_counter(&memory), "the enemy counters");
        memory.put(ACTIVE_SIDE, &[1]);
        memory.put(side + REC_UNIT, &[TRUNKS]);
        assert!(may_counter(&memory), "plain Trunks");
    }

    /// A round's records: party slots with `(character, unit, card)`, enemies with `card`; nobody has acted.
    fn round(party: &[(u8, u8, u8)], enemies: &[u8]) -> Memory {
        let mut memory = forms();
        for (slot, &(character, unit, card)) in party.iter().enumerate() {
            let record = fighter(&mut memory, slot as u32, character, unit, 0);
            memory.put(record + REC_CARD, &[card, 0]);
            memory.put(record + REC_ROUND, &[0x80]);
        }
        for (slot, &card) in enemies.iter().enumerate() {
            let record = ENEMIES + 0x20 * slot as u32;
            memory.put(record, &[0xC0]);
            memory.put(record + REC_CARD, &[card, 0]);
        }
        memory
    }

    /// The order of a whole round: each pick, then the one picked has acted. `P` and a slot for the party, `E` for an enemy.
    fn order_of(memory: &mut Memory) -> Vec<String> {
        let ties = [0; PARTY_SLOTS as usize];
        let mut out = Vec::new();
        loop {
            let (_, y) = match order::rules(memory) {
                Some((first, last)) => order::moved(memory, &ties, &first, &last, 0xFFFF),
                None => order::pick(memory, &ties, |_| false, 0xFFFF),
            };
            if memory.read(PICKED + 4) == 0 {
                return out;
            }
            let enemy = memory.read(PICKED + 3) != 0;
            let record = if enemy { ENEMIES } else { party_record(0) } + u32::from(y);
            let mark = memory.read(record + REC_ROUND) | ACTED;
            memory.write(record + REC_ROUND, mark | 0x80);
            out.push(format!("{}{}", if enemy { 'E' } else { 'P' }, y / 0x20));
        }
    }

    #[test]
    fn the_pick_is_the_games_by_the_cards_values() {
        let mut memory = round(&[(0, 0, 3), (7, 80, 6)], &[5, 1]);
        assert!(order::rules(&memory).is_none(), "nobody acts last: the game picks");
        assert_eq!(order_of(&mut memory), ["P1", "E0", "P0", "E1"]);
        let mut memory = round(&[(0, 0, 3), (7, 80, 6)], &[5, 1]);
        let (x, y) = order::pick(&mut memory, &[0; 9], |_| false, 0x1234);
        assert_eq!((x, y), (0xA0, 0x20));
        let picked: Vec<u8> = (0..6).map(|k| memory.read(PICKED + k)).collect();
        assert_eq!(
            picked,
            [6, 0, 0, 0, 2, 2],
            "Vegeta's card, no enemy, the best changed twice, two counted"
        );
    }

    #[test]
    fn a_fighter_who_acts_last_comes_after_everyone_of_both_sides() {
        // Ultra Trunks has the best card and still acts last.
        let mut memory = round(&[(0, 0, 3), (9, ULTRA_TRUNKS, 7), (7, 80, 6)], &[5, 1]);
        assert_eq!(order_of(&mut memory), ["P2", "E0", "P0", "E1", "P1"]);
        // Two who act last: after everyone else, in the order of their cards.
        let mut table = vec![2];
        table.extend(row(7, 110, SUPER_VEGETA, 250, 20, VEGETA_FLAG, 100, ACTS_LAST, 80));
        table.extend(row(9, 111, ULTRA_TRUNKS, 400, 25, TRUNKS_FLAG, 15, ACTS_LAST, TRUNKS));
        let mut memory = round(&[(9, ULTRA_TRUNKS, 4), (0, 0, 3), (7, SUPER_VEGETA, 6)], &[5]);
        memory.directory(&[(Family::Form, 0, table)]);
        assert_eq!(order_of(&mut memory), ["E0", "P1", "P2", "P0"]);
        // Alone with the enemies who have acted, he acts.
        let mut memory = round(&[(9, ULTRA_TRUNKS, 1)], &[5]);
        assert_eq!(order_of(&mut memory), ["E0", "P0"]);
    }

    #[test]
    fn a_first_move_does_not_bring_a_fighter_who_acts_last_forward() {
        const BANG: u8 = 122;
        let mut table = vec![1];
        table.extend(row(9, 111, ULTRA_TRUNKS, 400, 25, TRUNKS_FLAG, 15, ACTS_LAST, TRUNKS));
        // Ultra Trunks and Vegeta have chosen the `first` move; Trunks has the best card.
        let mut memory = round(&[(9, ULTRA_TRUNKS, 7), (0, 0, 6), (7, 80, 2)], &[5]);
        let rules = [ssd_mod::tables::ATTACK_FIRST, 0, 0, 0, 0].to_vec();
        memory
            .directory(&[(Family::Form, 0, table), (Family::AttackRules, u16::from(BANG), rules)]);
        for slot in [0, 2] {
            memory.put(party_record(slot) + REC_COMMAND, &[BANG]);
        }
        assert_eq!(order_of(&mut memory), ["P2", "P1", "E0", "P0"]);
    }
}
