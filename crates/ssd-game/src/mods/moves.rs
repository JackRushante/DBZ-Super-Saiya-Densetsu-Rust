//! The rules of a pack's attacks that act on the user's turn: `hp_cost` and `charge` (`docs/mods/tables.md`, "Attack
//! rules"). Every hook declines for a move without them. Addresses are from the listing of `xtask disasm`.
//!
//! **The turn** ([`TURN_KEY`], where the game looks for a paralysed fighter): the user of a move with `hp_cost` pays it
//! here. The user of a charged move pays its KI too, with what a form of his adds ([`pay`]), is noted as charging, and the
//! turn says the move's message and does nothing else: it is the turn of a fighter who cannot move ([`SAY`]) with the
//! move's words in place of that line ([`line`]). On his next turn the game loads
//! his record ([`LOAD_KEYS`]): the charged move and its target are put back in it, and the turn is that move, which takes
//! no KI ([`releasing`], [`discount`]). The commands menu does not ask for a charging fighter's move ([`MENU_KEY`]). A
//! stun or a fall in between loses the charge.
//!
//! The mod state block holds who is charging (seven entries of two bytes: the fighter and the target, then the move; 0:
//! free; five at `+E6` to `+EF` and two at `+8C` to `+8F`) under a mark (`+5E`), and the kind of the turn under way
//! (`+5F`). None of it is saved, and a battle starts with none ([`new_battle`]); an enemy's change of form
//! ends only its own ([`put_back`]).

use super::scene_ext::{Bus, Cpu};
use super::state::{BLOCK, ENEMY_SLOTS, PARTY_SLOTS, enemy_record, party_record, side_record};
use crate::data as d;
use ssd_mod::Family;
use ssd_mod::tables::{
    ATTACK_ANNOUNCE, ATTACK_ANNOUNCE_AT, ATTACK_CHARGE, ATTACK_HP_COST_AT, ATTACK_MESSAGE_AT,
    UNIT_ENDLESS_KI,
};
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind, RoutineFn};

/// `05:ADBD` and `05:AE33`: the actor's record is in its side record (the party's, the enemy's) and the target is about
/// to be read from it.
pub(super) const LOAD_KEYS: [u32; 2] = [0x05_ADBD, 0x05_AE33];
/// `05:85BB`: the start of a turn.
pub(super) const TURN_KEY: u32 = 0x05_85BB;
/// `05:85CC`: the `JSL` that says the battle message in `Y` and goes on to the turn's end.
const SAY: u32 = 0x05_85CC;
/// The battle message of a fighter who cannot move, whose turn is one without a move: message and string 85 of the
/// battle's table ([`line`] gives the string the words of the charged move).
const CANNOT_MOVE: u16 = 85;
const BATTLE_TABLE: u8 = 1;
/// The strings of the battle's table that announce a move by its name (`NAME "Kame hame ha!"`, `NAME KI Beam!`, ...):
/// what a move that borrows an original's animation says unless it has its own `announce`.
const ANNOUNCEMENTS: [u16; 35] = [
    6, 8, 9, 10, 13, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 26, 27, 28, 29, 30, 31, 32, 34, 35,
    36, 39, 49, 52, 55, 57, 60, 65, 78, 81, 86,
];
/// `01:9C4A`: the commands menu has the member's card (`X` is his record's offset) and is about to open the list of moves
/// or the choice of a target; [`CONFIRM`] takes the choice as made.
pub(super) const MENU_KEY: u32 = 0x01_9C4A;
const CONFIRM: u32 = 0x01_9D10;

/// The commands the game's KI costs cover, and their table; past them only a pack's attack has a cost.
const ORIGINAL_ATTACKS: u8 = 69;
const KI_COSTS: u32 = 0x03_884B;

const UNIT: u32 = 0x01;
const HP: u32 = 0x03;
const KI: u32 = 0x05;
const MAX_HP: u32 = 0x0A;
const COMMAND: u32 = 0x12;
const TARGET: u32 = 0x18;
const PARALYSIS: u32 = 0x19;
const CHARACTER: u32 = 0x1C;
const STANDING: u8 = 0x40;

