//! The story battles of a pack's scene: the battles whose loss goes on in the story, and the objectives.
//!
//! `battle.lose` (`$42`, a group, a byte, the won label, the lost label) is the original's `battle` (`$11`, whose two
//! operands it takes) and `battle.with.lose` (`$43`) is `battle.with`, each with a second label. `battle.hold` (`$40`)
//! and `battle.until` (`$41`) give the next battle an objective; the assembler takes them only right before a battle
//! they can end. The battle in progress is kept in upper work RAM ([`STATE`]), valid only with the marker `SSDl`:
//! its kind, the two objectives, the rounds gone by and whether it is lost. Without the marker every hook here
//! declines.
//!
//! **How the game ends a battle** (bank `$05`, the state machine at `05:834E`, indexed by `battle_phase`, `$AB`). The
//! result is in `$15FA`: `$80` the enemies are down, `$81` the party is. Phase `$13` ends the battle. Its first state
//! reads the result at `05:8DE2` (`05:90A5`): won, the EXP is announced and paid to the records with bit 6 set; lost,
//! the battle's end (`05:97C9`) chooses Game Over (`05:980F`).
//!
//! - [`decide`] (`05:8DE2`): a story battle that is not won is marked lost, everyone is stood up with full HP and KI,
//!   so that the whole party is paid, and the result becomes `$80`: no Game Over, and the field resumes the scene as
//!   after a win. With EXP to pay the phase goes on at its second state (the "XP gain" message, then the payment),
//!   without the announcement of a win; with none it goes straight to `05:9010`, the end.
//! - [`round_over`] (`05:855D`): no one is left to act, so the round is over. `hold` counts these, and after its
//!   rounds ends the fight with the result of a party that fell. Otherwise the heart virus (`battle.drain`, `$46`,
//!   [`heart_virus`]) takes its share of the named member's KI, so he begins the next round with less.
//! - [`attack_over`] (`05:9FA8`): an attack is over and the records are copied back. When the enemies' HP, all
//!   together (or the one enemy `battle.until <percent>, <slot>`, `$47`, names), is at `until`'s share of their maxima
//!   or below, with some left and a fighter standing, the fight ends
//!   with the result of a win.
//! - [`battle_end`] (the end of a battle, `scene_ext`'s hook at `05:97EA`): after a lost story battle the party is
//!   stood up with full HP and KI again (a level gained in the payment raises the maxima), the fighters of a
//!   `battle.with.lose` before they go back and the whole party after.
//!
//! **The fallen.** The game takes a fighter who falls out of the party at the next round (`03:EF29`: the record goes to
//! the roster with no HP and the others move up), for good. A story battle keeps the party before its fight
//! (`scene_ext`'s kept party, which `battle.with.lose` has already) and the characters who go into it. When the fight is
//! lost, and always for a ladder's trial, [`settle`] puts the ones taken out back among the fighters, so they are paid and
//! rested with the others, and the kept party gives everyone his place back. After any other won fight the game's own
//! way stands: a party that was kept for this alone is forgotten.
//!
//! The command's later frame takes the won label or the lost one and forgets the battle. A reset in the battle never
//! reaches it, so the boot forgets it, as does the first frame of the next battle of a pack's scene.

use super::heart_virus;
use super::scene_ext::{self, Bus, Cpu, Then};
use super::state;
use ssd_oracle::Ctx;

/// `05:855D`: the jump that ends a round.
pub(super) const ROUND_KEY: u32 = 0x05_855D;
/// An `RTL` of the battle's phases, for a handler that ends here.
const ROUND_RETURN: u32 = 0x05_844D;
/// `05:9FA8`: the checks at the end of an attack.
pub(super) const ATTACK_KEY: u32 = 0x05_9FA8;
/// The `RTL` of those checks.
const ATTACK_RETURN: u32 = 0x05_9FE1;
/// `05:8DE2`: where the end of a battle reads whether it is won.
pub(super) const DECIDE_KEY: u32 = 0x05_8DE2;
/// An `RTL` of the ending's states, and the end of the ending.
const ENDING_RETURN: u32 = 0x05_8E73;
const ENDING_OVER: u32 = 0x05_9010;

/// The battle in progress: the marker, then the bytes at [`KIND`] to [`LOST`].
const STATE: u32 = 0x7F_F980;
const MARKER: [u8; 4] = *b"SSDl";
const KIND: u32 = STATE + 4;
const HOLD: u32 = STATE + 5;
const UNTIL: u32 = STATE + 6;
const ROUNDS: u32 = STATE + 7;
const LOST: u32 = STATE + 8;
/// The heart virus: the character plus one (0 for none) and the percent; and the enemy `until` counts, as a slot plus
/// one (0 for all).
const DRAIN_WHO: u32 = STATE + 9;
const DRAIN_PERCENT: u32 = STATE + 10;
const UNTIL_ENEMY: u32 = STATE + 11;
/// The characters who went into the fight, a bit each, and whether the party was kept for the fallen alone.
const FIGHTERS: u32 = STATE + 12;
const OWN_KEEP: u32 = STATE + 14;
const LEN: u32 = 15;

/// The kinds: objectives that wait for their battle, a battle whose loss is a Game Over, and a story battle.
const PENDING: u8 = 0;
const ORDINARY: u8 = 1;
const STORY: u8 = 2;

