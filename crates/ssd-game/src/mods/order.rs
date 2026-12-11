//! Who acts next in a round, when a rule moves a fighter: the attacks with `first` (`docs/mods/tables.md`, "Attack
//! rules") and the forms that act last (`docs/mods/forms.md`). The game picks at `05:B20E`, called at [`KEY`]: the highest
//! card values, then the tie-break byte, then a coin of `rng_seed_a` (`docs/re/data/battle.md`). With a fighter in the
//! battle whom a rule moves, the pick is made here in the same way, among those whose turn may come soonest: the fighters
//! of a `first` move, then everyone else, then those who act last. A fighter who acts last does so even with a `first`
//! move. Two of a kind keep the order the game gives them. Without such a fighter the game picks.

use super::scene_ext::{Bus, Cpu};
use super::state::{ENEMY_SLOTS, PARTY_SLOTS, enemy_record, party_record};
use super::{drops, forms, moves};
use ssd_mod::tables::ATTACK_FIRST;
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind, RoutineFn};

/// `05:84DA`: the `JSL` that picks who acts next.
pub(super) const KEY: u32 = 0x05_84DA;
const PICKED_NEXT: u32 = 0x05_84DE;

const IN_BATTLE: u8 = 0x40;
const TIE: u32 = 0x0E;
const COMMAND: u32 = 0x12;
const CARD: u32 = 0x14;
const ROUND: u32 = 0x18;
const ACTED: u8 = 0x70;
/// `$00` to `$05`: what the pick leaves: the best card and tie-break byte, the enemies picked, the picks and the party's
/// fighters still to act.
const PICKED: u32 = 0x7E_0000;
const SEED_A: u32 = 0x7E_002F;

/// A fighter of the battle: whether an enemy, and his record's offset.
pub(super) type Fighter = (bool, u32);

fn may_act(bus: &impl Bus, (enemy, offset): Fighter) -> bool {
    let record = if enemy { enemy_record(0) } else { party_record(0) } + offset;
    let round = bus.read(record + ROUND);
    let waits = if enemy { round & ACTED != ACTED } else { round & 0x80 != 0 && round < 0xF0 };
    bus.read(record) & IN_BATTLE != 0 && waits
}

/// The fighters still to act whose move of this turn, the charged one included, is `first`.
fn first(bus: &impl Bus) -> Vec<Fighter> {
    let party = (0..PARTY_SLOTS).map(|slot| (false, slot * 0x20));
    let enemies = (0..ENEMY_SLOTS).map(|slot| (true, slot * 0x20));
    party
        .chain(enemies)
        .filter(|&(enemy, offset)| {
            if !may_act(bus, (enemy, offset)) {
                return false;
            }
            let record = if enemy { enemy_record(0) } else { party_record(0) } + offset;
            let command =
                moves::charged(bus, enemy, offset).unwrap_or_else(|| bus.read(record + COMMAND));
            moves::flags(bus, command) & ATTACK_FIRST != 0
        })
        .collect()
}

/// The fighters who act after everyone else: those of a form that acts last (`forms`), who are of the party.
fn last(bus: &impl Bus) -> Vec<Fighter> {
    forms::last(bus).into_iter().map(|offset| (false, offset)).collect()
}

/// The fighters of a `first` move and those who act last; `None` without either: the game picks.
pub(super) fn rules(bus: &impl Bus) -> Option<(Vec<Fighter>, Vec<Fighter>)> {
    let (first, last) = (first(bus), last(bus));
    (!first.is_empty() || !last.is_empty()).then_some((first, last))
}

/// The coin of two equal fighters: the game's `rng_next_a` (`00:82A3`) and bit 6 of the seed.
fn coin(bus: &mut impl Bus) -> bool {
    let seed = u16::from_le_bytes([bus.read(SEED_A), bus.read(SEED_A + 1)]);
    let [low, high] = seed.wrapping_mul(5).wrapping_add(0x11).to_le_bytes();
    bus.write(SEED_A, low);
    bus.write(SEED_A + 1, high);
    low & 0x40 != 0
}