/// `$14C3`, `$14C5`: the offsets of the party's and the enemy's fighter of the turn; `$14C7` bit 2: the move goes on to
/// its next target.
const PARTY_OFFSET: u32 = 0x7E_14C3;
const ENEMY_OFFSET: u32 = 0x7E_14C5;
const TURN_FLAGS: u32 = 0x7E_14C7;
const GOES_ON: u8 = 0x04;
const ENEMY_ACTS: u8 = 0x01;
/// `$00`: the KI the end of the move takes, a word.
const MOVE_COST: u32 = 0x7E_0000;

/// The mark of the entries and the turn's kind (`+5E`, `+5F`).
pub(super) const MARK: usize = 0x5E;
/// The entries, in the block's two free ranges: the first five at `+E6`, the other two at `+8C`.
pub(super) const ENTRIES: usize = 0xE6;
pub(super) const FIRST_ENTRY_COUNT: usize = 5;
pub(super) const MORE_ENTRIES: usize = 0x8C;
pub(super) const MORE_ENTRY_COUNT: usize = 2;
const ENTRY_COUNT: usize = FIRST_ENTRY_COUNT + MORE_ENTRY_COUNT;
const MARK_AT: u32 = BLOCK + MARK as u32;
const TURN_AT: u32 = MARK_AT + 1;
const MARKED: u8 = b'C';
/// The kinds of the turn under way: the first of a charged move, and its blow.
const GATHERS: u8 = 1;
const RELEASES: u8 = 2;
/// The bit of an enemy in an entry's first byte; the low four bits are the character or the enemy's slot.
const ENEMY: u8 = 0x80;

fn word(bus: &impl Bus, at: u32) -> u16 {
    u16::from_le_bytes([bus.read(at), bus.read(at + 1)])
}

fn store(bus: &mut impl Bus, at: u32, value: u16) {
    let [low, high] = value.to_le_bytes();
    bus.write(at, low);
    bus.write(at + 1, high);
}

fn item(bus: &impl Bus, family: Family, id: u8) -> Option<u32> {
    ssd_mod::find(|address| bus.read(address), family, u16::from(id))
}

/// The flags of the rules of `command`, 0 without rules.
pub(super) fn flags(bus: &impl Bus, command: u8) -> u8 {
    item(bus, Family::AttackRules, command).map_or(0, |at| bus.read(at))
}

fn ki_cost(bus: &impl Bus, command: u8) -> u16 {
    u16::from(match item(bus, Family::Attack, command) {
        Some(at) => bus.read(at),
        None if command < ORIGINAL_ATTACKS => bus.read(KI_COSTS + u32::from(command)),
        None => 0,
    })
}

/// The name an entry has for the fighter whose record is at `record` (a party record, an enemy record or a side record
/// copied from the one at `offset`).
fn who(bus: &impl Bus, enemy: bool, record: u32, offset: u32) -> u8 {
    if enemy { ENEMY | (offset / 0x20) as u8 } else { bus.read(record + CHARACTER) & 0x0F }
}

fn marked(bus: &impl Bus) -> bool {
    bus.read(MARK_AT) == MARKED
}

/// The bus addresses of the entries.
fn places() -> impl Iterator<Item = u32> {
    (0..ENTRY_COUNT).map(|k| {
        let at = match k.checked_sub(FIRST_ENTRY_COUNT) {
            None => ENTRIES + 2 * k,
            Some(more) => MORE_ENTRIES + 2 * more,
        };
        BLOCK + at as u32
    })
}

/// The place of the entry of `who`, its target and its move.
fn entry(bus: &impl Bus, who: u8) -> Option<(u32, u8, u8)> {
    if !marked(bus) {
        return None;
    }
    places().find_map(|at| {
        let (first, command) = (bus.read(at), bus.read(at + 1));
        (command != 0 && first & !0x70 == who).then_some((at, first >> 4 & 0x07, command))
    })
}

