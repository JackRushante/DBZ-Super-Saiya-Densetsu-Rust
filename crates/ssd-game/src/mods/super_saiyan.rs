//! **`super_saiyan_card`** (`docs/mods/features.md`): a command with which the player turns a fighter into a Super Saiyan.
//! The original has no such command: Goku's transformation is a step of the last fight (`docs/re/data/kaioken-bp.md`,
//! section 6), and Vegeta's Super Saiyan is a unit only an enemy has. A pack puts an attack in the character's command list
//! and names it here, with the characters that may turn ([`FIGHTERS`]), each always or from an extended flag on.
//!
//! **The turn** ([`CARD_KEY`]). When the battle copies the record of a fighter who has chosen the card into the side record
//! for the turn (`05:AE81`), the record first takes the Super Saiyan's unit, full HP and KI, the BP times `bp_percent` (40
//! bits where the mod state block is live) and the plain attack as its command, so that the turn is the Super Saiyan's
//! strike with the card the player picked: the attack's own animation and factor are kept. The victory's BP restore
//! (`05:8DDA`, from the snapshot at `$7E:4C00`) takes the boost away; the unit stays until a scene or the game gives
//! another.
//!
//! **The KI cost** ([`KI_KEY`]). `05:9C57` ends every move: it takes the move's cost, a word in `$00` (plus the Kaioken's
//! surcharge in `$08`), from the acting side record's KI, which stops at 0. While the party's fighter is a Super Saiyan,
//! `ki_cost` is added to `$00`. `$08` is left alone: a nonzero `$08` is what stops the Kaioken when the KI runs out.
//!
//! **The power-up** ([`POWER_KEY`]). The turn that transforms is shown as a power-up in place of the plain blow: "...
//! gathers energy!", the aura, the flashes and the burst of the fighter's own great ki attack ([`Fighter::power`]). The
//! side record takes that attack's command for the move alone: it keeps the blow's factor and the card's numbers, costs no
//! KI of its own, counts as a blow for an absorber ([`powering`]), and the command is the blow again when the move ends
//! ([`KI_KEY`]). (The Kaioken's own power-up cannot serve: its close-up is drawn for Goku, and its script turns the
//! fighter into him.)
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

/// `05:AE81`: the copy of the party record at offset Y into side record A (`STY $14C3`, then 32 bytes).
pub(super) const CARD_KEY: u32 = 0x05_AE81;
/// `05:9CFE` (M8): in the routine that ends every move, the move's KI cost is in `$00` and is about to be taken from the
/// acting side record's KI.
pub(super) const KI_KEY: u32 = 0x05_9CFE;
/// `01:9EE3` (the party member's commands menu): the move's cost is in `$00`, and is about to be compared with the KI
/// (`$0B05`) of the party record at offset Y.
pub(super) const MENU_KEY: u32 = 0x01_9EE3;
/// `05:AB07`: the attack's set-up has the acting side's record and is about to load the animation of its command.
pub(super) const POWER_KEY: u32 = 0x05_AB07;
/// `05:AB40`: the set-up after the command's animation and what comes with it.
const POWER_DONE: u32 = 0x05_AB40;
/// `$14E0`: the animation of the action, a word.
const ANIMATION: u32 = 0x7E_14E0;
/// The set-up's animation number that shows "... gathers energy!" (the one of the table `1D:8E3A` for the Kaioken).
const GATHERS: u8 = 0x0E;
/// Where the turn that transforms has got to: two bytes of the mod state block, [`TURNING`] until its animation is
/// chosen, then [`POWERING`] until the move ends.
const TURNING_AT: u32 = BLOCK + state::SSJ_TURNING as u32;
const TURNING: [u8; 2] = *b"Jt";
const POWERING: [u8; 2] = *b"Jp";
/// `$14C2`: bit 0 says that the enemy side attacks.
const ACTIVE_SIDE: u32 = 0x7E_14C2;
/// `$00`: the move's KI cost, a word.
const MOVE_COST: u32 = 0x7E_0000;

/// A character the card can name.
struct Fighter {
    /// The party's units of the character before he is a Super Saiyan.
    units: &'static [u8],
    /// The unit he turns into.
    super_saiyan: u8,
    /// The unit he turns back into when his KI runs out: the one a Kaioken's end gives Goku.
    normal: u8,
    /// The command whose animation shows the power-up.
    power: u8,
}