/// `battle_phase`, its state, its value in a change of form and at the end of a battle.
const PHASE: u32 = 0x7E_00AB;
const PHASE_STATE: u32 = 0x7E_00AC;
const FORM_CHANGE: u8 = 0x16;
const ENDING: u8 = 0x13;
/// The result of the battle, and its two values.
const RESULT: u32 = 0x7E_15FA;
const WON: u8 = 0x80;
const PARTY_LOST: u8 = 0x81;
/// What the original sets before a win's result (the message window's byte).
const WINDOW: u32 = 0x7E_00B6;
const WINDOW_AT_A_WIN: u8 = 3;
/// Bit 1: the game goes back to the map whatever the result.
const NO_GAME_OVER: u32 = 0x7E_01E7;
/// The EXP of the battle, 24 bits.
const EXP_AWARD: u32 = 0x7E_14F3;
/// The party records and the enemy slots, 32 bytes each.
const PARTY: u32 = 0x7E_0B00;
const PARTY_SLOTS: u32 = 9;
const ENEMIES: u32 = 0x7E_0E00;
const ENEMY_SLOTS: u32 = 5;
const RECORD: u32 = 0x20;
/// A record's flags: in use (bits 7 and 6), and bit 6 for one who stands.
const IN_USE: u8 = 0xC0;
const STANDING: u8 = 0x40;
/// A record's HP, and its maximum HP; the KI follows each.
const HP: u32 = 0x03;
const MAXIMA: u32 = 0x0A;
/// A record's character.
const CHARACTER: u32 = 0x1C;

/// What the end of a battle does at `05:8DE2`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Decision {
    /// What the original does.
    Original,
    /// A lost story battle, which goes on without a Game Over; `exp` when there is EXP to pay.
    Lost { exp: bool },
}

/// The kind of the battle in progress, `None` without one.
fn kind(bus: &impl Bus) -> Option<u8> {
    let marked = MARKER.iter().enumerate().all(|(k, &byte)| bus.read(STATE + k as u32) == byte);
    marked.then(|| bus.read(KIND))
}

/// Whether the battle in progress is a story battle.
pub(super) fn is_story(bus: &impl Bus) -> bool {
    kind(bus) == Some(STORY)
}

/// The objectives of the next battle are being given: a state left by a battle before is forgotten.
pub(super) fn pending(bus: &mut impl Bus) {
    if kind(bus) != Some(PENDING) {
        open(bus);
    }
}

/// The objectives given become the story battle in progress (what the battle's start does), for the tests of the
/// modules that read it.
#[cfg(test)]
pub(super) fn begin_story(bus: &mut impl Bus) {
    bus.write(KIND, STORY);
}

/// Ends the story battle in progress now, as won or as lost, as the objectives do (a scene inside the battle).
pub(super) fn end_now(bus: &mut impl Bus, won: bool) {
    if won {
        bus.write(WINDOW, WINDOW_AT_A_WIN);
        end_fight(bus, WON);
    } else {
        bus.write(LOST, 1);
        end_fight(bus, PARTY_LOST);
    }
}

/// Writes the marker over a state with nothing in it; the interludes of a battle before are forgotten.
fn open(bus: &mut impl Bus) {
    super::interludes::forget(bus);
    for at in STATE..STATE + LEN {
        bus.write(at, 0);
    }
    for (k, &byte) in MARKER.iter().enumerate() {
        bus.write(STATE + k as u32, byte);
    }
}

/// Forgets the battle in progress, when there is one.
pub(super) fn forget(bus: &mut impl Bus) {
    super::interludes::forget(bus);
    if kind(bus).is_some() {
        for k in 0..MARKER.len() as u32 {
            bus.write(STATE + k, 0);
        }
    }
}

/// Gives the next battle an objective: `battle.hold` (`$40`), else `battle.until`.
pub(super) fn objective(bus: &mut impl Bus, code: u8, value: u8) {
    if kind(bus) != Some(PENDING) {
        open(bus);
    }
    bus.write(if code == 0x40 { HOLD } else { UNTIL }, value);
    if code != 0x40 {
        bus.write(UNTIL_ENEMY, 0);
    }
}

/// `battle.until <percent>, <slot>` (`$47`): the objective of `until`, counting the enemy in `slot` alone.
pub(super) fn objective_enemy(bus: &mut impl Bus, percent: u8, slot: u8) {
    objective(bus, 0x41, percent);
    bus.write(UNTIL_ENEMY, slot.saturating_add(1));
}

/// `battle.drain <character>, <percent>` (`$46`): the heart virus for the next battle.
pub(super) fn drain(bus: &mut impl Bus, character: u8, percent: u8) {
    if kind(bus) != Some(PENDING) {
        open(bus);
    }
    bus.write(DRAIN_WHO, character.saturating_add(1));
    bus.write(DRAIN_PERCENT, percent);
}

/// The first frame of a battle of a pack's scene: a `story` battle, or one whose loss is a Game Over, which is kept
/// only for the objectives that wait for it. What a battle left open is forgotten.
pub(super) fn begin(bus: &mut impl Bus, story: bool) {
    let pending = kind(bus) == Some(PENDING);
    if story {
        if !pending {
            open(bus);
        }
        bus.write(KIND, STORY);
        enlist(bus);
    } else if pending {
        bus.write(KIND, ORDINARY);
    } else {
        forget(bus);
    }
}