fn free(bus: &mut impl Bus, at: u32) {
    store(bus, at, 0);
}

/// Puts the mark in place, with every entry free: the power-on fill of work RAM is random.
fn mark(bus: &mut impl Bus) {
    if !marked(bus) {
        places().for_each(|at| free(bus, at));
        bus.write(TURN_AT, 0);
        bus.write(MARK_AT, MARKED);
    }
}

/// Notes `who` as charging `command` at `target`. Whether there was an entry for it.
fn note(bus: &mut impl Bus, who: u8, target: u8, command: u8) -> bool {
    mark(bus);
    let Some(at) = places().find(|&at| bus.read(at + 1) == 0) else { return false };
    bus.write(at, who | (target & 0x07) << 4);
    bus.write(at + 1, command);
    true
}

/// The kind of the turn under way.
fn kind(bus: &impl Bus) -> u8 {
    if marked(bus) { bus.read(TURN_AT) } else { 0 }
}

fn set_kind(bus: &mut impl Bus, kind: u8) {
    if marked(bus) {
        bus.write(TURN_AT, kind);
    }
}

fn records(enemy: bool, offset: u32) -> u32 {
    if enemy { enemy_record(0) + offset } else { party_record(0) + offset }
}

/// The charged move of the party's record at `offset`, or of the enemy's.
pub(super) fn charged(bus: &impl Bus, enemy: bool, offset: u32) -> Option<u8> {
    let who = who(bus, enemy, records(enemy, offset), offset);
    entry(bus, who).map(|(_, _, command)| command)
}

/// A battle begins: nobody is charging.
pub(super) fn new_battle(bus: &mut impl Bus) {
    if marked(bus) {
        store(bus, MARK_AT, 0);
    }
}

/// Who is charging, and the kind of the turn under way.
pub(super) struct Charges {
    entries: [[u8; 2]; ENTRY_COUNT],
    kind: u8,
}

/// The charges of the battle in progress, for [`put_back`]; `None` when nobody has charged a move in it.
pub(super) fn charges(bus: &impl Bus) -> Option<Charges> {
    let mut places = places();
    marked(bus).then(|| Charges {
        entries: std::array::from_fn(|_| {
            places.next().map_or([0; 2], |at| [bus.read(at), bus.read(at + 1)])
        }),
        kind: kind(bus),
    })
}

/// The record builder has run again in the battle in progress, for the next form of the enemy of `slot`, and ended every
/// charge as a battle's start does ([`new_battle`]): the others' are put back. The enemy that changed has none.
pub(super) fn put_back(bus: &mut impl Bus, charges: Option<&Charges>, slot: u32) {
    let Some(charges) = charges else { return };
    mark(bus);
    set_kind(bus, charges.kind);
    for (at, &[who, command]) in places().zip(&charges.entries) {
        let changed = who & !0x70 == ENEMY | slot as u8;
        bus.write(at, if changed { 0 } else { who });
        bus.write(at + 1, if changed { 0 } else { command });
    }
}

/// Frees the entries of the fighters who no longer stand.
pub(super) fn drop_fallen(bus: &mut impl Bus) {
    if !marked(bus) {
        return;
    }
    for at in places() {
        let (first, command) = (bus.read(at) & !0x70, bus.read(at + 1));
        if command == 0 {
            continue;
        }
        let stands = |record: u32| bus.read(record) & STANDING != 0;
        let standing = if first & ENEMY != 0 {
            u32::from(first & 0x0F) < ENEMY_SLOTS && stands(enemy_record(u32::from(first & 0x0F)))
        } else {
            let mut party = (0..PARTY_SLOTS).map(party_record);
            party.any(|record| bus.read(record + CHARACTER) == first && stands(record))
        };
        if !standing {
            free(bus, at);
        }
    }
}

/// The offset of the record of the turn's fighter, and its name in an entry.
fn actor(bus: &impl Bus, enemy: bool) -> (u32, u8) {
    let offset = u32::from(word(bus, if enemy { ENEMY_OFFSET } else { PARTY_OFFSET }));
    (offset, who(bus, enemy, side_record(enemy), offset))
}