/// Whether `values` beat `best` (which they then become): higher in order, or equal and the coin says so.
fn better(bus: &mut impl Bus, best: &mut [u8; 3], values: [u8; 3]) -> bool {
    let wins = match values.cmp(best) {
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Equal => coin(bus),
    };
    if wins {
        *best = values;
    }
    wins
}

/// The game's pick (`05:B20E`) without the fighters of `skip`: what it returns in `X` and `Y`, with `$00` to `$05` as it
/// leaves them. `ties` are the party's tie-break bytes, `y` the register it was entered with.
pub(super) fn pick(
    bus: &mut impl Bus,
    ties: &[u8; PARTY_SLOTS as usize],
    skip: impl Fn(Fighter) -> bool,
    y: u16,
) -> (u16, u16) {
    let mut best = [0_u8; 3];
    let (mut enemies, mut picked, mut counted) = (0_u8, 0_u8, 0_u8);
    let mut chosen = y;
    for slot in 0..PARTY_SLOTS {
        let (offset, record) = (slot * 0x20, party_record(slot));
        let round = bus.read(record + ROUND);
        if bus.read(record) & IN_BATTLE == 0 || round & 0x80 == 0 {
            continue;
        }
        counted += 1;
        if round >= 0xF0 || skip((false, offset)) {
            continue;
        }
        let values = [bus.read(record + CARD), bus.read(record + CARD + 1), ties[slot as usize]];
        if better(bus, &mut best, values) {
            chosen = offset as u16;
            picked += 1;
        }
    }
    let mut x = (PARTY_SLOTS * 0x20) as u16;
    if counted != 0 {
        for slot in 0..ENEMY_SLOTS {
            let (offset, record) = (slot * 0x20, enemy_record(slot));
            if !may_act(bus, (true, offset)) || skip((true, offset)) {
                continue;
            }
            let tie = bus.read(record + TIE);
            let values = [bus.read(record + CARD), bus.read(record + CARD + 1), tie];
            if better(bus, &mut best, values) {
                chosen = offset as u16;
                enemies += 1;
                picked += 1;
            }
        }
        x = (ENEMY_SLOTS * 0x20) as u16;
    }
    for (k, byte) in (0..).zip([best[0], best[1], best[2], enemies, picked, counted]) {
        bus.write(PICKED + k, byte);
    }
    (x, chosen)
}

/// The pick with rules: among the fighters of `first` who do not act last, else among everyone but those of `last`, else
/// among all.
pub(super) fn moved(
    bus: &mut impl Bus,
    ties: &[u8; PARTY_SLOTS as usize],
    first: &[Fighter],
    last: &[Fighter],
    y: u16,
) -> (u16, u16) {
    let soon = |fighter: &Fighter| first.contains(fighter) && !last.contains(fighter);
    if first.iter().any(soon) {
        let result = pick(bus, ties, |fighter| !soon(&fighter), y);
        if bus.read(PICKED + 4) != 0 {
            return result;
        }
    }
    let result = pick(bus, ties, |fighter| last.contains(&fighter), y);
    if bus.read(PICKED + 4) != 0 {
        return result;
    }
    pick(bus, ties, |_| false, y)
}

fn wrapper(ctx: &mut Ctx<'_>) {
    // Without an attack's rules or a form's in the image there is nobody to move.
    let Some((first, last)) = rules(&Cpu(&mut *ctx)) else {
        ctx.resume_at(KEY);
        return;
    };
    let ties = std::array::from_fn(|slot| drops::tie_of(ctx, slot as u32 * 0x20));
    let y = ctx.y();
    let (x, y) = moved(&mut Cpu(&mut *ctx), &ties, &first, &last, y);
    ctx.set_x(x);
    ctx.set_y(y);
    ctx.resume_at(PICKED_NEXT);
}

