//! The fighters of the party who fall in a battle, and what the battle alone had given them.
//!
//! The game keeps the party's battle power at a battle's start (`$7E:4C00`, 3 bytes a character) and gives it back when
//! the battle is won or lost (`05:8DDA`) and when the party runs (`01:98DA`), to those who stand. It passes over the
//! fallen, whose records go to the roster at the end of the round (`03:EF29`) as they are. So a form of the packs, the
//! Super Saiyan of `super_saiyan_card` and the battle power absorbed moves give (`absorb_bp_percent`) would stay with a
//! fighter who fell with them, for good. Here he has his own back:
//!
//! - [`turn_back`], when a round is over, before `03:EF29`; and [`battle_decided`], where the game reads the result of a
//!   battle (a battle may end in the middle of a round), before the EXP is paid, so a level gained counts from his own
//!   battle power. A transformed fighter has the unit he had before, a Kaioken over as after any battle.
//! - Of a battle at whose end the packs stand the fallen up (a lost story battle, a ladder's trial), all of them have the
//!   battle power of the battle's start, as those who stood and those who had already left the party have: a Kaioken or a
//!   power-up object does not stay either.
//! - [`battle_end`]: a save state made before all this may hold a fighter in the roster as he fell, in his form. He is
//!   put right only when the game's own bytes confirm what he was.
//!
//! Without a pack that transforms, absorbs or has story battles nothing is written: the game's own way with its fallen (a
//! Kaioken's battle power goes to the roster) stands.

use super::scene_ext::Bus;
use super::state::{self, BLOCK, PARTY_SLOTS, party_record};
use super::super_saiyan::{Before, super_saiyan_bp, turn_back_to};
use super::{androids, forms, story_battle, super_saiyan};

/// A record's flags (bit 6: it stands; either of the two: it is in use), unit, BP and character.
const IN_USE: u8 = 0xC0;
const STANDING: u8 = 0x40;
const UNIT: u32 = 0x01;
const BP: u32 = 0x07;
const CHARACTER: u32 = 0x1C;
/// The roster's records, by character.
const ROSTER: u32 = 0x7E_2800;
const RECORD: u32 = 0x20;
/// Goku with the Kaioken on, and with it learned: a map's return turns the one into the other for the party (`03:F087`),
/// not for the roster.
const KAIOKEN_ON: u8 = 0x3A;
const KAIOKEN_LEARNED: u8 = 0x39;

/// What the transformed fighter in the record at `record` was; `None` when he is himself.
pub(super) fn before(bus: &impl Bus, record: u32) -> Option<Before> {
    let before = forms::before(bus, record).or_else(|| super_saiyan::before(bus, record))?;
    Some(Before { unit: rested(before.unit), ..before })
}

/// The roster's record of character `id`.
pub(super) fn roster_record(id: u8) -> u32 {
    ROSTER + RECORD * u32::from(id)
}

/// `unit` with a Kaioken over.
fn rested(unit: u8) -> u8 {
    if unit == KAIOKEN_ON { KAIOKEN_LEARNED } else { unit }
}

/// The fallen of the party have their own units and the battle power of the battle's start: `all`, or those who were
/// transformed or gain battle power by absorbing.
fn give_back(bus: &mut impl Bus, all: bool) {
    for slot in 0..PARTY_SLOTS {
        let record = party_record(slot);
        let flags = bus.read(record) & IN_USE;
        if flags == 0 || flags & STANDING != 0 {
            continue;
        }
        let unit = bus.read(record + UNIT);
        let own = match before(bus, record) {
            Some(before) => before.unit,
            None if all || androids::gains_bp(bus, unit) => rested(unit),
            None => continue,
        };
        turn_back_to(bus, record, own, BLOCK + state::PARTY_HIGH as u32 + 2 * slot);
    }
}

/// A round is over: before the game sends the fallen to the roster.
pub(super) fn turn_back(bus: &mut impl Bus) {
    give_back(bus, false);
}

/// The game reads the result of a battle: before anyone is stood up or paid.
pub(super) fn battle_decided(bus: &mut impl Bus) {
    let all = story_battle::stands_up(bus);
    give_back(bus, all);
}