/// The actor's record is loaded: a charging one gets his move and target back.
fn loaded(bus: &mut impl Bus, enemy: bool) {
    if !marked(bus) || bus.read(TURN_FLAGS) & GOES_ON != 0 {
        return;
    }
    set_kind(bus, 0);
    drop_fallen(bus);
    let (offset, who) = actor(bus, enemy);
    let Some((_, target, command)) = entry(bus, who) else { return };
    for record in [side_record(enemy), records(enemy, offset)] {
        bus.write(record + COMMAND, command);
        let kept = bus.read(record + TARGET) & !0x07;
        bus.write(record + TARGET, kept | target);
    }
}

/// A turn starts. Whether it is the first turn of a charged move, which says its line and does nothing else.
fn turn(bus: &mut impl Bus) -> bool {
    if bus.read(TURN_FLAGS) & GOES_ON != 0 {
        return false;
    }
    let enemy = bus.read(d::ACTIVE_SIDE) & ENEMY_ACTS != 0;
    let side = side_record(enemy);
    let (_, who) = actor(bus, enemy);
    let noted = entry(bus, who);
    if let Some((at, _, _)) = noted {
        free(bus, at);
    }
    if bus.read(side + PARALYSIS) & 0x80 != 0 {
        return false;
    }
    let command = bus.read(side + COMMAND);
    if noted.is_some_and(|(_, _, charged)| charged == command) {
        set_kind(bus, RELEASES);
        return false;
    }
    let Some(rules) = item(bus, Family::AttackRules, command) else { return false };
    let cost = u32::from(bus.read(rules + ATTACK_HP_COST_AT));
    let hp = word(bus, side + HP);
    if cost != 0 && hp != 0 {
        let cost = u32::from(word(bus, side + MAX_HP)) * cost / 100;
        store(bus, side + HP, u32::from(hp).saturating_sub(cost).max(1) as u16);
    }
    if bus.read(rules) & ATTACK_CHARGE == 0 {
        return false;
    }
    // With every entry taken the move is made at once.
    let target = bus.read(side + TARGET);
    if !note(bus, who, target, command) {
        return false;
    }
    set_kind(bus, GATHERS);
    pay(bus, side, command);
    true
}

/// The first turn of a charged move pays all that the move costs: its own KI and what a form of its user adds
/// (`super_saiyan::form_cost`, which also ends a form the KI does not cover), summed in `$00` as at the end of a move; `$00`
/// is left as it was. A unit with endless KI pays nothing.
fn pay(bus: &mut impl Bus, side: u32, command: u8) {
    let endless = item(bus, Family::UnitRules, bus.read(side + UNIT))
        .is_some_and(|at| bus.read(at) & UNIT_ENDLESS_KI != 0);
    let kept = word(bus, MOVE_COST);
    store(bus, MOVE_COST, ki_cost(bus, command));
    super::super_saiyan::form_cost(bus);
    let cost = word(bus, MOVE_COST);
    store(bus, MOVE_COST, kept);
    if !endless {
        let ki = word(bus, side + KI).saturating_sub(cost);
        store(bus, side + KI, ki);
    }
}

/// The string the battle reads for `string` of `table`: while a fighter gathers power, the words of his move's
/// `charge_message` in place of "can't move"; else a move's own `announce` in place of the borrowed announcement.
pub(super) fn line(bus: &impl Bus, table: u8, string: u16) -> Option<u32> {
    if table != BATTLE_TABLE {
        return None;
    }
    let gathers = kind(bus) == GATHERS;
    let (flag, at) = if gathers && string == CANNOT_MOVE {
        (ATTACK_CHARGE, ATTACK_MESSAGE_AT)
    } else if !gathers && ANNOUNCEMENTS.contains(&string) {
        (ATTACK_ANNOUNCE, ATTACK_ANNOUNCE_AT)
    } else {
        return None;
    };
    let side = side_record(bus.read(d::ACTIVE_SIDE) & ENEMY_ACTS != 0);
    let rules = item(bus, Family::AttackRules, bus.read(side + COMMAND))?;
    if bus.read(rules) & flag == 0 {
        return None;
    }
    let message = word(bus, rules + at);
    let find = |family, id| ssd_mod::find(|address| bus.read(address), family, id);
    let list = find(Family::Message, message)?;
    let family = if bus.read(list) == 3 { Family::String3 } else { Family::String2 };
    find(family, word(bus, list + 2))
}

