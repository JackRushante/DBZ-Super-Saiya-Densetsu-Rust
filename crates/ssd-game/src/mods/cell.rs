//! The rules of a pack's attacks (`[[attack]]` `drain_hp`, `drain_ki`, `stun`; `Family::AttackRules`) and the units that
//! regenerate (`[[unit]]` `regenerates`), `docs/mods/tables.md`. Every hook declines for a move or a unit without a rule,
//! so a run without such a one is the original's. A counter-attack (`active_side` bit 1) strikes with the plain attack and
//! has no rule, and a side the story protects (`$1700`) is neither drained nor stunned. Addresses are from the listing of
//! `xtask disasm`; the hit step is `05:A435` (`docs/re/data/battle.md`).
//!
//! **`stun`** is the mark of the original's paralysis (`docs/re/data/battle.md`, "A paralysed fighter"): `+19` of the
//! defender's side record becomes `$81` at [`STUN_KEY`], where the dodge is settled. The game does the rest, for both
//! sides: the fighter's next turn shows battle message 85, "{name:1} can't move!", and the round's end clears the mark.
//! A move that is not dodged stuns, whatever its damage. A battle's start clears the mark, so nothing is saved.
//!
//! **The drain** acts right after the HP subtraction, from the hook of `scaling` at `05:A46E` ([`damaged`]), so a miss, a
//! graze and a blow of no damage drain nothing, and a ki move that the defender absorbs (`androids`) never gets there. When
//! the user gains HP and the target stands, the damage word becomes the HP gained and [`MESSAGE_KEY`] returns battle
//! message 84, "{name:1} drained {num:1} HP from {name:2}!", which names the actor first; `androids`' hook at the message's
//! start writes its number ([`names`]).
//!
//! **Regeneration** runs when a round is over ([`round_end`], from `story_battle`'s hook at `05:855D`), in every battle,
//! with no message.

use super::androids::number_tiles;
use super::scene_ext::{Bus, Cpu};
use super::state::{ENEMY_SLOTS, PARTY_SLOTS, enemy_record, party_record, side_record};
use super::story_battle;
use crate::data as d;
use ssd_mod::Family;
use ssd_mod::tables::{
    ATTACK_DRAIN_HP_AT, ATTACK_DRAIN_KI_AT, ATTACK_STUN, UNIT_ENDLESS_KI, UNIT_REGENERATES,
    UNIT_REGENERATES_AT,
};
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind, RoutineFn};

/// `05:A446`: the hit step after the dodge is settled, before it looks at the damage.
pub(super) const STUN_KEY: u32 = 0x05_A446;
/// `05:A480`: the hit step's message for a defender who still stands.
pub(super) const MESSAGE_KEY: u32 = 0x05_A480;

/// `05:A483`: an `RTS` of the hit step, which returns the message in `Y`.
const HIT_DONE: u32 = 0x05_A483;
/// The battle message "{name:1} drained {num:1} HP from {name:2}!".
const DRAINED: u16 = 84;
/// `+19` of a fighter who loses one action (the original's object 7).
const PARALYSED: u8 = 0x81;
/// One byte of the mod state block: the damage's step found a drain to announce. Written for every hit of a move that
/// drains and read by the same hit step, so it is never saved.
pub(super) const ANNOUNCE_AT: u32 = super::state::BLOCK + ANNOUNCE as u32;
pub(super) const ANNOUNCE: usize = 0xF1;

/// A record's flags (bit 6: it stands), unit, HP, KI, their maxima, command and paralysis.
const UNIT: u32 = 0x01;
const HP: u32 = 0x03;
const KI: u32 = 0x05;
const MAX_HP: u32 = 0x0A;
const MAX_KI: u32 = 0x0C;
const COMMAND: u32 = 0x12;
const PARALYSIS: u32 = 0x19;
const STANDING: u8 = 0x40;