/// The fight of a story battle begins: its fighters are noted, and the party kept if a battle of chosen fighters has not.
fn enlist(bus: &mut impl Bus) {
    let mut fighters = 0_u16;
    for slot in 0..PARTY_SLOTS {
        let record = PARTY + RECORD * slot;
        if bus.read(record) & IN_USE != 0 {
            fighters |= 1_u16.checked_shl(u32::from(bus.read(record + CHARACTER))).unwrap_or(0);
        }
    }
    let [low, high] = fighters.to_le_bytes();
    bus.write(FIGHTERS, low);
    bus.write(FIGHTERS + 1, high);
    if !scene_ext::kept(bus) {
        scene_ext::keep(bus);
        bus.write(OWN_KEEP, 1);
    }
}

/// Puts the fighters of the kept party that the game has taken out of the battle's party back in free slots, standing
/// with full HP and KI.
fn rejoin(bus: &mut impl Bus) {
    let fighters = u16::from_le_bytes([bus.read(FIGHTERS), bus.read(FIGHTERS + 1)]);
    for (mut record, high) in scene_ext::kept_fighters(bus) {
        let character = record[CHARACTER as usize];
        let fought = fighters.checked_shr(u32::from(character)).is_some_and(|bits| bits & 1 != 0);
        let there = (0..PARTY_SLOTS)
            .map(|slot| PARTY + RECORD * slot)
            .any(|at| bus.read(at) != 0 && bus.read(at + CHARACTER) == character);
        let free = (0..PARTY_SLOTS).find(|&slot| bus.read(PARTY + RECORD * slot) == 0);
        let Some(slot) = free.filter(|_| fought && !there) else { continue };
        record[0] = IN_USE;
        let maxima = MAXIMA as usize;
        record.copy_within(maxima..maxima + 4, HP as usize);
        for (k, &byte) in record.iter().enumerate() {
            bus.write(PARTY + RECORD * slot + k as u32, byte);
        }
        let part = state::BLOCK + state::PARTY_HIGH as u32 + 2 * slot;
        bus.write(part, high[0]);
        bus.write(part + 1, high[1]);
    }
}

/// The story battle's result is known (see the module documentation, "The fallen").
pub(super) fn settle(bus: &mut impl Bus) {
    if kind(bus) != Some(STORY) {
        return;
    }
    if stands_up(bus) {
        rejoin(bus);
    } else if bus.read(OWN_KEEP) != 0 {
        scene_ext::forget_battle(bus);
    }
}

/// Whether the fight under way is one whose fallen are stood up at its end: a lost story battle, or a ladder's trial.
pub(super) fn stands_up(bus: &impl Bus) -> bool {
    kind(bus) == Some(STORY)
        && (lost(bus) || super::gravity::ladder_on(|address| bus.read(address)))
}

/// Whether the story battle in progress is lost: marked so, or its result is not a win.
fn lost(bus: &impl Bus) -> bool {
    bus.read(LOST) != 0 || bus.read(RESULT) != WON
}

/// Whether a story battle is on and has been won, as far as its result says.
pub(super) fn won(bus: &impl Bus) -> bool {
    kind(bus) == Some(STORY) && !lost(bus)
}

/// Stands every member of the party up with full HP and KI.
fn restore(bus: &mut impl Bus) {
    for slot in 0..PARTY_SLOTS {
        let record = PARTY + RECORD * slot;
        let flags = bus.read(record);
        if flags & IN_USE == 0 {
            continue;
        }
        bus.write(record, flags | IN_USE);
        for k in 0..4 {
            let byte = bus.read(record + MAXIMA + k);
            bus.write(record + HP + k, byte);
        }
    }
}

/// Ends the fight in progress with `result`, as the checks at the end of an attack do.
fn end_fight(bus: &mut impl Bus, result: u8) {
    bus.write(RESULT, result);
    bus.write(PHASE, ENDING);
    bus.write(PHASE_STATE, 0);
}

/// A round is over: the heart virus takes its share, and `hold` may end the fight here, as lost.
pub(super) fn round_over(bus: &mut impl Bus) -> bool {
    if kind(bus) != Some(STORY) {
        return false;
    }
    let ends = hold_over(bus);
    if !ends {
        super::ladder::thin_air(bus);
    }
    if !ends && bus.read(DRAIN_WHO) != 0 {
        heart_virus::drain(bus, bus.read(DRAIN_WHO) - 1, bus.read(DRAIN_PERCENT));
    }
    ends
}

/// A round is over: whether `hold` ends the fight here, as lost.
fn hold_over(bus: &mut impl Bus) -> bool {
    if bus.read(HOLD) == 0 {
        return false;
    }
    let rounds = bus.read(ROUNDS).saturating_add(1);
    bus.write(ROUNDS, rounds);
    if rounds < bus.read(HOLD) {
        return false;
    }
    bus.write(LOST, 1);
    end_fight(bus, PARTY_LOST);
    true
}