/// The characters, in the order of the slot's unlocks: Goku (plain, with the Kaioken learned, and with the Kaioken on;
/// unit 59 is his Super Saiyan) and Vegeta (the party's unit 80; unit 75 is his Super Saiyan, with the same command
/// list).
const FIGHTERS: [Fighter; 2] = [
    // The KameHameHa and the Galick Ho
    Fighter { units: &[0x00, 0x39, 0x3A], super_saiyan: 0x3B, normal: 0x39, power: 5 },
    Fighter { units: &[80], super_saiyan: 75, normal: 80, power: 28 },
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
fn super_saiyan_bp(bp: u64, percent: u16, wide: bool) -> u64 {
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

/// [`CARD_KEY`] on a bus: `params` is the address of the feature's slot, `offset` the party record's offset (Y). A
/// fighter who has chosen the card, and whose Super Saiyan is unlocked, turns before his record is copied for the turn.
fn turn(bus: &mut impl Bus, params: u32, offset: u32) {
    if offset >= 0x20 * PARTY_SLOTS {
        return;
    }
    let card = Card::read(bus, params);
    let record = party_record(0) + offset;
    if bus.read(record + REC_COMMAND) != card.attack {
        return;
    }
    let unit = bus.read(record + REC_UNIT);
    let Some((fighter, &unlock)) =
        FIGHTERS.iter().zip(&card.unlocks).find(|(fighter, _)| fighter.units.contains(&unit))
    else {
        return;
    };
    if !unlocked(bus, unlock) {
        return;
    }
    let wide = (0..4).all(|k| bus.read(state::MARKER_AT + k) == state::MARKER[k as usize]);
    let high_at = BLOCK + state::PARTY_HIGH as u32 + 2 * (offset / 0x20);
    let low =
        u32::from(word(bus, record + REC_BP)) | u32::from(bus.read(record + REC_BP + 2)) << 16;
    let high = if wide { word(bus, high_at) } else { 0 };
    let boosted = super_saiyan_bp(state::wide(low, high), card.bp_percent, wide);
    let (low, high) = state::split(boosted);
    set_word(bus, record + REC_BP, low as u16);
    bus.write(record + REC_BP + 2, (low >> 16) as u8);
    if wide {
        set_word(bus, high_at, high);
    }
    remember_unit(bus, record, unit);
    bus.write(record + REC_UNIT, fighter.super_saiyan);
    // Full HP and KI, as the original's transformation gives: the maxima (`+0A`, `+0C`) over `+03`, `+05`.
    for k in 0..4 {
        let byte = bus.read(record + REC_MAXIMA + k);
        bus.write(record + REC_HP + k, byte);
    }
    // The turn goes on as the plain attack of the new form.
    bus.write(record + REC_COMMAND, 0);
    bus.write(record + REC_SLOT, 0);
    set_word(bus, TURNING_AT, u16::from_le_bytes(TURNING));
}

/// Whether the move under way is the power-up of the turn that transformed.
pub(super) fn powering(read: impl Fn(u32) -> u8) -> bool {
    [read(TURNING_AT), read(TURNING_AT + 1)] == POWERING && read(ACTIVE_SIDE) & 1 == 0
}

/// [`POWER_KEY`] on a bus: the party's turn that has just transformed takes the power-up's animation. Whether it did.
fn power_up(bus: &mut impl Bus) -> bool {
    if word(bus, TURNING_AT) != u16::from_le_bytes(TURNING) || bus.read(ACTIVE_SIDE) & 1 != 0 {
        return false;
    }
    let side = side_record(false);
    let unit = bus.read(side + REC_UNIT);
    let Some(fighter) = FIGHTERS.iter().find(|fighter| fighter.super_saiyan == unit) else {
        return false;
    };
    bus.write(side + REC_COMMAND, fighter.power);
    set_word(bus, ANIMATION, u16::from(GATHERS));
    set_word(bus, TURNING_AT, u16::from_le_bytes(POWERING));
    true
}

/// The power-up's move ends: the side record's command is the blow again, which costs no KI.
fn power_down(bus: &mut impl Bus) {
    if powering(|at| bus.read(at)) {
        bus.write(side_record(false) + REC_COMMAND, 0);
        set_word(bus, MOVE_COST, 0);
        set_word(bus, TURNING_AT, 0);
    }
}

/// [`POWER_KEY`]: [`power_up`], with the feature on.
pub(super) fn power_wrapper(ctx: &mut Ctx<'_>) {
    let powered =
        overlay(ctx, Family::Feature, SUPER_SAIYAN_CARD).is_some() && power_up(&mut Cpu(&mut *ctx));
    ctx.resume_at(if powered { POWER_DONE } else { POWER_KEY });
}

/// Remembers the unit the record's character had before the transformation (the marker's first write clears the bytes).
fn remember_unit(bus: &mut impl Bus, record: u32, unit: u8) {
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
    let id = bus.read(record + REC_CHARACTER);
    let marked = (0..4)
        .all(|k| bus.read(state::BEFORE_UNIT_MARKER_AT + k) == state::BEFORE_UNIT_MARK[k as usize]);
    if id >= state::CHARACTERS || !marked {
        return fighter.normal;
    }
    match bus.read(state::before_unit_at(id)).checked_sub(1) {
        Some(unit) if fighter.units.contains(&unit) => unit,
        _ => fighter.normal,
    }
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
    power_down(bus);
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
        // The turn that transforms pays the extra, and not the attack's own cost.
        set_word(bus, MOVE_COST, cost.max(extra));
    }
}

/// [`CARD_KEY`]: [`turn`], with the feature on.
pub(super) fn card_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(at) = overlay(ctx, Family::Feature, SUPER_SAIYAN_CARD) {
        let offset = u32::from(ctx.y());
        turn(&mut Cpu(&mut *ctx), at, offset);
    }
    ctx.resume_at(CARD_KEY);
}