/// The bits of `active_side`: the enemy acts; the counter-attack.
const ENEMY_ACTS: u8 = 0x01;
const COUNTER: u8 = 0x02;
/// `$14CC`: 0 for a dodged attack.
const HIT_FLAG: u32 = 0x7E_14CC;
/// `$1700`: the sides the story protects from damage (1 side A, 2 side B, 3 both; `05:BDDF`).
const PROTECTION: u32 = 0x7E_1700;
const MESSAGE: u32 = 0x7E_14E4;
const NUMBER: u32 = 0x7E_1610;

/// The rules of an attack: the bytes of its [`Family::AttackRules`] item.
#[derive(Debug, Clone, Copy)]
struct Rules {
    flags: u8,
    drain_hp: u8,
    drain_ki: u8,
}

fn item(bus: &impl Bus, family: Family, id: u8) -> Option<u32> {
    ssd_mod::find(|address| bus.read(address), family, u16::from(id))
}

fn word(bus: &impl Bus, at: u32) -> u16 {
    u16::from_le_bytes([bus.read(at), bus.read(at + 1)])
}

fn store(bus: &mut impl Bus, at: u32, value: u16) {
    let [low, high] = value.to_le_bytes();
    bus.write(at, low);
    bus.write(at + 1, high);
}

/// The side records of the hit under way, the user's and the target's, and the rules of the user's move; `None` for a
/// move without a rule and for a counter-attack.
fn under_way(bus: &impl Bus) -> Option<(u32, u32, Rules)> {
    let active = bus.read(d::ACTIVE_SIDE);
    if active & COUNTER != 0 {
        return None;
    }
    let enemy = active & ENEMY_ACTS != 0;
    let (user, target) = (side_record(enemy), side_record(!enemy));
    let at = item(bus, Family::AttackRules, bus.read(user + COMMAND))?;
    let rules = Rules {
        flags: bus.read(at),
        drain_hp: bus.read(at + ATTACK_DRAIN_HP_AT),
        drain_ki: bus.read(at + ATTACK_DRAIN_KI_AT),
    };
    Some((user, target, rules))
}

/// Whether the story protects the target, so that no hit changes it: the test of `05:BDDF` on `$1700`.
fn protected(bus: &impl Bus) -> bool {
    let sides = bus.read(PROTECTION) & 0x03;
    let hit = if bus.read(d::ACTIVE_SIDE) & ENEMY_ACTS == 0 { 0x02 } else { 0x01 };
    sides == 0x03 || sides == hit
}

/// A hit step with the dodge settled: the stun.
fn hit(bus: &mut impl Bus) {
    let Some((_, target, rules)) = under_way(bus) else { return };
    if rules.flags & ATTACK_STUN == 0 || bus.read(HIT_FLAG) == 0 || protected(bus) {
        return;
    }
    let mark = bus.read(target + PARALYSIS).max(PARALYSED);
    bus.write(target + PARALYSIS, mark);
}

/// The damage is off the target's HP: the drain.
pub(super) fn damaged(bus: &mut impl Bus) {
    let Some((user, target, rules)) = under_way(bus) else { return };
    if rules.drain_hp == 0 && rules.drain_ki == 0 {
        return;
    }
    bus.write(ANNOUNCE_AT, 0);
    if protected(bus) {
        return;
    }
    let damage =
        u32::from(word(bus, d::BATTLE_DAMAGE)) | u32::from(bus.read(d::BATTLE_DAMAGE + 2)) << 16;
    // The subtraction wraps: the HP before it is the HP left and the damage's low word.
    let left = word(bus, target + HP);
    let before = left.wrapping_add(damage as u16);
    let dealt = damage.min(u32::from(before));
    let hp = word(bus, user + HP);
    let room = u32::from(word(bus, user + MAX_HP).saturating_sub(hp));
    let gained = (dealt * u32::from(rules.drain_hp) / 100).min(room) as u16;
    store(bus, user + HP, hp + gained);

    let ki = word(bus, target + KI);
    let taken = ki.min(u16::from(rules.drain_ki));
    let endless = item(bus, Family::UnitRules, bus.read(target + UNIT))
        .is_some_and(|at| bus.read(at) & UNIT_ENDLESS_KI != 0);
    if !endless {
        store(bus, target + KI, ki - taken);
    }
    let own = word(bus, user + KI);
    let room = word(bus, user + MAX_KI).saturating_sub(own);
    store(bus, user + KI, own + taken.min(room));

    // Only a target that still stands gets the drain's message: a knock-out keeps its own.
    if gained != 0 && damage < u32::from(before) {
        store(bus, d::BATTLE_DAMAGE, gained);
        bus.write(d::BATTLE_DAMAGE + 2, 0);
        bus.write(ANNOUNCE_AT, 1);
    }
}