/// Whether the turn under way is the blow of a charged move.
pub(super) fn releasing(bus: &impl Bus) -> bool {
    kind(bus) == RELEASES
}

/// The command whose KI the end of a move takes (`05:9CEC`, `05:9CF4`): the acting fighter's record's, the move he chose.
/// A special attack clears the side record's command, so the side record does not say it.
pub(super) fn paid_command(bus: &impl Bus, enemy: bool) -> u8 {
    let (offset, _) = actor(bus, enemy);
    bus.read(records(enemy, offset) + COMMAND)
}

/// The blow of a charged move takes no KI of its own (a form adds none to it, `super_saiyan::form_cost`).
pub(super) fn discount(bus: &mut impl Bus, command: u8) {
    if kind(bus) == RELEASES {
        let cost = word(bus, MOVE_COST).saturating_sub(ki_cost(bus, command));
        store(bus, MOVE_COST, cost);
    }
}

fn load_wrapper<const ENEMY_SIDE: usize>(ctx: &mut Ctx<'_>) {
    loaded(&mut Cpu(&mut *ctx), ENEMY_SIDE == 1);
    ctx.resume_at(LOAD_KEYS[ENEMY_SIDE]);
}

fn turn_wrapper(ctx: &mut Ctx<'_>) {
    if turn(&mut Cpu(&mut *ctx)) {
        ctx.set_y(CANNOT_MOVE);
        ctx.resume_at(SAY);
    } else {
        ctx.resume_at(TURN_KEY);
    }
}

