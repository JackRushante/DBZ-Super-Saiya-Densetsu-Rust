//! The ladders of trials of the packs (`docs/mods/trials.md`): the scene command `trial <ladder> <trial> <won> <lost>`
//! (`$56`), the thin air of a ladder and the levels a won trial gives. The data is `Family::Ladder` (`ssd_mod::ladder`).
//!
//! **A trial** is a gravity's fight (`gravity`) with numbers of its own: the same bytes of the mod state block hold the
//! level, HP and EXP the enemies are made with, under the phase of a ladder, and the fight is a story battle
//! (`story_battle`), so a loss is no Game Over. The command keeps the offset at its labels, so its operands stay readable
//! behind it for the fight's later frame, which sets the flag of a won trial.
//!
//! **The fallen** are back after a trial, won or lost (`story_battle`, "The fallen"), so they are paid and trained with
//! the others.
//!
//! **The thin air** ([`thin_air`]) acts where the heart virus does, when a round is over.
//!
//! **The levels** ([`ending_wrapper`]) are given by the game's own end of a battle. Where it reads that the fight is won
//! (`05:8DE2`, before the EXP is paid), each fighter's EXP is raised to the start of the level he is to reach, and a
//! fighter who fell is stood up. The game then pays the fight's EXP, runs its level-up check on each fighter (the rows,
//! cap, moves and BP of any level-up) and says "level up" as after any battle. A fight that pays no EXP would skip the
//! payment, so it pays 1.
//!
//! Bytes of its own in the mod state block: [`AIR`] (`+0x56`) and [`GIVE`] (`+0x57`), written when a trial starts and read
//! only while the phase is a ladder's; not saved.

use super::scene_ext::{self, Bus, Cpu, Then};
use super::state::{BLOCK, PARTY_SLOTS, party_record};
use super::{gravity, levels, story_battle};
use ssd_mod::Family;
use ssd_mod::ladder::{HEADER_LEN, NO_FLAG, TRIAL_LEN};
use ssd_mod::tables::UNIT_ENDLESS_KI;
use ssd_oracle::Ctx;

/// The opcode of the scene command `trial`.
pub(super) const COMMAND: u8 = 0x56;

/// The KI the thin air of the trial under way takes each round, and the levels its win gives.
pub(super) const AIR: usize = 0x56;
const AIR_AT: u32 = BLOCK + AIR as u32;
const GIVE_AT: u32 = AIR_AT + 1;

/// A record's flags (bit 6: it stands; either of the two: it is in use), unit, HP, KI and maxima.
const IN_USE: u8 = 0xC0;
const UNIT: u32 = 0x01;
const HP: u32 = 0x03;
const KI: u32 = 0x05;
const MAXIMA: u32 = 0x0A;
/// The EXP of the battle, 24 bits.
const EXP_AWARD: u32 = 0x7E_14F3;

/// A trial of a ladder, as its item holds it, and the air of the ladder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Found {
    air: u8,
    group: u8,
    level: i8,
    hp: u16,
    exp: u16,
    levels: u8,
    flag: u16,
}

fn word(bus: &impl Bus, at: u32) -> u16 {
    u16::from_le_bytes([bus.read(at), bus.read(at + 1)])
}

fn store(bus: &mut impl Bus, at: u32, value: u16) {
    let [low, high] = value.to_le_bytes();
    bus.write(at, low);
    bus.write(at + 1, high);
}

/// Trial `number` (from 1) of ladder `id`, if the image has it.
fn find(bus: &impl Bus, id: u8, number: u8) -> Option<Found> {
    let item = ssd_mod::find(|address| bus.read(address), Family::Ladder, u16::from(id))?;
    let index = number.checked_sub(1).filter(|&index| index < bus.read(item + 1))?;
    let at = item + HEADER_LEN as u32 + u32::from(index) * TRIAL_LEN as u32;
    Some(Found {
        air: bus.read(item),
        group: bus.read(at),
        level: bus.read(at + 1) as i8,
        hp: word(bus, at + 2),
        exp: word(bus, at + 4),
        levels: bus.read(at + 6),
        flag: word(bus, at + 7),
    })
}

/// The first frame of `trial`: `at` is the script position of its operands. A trial the pack does not have goes to the
/// lost label.
pub(super) fn run(bus: &mut impl Bus, pointer: u32, at: u16) -> Then {
    let [id, number] = scene_ext::operand(bus, pointer, at).to_le_bytes();
    let Some(found) = find(bus, id, number) else {
        story_battle::jump(bus, pointer, at + 4);
        return Then::Tail;
    };
    gravity::begin_ladder(bus, found.level, found.hp, found.exp);
    bus.write(AIR_AT, found.air);
    bus.write(GIVE_AT, found.levels);
    scene_ext::set_offset(bus, at + 2);
    story_battle::begin(bus, true);
    scene_ext::start_battle(bus, found.group);
    Then::StartBattle
}