/// Whether the message of the hit under way is the drain's.
fn drained(bus: &mut impl Bus) -> bool {
    let drains = under_way(bus).is_some_and(|(_, _, rules)| rules.drain_hp != 0);
    let announced = drains && bus.read(ANNOUNCE_AT) == 1;
    if announced {
        bus.write(ANNOUNCE_AT, 0);
    }
    announced
}

/// The number of the drain's message, which no caller writes.
pub(super) fn names(bus: &mut impl Bus) {
    if word(bus, MESSAGE) != DRAINED
        || under_way(bus).is_none_or(|(_, _, rules)| rules.drain_hp == 0)
    {
        return;
    }
    for (k, tile) in (0..).zip(number_tiles(u32::from(word(bus, d::BATTLE_DAMAGE)))) {
        bus.write(NUMBER + k, tile);
    }
}

/// Gives each fighter who stands and regenerates its share of its maximum HP.
fn regenerate(bus: &mut impl Bus) {
    let records = (0..PARTY_SLOTS).map(party_record).chain((0..ENEMY_SLOTS).map(enemy_record));
    for record in records {
        let (hp, maximum) = (word(bus, record + HP), word(bus, record + MAX_HP));
        if bus.read(record) & STANDING == 0 || hp == 0 || hp >= maximum {
            continue;
        }
        let Some(at) = item(bus, Family::UnitRules, bus.read(record + UNIT)) else { continue };
        if bus.read(at) & UNIT_REGENERATES == 0 {
            continue;
        }
        let share = u32::from(maximum) * u32::from(bus.read(at + UNIT_REGENERATES_AT)) / 100;
        store(bus, record + HP, (u32::from(hp) + share).min(u32::from(maximum)) as u16);
    }
}

/// A round is over: those who regenerate do, then the story battle's own end of a round. Whether the fight ends here.
pub(super) fn round_end(bus: &mut impl Bus) -> bool {
    super::moves::drop_fallen(bus);
    regenerate(bus);
    super::androids::restore_fallen(bus);
    story_battle::round_over(bus)
}

/// [`STUN_KEY`].
fn stun_wrapper(ctx: &mut Ctx<'_>) {
    hit(&mut Cpu(&mut *ctx));
    ctx.resume_at(STUN_KEY);
}

/// [`MESSAGE_KEY`]: the drain's message in place of the damage's.
fn message_wrapper(ctx: &mut Ctx<'_>) {
    if drained(&mut Cpu(&mut *ctx)) {
        ctx.set_y(DRAINED);
        ctx.resume_at(HIT_DONE);
    } else {
        ctx.resume_at(MESSAGE_KEY);
    }
}