/// The battle power that `percents` raised to `now`, whose 24 low bits are `low`; `None` when there is none.
fn unraised(now: u64, low: u64, percents: [u16; 2], wide: bool) -> Option<u64> {
    let raise = |bp| percents.iter().fold(bp, |bp, &percent| super_saiyan_bp(bp, percent, wide));
    let highest = if wide { u64::from(u16::MAX) } else { 0 };
    // `raise` never falls as the high part grows, so the first one that reaches `now` is the only one that can be it.
    let (mut from, mut to) = (0, highest);
    while from < to {
        let middle = u64::midpoint(from, to);
        if raise(middle << 24 | low) < now {
            from = middle + 1;
        } else {
            to = middle;
        }
    }
    let own = from << 24 | low;
    (raise(own) == now).then_some(own)
}

/// The end of a battle: a fighter whom a save state holds in the roster in his form, as he fell, is himself. The wide
/// part of the battle's start is lost (the roster's took its place), so it is worked out of what he has, and he is left
/// alone when that is not exactly what the form made of the battle power the game kept.
pub(super) fn battle_end(bus: &mut impl Bus) {
    let wide = (0..4).all(|k| bus.read(state::MARKER_AT + k) == state::MARKER[k as usize]);
    let value = |bus: &_, at: u32, len: u32| {
        (0..len).map(|k| u64::from(Bus::read(bus, at + k)) << (8 * k)).sum::<u64>()
    };
    for id in 0..state::CHARACTERS {
        let record = roster_record(id);
        let in_party = (0..PARTY_SLOTS)
            .map(party_record)
            .any(|at| bus.read(at) & IN_USE != 0 && bus.read(at + CHARACTER) == id);
        if in_party || bus.read(record + CHARACTER) != id {
            continue;
        }
        let Some(before) = before(bus, record) else { continue };
        let high_at = BLOCK + state::snapshot_high(id).unwrap_or(0) as u32;
        let high = if wide { value(bus, high_at, 2) } else { 0 };
        let now = value(bus, record + BP, 3) | high << 24;
        let low = value(bus, state::snapshot_at(id), 3);
        let Some(own) = unraised(now, low, before.percents, wide) else { continue };
        if wide {
            for (k, &byte) in own.to_le_bytes()[3..5].iter().enumerate() {
                bus.write(high_at + k as u32, byte);
            }
        }
        turn_back_to(bus, record, before.unit, high_at);
    }
}

#[cfg(test)]
mod tests {
    use super::super::state::{MARKER, MARKER_AT};
    use super::*;
    use ssd_mod::Family;
    use ssd_mod::feature::{SAIYAN_CHARACTERS, SUPER_SAIYAN_CARD, UNLOCK_ALWAYS};
    use ssd_mod::tables::{UNIT_ABSORBS_BP, UNIT_ABSORBS_KI};
    use std::collections::BTreeMap;

    /// A bus of sparse bytes: an unwritten address reads zero.
    #[derive(Default, Clone, PartialEq, Debug)]
    struct Memory(BTreeMap<u32, u8>);

    impl Bus for Memory {
        fn read(&self, address: u32) -> u8 {
            self.0.get(&address).copied().unwrap_or(0)
        }

        fn write(&mut self, address: u32, value: u8) {
            self.0.insert(address, value);
        }
    }

    const GAINS: u8 = 105;
    const ABSORBS: u8 = 106;
    const TRUNKS: u8 = 107;
    const SUPER_TRUNKS: u8 = 145;
    const ULTRA_TRUNKS: u8 = 133;
    const GOKU: u8 = 0x39;
    const SUPER_SAIYAN_GOKU: u8 = 0x3B;
    /// The BP of the battle's start, with a high part.
    const OWN: u64 = 0x2_654321;
    const STANDS: u8 = 0xC0;
    const FELL: u8 = 0x80;

    impl Memory {
        fn put(&mut self, address: u32, bytes: &[u8]) {
            for (k, &byte) in bytes.iter().enumerate() {
                self.write(address + k as u32, byte);
            }
        }

        fn value(&self, at: u32, len: u32) -> u64 {
            (0..len).map(|k| u64::from(self.read(at + k)) << (8 * k)).sum()
        }