/// An attack is over: whether `until` ends the fight here, as won.
pub(super) fn attack_over(bus: &mut impl Bus) -> bool {
    if !matches!(kind(bus), Some(ORDINARY | STORY)) || bus.read(UNTIL) == 0 {
        return false;
    }
    let standing = (0..PARTY_SLOTS).any(|slot| bus.read(PARTY + RECORD * slot) & STANDING != 0);
    let word = |at: u32| u32::from(bus.read(at)) | u32::from(bus.read(at + 1)) << 8;
    let (mut hp, mut maxima) = (0, 0);
    // With an enemy named, only its slot counts.
    let only = bus.read(UNTIL_ENEMY);
    for slot in (0..ENEMY_SLOTS).filter(|&slot| only == 0 || slot + 1 == u32::from(only)) {
        let enemy = ENEMIES + RECORD * slot;
        if bus.read(enemy) & STANDING != 0 {
            hp += word(enemy + HP);
        }
        maxima += word(enemy + MAXIMA);
    }
    // With no HP left, or no one standing, the game ends the fight itself.
    if !standing || hp == 0 || hp * 100 > maxima * u32::from(bus.read(UNTIL)) {
        return false;
    }
    bus.write(WINDOW, WINDOW_AT_A_WIN);
    end_fight(bus, WON);
    true
}

/// The end of a battle reads its result (see the module documentation).
pub(super) fn decide(bus: &mut impl Bus) -> Decision {
    settle(bus);
    if kind(bus) != Some(STORY) || !lost(bus) {
        return Decision::Original;
    }
    bus.write(LOST, 1);
    if bus.read(NO_GAME_OVER) & 0x02 != 0 {
        return Decision::Original;
    }
    restore(bus);
    bus.write(RESULT, WON);
    Decision::Lost { exp: (0..3).any(|k| bus.read(EXP_AWARD + k) != 0) }
}

/// The end of a battle: the party of a battle of chosen fighters comes back, and after a lost story battle the party
/// is rested and the result is no Game Over.
pub(super) fn battle_end(bus: &mut impl Bus) {
    if bus.read(PHASE) != FORM_CHANGE {
        settle(bus);
    }
    let kind = kind(bus);
    if kind.is_none() || bus.read(PHASE) == FORM_CHANGE {
        scene_ext::after_battle(bus);
        return;
    }
    let lost = kind == Some(STORY) && lost(bus);
    // The fighters go back rested, and then everyone is.
    if lost {
        restore(bus);
    }
    scene_ext::after_battle(bus);
    if lost {
        restore(bus);
        bus.write(LOST, 1);
        bus.write(RESULT, WON);
    }
    if kind == Some(ORDINARY) {
        forget(bus);
    }
}

/// Moves the script to the label whose word is at script position `at`, as `ifflag` does.
pub(super) fn jump(bus: &mut impl Bus, pointer: u32, at: u16) {
    let label = scene_ext::operand(bus, pointer, at);
    scene_ext::set_offset(bus, label.wrapping_sub((pointer & 0xFFFF) as u16));
}

/// The first frame of `battle.lose`: the operands of `battle`, read as the original reads them, with the offset left
/// at the won label's word.
pub(super) fn start(bus: &mut impl Bus, pointer: u32, at: u16) -> Then {
    let [group, background] = scene_ext::operand(bus, pointer, at).to_le_bytes();
    scene_ext::set_offset(bus, at + 2);
    begin(bus, true);
    scene_ext::start_battle(bus, group);
    bus.write(scene_ext::BATTLE_BACKGROUND, background);
    Then::StartOwnBattle
}

/// A later frame of a story battle's command, after the battle: on to the won label or the lost one.
pub(super) fn result(bus: &mut impl Bus, pointer: u32, at: u16) -> Then {
    // As for `battle.with`: the party is back even when the battle's end was not passed.
    scene_ext::after_battle(bus);
    let lost = if kind(bus) == Some(STORY) { lost(bus) } else { bus.read(RESULT) != WON };
    if lost {
        restore(bus);
    }
    forget(bus);
    jump(bus, pointer, if lost { at + 2 } else { at });
    Then::Tail
}

/// [`ROUND_KEY`].
pub(super) fn round_wrapper(ctx: &mut Ctx<'_>) {
    // A round's interlude plays before the next frame of the battle (`interludes`).
    super::interludes::round_over(&mut Cpu(&mut *ctx));
    let over = super::cell::round_end(&mut Cpu(&mut *ctx));
    ctx.resume_at(if over { ROUND_RETURN } else { ROUND_KEY });
}

/// [`ATTACK_KEY`].
pub(super) fn attack_wrapper(ctx: &mut Ctx<'_>) {
    let over = attack_over(&mut Cpu(&mut *ctx));
    // The objective first: a fight it ends is won with the form that stands; otherwise an enemy's change of form (`unit_form`).
    if over {
        super::unit_form::forget(&mut Cpu(&mut *ctx));
    } else {
        super::unit_form::attack_end(ctx);
        // Then an interlude whose HP trigger holds, played before the next frame of the battle (`interludes`).
        super::interludes::attack_end(&mut Cpu(&mut *ctx));
    }
    ctx.resume_at(if over { ATTACK_RETURN } else { ATTACK_KEY });
}

/// [`DECIDE_KEY`].
pub(super) fn decide_wrapper(ctx: &mut Ctx<'_>) {
    // Before `settle` and `decide` stand the fallen up.
    super::fallen::battle_decided(&mut Cpu(&mut *ctx));
    settle(&mut Cpu(&mut *ctx));
    super::ladder::ending_wrapper(ctx);
    let mut bus = Cpu(&mut *ctx);
    let next = match decide(&mut bus) {
        Decision::Original => DECIDE_KEY,
        Decision::Lost { exp: true } => {
            bus.write(PHASE_STATE, 1);
            ENDING_RETURN
        }
        Decision::Lost { exp: false } => ENDING_OVER,
    };
    ctx.resume_at(next);
}