/// The hook entries of the attack rules, both `Patch`.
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
        patch("mod_attack_stun", STUN_KEY, stun_wrapper),
        patch("mod_attack_drain_message", MESSAGE_KEY, message_wrapper),
    ]
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Default, Clone, PartialEq)]
    pub(in crate::mods) struct Memory(BTreeMap<u32, u8>);

    impl Bus for Memory {
        fn read(&self, address: u32) -> u8 {
            self.0.get(&address).copied().unwrap_or(0)
        }

        fn write(&mut self, address: u32, value: u8) {
            self.0.insert(address, value);
        }
    }

    const SIDE_A: u32 = 0x7E_1400;
    const SIDE_B: u32 = 0x7E_1440;
    const PARTY: u32 = 0x7E_0B00;
    const ENEMIES: u32 = 0x7E_0E00;
    const ACTIVE_SIDE: u32 = 0x7E_14C2;
    const HIT_FLAG: u32 = 0x7E_14CC;
    const DAMAGE: u32 = 0x7E_14CF;
    const MESSAGE: u32 = 0x7E_14E4;
    const NUMBER: u32 = 0x7E_1610;
    const PROTECTION: u32 = 0x7E_1700;
    const MOVE: u8 = 69;
    const PLAIN_MOVE: u8 = 70;
    const UNIT: u8 = 105;
    const ENDLESS: u8 = 106;

    impl Memory {
        pub(in crate::mods) fn put(&mut self, address: u32, bytes: &[u8]) {
            for (k, &byte) in bytes.iter().enumerate() {
                self.write(address + k as u32, byte);
            }
        }

        pub(in crate::mods) fn word(&self, address: u32) -> u16 {
            u16::from_le_bytes([self.read(address), self.read(address + 1)])
        }

        /// A record in use and standing: its unit, HP, maximum HP, KI and maximum KI.
        pub(in crate::mods) fn fighter(&mut self, at: u32, unit: u8, hp: [u16; 2], ki: [u16; 2]) {
            self.put(at, &[0xC0, unit]);
            self.put(at + 3, &hp[0].to_le_bytes());
            self.put(at + 5, &ki[0].to_le_bytes());
            self.put(at + 0x0A, &hp[1].to_le_bytes());
            self.put(at + 0x0C, &ki[1].to_le_bytes());
        }

        /// A directory of the packs' items, as the image has it: one item a family.
        pub(in crate::mods) fn directory(&mut self, items: &[(Family, u16, &[u8])]) {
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

    /// The enemy (side B) strikes the party's fighter with [`MOVE`] of the rules `[flags, drain_hp, drain_ki]`.
    fn battle(flags: u8, drain_hp: u8, drain_ki: u8) -> Memory {
        let mut memory = Memory::default();
        memory.directory(&[
            (Family::AttackRules, u16::from(MOVE), &[flags, drain_hp, drain_ki, 0, 0]),
            (Family::UnitRules, u16::from(UNIT), &[UNIT_REGENERATES, 0xFF, 0, 8]),
            (Family::UnitRules, u16::from(ENDLESS), &[UNIT_ENDLESS_KI, 0xFF, 0]),
        ]);
        memory.fighter(SIDE_A, 1, [500, 800], [50, 60]);
        memory.fighter(SIDE_B, UNIT, [400, 1000], [10, 100]);
        memory.put(SIDE_B + 0x12, &[MOVE]);
        memory.put(ACTIVE_SIDE, &[1]);
        memory.put(HIT_FLAG, &[1]);
        memory
    }

    /// The hit takes `damage` off the party fighter's HP, as `05:BDDC` does, and the drain follows.
    fn strike(memory: &mut Memory, damage: u16) {
        let hp = memory.word(SIDE_A + 3).wrapping_sub(damage);
        memory.put(SIDE_A + 3, &hp.to_le_bytes());
        memory.put(DAMAGE, &[damage as u8, (damage >> 8) as u8, 0]);
        damaged(memory);
    }

    #[test]
    fn a_drain_gives_the_user_a_share_of_the_damage_up_to_its_maximum() {
        let mut memory = battle(0, 50, 0);
        strike(&mut memory, 301);
        assert_eq!(memory.word(SIDE_B + 3), 550, "400 and half of 301");
        assert_eq!(memory.word(DAMAGE), 150, "the number of the message is the HP gained");
        assert!(drained(&mut memory), "the message of the drain");
        assert!(!drained(&mut memory), "once");
        memory.put(MESSAGE, &84_u16.to_le_bytes());
        names(&mut memory);
        assert_eq!([0, 1, 2, 3].map(|k| memory.read(NUMBER + k)), [0x81, 0x85, 0x80, 0xFF]);

        let mut memory = battle(0, 100, 0);
        memory.put(SIDE_B + 3, &990_u16.to_le_bytes());
        strike(&mut memory, 300);
        assert_eq!(memory.word(SIDE_B + 3), 1000, "never above the maximum");

        let mut memory = battle(0, 100, 0);
        memory.put(SIDE_B + 3, &1000_u16.to_le_bytes());
        strike(&mut memory, 300);
        assert_eq!(memory.word(DAMAGE), 300, "at full HP the damage stays");
        assert!(!drained(&mut memory), "and so does its message");

        let mut memory = battle(0, 100, 0);
        strike(&mut memory, 900);
        assert_eq!(memory.word(SIDE_B + 3), 900, "only the 500 the target had");
        assert!(!drained(&mut memory), "a knock-out keeps its own message");
        assert_eq!(memory.word(DAMAGE), 900);

        let mut memory = battle(0, 100, 0);
        memory.put(PROTECTION, &[1]);
        memory.put(ACTIVE_SIDE, &[1]);
        let before = memory.word(SIDE_B + 3);
        memory.put(DAMAGE, &[100, 0, 0]);
        damaged(&mut memory);
        assert_eq!(memory.word(SIDE_B + 3), before, "a side the story protects");
        assert!(!drained(&mut memory));
    }

    #[test]
    fn a_drain_takes_no_more_ki_than_the_target_has() {
        let mut memory = battle(0, 0, 30);
        strike(&mut memory, 10);
        assert_eq!((memory.word(SIDE_A + 5), memory.word(SIDE_B + 5)), (20, 40));
        assert!(!drained(&mut memory), "no HP gained: the damage's own message");
        strike(&mut memory, 10);
        assert_eq!((memory.word(SIDE_A + 5), memory.word(SIDE_B + 5)), (0, 60));
        strike(&mut memory, 10);
        assert_eq!((memory.word(SIDE_A + 5), memory.word(SIDE_B + 5)), (0, 60), "no KI left");

        let mut memory = battle(0, 0, 30);
        memory.put(SIDE_B + 5, &90_u16.to_le_bytes());
        strike(&mut memory, 10);
        assert_eq!((memory.word(SIDE_A + 5), memory.word(SIDE_B + 5)), (20, 100), "its maximum");

        let mut memory = battle(0, 0, 30);
        memory.put(SIDE_A + 1, &[ENDLESS]);
        strike(&mut memory, 10);
        assert_eq!((memory.word(SIDE_A + 5), memory.word(SIDE_B + 5)), (50, 40), "endless KI");
    }

    #[test]
    fn a_missed_blow_drains_nothing() {
        // The hit step returns before the subtraction: only the stun's hook runs, and it stuns no one who dodged.
        let mut memory = battle(ATTACK_STUN, 50, 30);
        memory.put(HIT_FLAG, &[0]);
        let before = memory.clone();
        hit(&mut memory);
        assert!(memory == before);

        // A move without a rule, and a counter-attack, change nothing at all.
        for (command, active) in [(PLAIN_MOVE, 1), (MOVE, 0b11)] {
            let mut memory = battle(ATTACK_STUN, 50, 30);
            memory.put(SIDE_B + 0x12, &[command]);
            memory.put(ACTIVE_SIDE, &[active]);
            memory.put(DAMAGE, &[100, 0, 0]);
            let before = memory.clone();
            hit(&mut memory);
            damaged(&mut memory);
            assert!(!drained(&mut memory));
            names(&mut memory);
            assert!(memory == before, "command {command}, active side {active}");
        }
    }

    #[test]
    fn a_stunned_fighter_loses_one_action_and_then_acts_again() {
        let mut memory = battle(ATTACK_STUN, 0, 0);
        hit(&mut memory);
        assert_eq!(memory.read(SIDE_A + 0x19), 0x81, "the original's mark of one lost action");
        assert_eq!(memory.read(SIDE_B + 0x19), 0, "not the user");
        // The turn's count leaves $80, which the round's end clears; a new stun is one action again.
        memory.put(SIDE_A + 0x19, &[0x80]);
        hit(&mut memory);
        assert_eq!(memory.read(SIDE_A + 0x19), 0x81);
        memory.put(SIDE_A + 0x19, &[0x83]);
        hit(&mut memory);
        assert_eq!(memory.read(SIDE_A + 0x19), 0x83, "a longer paralysis is not cut short");
        // The party's move stuns the enemy.
        let mut memory = battle(ATTACK_STUN, 0, 0);
        memory.put(ACTIVE_SIDE, &[0]);
        memory.put(SIDE_A + 0x12, &[MOVE]);
        hit(&mut memory);
        assert_eq!((memory.read(SIDE_A + 0x19), memory.read(SIDE_B + 0x19)), (0, 0x81));
    }

    #[test]
    fn a_stun_on_the_last_member_standing_does_not_end_the_battle() {
        let mut memory = battle(ATTACK_STUN, 0, 0);
        memory.fighter(PARTY, 1, [500, 800], [50, 60]);
        let before = memory.clone();
        hit(&mut memory);
        let changed: Vec<u32> = memory
            .0
            .iter()
            .filter(|(at, byte)| before.read(**at) != **byte)
            .map(|(&at, _)| at)
            .collect();
        assert_eq!(changed, [SIDE_A + 0x19], "still standing, no result, no phase");
    }

    #[test]
    fn regeneration_never_revives_and_never_passes_the_maximum() {
        let mut memory = battle(0, 0, 0);
        memory.fighter(ENEMIES, UNIT, [100, 1000], [0, 0]);
        memory.fighter(ENEMIES + 0x20, UNIT, [990, 1000], [0, 0]);
        memory.fighter(ENEMIES + 0x40, UNIT, [0, 1000], [0, 0]);
        memory.put(ENEMIES + 0x40, &[0x80]);
        memory.fighter(ENEMIES + 0x60, ENDLESS, [100, 1000], [0, 0]);
        memory.fighter(ENEMIES + 0x80, UNIT, [65_000, 65_535], [0, 0]);
        memory.fighter(PARTY, UNIT, [100, 200], [0, 0]);
        assert!(!round_end(&mut memory));
        let hp: Vec<u16> = (0..5).map(|slot| memory.word(ENEMIES + 0x20 * slot + 3)).collect();
        assert_eq!(hp, [180, 1000, 0, 100, 65_535]);
        assert_eq!(memory.word(PARTY + 3), 116, "a unit of the party's too");
    }

    /// `battle.until` is tested when an attack is over (`story_battle::attack_over`, `05:9FA8`), never at a round's end:
    /// the round's end regenerates and goes on, whatever the HP, so a unit can never regain HP from a share an attack
    /// brought it to (the battle ended there). `cell_battles_real_rom` plays the order in the game.
    #[test]
    fn the_share_of_until_is_tested_when_an_attack_is_over_and_not_at_a_rounds_end() {
        let mut memory = battle(0, 0, 0);
        memory.fighter(PARTY, 1, [500, 800], [0, 0]);
        memory.fighter(ENEMIES, UNIT, [570, 1000], [0, 0]);
        story_battle::objective(&mut memory, 0x41, 50);
        story_battle::begin(&mut memory, false);
        // A round's end at the share: it regenerates and the fight goes on, no result written.
        memory.put(ENEMIES + 3, &450_u16.to_le_bytes());
        assert!(!round_end(&mut memory));
        assert_eq!(memory.word(ENEMIES + 3), 530);
        assert_eq!(memory.read(0x7E_15FA), 0, "no result at a round's end");
        assert!(!story_battle::attack_over(&mut memory), "530 of 1000: above the share");
        // The attack that brings it to the share ends the fight as won, before any round's end.
        memory.put(ENEMIES + 3, &500_u16.to_le_bytes());
        assert!(story_battle::attack_over(&mut memory), "500 of 1000");
        assert_eq!(memory.read(0x7E_15FA), 0x80, "won");
    }

    #[test]
    fn the_hooks_are_at_their_addresses_and_none_is_a_cheat_key() {
        let keys: Vec<u32> = hook_entries().iter().map(|entry| entry.key).collect();
        assert_eq!(keys, [0x05_A446, 0x05_A480]);
        let cheats = crate::cheats::entry_points();
        assert!(keys.iter().all(|key| !cheats.contains(key)));
    }
}
