//! The player's choices that the battle hooks read: a marker and a byte of flags in the mod state block
//! (`super::state::ENEMY_CHOICE`, `docs/mods/state.md`). The host writes them from the screens (Options > Difficulty and
//! the Cheats) whenever work RAM says otherwise, as an event of the frame, so a replay carries them. Without the marker
//! (the power-on fill of work RAM, a run nobody changed anything in) every choice is at its default, and a run that keeps
//! the defaults writes nothing.

use super::state::{BLOCK, ENEMY_CHOICE, ENEMY_CHOICE_MARKER};
use ssd_oracle::{Ctx, HostEvent};

/// The bus address of the marker, and of the flags after it.
const MARKER_AT: u32 = BLOCK + ENEMY_CHOICE as u32;
const FLAGS_AT: u32 = MARKER_AT + 4;

/// Options > Difficulty, "Enemy levels" says "Original".
pub(super) const ORIGINAL_ENEMIES: u8 = 0x01;
/// Not a choice: the battle whose records were built last keeps the original's enemies (`scaling`).
pub(super) const ORIGINAL_HELD: u8 = 0x02;
/// Options > Difficulty, "Zeni from battles" (`battle_money`).
pub(super) const BATTLE_ZENI: u8 = 0x04;
/// Options > Difficulty, "Quick win" (`quick_win`).
pub(super) const QUICK_WIN: u8 = 0x08;
/// The cheat "Always drop" (`drops`).
pub(super) const ALWAYS_DROP: u8 = 0x10;
/// Not a choice: the battle just built is being won at once (`quick_win`).
pub(super) const QUICK_HELD: u8 = 0x20;
/// The rules that act in random battles alone: with one of them on `scaling` tells the two kinds of battle apart.
pub(super) const RANDOM_ONLY: u8 = BATTLE_ZENI | QUICK_WIN;
/// The flags the host writes; the others are the hooks' own.
const HOST: u8 = ORIGINAL_ENEMIES | BATTLE_ZENI | QUICK_WIN | ALWAYS_DROP;

/// What the screens say now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct BattleChoices {
    /// The enemies keep the original's levels, whatever a data pack makes of them.
    pub original_enemies: bool,
    /// A won random battle also pays zeni.
    pub battle_zeni: bool,
    /// A random battle against weak enemies is won at once.
    pub quick_win: bool,
    /// A won battle leaves everything its enemies can leave.
    pub always_drop: bool,
}

impl BattleChoices {
    fn flags(self) -> u8 {
        [
            (self.original_enemies, ORIGINAL_ENEMIES),
            (self.battle_zeni, BATTLE_ZENI),
            (self.quick_win, QUICK_WIN),
            (self.always_drop, ALWAYS_DROP),
        ]
        .into_iter()
        .filter(|&(on, _)| on)
        .fold(0, |flags, (_, bit)| flags | bit)
    }
}

/// The flags as `read` finds them, zero without the marker.
fn read_flags(read: impl Fn(u32) -> u8) -> u8 {
    let marked = (MARKER_AT..).zip(ENEMY_CHOICE_MARKER).all(|(at, byte)| read(at) == byte);
    if marked { read(FLAGS_AT) } else { 0 }
}

/// The flags in work RAM.
pub(super) fn flags(ctx: &Ctx<'_>) -> u8 {
    read_flags(|address| ctx.peek8(address))
}

/// Whether the flag `bit` is set.
pub(super) fn on(ctx: &Ctx<'_>, bit: u8) -> bool {
    flags(ctx) & bit != 0
}

/// Writes the flags back: only after a read that found one of them set, or a change of a hook's own flag to clear.
pub(super) fn set_flags(ctx: &mut Ctx<'_>, flags: u8) {
    ctx.write8(FLAGS_AT, flags);
}

/// The write that makes work RAM say what the screens say, if it says otherwise.
#[must_use]
pub fn battle_choices_event(wram: &[u8], choices: BattleChoices) -> Option<HostEvent> {
    let now = read_flags(|address| wram.get((address - 0x7E_0000) as usize).copied().unwrap_or(0));
    let wanted = choices.flags();
    (now & HOST != wanted).then(|| {
        let mut bytes = ENEMY_CHOICE_MARKER.to_vec();
        bytes.push((now & !HOST) | wanted);
        HostEvent::Wram { address: MARKER_AT, bytes }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(wram: &mut [u8], event: HostEvent) {
        let HostEvent::Wram { address, bytes } = event else { panic!("a write of work RAM") };
        let at = (address - 0x7E_0000) as usize;
        wram[at..at + bytes.len()].copy_from_slice(&bytes);
    }

    #[test]
    fn the_defaults_write_nothing_and_each_choice_is_written_once_and_taken_back() {
        for fill in [0x00, 0x55, 0xFF] {
            let mut wram = vec![fill; 0x2_0000];
            assert_eq!(battle_choices_event(&wram, BattleChoices::default()), None, "{fill:02X}");
            let one = BattleChoices { always_drop: true, ..Default::default() };
            let zeni = BattleChoices { battle_zeni: true, ..Default::default() };
            let quick = BattleChoices { quick_win: true, ..Default::default() };
            let all = BattleChoices {
                original_enemies: true,
                battle_zeni: true,
                quick_win: true,
                always_drop: true,
            };
            for choices in [one, zeni, quick, all, BattleChoices::default()] {
                let event = battle_choices_event(&wram, choices).expect("a change is written");
                apply(&mut wram, event);
                assert_eq!(battle_choices_event(&wram, choices), None, "written once");
            }
        }
    }

    #[test]
    fn a_change_leaves_the_flag_of_the_battle_under_way() {
        let mut wram = vec![0; 0x2_0000];
        let original = BattleChoices { original_enemies: true, ..Default::default() };
        let event = battle_choices_event(&wram, original).unwrap();
        apply(&mut wram, event);
        let at = (FLAGS_AT - 0x7E_0000) as usize;
        wram[at] |= ORIGINAL_HELD;
        let event = battle_choices_event(&wram, BattleChoices::default()).unwrap();
        apply(&mut wram, event);
        assert_eq!(wram[at], ORIGINAL_HELD);
    }
}