/// The hook entry, a `Patch`.
pub(super) fn hook_entries() -> Vec<HookEntry> {
    let func: RoutineFn = wrapper;
    vec![HookEntry {
        name: "mod_move_order".to_owned(),
        key: KEY,
        mode: HookMode::Patch,
        action: HookAction::Routine { func, ret: ReturnKind::Rtl },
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
    use super::super::cell::tests::Memory;
    use super::*;
    use ssd_mod::Family;

    const PARTY: u32 = 0x7E_0B00;
    const ENEMIES: u32 = 0x7E_0E00;
    const FIRST: u8 = 120;

    /// A fighter still to act, with the card's first value: the higher acts sooner.
    fn put(memory: &mut Memory, record: u32, card: u8, command: u8) {
        memory.fighter(record, 5, [100, 100], [10, 10]);
        memory.put(record + COMMAND, &[command]);
        memory.put(record + CARD, &[card, 0]);
        memory.put(record + ROUND, &[0x80]);
        memory.put(record + 0x1C, &[(record & 0xFF) as u8 / 0x20]);
    }

    /// `P0`, `P1`, `E0` and `E1` with cards 5, 4, 3 and 2; those named in `first` have chosen the `first` move.
    fn battle(first: &[&str]) -> Memory {
        let mut memory = Memory::default();
        memory.directory(&[(Family::AttackRules, u16::from(FIRST), &[ATTACK_FIRST, 0, 0, 0, 0])]);
        let fighters = [
            ("P0", PARTY, 5),
            ("P1", PARTY + 0x20, 4),
            ("E0", ENEMIES, 3),
            ("E1", ENEMIES + 0x20, 2),
        ];
        for (name, record, card) in fighters {
            put(&mut memory, record, card, if first.contains(&name) { FIRST } else { 0 });
        }
        memory
    }

    /// The order of a whole round: each pick, then the one picked has acted.
    fn round(memory: &mut Memory, last: &[Fighter]) -> Vec<String> {
        let mut names = Vec::new();
        for _ in 0..4 {
            let ties = [0; PARTY_SLOTS as usize];
            let firsts = first(memory);
            let (_, y) = if firsts.is_empty() && last.is_empty() {
                pick(memory, &ties, |_| false, 0xFFFF)
            } else {
                moved(memory, &ties, &firsts, last, 0xFFFF)
            };
            let enemy = memory.read(PICKED + 3) != 0;
            let record = if enemy { ENEMIES } else { PARTY } + u32::from(y);
            memory.put(record + ROUND, &[0xF0]);
            names.push(format!("{}{}", if enemy { 'E' } else { 'P' }, y / 0x20));
        }
        names
    }

    #[test]
    fn a_first_move_is_made_before_every_other_of_its_round() {
        assert_eq!(round(&mut battle(&[]), &[]), ["P0", "P1", "E0", "E1"]);
        assert_eq!(round(&mut battle(&["E1"]), &[]), ["E1", "P0", "P1", "E0"]);
        assert_eq!(round(&mut battle(&["P1"]), &[]), ["P1", "P0", "E0", "E1"]);
        // Two keep their order between them, of one side or of both.
        assert_eq!(round(&mut battle(&["E1", "P1"]), &[]), ["P1", "E1", "P0", "E0"]);
        assert_eq!(round(&mut battle(&["E1", "E0"]), &[]), ["E0", "E1", "P0", "P1"]);
    }

    #[test]
    fn who_acts_last_comes_after_everyone_even_with_a_first_move() {
        let last = [(false, 0)];
        assert_eq!(round(&mut battle(&["E1"]), &last), ["E1", "P1", "E0", "P0"]);
        assert_eq!(round(&mut battle(&["P0"]), &last), ["P1", "E0", "E1", "P0"]);
    }

    #[test]
    fn a_charging_fighter_is_as_first_as_his_charged_move() {
        let mut memory = battle(&[]);
        // P1 is charging the first move, whatever his record says this round.
        let [at, mark] =
            [moves::ENTRIES as u32, moves::MARK as u32].map(|k| super::super::state::BLOCK + k);
        memory.put(mark, &[b'C', 0]);
        memory.put(at, &[1, FIRST]);
        assert_eq!(first(&memory), [(false, 0x20)]);
    }

    #[test]
    fn the_hook_is_at_its_address_and_is_no_cheat_key() {
        let keys: Vec<u32> = hook_entries().iter().map(|entry| entry.key).collect();
        assert_eq!(keys, [0x05_84DA]);
        assert!(!crate::cheats::entry_points().contains(&KEY));
    }
}