/// A later frame of `trial`: the fight is over. `at` is the script position of its labels.
pub(super) fn result(bus: &mut impl Bus, pointer: u32, at: u16) -> Then {
    let [id, number] = scene_ext::operand(bus, pointer, at - 2).to_le_bytes();
    if story_battle::won(bus)
        && let Some(found) = find(bus, id, number)
        && found.flag != NO_FLAG
    {
        scene_ext::set(bus, found.flag);
    }
    gravity::result(bus, pointer, at)
}

/// A round is over: the thin air of a ladder's trial takes its KI from every fighter who stands, never below 0. A unit
/// with endless KI loses none.
pub(super) fn thin_air(bus: &mut impl Bus) {
    if !gravity::ladder_on(|address| bus.read(address)) {
        return;
    }
    let air = u16::from(bus.read(AIR_AT));
    if air == 0 {
        return;
    }
    for slot in 0..PARTY_SLOTS {
        let record = party_record(slot);
        if bus.read(record) & IN_USE != IN_USE {
            continue;
        }
        let unit = u16::from(bus.read(record + UNIT));
        let endless = ssd_mod::find(|address| bus.read(address), Family::UnitRules, unit)
            .is_some_and(|at| bus.read(at) & UNIT_ENDLESS_KI != 0);
        if !endless {
            let left = word(bus, record + KI).saturating_sub(air);
            store(bus, record + KI, left);
        }
    }
}