fn menu_wrapper(ctx: &mut Ctx<'_>) {
    let offset = u32::from(ctx.x());
    let skip = charged(&Cpu(&mut *ctx), false, offset).is_some();
    ctx.resume_at(if skip { CONFIRM } else { MENU_KEY });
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
        patch("mod_move_load_party", LOAD_KEYS[0], load_wrapper::<0>),
        patch("mod_move_load_enemy", LOAD_KEYS[1], load_wrapper::<1>),
        patch("mod_move_turn", TURN_KEY, turn_wrapper),
        patch("mod_move_menu", MENU_KEY, menu_wrapper),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::cell::tests::Memory;
    use super::*;
    use ssd_mod::tables::{ATTACK_FIRST, ATTACK_STUN};

    const KIKOHO: u8 = 120;
    const FLASH: u8 = 121;
    const MESSAGE: u16 = 3340;
    const PARTY: u32 = 0x7E_0B00;
    const ENEMIES: u32 = 0x7E_0E00;
    const SIDE_A: u32 = 0x7E_1400;
    const SIDE_B: u32 = 0x7E_1440;
    const ACTIVE: u32 = 0x7E_14C2;
    const ENDLESS: u8 = 106;

    /// Character 3 in party slot 1 and an enemy in slot 2, both loaded in the side records; the party acts.
    fn battle(command: u8) -> Memory {
        let mut memory = Memory::default();
        let [low, high] = MESSAGE.to_le_bytes();
        memory.directory(&[
            (Family::Message, MESSAGE, &[3, 0, 7, 0]),
            (Family::String3, 7, &[0x5A]),
            (Family::Attack, u16::from(KIKOHO), &[10]),
            (Family::Attack, u16::from(FLASH), &[60]),
            (Family::AttackRules, u16::from(KIKOHO), &[ATTACK_STUN, 0, 0, 15, 0]),
            (
                Family::AttackRules,
                u16::from(FLASH),
                &[ATTACK_CHARGE | ATTACK_FIRST, 0, 0, 15, 0, low, high],
            ),
            (Family::UnitRules, u16::from(ENDLESS), &[UNIT_ENDLESS_KI, 0xFF, 0]),
        ]);
        for (record, side) in [(PARTY + 0x20, SIDE_A), (ENEMIES + 0x40, SIDE_B)] {
            for at in [record, side] {
                memory.fighter(at, 5, [800, 1000], [100, 200]);
                memory.put(at + 0x12, &[command]);
                memory.put(at + 0x18, &[0x82]);
                memory.put(at + 0x1C, &[3]);
            }
        }
        memory.put(PARTY_OFFSET, &[0x20, 0]);
        memory.put(ENEMY_OFFSET, &[0x40, 0]);
        memory
    }

    /// The next turn of the same fighter: his record is loaded with `command` as the menu or the enemy's choice left it.
    fn again(memory: &mut Memory, enemy: bool, command: u8, target: u8) -> bool {
        let side = side_record(enemy);
        memory.put(side + 0x12, &[command]);
        memory.put(side + 0x18, &[0x80 | target]);
        memory.put(ACTIVE, &[u8::from(enemy)]);
        loaded(memory, enemy);
        turn(memory)
    }

    #[test]
    fn the_hp_cost_is_a_percent_of_the_maximum_and_leaves_one_hp() {
        for (hp, maximum, left) in [
            (800, 1000, 650),
            (1000, 1000, 850),
            (150, 1000, 1),
            (90, 1000, 1),
            (1, 1000, 1),
            (60_000, 65_535, 50_170),
        ] {
            let mut memory = battle(KIKOHO);
            memory.put(SIDE_A + 3, &u16::to_le_bytes(hp));
            memory.put(SIDE_A + 0x0A, &u16::to_le_bytes(maximum));
            assert!(!turn(&mut memory), "the move is made at once");
            assert_eq!(memory.word(SIDE_A + 3), left, "{hp} of {maximum}");
            assert_eq!(memory.word(SIDE_A + 5), 100, "its KI is the end of the move's");
        }
        // A knocked-out record is never brought up to 1; the next targets of one move pay nothing; nor does a paralysed
        // fighter.
        for (flags, paralysis, hp) in [(GOES_ON, 0, 800), (0, 0x81, 800)] {
            let mut memory = battle(KIKOHO);
            memory.put(TURN_FLAGS, &[flags]);
            memory.put(SIDE_A + 0x19, &[paralysis]);
            turn(&mut memory);
            assert_eq!(memory.word(SIDE_A + 3), hp);
        }
        // The enemy pays too.
        let mut memory = battle(KIKOHO);
        memory.put(ACTIVE, &[1]);
        turn(&mut memory);
        assert_eq!((memory.word(SIDE_A + 3), memory.word(SIDE_B + 3)), (800, 650));
    }

    #[test]
    fn a_charged_move_gathers_for_a_turn_and_strikes_on_the_next() {
        for enemy in [false, true] {
            let mut memory = battle(FLASH);
            let side = side_record(enemy);
            memory.put(ACTIVE, &[u8::from(enemy)]);
            assert!(turn(&mut memory));
            assert_eq!((memory.word(side + 3), memory.word(side + 5)), (650, 40), "paid here");
            let words = line(&memory, 1, 85).expect("the move's words");
            assert_eq!(memory.read(words), 0x5A, "of its message");
            assert!(line(&memory, 1, 84).is_none() && line(&memory, 3, 85).is_none());
            let offset = if enemy { 0x40 } else { 0x20 };
            assert_eq!(charged(&memory, enemy, offset), Some(FLASH));
            // The next turn is the blow, whatever was chosen, at the target of the first.
            assert!(!again(&mut memory, enemy, 0, 4));
            assert!(line(&memory, 1, 85).is_none(), "a stun says its own line");
            assert_eq!(memory.read(side + 0x12), FLASH);
            assert_eq!(memory.read(side + 0x18), 0x82);
            let record = if enemy { ENEMIES + 0x40 } else { PARTY + 0x20 };
            assert_eq!(memory.read(record + 0x12), FLASH, "the record too");
            assert_eq!((memory.word(side + 3), memory.word(side + 5)), (650, 40), "no cost again");
            assert_eq!(charged(&memory, enemy, offset), None);
            // Its KI is not taken at the end of the move.
            memory.put(MOVE_COST, &[72, 0]);
            discount(&mut memory, FLASH);
            assert_eq!(memory.word(MOVE_COST), 12);
            // A move that goes on to its next target is the same blow.
            memory.put(TURN_FLAGS, &[GOES_ON]);
            loaded(&mut memory, enemy);
            assert!(!turn(&mut memory));
            memory.put(TURN_FLAGS, &[0]);
            // And the turn after is an ordinary one again.
            assert!(again(&mut memory, enemy, FLASH, 1), "it gathers anew");
        }
    }

    /// Character 3 gathers the Flash (KI 60) in a form of 20 KI a move: his unit is the form's, his own is 80.
    fn in_a_form(ki: u16) -> Memory {
        let mut memory = battle(FLASH);
        let mut table = vec![1, 3, 110, 5];
        table.extend(250_u16.to_le_bytes());
        table.push(20);
        table.extend(ssd_mod::forms::OPEN_ALWAYS.to_le_bytes());
        table.extend([100, 0]);
        table.extend(ssd_mod::forms::NO_LINE.to_le_bytes());
        table.extend([80, 80, ssd_mod::forms::NO_UNIT, ssd_mod::forms::NO_UNIT]);
        let [low, high] = MESSAGE.to_le_bytes();
        memory.directory(&[
            (Family::Attack, u16::from(FLASH), &[60]),
            (Family::AttackRules, u16::from(FLASH), &[ATTACK_CHARGE, 0, 0, 0, 0, low, high]),
            (Family::Form, 0, &table),
        ]);
        memory.put(SIDE_A + 5, &ki.to_le_bytes());
        memory
    }

    #[test]
    fn a_charged_move_of_a_form_pays_both_when_it_gathers_and_nothing_at_the_blow() {
        let mut memory = in_a_form(100);
        memory.put(MOVE_COST, &[0x34, 0x12]);
        assert!(turn(&mut memory));
        assert_eq!(memory.word(SIDE_A + 5), 100 - 60 - 20);
        assert_eq!(memory.word(MOVE_COST), 0x1234, "`$00` stays what it was");
        assert_eq!(memory.read(SIDE_A + 1), 5, "his KI paid it: the form stays");
        // The blow: the end of the move adds nothing, takes nothing and ends no form, though the KI is under the cost.
        assert!(!again(&mut memory, false, 0, 0));
        memory.put(MOVE_COST, &[60, 0]);
        super::super::super_saiyan::form_cost(&mut memory);
        discount(&mut memory, FLASH);
        assert_eq!(memory.word(MOVE_COST), 0);
        assert_eq!(memory.read(SIDE_A + 1), 5);
        // The next move of the form costs what it did.
        assert!(!again(&mut memory, false, 0, 0));
        memory.put(SIDE_A + 5, &[100, 0]);
        memory.put(MOVE_COST, &[10, 0]);
        super::super::super_saiyan::form_cost(&mut memory);
        discount(&mut memory, 0);
        assert_eq!(memory.word(MOVE_COST), 30);

        // A KI that does not cover both ends the form at the gathering turn, as at the end of any move.
        let mut memory = in_a_form(70);
        assert!(turn(&mut memory));
        assert_eq!((memory.word(SIDE_A + 5), memory.read(SIDE_A + 1)), (0, 80));
    }

    #[test]
    fn the_blow_of_a_special_attack_is_not_paid_again() {
        for enemy in [false, true] {
            let mut memory = battle(FLASH);
            let side = side_record(enemy);
            memory.put(ACTIVE, &[u8::from(enemy)]);
            assert!(turn(&mut memory));
            assert!(!again(&mut memory, enemy, 0, 4));
            // A special attack on the blow clears the side record's command; the end of the move takes the KI of the
            // fighter's record's, the charged move.
            memory.put(side + 0x12, &[0]);
            assert_eq!(paid_command(&memory, enemy), FLASH);
            memory.put(MOVE_COST, &[60, 0]);
            let command = paid_command(&memory, enemy);
            discount(&mut memory, command);
            assert_eq!(memory.word(MOVE_COST), 0);
        }
    }

    #[test]
    fn a_stun_or_a_fall_loses_the_charge() {
        let mut memory = battle(FLASH);
        turn(&mut memory);
        memory.put(SIDE_A + 0x19, &[0x81]);
        assert!(!again(&mut memory, false, 0, 0));
        assert_eq!(charged(&memory, false, 0x20), None, "stunned");
        memory.put(SIDE_A + 0x19, &[0]);
        assert!(!again(&mut memory, false, 0, 0));
        assert_eq!(memory.read(SIDE_A + 0x12), 0, "his own choice again");

        for enemy in [false, true] {
            let mut memory = battle(FLASH);
            memory.put(ACTIVE, &[u8::from(enemy)]);
            turn(&mut memory);
            let (record, offset) =
                if enemy { (ENEMIES + 0x40, 0x40) } else { (PARTY + 0x20, 0x20) };
            memory.put(record, &[0x80]);
            drop_fallen(&mut memory);
            memory.put(record, &[0xC0]);
            assert_eq!(charged(&memory, enemy, offset), None, "he fell");
        }
    }

    #[test]
    fn a_charge_follows_its_character_to_another_slot_and_ends_with_the_battle() {
        let mut memory = battle(FLASH);
        turn(&mut memory);
        // The game moves the members up when one is knocked out.
        memory.fighter(PARTY, 5, [800, 1000], [100, 200]);
        memory.put(PARTY + 0x1C, &[3]);
        memory.put(PARTY + 0x20, &[0]);
        drop_fallen(&mut memory);
        assert_eq!(charged(&memory, false, 0), Some(FLASH));
        new_battle(&mut memory);
        assert_eq!(charged(&memory, false, 0), None);
    }

    #[test]
    fn a_change_of_form_ends_only_the_charge_of_the_enemy_that_changes() {
        let mut memory = battle(FLASH);
        assert!(charges(&memory).is_none());
        put_back(&mut memory, None, 0);
        assert!(!marked(&memory), "nobody charged: nothing to put back");
        turn(&mut memory);
        for slot in [0, 2] {
            assert!(note(&mut memory, ENEMY | slot, 3, FLASH));
        }
        set_kind(&mut memory, RELEASES);
        let kept = charges(&memory);
        new_battle(&mut memory);
        put_back(&mut memory, kept.as_ref(), 2);
        assert_eq!(charged(&memory, false, 0x20), Some(FLASH), "the party's");
        assert_eq!(charged(&memory, true, 0), Some(FLASH), "another enemy's");
        assert_eq!(charged(&memory, true, 0x40), None, "the new form's");
        assert_eq!(entry(&memory, ENEMY).map(|(_, target, _)| target), Some(3));
        assert_eq!(kind(&memory), RELEASES, "the turn under way goes on");
    }

    #[test]
    fn endless_ki_is_not_paid_and_a_move_without_a_rule_changes_nothing() {
        let mut memory = battle(FLASH);
        memory.put(SIDE_A + 1, &[ENDLESS]);
        assert!(turn(&mut memory));
        assert_eq!(memory.word(SIDE_A + 5), 100);

        let mut memory = battle(3);
        let before = memory.clone();
        loaded(&mut memory, false);
        assert!(!turn(&mut memory));
        assert!(line(&memory, 1, 85).is_none());
        new_battle(&mut memory);
        drop_fallen(&mut memory);
        discount(&mut memory, 3);
        assert!(memory == before);
    }
}