/// [`KI_KEY`]: [`charge`], with the feature on.
pub(super) fn ki_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(at) = overlay(ctx, Family::Feature, SUPER_SAIYAN_CARD) {
        let unit = ctx.peek8(side_record(false) + REC_UNIT);
        let endless = has_rule(ctx, unit, UNIT_ENDLESS_KI);
        charge(&mut Cpu(&mut *ctx), at, endless);
    }
    ctx.resume_at(KI_KEY);
}

/// [`MENU_KEY`]: [`menu_cost`], with the feature on.
pub(super) fn menu_wrapper(ctx: &mut Ctx<'_>) {
    if let Some(at) = overlay(ctx, Family::Feature, SUPER_SAIYAN_CARD) {
        let offset = u32::from(ctx.y());
        let unit = ctx.peek8(party_record(0) + offset + REC_UNIT);
        let endless = has_rule(ctx, unit, UNIT_ENDLESS_KI);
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

    fn unchanged_by_a_turn(mut memory: Memory, slot: u32) {
        let before = memory.0.clone();
        turn(&mut memory, PARAMS, 0x20 * slot);
        assert_eq!(memory.0, before);
    }

    #[test]
    fn the_turn_that_transforms_is_shown_as_a_power_up_and_stays_a_blow() {
        for (unit, power) in [(0x00, 5), (80, 28)] {
            let mut memory = vegeta_by_flag(10);
            unlock(&mut memory, VEGETA_FLAG);
            let record = fighter(&mut memory, 0, unit, CARD);
            turn(&mut memory, PARAMS, 0);
            assert!(!powering(|at| memory.read(at)), "not before the move is set up");
            // The turn's copy to the side record, then the attack's set-up.
            let side = side_record(false);
            let bytes = memory.bytes::<0x20>(record);
            memory.put(side, &bytes);
            assert!(power_up(&mut memory));
            assert_eq!(memory.read(side + 0x12), power);
            assert_eq!(memory.value(ANIMATION, 2), u64::from(GATHERS));
            assert!(powering(|at| memory.read(at)));
            assert!(!power_up(&mut memory), "once");
            // The move's end: the blow again, and only the form's KI is paid.
            memory.put(MOVE_COST, &[40, 0]);
            charge(&mut memory, PARAMS, false);
            assert_eq!(memory.read(side + 0x12), 0);
            assert_eq!(memory.value(MOVE_COST, 2), 10);
            assert!(!powering(|at| memory.read(at)));
        }
    }

    #[test]
    fn an_enemys_move_or_another_turn_takes_no_power_up() {
        let mut memory = old_data();
        fighter(&mut memory, 0, 0x00, CARD);
        turn(&mut memory, PARAMS, 0);
        memory.put(side_record(false) + 1, &[0x3B]);
        memory.put(ACTIVE_SIDE, &[1]);
        assert!(!power_up(&mut memory), "the enemy acts");
        memory.put(ACTIVE_SIDE, &[0]);
        // The record is copied again when the fighter is hit before his move: the power-up waits for the move.
        turn(&mut memory, PARAMS, 0);
        memory.put(side_record(false) + 1, &[1]);
        assert!(!power_up(&mut memory), "another fighter's move");
        memory.put(side_record(false) + 1, &[0x3B]);
        assert!(power_up(&mut memory), "his own");
    }

    #[test]
    fn goku_turns_as_before_with_the_old_data() {
        for unit in [0x00, 0x39, 0x3A] {
            let mut memory = old_data();
            let record = fighter(&mut memory, 2, unit, CARD);
            turn(&mut memory, PARAMS, 0x40);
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
        turn(&mut memory, PARAMS, 0x20);
        assert_eq!(memory.read(record + 1), 80, "another flag does not unlock him");
        unlock(&mut memory, VEGETA_FLAG);
        turn(&mut memory, PARAMS, 0x20);
        assert_eq!(memory.read(record + 1), 75, "Super Saiyan Vegeta");
        assert_eq!(memory.value(record + 7, 3), 2_000_000);
        assert_eq!(memory.bytes::<4>(record + 3), [0x20, 0x03, 189, 0]);
        assert_eq!(memory.read(record + 0x12), 0);
    }

    #[test]
    fn a_character_named_never_does_not_turn_and_one_named_always_needs_no_flag() {
        let mut memory = new_data(0, "never".into(), "always".into());
        let goku = fighter(&mut memory, 0, 0, CARD);
        let vegeta = fighter(&mut memory, 1, 80, CARD);
        turn(&mut memory, PARAMS, 0);
        turn(&mut memory, PARAMS, 0x20);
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
        turn(&mut memory, PARAMS, 0x20);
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
            turn(&mut memory, PARAMS, 0);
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
        // `STY $14C3`, and the `JSR` after the KI cost's `JSL`.
        assert_eq!(rom[at(CARD_KEY)], 0x8C);
        assert_eq!(rom[at(KI_KEY)], 0x20);
        assert_eq!(rom[at(KI_KEY - 4)], 0x22);
    }
}