/// The end of a fight reads its result, with the fallen back: a won trial gives its levels (see the module documentation).
pub(super) fn ending_wrapper(ctx: &mut Ctx<'_>) {
    let bus = Cpu(&mut *ctx);
    if !gravity::ladder_on(|address| bus.read(address)) || !story_battle::won(&bus) {
        return;
    }
    let gain = ctx.peek8(GIVE_AT);
    if gain == 0 {
        return;
    }
    // Once a fight.
    ctx.write8(GIVE_AT, 0);
    let mut trained = false;
    for slot in 0..PARTY_SLOTS {
        let record = party_record(slot);
        let flags = ctx.peek8(record);
        if flags & IN_USE == 0 || !levels::train(ctx, record, gain) {
            continue;
        }
        trained = true;
        if flags & IN_USE != IN_USE {
            ctx.write8(record, flags | IN_USE);
            for k in 0..4 {
                let byte = ctx.peek8(record + MAXIMA + k);
                ctx.write8(record + HP + k, byte);
            }
        }
    }
    if trained && (0..3).all(|k| ctx.peek8(EXP_AWARD + k) == 0) {
        ctx.write8(EXP_AWARD, 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        fn put(&mut self, at: u32, bytes: &[u8]) {
            for (k, &byte) in bytes.iter().enumerate() {
                self.write(at + k as u32, byte);
            }
        }
    }

    const ITEM: u32 = 0x21_9000;
    const RULES: u32 = 0x21_9100;
    const ENDLESS: u8 = 7;

    /// An image with ladder 2 (the air of `air`, two trials) and the rules of an endless unit.
    fn image(air: u8) -> Memory {
        let ladder = ssd_mod::ladder::Ladder {
            id: 2,
            ki_per_round: air,
            trials: vec![
                ssd_mod::ladder::Trial {
                    group: 170,
                    level: 1,
                    hp: 100,
                    exp: 200,
                    levels: 3,
                    flag: Some(225),
                },
                ssd_mod::ladder::Trial {
                    group: 171,
                    level: -2,
                    hp: 300,
                    exp: 0,
                    levels: 0,
                    flag: None,
                },
            ],
        };
        let mut memory = Memory::default();
        memory.put(ITEM, &ssd_mod::ladder::encode(&ladder));
        memory.put(RULES, &[UNIT_ENDLESS_KI, 0xFF, 0]);
        memory.put(0x20_8000, &[b'S', b'S', b'D', b'P', 1, 2, 0, 0]);
        memory.put(0x20_8008, &[Family::UnitRules as u8, 0, 1, 0, 0x00, 0x81, 0x20, 0]);
        memory.put(0x20_8010, &[Family::Ladder as u8, 0, 1, 0, 0x10, 0x81, 0x20, 0]);
        memory.put(0x20_8100, &[ENDLESS, 0, 0x00, 0x91, 0x21, 0]);
        memory.put(0x20_8110, &[2, 0, 0x00, 0x90, 0x21, 0]);
        memory
    }

    fn fighter(memory: &mut Memory, slot: u32, flags: u8, unit: u8, ki: u16) {
        let record = party_record(slot);
        memory.put(record, &[flags, unit]);
        memory.put(record + KI, &ki.to_le_bytes());
    }

    fn ki(memory: &Memory, slot: u32) -> u16 {
        word(memory, party_record(slot) + KI)
    }

    #[test]
    fn a_trial_is_found_by_its_ladder_and_its_number_from_1() {
        let memory = image(3);
        let first = find(&memory, 2, 1).unwrap();
        assert_eq!(
            (first.air, first.group, first.level, first.levels, first.flag),
            (3, 170, 1, 3, 225)
        );
        let second = find(&memory, 2, 2).unwrap();
        assert_eq!((second.group, second.level, second.hp, second.flag), (171, -2, 300, NO_FLAG));
        assert_eq!(find(&memory, 2, 0), None);
        assert_eq!(find(&memory, 2, 3), None);
        assert_eq!(find(&memory, 1, 1), None);
    }

    #[test]
    fn the_thin_air_takes_its_ki_from_those_who_stand_down_to_nothing() {
        let mut memory = image(3);
        fighter(&mut memory, 0, 0xC0, 1, 10);
        fighter(&mut memory, 1, 0xC0, 1, 2);
        fighter(&mut memory, 2, 0x80, 1, 10);
        fighter(&mut memory, 3, 0xC0, ENDLESS, 10);
        fighter(&mut memory, 8, 0xC0, 1, 1000);
        gravity::begin_ladder(&mut memory, 0, 100, 100);
        memory.write(AIR_AT, 3);
        thin_air(&mut memory);
        assert_eq!(
            [0, 1, 2, 3, 8].map(|slot| ki(&memory, slot)),
            [7, 0, 10, 10, 997],
            "never under 0; the fallen and the endless lose none"
        );
        memory.write(AIR_AT, 255);
        thin_air(&mut memory);
        assert_eq!([ki(&memory, 0), ki(&memory, 8)], [0, 742]);
    }

    #[test]
    fn outside_a_ladders_trial_the_air_takes_nothing() {
        let mut memory = image(3);
        fighter(&mut memory, 0, 0xC0, 1, 10);
        memory.write(AIR_AT, 3);
        thin_air(&mut memory);
        assert_eq!(ki(&memory, 0), 10, "no trial");
        gravity::begin_ladder(&mut memory, 0, 100, 100);
        gravity::forget(&mut memory);
        thin_air(&mut memory);
        assert_eq!(ki(&memory, 0), 10, "forgotten");
    }

    /// `trial 2, 1, won, lost` at `$06:8100`, the labels at offsets `$20` and `$30`.
    fn script(memory: &mut Memory, ladder: u8, number: u8) {
        memory.put(0x7E_00A5, &[0x00, 0x81, 0x06]);
        memory.put(0x06_8100, &[COMMAND, ladder, number, 0x20, 0x81, 0x30, 0x81]);
    }

    #[test]
    fn the_command_starts_the_trials_fight_and_a_won_one_sets_its_flag() {
        for (result_byte, offset, flag) in [(0x80_u8, 0x20_u8, true), (0x81, 0x30, false)] {
            let mut memory = image(3);
            script(&mut memory, 2, 1);
            assert_eq!(run(&mut memory, 0x06_8100, 1), Then::StartBattle);
            assert_eq!(memory.read(0x7E_0EA3), 170);
            assert_eq!((memory.read(AIR_AT), memory.read(GIVE_AT)), (3, 3));
            assert_eq!(memory.read(0x7E_01DC), 3, "at the labels");
            let trial = gravity::trial(|address| memory.read(address)).unwrap();
            assert_eq!((trial.level, trial.hp, trial.exp), (1, 100, 200));
            memory.write(0x7E_15FA, result_byte);
            result(&mut memory, 0x06_8100, 3);
            assert_eq!(memory.read(0x7E_01DC), offset);
            assert_eq!(scene_ext::is_set(&memory, 225), flag);
            assert_eq!(gravity::trial(|address| memory.read(address)), None);
        }
    }

    #[test]
    fn a_trial_the_pack_does_not_have_goes_to_the_lost_label() {
        let mut memory = image(3);
        script(&mut memory, 2, 9);
        assert_eq!(run(&mut memory, 0x06_8100, 1), Then::Tail);
        assert_eq!(memory.read(0x7E_01DC), 0x30);
        assert_eq!(gravity::trial(|address| memory.read(address)), None);
    }
}