#[cfg(test)]
mod tests {
    use super::super::scene_ext::{before_original, run};
    use super::*;
    use std::collections::BTreeMap;

    /// A bus of sparse bytes: an unwritten address reads zero.
    #[derive(Default, Clone, PartialEq)]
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

        fn get<const N: usize>(&self, address: u32) -> [u8; N] {
            std::array::from_fn(|k| self.read(address + k as u32))
        }

        fn word(&self, address: u32) -> u16 {
            u16::from_le_bytes(self.get(address))
        }

        fn offset(&self) -> u16 {
            self.word(0x7E_01DC)
        }

        /// The scene's next command: its script at `$82:9000`, the offset past the opcode, no step.
        fn command(&mut self, bytes: &[u8]) {
            self.put(0x7E_00A5, &[0x00, 0x90, 0x82]);
            self.put(0x82_9000, bytes);
            self.put(0x7E_01DC, &[1, 0]);
            self.put(STEP, &[0]);
            self.put(SCENE_OP, &[bytes[0]]);
        }
    }

    const SCENE_OP: u32 = 0x7E_01D9;
    const STEP: u32 = 0x7E_01DA;
    const GROUP: u32 = 0x7E_0EA3;
    const BACKGROUND: u32 = 0x7E_164B;
    const FLEE: u32 = 0x7E_0EA2;
    const PHASE_STEP: u32 = 0x7E_00AC;
    /// The labels of the scripts below: offsets `$20` (won) and `$30` (lost).
    const AT_WON: u16 = 0x20;
    const AT_LOST: u16 = 0x30;
    /// `battle.lose 112, $05, won, lost`.
    const LOSE: [u8; 7] = [0x42, 112, 0x05, 0x20, 0x90, 0x30, 0x90];
    /// `battle.with.lose 2, 112, won, lost`.
    const WITH_LOSE: [u8; 8] = [0x43, 2, 0xFF, 112, 0x20, 0x90, 0x30, 0x90];

    /// A record in use of `character` with 7 of `max` HP and 3 of 40 KI.
    fn record(character: u8, max: u16) -> [u8; 32] {
        let mut record = [0; 32];
        record[0] = 0xC0;
        record[2] = 40;
        record[3] = 7;
        record[5] = 3;
        record[0x0A..0x0C].copy_from_slice(&max.to_le_bytes());
        record[0x0C] = 40;
        record[0x1C] = character;
        record
    }

    /// A party of characters 0, 1 and 2, hurt.
    fn party() -> Memory {
        let mut memory = Memory::default();
        for (slot, max) in [(0_u32, 500_u16), (1, 600), (2, 700)] {
            memory.put(PARTY + 0x20 * slot, &record(slot as u8, max));
        }
        memory.put(0x7E_0190, &[0, 1, 2, 0xFF]);
        memory.put(0x7E_01BB, &[3]);
        memory
    }

    fn hp_ki(memory: &Memory, slot: u32) -> (u8, u16, u16) {
        let at = PARTY + 0x20 * slot;
        (memory.read(at), memory.word(at + 3), memory.word(at + 5))
    }

    fn assert_rested(memory: &Memory) {
        for (slot, max) in [(0, 500), (1, 600), (2, 700)] {
            assert_eq!(hp_ki(memory, slot), (0xC0, max, 40), "slot {slot}");
        }
    }

    /// Every record of the party falls as the game leaves it: bit 7 only, no HP.
    fn fall(memory: &mut Memory) {
        for slot in 0..9 {
            let at = PARTY + 0x20 * slot;
            if memory.read(at) != 0 {
                memory.put(at, &[0x80]);
                memory.put(at + 3, &[0, 0]);
            }
        }
    }

    /// An enemy in slot `slot` with `hp` of `max`.
    fn enemy(memory: &mut Memory, slot: u32, hp: u16, max: u16) {
        let at = ENEMIES + 0x20 * slot;
        memory.put(at, &[if hp > 0 { 0xC0 } else { 0x80 }]);
        memory.put(at + 3, &hp.to_le_bytes());
        memory.put(at + 0x0A, &max.to_le_bytes());
    }

    /// The battle ends with `result` in `$15FA`: the decision, then the end of the battle.
    fn end(memory: &mut Memory, result: u8) -> Decision {
        memory.put(RESULT, &[result]);
        let decision = decide(memory);
        battle_end(memory);
        decision
    }

    #[test]
    fn the_addresses_are_the_documented_ones() {
        assert_eq!(
            [ROUND_KEY, ROUND_RETURN, ATTACK_KEY, ATTACK_RETURN],
            [0x05_855D, 0x05_844D, 0x05_9FA8, 0x05_9FE1]
        );
        assert_eq!([DECIDE_KEY, ENDING_RETURN, ENDING_OVER], [0x05_8DE2, 0x05_8E73, 0x05_9010]);
        assert_eq!(STATE, 0x7F_F980);
    }

    #[test]
    fn battle_lose_starts_the_originals_battle_with_no_flight() {
        let mut memory = party();
        memory.command(&LOSE);
        assert_eq!(run(&mut memory, 0x42), Then::StartOwnBattle);
        assert_eq!((memory.read(GROUP), memory.read(BACKGROUND)), (112, 5));
        assert_eq!(memory.read(FLEE) & 0x20, 0x20);
        assert_eq!((memory.read(STEP), memory.offset()), (1, 3), "at the won label's word");
    }

    #[test]
    fn a_lost_story_battle_goes_to_its_lost_label_with_the_party_restored() {
        let mut memory = party();
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        fall(&mut memory);
        assert_eq!(end(&mut memory, PARTY_LOST), Decision::Lost { exp: false });
        assert_eq!(memory.read(RESULT), WON, "no Game Over: the game goes on as after a win");
        assert_rested(&memory);
        assert_eq!(run(&mut memory, 0x42), Then::Tail);
        assert_eq!(memory.offset(), AT_LOST);
    }

    #[test]
    fn the_fallen_are_up_when_the_game_pays_the_exp_of_the_fight() {
        let mut memory = party();
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        fall(&mut memory);
        memory.put(EXP_AWARD, &[0, 1, 0]);
        memory.put(RESULT, &[PARTY_LOST]);
        assert_eq!(decide(&mut memory), Decision::Lost { exp: true });
        assert_rested(&memory);
    }

    #[test]
    fn a_won_story_battle_takes_its_won_label_and_keeps_the_party_as_it_is() {
        let mut memory = party();
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        assert_eq!(end(&mut memory, WON), Decision::Original);
        assert_eq!(hp_ki(&memory, 0), (0xC0, 7, 3), "no rest after a win");
        assert_eq!(run(&mut memory, 0x42), Then::Tail);
        assert_eq!(memory.offset(), AT_WON);
    }

    #[test]
    fn an_ordinary_battle_lost_after_a_story_battle_is_still_a_game_over() {
        let mut memory = party();
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        fall(&mut memory);
        end(&mut memory, PARTY_LOST);
        run(&mut memory, 0x42);
        // `battle`, in the same chapter.
        memory.command(&[0x11, 112, 0, 0x20, 0x90]);
        before_original(&mut memory, 82, 0x11);
        fall(&mut memory);
        let before = memory.clone();
        assert_eq!(end(&mut memory, PARTY_LOST), Decision::Original);
        assert_eq!(memory.read(RESULT), PARTY_LOST);
        assert_eq!(hp_ki(&memory, 0), hp_ki(&before, 0));
    }

    #[test]
    fn a_story_battle_left_open_is_forgotten_by_the_next_battle_and_by_the_boot() {
        for next in [true, false] {
            let mut memory = party();
            memory.command(&LOSE);
            run(&mut memory, 0x42);
            if next {
                memory.command(&[0x11, 112, 0, 0x20, 0x90]);
                before_original(&mut memory, 82, 0x11);
            } else {
                forget(&mut memory);
            }
            fall(&mut memory);
            assert_eq!(end(&mut memory, PARTY_LOST), Decision::Original, "next battle: {next}");
            assert_eq!(memory.read(RESULT), PARTY_LOST);
        }
    }

    #[test]
    fn hold_ends_the_fight_as_lost_after_its_rounds() {
        let mut memory = party();
        memory.command(&[0x40, 3]);
        assert_eq!(run(&mut memory, 0x40), Then::Tail);
        assert_eq!(memory.offset(), 2);
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        memory.put(PHASE, &[1]);
        memory.put(PHASE_STEP, &[9]);
        assert!(!round_over(&mut memory));
        assert!(!round_over(&mut memory));
        assert_eq!(memory.read(PHASE), 1);
        assert!(round_over(&mut memory), "the third round is over");
        assert_eq!((memory.read(PHASE), memory.read(PHASE_STEP)), (ENDING, 0));
        assert_eq!(memory.read(RESULT), PARTY_LOST);
        // The party still stands, and it is a loss all the same.
        assert_eq!(decide(&mut memory), Decision::Lost { exp: false });
        battle_end(&mut memory);
        assert_rested(&memory);
        run(&mut memory, 0x42);
        assert_eq!(memory.offset(), AT_LOST);
    }

    #[test]
    fn until_ends_the_fight_as_won_at_the_share_of_the_enemies_hp() {
        let mut memory = party();
        memory.command(&[0x41, 40]);
        assert_eq!(run(&mut memory, 0x41), Then::Tail);
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        // Two enemies, 1000 HP together: 40 percent is 400.
        enemy(&mut memory, 1, 300, 600);
        enemy(&mut memory, 2, 101, 400);
        assert!(!attack_over(&mut memory), "401 is above");
        enemy(&mut memory, 2, 100, 400);
        assert!(attack_over(&mut memory));
        assert_eq!((memory.read(PHASE), memory.read(PHASE_STEP)), (ENDING, 0));
        assert_eq!(memory.read(RESULT), WON);
        assert_eq!(decide(&mut memory), Decision::Original);
        battle_end(&mut memory);
        run(&mut memory, 0x42);
        assert_eq!(memory.offset(), AT_WON);
    }

    #[test]
    fn until_leaves_a_fight_that_the_game_ends_to_the_game() {
        let mut memory = party();
        memory.command(&[0x41, 99]);
        run(&mut memory, 0x41);
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        enemy(&mut memory, 0, 0, 600);
        assert!(!attack_over(&mut memory), "the last enemy is down: the game's own win");
        enemy(&mut memory, 0, 1, 600);
        fall(&mut memory);
        assert!(!attack_over(&mut memory), "no one stands: the game's own loss");
    }

    #[test]
    fn an_ordinary_battle_takes_until_and_a_loss_of_it_is_still_a_game_over() {
        let mut memory = party();
        memory.command(&[0x41, 50]);
        run(&mut memory, 0x41);
        memory.command(&[0x11, 112, 0, 0x20, 0x90]);
        before_original(&mut memory, 82, 0x11);
        enemy(&mut memory, 0, 300, 600);
        assert!(!round_over(&mut memory));
        assert!(attack_over(&mut memory));
        assert_eq!(end(&mut memory, WON), Decision::Original);
        // Lost before the share: the original's loss.
        memory.command(&[0x41, 50]);
        run(&mut memory, 0x41);
        memory.command(&[0x11, 112, 0, 0x20, 0x90]);
        before_original(&mut memory, 82, 0x11);
        fall(&mut memory);
        assert_eq!(end(&mut memory, PARTY_LOST), Decision::Original);
        assert_eq!(memory.read(RESULT), PARTY_LOST);
        assert_eq!(hp_ki(&memory, 0), (0x80, 0, 3));
    }

    #[test]
    fn an_objective_is_for_one_battle() {
        let mut memory = party();
        memory.command(&[0x40, 1]);
        run(&mut memory, 0x40);
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        assert!(round_over(&mut memory));
        end(&mut memory, PARTY_LOST);
        run(&mut memory, 0x42);
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        assert!(!round_over(&mut memory), "the second battle has no objective");
    }

    #[test]
    fn a_story_battle_of_chosen_fighters_restores_the_whole_party_after_a_loss() {
        let mut memory = party();
        memory.command(&[0x41, 10]);
        run(&mut memory, 0x41);
        memory.command(&WITH_LOSE);
        assert_eq!(run(&mut memory, 0x43), Then::StartBattle);
        assert_eq!(memory.get::<2>(0x7E_0190), [2, 0xFF]);
        assert_eq!((memory.read(GROUP), memory.offset()), (112, 4));
        enemy(&mut memory, 0, 60, 600);
        assert!(attack_over(&mut memory), "the objective holds in it too");
        memory.put(RESULT, &[0]);
        fall(&mut memory);
        end(&mut memory, PARTY_LOST);
        assert_eq!(memory.get::<4>(0x7E_0190), [0, 1, 2, 0xFF]);
        assert_rested(&memory);
        assert_eq!(run(&mut memory, 0x43), Then::Tail);
        assert_eq!(memory.offset(), AT_LOST);
    }

    #[test]
    fn a_won_story_battle_of_chosen_fighters_takes_its_won_label() {
        let mut memory = party();
        memory.command(&WITH_LOSE);
        run(&mut memory, 0x43);
        end(&mut memory, WON);
        assert_eq!(hp_ki(&memory, 0), (0xC0, 7, 3), "who did not fight is as before");
        assert_eq!(hp_ki(&memory, 2), (0xC0, 700, 40), "who did fought from full");
        run(&mut memory, 0x43);
        assert_eq!(memory.offset(), AT_WON);
    }

    #[test]
    fn a_story_battle_with_no_fighter_goes_to_its_lost_label() {
        let mut memory = party();
        memory.command(&[0x43, 11, 0xFF, 112, 0x20, 0x90, 0x30, 0x90]);
        assert_eq!(run(&mut memory, 0x43), Then::Tail);
        assert_eq!(memory.offset(), AT_LOST);
    }

    /// What the game does at a round's end with the member in slot 1, who has fallen: the others move up.
    fn taken_out(memory: &mut Memory) {
        let third: [u8; 32] = memory.get(PARTY + 0x40);
        memory.put(PARTY + 0x20, &third);
        memory.put(PARTY + 0x40, &[0; 32]);
        memory.put(0x7E_01BB, &[2]);
    }

    fn characters(memory: &Memory) -> Vec<u8> {
        (0..u32::from(memory.read(0x7E_01BB)))
            .map(|slot| memory.read(PARTY + 0x20 * slot + CHARACTER))
            .collect()
    }

    #[test]
    fn a_fighter_the_game_took_out_is_back_in_his_place_after_a_lost_story_battle() {
        let mut memory = party();
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        taken_out(&mut memory);
        fall(&mut memory);
        end(&mut memory, PARTY_LOST);
        assert_eq!(characters(&memory), [0, 1, 2]);
        assert_rested(&memory);
    }

    #[test]
    fn after_a_won_story_battle_the_game_has_its_way_with_the_fallen() {
        let mut memory = party();
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        taken_out(&mut memory);
        end(&mut memory, WON);
        assert_eq!(characters(&memory), [0, 2]);
        run(&mut memory, 0x42);
        assert_eq!(characters(&memory), [0, 2]);
    }

    #[test]
    fn only_those_who_went_into_a_battle_of_chosen_fighters_rejoin_it() {
        let mut memory = party();
        memory.command(&WITH_LOSE);
        run(&mut memory, 0x43);
        // The chosen fighter, character 2, is taken out: no one else comes in for him.
        memory.put(PARTY, &[0; 32]);
        memory.put(0x7E_01BB, &[0]);
        memory.put(RESULT, &[PARTY_LOST]);
        decide(&mut memory);
        assert_eq!(memory.read(PARTY + CHARACTER), 2);
        assert_eq!(memory.read(PARTY + 0x20), 0, "who did not fight stays out of the fight");
        battle_end(&mut memory);
        assert_eq!(characters(&memory), [0, 1, 2]);
    }

    #[test]
    fn a_form_change_keeps_the_story_battle() {
        let mut memory = party();
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        memory.put(PHASE, &[0x16]);
        memory.put(RESULT, &[WON]);
        battle_end(&mut memory);
        memory.put(PHASE, &[ENDING]);
        fall(&mut memory);
        assert_eq!(end(&mut memory, PARTY_LOST), Decision::Lost { exp: false });
    }

    #[test]
    fn a_party_that_leaves_a_story_battle_has_not_won_it() {
        let mut memory = party();
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        // The game's own way back to the map, bit 1 of `$01E7`, which it takes for no loss.
        memory.put(0x7E_01E7, &[0x02]);
        assert_eq!(end(&mut memory, 0), Decision::Original);
        assert_rested(&memory);
        run(&mut memory, 0x42);
        assert_eq!(memory.offset(), AT_LOST);
    }

    #[test]
    fn without_a_story_battle_the_hooks_write_nothing() {
        let mut memory = party();
        enemy(&mut memory, 0, 1, 600);
        memory.put(RESULT, &[PARTY_LOST]);
        let before = memory.clone();
        assert!(!round_over(&mut memory));
        assert!(!attack_over(&mut memory));
        assert_eq!(decide(&mut memory), Decision::Original);
        battle_end(&mut memory);
        forget(&mut memory);
        assert!(memory == before);
    }

    /// The KI of the party member in `slot`.
    fn ki(memory: &Memory, slot: u32) -> u16 {
        memory.word(PARTY + 0x20 * slot + 5)
    }

    #[test]
    fn the_drain_takes_a_share_of_the_maximum_ki_of_one_member_at_the_end_of_each_round() {
        let mut memory = party();
        for slot in 0..3 {
            memory.put(PARTY + 0x20 * slot + 5, &[40, 0]);
        }
        memory.command(&[0x46, 1, 25]);
        assert_eq!(run(&mut memory, 0x46), Then::Tail);
        assert_eq!(memory.offset(), 3);
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        assert!(!round_over(&mut memory));
        assert_eq!([ki(&memory, 0), ki(&memory, 1), ki(&memory, 2)], [40, 30, 40]);
        assert!(!round_over(&mut memory));
        assert_eq!(ki(&memory, 1), 20);
        for _ in 0..5 {
            round_over(&mut memory);
        }
        assert_eq!(ki(&memory, 1), 0, "never below nothing");
        assert_eq!(ki(&memory, 0), 40);
    }

    #[test]
    fn the_drain_ends_with_its_battle_and_works_with_hold() {
        let mut memory = party();
        memory.put(PARTY + 0x20 + 5, &[40, 0]);
        memory.command(&[0x46, 1, 50]);
        run(&mut memory, 0x46);
        memory.command(&[0x40, 2]);
        run(&mut memory, 0x40);
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        assert!(!round_over(&mut memory));
        assert_eq!(ki(&memory, 1), 20);
        assert!(round_over(&mut memory), "hold still counts its rounds");
        end(&mut memory, PARTY_LOST);
        run(&mut memory, 0x42);
        memory.put(PARTY + 0x20 + 5, &[40, 0]);
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        assert!(!round_over(&mut memory));
        assert_eq!(ki(&memory, 1), 40, "the next battle has no drain");
    }

    #[test]
    fn the_drain_of_a_member_who_is_not_in_the_party_or_is_down_does_nothing() {
        let mut memory = party();
        memory.command(&[0x46, 9, 50]);
        run(&mut memory, 0x46);
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        let before = memory.clone();
        assert!(!round_over(&mut memory));
        assert!(memory == before, "no one of character 9");
    }

    #[test]
    fn until_on_one_enemy_counts_only_that_enemys_hp() {
        let mut memory = party();
        memory.command(&[0x47, 50, 1]);
        assert_eq!(run(&mut memory, 0x47), Then::Tail);
        assert_eq!(memory.offset(), 3);
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        // The boss in slot 1 and an escort in slot 2 at full HP: all together, 50 percent is far off.
        enemy(&mut memory, 1, 301, 600);
        enemy(&mut memory, 2, 400, 400);
        assert!(!attack_over(&mut memory), "301 of 600");
        enemy(&mut memory, 1, 300, 600);
        assert!(attack_over(&mut memory), "the boss alone is at half");
        assert_eq!(memory.read(RESULT), WON);
    }

    #[test]
    fn until_on_one_enemy_leaves_a_downed_enemy_to_the_game_and_the_other_until_alone() {
        let mut memory = party();
        memory.command(&[0x47, 50, 1]);
        run(&mut memory, 0x47);
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        enemy(&mut memory, 1, 0, 600);
        enemy(&mut memory, 2, 400, 400);
        assert!(!attack_over(&mut memory), "the boss is down: the game's own business");
        // A plain `until` after it counts all the enemies again.
        memory.command(&[0x41, 50]);
        run(&mut memory, 0x41);
        memory.command(&LOSE);
        run(&mut memory, 0x42);
        enemy(&mut memory, 1, 300, 600);
        assert!(!attack_over(&mut memory), "700 of 1000");
    }
}