        /// An image with the rules of [`GAINS`] and [`ABSORBS`], the card of Goku (200 percent) and Trunks' two forms: the
        /// Super Saiyan (200) and Ultra over it (300); the mod state block is live.
        fn image() -> Self {
            let row = |unit: u8, percent: u16, flags: u8, bases: [u8; 2]| {
                let mut row = vec![0; ssd_mod::forms::FILE_ROW_LEN];
                row[ssd_mod::forms::ROW_CHARACTER as usize] = 9;
                row[ssd_mod::forms::ROW_UNIT as usize] = unit;
                let at = ssd_mod::forms::ROW_BP_PERCENT as usize;
                row[at..at + 2].copy_from_slice(&percent.to_le_bytes());
                row[ssd_mod::forms::ROW_FLAGS as usize] = flags;
                row.extend([TRUNKS, bases[0], bases[1], ssd_mod::forms::NO_UNIT]);
                row
            };
            let over = ssd_mod::forms::OVER;
            let mut forms = vec![2];
            forms.extend(row(ULTRA_TRUNKS, 300, over, [SUPER_TRUNKS, TRUNKS]));
            forms.extend(row(SUPER_TRUNKS, 200, 0, [TRUNKS, 0xFF]));
            let [low, high] = UNLOCK_ALWAYS.to_le_bytes();
            let card = vec![SAIYAN_CHARACTERS, 75, 200, 0, 12, low, high, low, high];
            let mut items = [
                (Family::UnitRules, u16::from(GAINS), vec![UNIT_ABSORBS_KI | UNIT_ABSORBS_BP]),
                (Family::UnitRules, u16::from(ABSORBS), vec![UNIT_ABSORBS_KI]),
                (Family::Form, 0, forms),
                (Family::Feature, SUPER_SAIYAN_CARD, card),
            ];
            items.sort_by_key(|item| (item.0, item.1));
            let mut families: Vec<Family> = items.iter().map(|item| item.0).collect();
            families.dedup();
            let bus = |at: u32| [at as u8, (at >> 8) as u8, (at >> 16) as u8, 0];
            let mut memory = Self::default();
            memory.put(0x20_8000, b"SSDP");
            memory.put(0x20_8004, &[1, families.len() as u8, 0, 0]);
            let (mut array, mut data) = (0x20_8100_u32, 0x20_8400_u32);
            for (k, &family) in families.iter().enumerate() {
                let of: Vec<_> = items.iter().filter(|item| item.0 == family).collect();
                memory.put(0x20_8008 + 8 * k as u32, &[family as u8, 0, of.len() as u8, 0]);
                memory.put(0x20_800C + 8 * k as u32, &bus(array));
                for (_, id, bytes) in of {
                    memory.put(array, &id.to_le_bytes());
                    memory.put(array + 2, &bus(data));
                    memory.put(data, bytes);
                    (array, data) = (array + 6, data + bytes.len() as u32);
                }
            }
            memory.put(MARKER_AT, &MARKER);
            memory
        }

        /// Character `id` in party `slot`: his snapshot has [`OWN`], his record `unit` and `bp`.
        fn member(&mut self, slot: u32, flags: u8, id: u8, unit: u8, bp: u64) {
            self.fighter(party_record(slot), flags, id, unit, bp);
            self.put(BLOCK + state::PARTY_HIGH as u32 + 2 * slot, &bp.to_le_bytes()[3..5]);
            self.put(state::snapshot_at(id), &OWN.to_le_bytes()[..3]);
            self.put(high_of(id), &OWN.to_le_bytes()[3..5]);
        }

        fn fighter(&mut self, record: u32, flags: u8, id: u8, unit: u8, bp: u64) {
            self.put(record, &[flags, unit]);
            self.put(record + BP, &bp.to_le_bytes()[..3]);
            self.put(record + CHARACTER, &[id]);
        }

        /// The unit and the whole BP of party `slot`.
        fn slot(&self, slot: u32) -> (u8, u64) {
            let record = party_record(slot);
            let high = self.value(BLOCK + state::PARTY_HIGH as u32 + 2 * slot, 2);
            (self.read(record + UNIT), self.value(record + BP, 3) | high << 24)
        }

        /// The unit and the whole BP of character `id` in the roster.
        fn rostered(&self, id: u8) -> (u8, u64) {
            let record = ROSTER + RECORD * u32::from(id);
            let high = self.value(high_of(id), 2);
            (self.read(record + UNIT), self.value(record + BP, 3) | high << 24)
        }
    }

    fn high_of(id: u8) -> u32 {
        BLOCK + state::snapshot_high(id).unwrap() as u32
    }

    #[test]
    fn the_fallen_who_gain_bp_have_the_bp_of_the_snapshot_back_and_no_one_else() {
        let mut memory = Memory::image();
        let now = 0x3_123456;
        memory.member(0, STANDS, 1, GAINS, now);
        memory.member(1, FELL, 2, GAINS, now);
        memory.member(2, FELL, 3, ABSORBS, now);
        turn_back(&mut memory);
        assert_eq!(
            [0, 1, 2].map(|slot| memory.slot(slot)),
            [(GAINS, now), (GAINS, OWN), (ABSORBS, now)]
        );
    }

