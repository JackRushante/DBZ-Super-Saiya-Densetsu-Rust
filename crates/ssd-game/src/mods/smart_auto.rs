//! **Smart Auto** (the Gameplay option; Enhanced and Remastered only).
//!
//! The original's Auto already lets the strongest fighter pick first, gives them the strongest technique card and, with
//! none, their own symbol's card or the strongest one. Which technique a technique card plays is a rotation of the
//! unit's own (`03:8E7B`), often a weak one. With the option on, the routine takes instead the damaging move of the
//! command list with the largest attack factor that the fighter's KI pays (the dearer one of two alike). With no such
//! move the routine runs as in the original. Goku's choice of the Kaioken or the Spirit Bomb is made elsewhere
//! (`03:83FF`) and stays.
//!
//! The option is a byte of the options block ([`SMART_AUTO`]), written by the host as an event of the frame: replays
//! carry it, and a run without it is the original's.

use super::androids::{has_rule, ki_cost};
use crate::cheats::BLOCK;
use ssd_menus::cheats::{MARKER, MARKER_BYTES, SMART_AUTO};
use ssd_mod::tables::UNIT_ENDLESS_KI;
use ssd_oracle::{Ctx, HookAction, HookEntry, HookMode, ReturnKind};

/// `03:8E7B`: the choice of a party member's technique by itself (`Y` the record's offset in the party).
pub(super) const KEY: u32 = 0x03_8E7B;
/// The routine's `RTL`.
const DONE: u32 = 0x03_8EC7;

/// The party records.
const PARTY: u32 = 0x7E_0B00;
/// A record's flags are at 0; the unit, the KI, the move's slot and the character.
const UNIT: u32 = 0x01;
const KI: u32 = 0x05;
const MOVE: u32 = 0x12;
const CHARACTER: u32 = 0x1C;
/// The slot of the move the choice made.
const CHOSEN: u32 = 0x7E_0D83;
/// The direct page word and byte that hold the command list's pointer (`03:8752`).
const LIST: u32 = 0x7E_001A;
/// Bit 7: Goku fights with the Kaioken, which adds to the cost of his moves.
const KAIOKEN_ON: u32 = 0x7E_0C36;
const KAIOKEN_EXTRA: u16 = 10;
/// A blank slot; the Kaioken and the Spirit Bomb, which Auto chooses by its own rule; a move without damage.
const BLANK: u8 = 0xFF;
const SPECIAL: [u8; 2] = [0x33, 0x35];
const NO_DAMAGE: u8 = 0xFF;

/// A move of a command list.
#[derive(Clone, Copy)]
struct Move {
    slot: u8,
    factor: u8,
    cost: u16,
}

/// The slot of the strongest of `moves` whose cost `ki` pays (`None` for `ki` pays any cost).
fn strongest(moves: impl IntoIterator<Item = Move>, ki: Option<u16>) -> Option<u8> {
    moves
        .into_iter()
        .filter(|m| m.factor != NO_DAMAGE && ki.is_none_or(|ki| m.cost <= ki))
        .max_by_key(|m| (m.factor, m.cost))
        .map(|m| m.slot)
}

/// Whether the host wrote the option as on.
fn on(ctx: &Ctx<'_>) -> bool {
    let at = |offset: usize| ctx.peek8(BLOCK + offset as u32);
    MARKER_BYTES.iter().enumerate().all(|(k, &byte)| at(MARKER + k) == byte) && at(SMART_AUTO) == 1
}

/// The slot Smart Auto takes for the party record at `record`, if it has one it can pay.
fn pick(ctx: &Ctx<'_>, record: u32) -> Option<u8> {
    let unit = ctx.peek8(record + UNIT);
    let list = u32::from(ctx.peek16(LIST)) | u32::from(ctx.peek8(LIST + 2)) << 16;
    // `[N][N commands][N attributes][N words]`; slot 0 is the plain attack, and the low byte of a word is the factor.
    let slots = u32::from(ctx.peek8(list));
    let goku = ctx.peek8(record + CHARACTER) == 0 && ctx.peek8(KAIOKEN_ON) & 0x80 != 0;
    let extra = if goku { KAIOKEN_EXTRA } else { 0 };
    let moves = (1..slots).filter_map(|slot| {
        let command = ctx.peek8(list + 1 + slot);
        (command != BLANK && !SPECIAL.contains(&command)).then(|| Move {
            slot: slot as u8,
            factor: ctx.peek8(list + 1 + 2 * slots + 2 * slot),
            cost: u16::from(ki_cost(ctx, command)) + extra,
        })
    });
    let ki = (!has_rule(ctx, unit, UNIT_ENDLESS_KI)).then(|| ctx.peek16(record + KI));
    strongest(moves, ki)
}

fn wrapper(ctx: &mut Ctx<'_>) {
    let record = PARTY + u32::from(ctx.y());
    match on(ctx).then(|| pick(ctx, record)).flatten() {
        Some(slot) => {
            ctx.write8(CHOSEN, slot);
            ctx.write8(record + MOVE, slot);
            ctx.resume_at(DONE);
        }
        None => ctx.resume_at(KEY),
    }
}

/// The hook entry, a `Patch`.
pub(super) fn hook_entries() -> Vec<HookEntry> {
    vec![HookEntry {
        name: "mod_smart_auto".to_owned(),
        key: KEY,
        mode: HookMode::Patch,
        action: HookAction::Routine { func: wrapper, ret: ReturnKind::Rtl },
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

    fn moves() -> Vec<Move> {
        vec![
            Move { slot: 1, factor: 6, cost: 5 },
            Move { slot: 2, factor: 10, cost: 20 },
            Move { slot: 4, factor: NO_DAMAGE, cost: 1 },
            Move { slot: 5, factor: 24, cost: 40 },
            Move { slot: 6, factor: 24, cost: 60 },
        ]
    }

    #[test]
    fn the_strongest_move_the_ki_pays_is_taken() {
        assert_eq!(strongest(moves(), Some(100)), Some(6), "the dearer of two alike");
        assert_eq!(strongest(moves(), Some(59)), Some(5));
        assert_eq!(strongest(moves(), Some(39)), Some(2));
        assert_eq!(strongest(moves(), Some(4)), None, "never a move without damage");
        assert_eq!(strongest(moves(), None), Some(6), "endless KI");
    }

    #[test]
    fn the_entry_is_a_patch_at_the_choice() {
        assert_eq!(KEY, 0x03_8E7B);
        assert!(hook_entries().iter().all(|e| e.key == KEY && e.mode == HookMode::Patch));
    }
}