    #[test]
    fn the_fallen_in_a_form_are_themselves_and_those_who_stand_go_on() {
        let mut memory = Memory::image();
        memory.member(0, FELL, 0, SUPER_SAIYAN_GOKU, 2 * OWN);
        memory.member(1, FELL, 9, ULTRA_TRUNKS, 6 * OWN);
        super_saiyan::remember_unit(&mut memory, party_record(0), 0);
        super_saiyan::remember_unit(&mut memory, party_record(1), TRUNKS);
        let mut standing = memory.clone();
        for slot in 0..2 {
            standing.put(party_record(slot), &[STANDS]);
        }
        turn_back(&mut memory);
        assert_eq!([memory.slot(0), memory.slot(1)], [(0, OWN), (TRUNKS, OWN)]);
        let before = standing.clone();
        turn_back(&mut standing);
        assert_eq!(standing, before, "nothing is written for those who stand");
        // From the Super Saiyan alone; and one who turned with the Kaioken on has it over.
        memory.member(1, FELL, 9, SUPER_TRUNKS, 2 * OWN);
        memory.member(0, FELL, 0, SUPER_SAIYAN_GOKU, 8 * OWN);
        super_saiyan::remember_unit(&mut memory, party_record(0), KAIOKEN_ON);
        battle_decided(&mut memory);
        assert_eq!([memory.slot(0), memory.slot(1)], [(GOKU, OWN), (TRUNKS, OWN)]);
    }

    #[test]
    fn all_the_fallen_of_a_lost_story_battle_have_the_battle_power_of_its_start() {
        let mut memory = Memory::default();
        memory.put(MARKER_AT, &MARKER);
        memory.member(0, FELL, 0, KAIOKEN_ON, 4 * OWN);
        memory.member(1, STANDS, 7, 80, 2 * OWN);
        story_battle::begin(&mut memory, true);
        turn_back(&mut memory);
        assert_eq!(memory.slot(0), (KAIOKEN_ON, 4 * OWN), "the round's end leaves him to the game");
        battle_decided(&mut memory);
        assert_eq!([memory.slot(0), memory.slot(1)], [(GOKU, OWN), (80, 2 * OWN)]);
    }

    #[test]
    fn without_the_packs_data_the_fallen_stay_as_the_game_has_them() {
        let mut memory = Memory::default();
        memory.put(MARKER_AT, &MARKER);
        memory.member(0, FELL, 0, KAIOKEN_ON, 4 * OWN);
        memory.member(1, FELL, 7, 75, 2 * OWN);
        memory.fighter(ROSTER, 0x80, 0, SUPER_SAIYAN_GOKU, 2 * OWN);
        let before = memory.clone();
        turn_back(&mut memory);
        battle_decided(&mut memory);
        battle_end(&mut memory);
        assert_eq!(memory, before);
    }

    #[test]
    fn a_fighter_a_state_holds_in_the_roster_in_his_form_is_himself_when_the_snapshot_confirms_it()
    {
        for (id, form, raised, own) in [
            (0, SUPER_SAIYAN_GOKU, 2 * OWN, GOKU),
            (9, SUPER_TRUNKS, 2 * OWN, TRUNKS),
            (9, ULTRA_TRUNKS, 6 * OWN, TRUNKS),
        ] {
            let mut memory = Memory::image();
            let record = ROSTER + RECORD * u32::from(id);
            memory.fighter(record, 0x80, id, form, raised);
            // The roster's wide part is where the snapshot's was.
            memory.put(state::snapshot_at(id), &OWN.to_le_bytes()[..3]);
            memory.put(high_of(id), &raised.to_le_bytes()[3..5]);
            // Another battle power than the form's, a snapshot of something else: he stays.
            for (at, by) in [(record + BP, 1), (state::snapshot_at(id), 1)] {
                let mut other = memory.clone();
                let byte = other.read(at).wrapping_add(by);
                other.write(at, byte);
                let before = other.clone();
                battle_end(&mut other);
                assert_eq!(other, before);
            }
            // One who is in the party has an old record in the roster.
            let mut there = memory.clone();
            there.member(3, STANDS, id, own, OWN);
            let before = there.clone();
            battle_end(&mut there);
            assert_eq!(there, before);
            battle_end(&mut memory);
            assert_eq!(memory.rostered(id), (own, OWN));
        }
    }
}
