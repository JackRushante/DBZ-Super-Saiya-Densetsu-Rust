//! "Load game" of the options' Game page: the way from power-on to the save of a slot. The host starts the machine
//! again, with the cartridge as it is, and [`Loader`] presses what a player presses on the title: Start, Continue, the slot
//! and Yes. The original loads the save itself, and the bag, the cheats and the options bind to it as after any Continue.
//! A chapter's session has no title (`crate::mods::chapter`): it is in its one save at once, or on the list of them.

use super::skin::{Kind, choice, title_cursor, title_runs};
use ssd_oracle::Joypad;

/// The frames a button is held, and the ones it is left alone after that: the title's screens fade in between two presses.
const PRESS: u16 = 4;
const REST: u16 = 20;
/// The way takes about 600 frames; past these the player goes on from what is on the screen.
const LONGEST: u16 = 3600;

/// The way to a slot, under way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Loader {
    slot: u8,
    frames: u16,
    /// The button pressed last, and the frames since its press began.
    pressed: Joypad,
    since: u16,
}

impl Loader {
    pub(super) fn new(slot: u8) -> Self {
        Self { slot, frames: 0, pressed: Joypad::default(), since: PRESS + REST }
    }

    /// The slot (0 to 2).
    pub(super) const fn slot(self) -> u8 {
        self.slot
    }

    /// The joypad of the next frame, as the player would hold it on the screen `kind` of work RAM.
    pub(super) fn pad(&mut self, kind: Option<Kind>, wram: &[u8]) -> Joypad {
        self.frames += 1;
        self.since = self.since.saturating_add(1);
        if self.since < PRESS {
            return self.pressed;
        }
        if self.since < PRESS + REST {
            return Joypad::default();
        }
        self.pressed = self.press(kind, wram);
        if self.pressed != Joypad::default() {
            self.since = 0;
        }
        self.pressed
    }

    /// The button the screen wants now, if any.
    fn press(self, kind: Option<Kind>, wram: &[u8]) -> Joypad {
        let a = Joypad { a: true, ..Joypad::default() };
        match kind {
            // New game, then Continue
            Some(Kind::Title) if title_cursor(wram) == 0 => {
                Joypad { right: true, ..Joypad::default() }
            }
            Some(Kind::Continue) if choice(wram) < self.slot => {
                Joypad { down: true, ..Joypad::default() }
            }
            Some(Kind::Continue) if choice(wram) > self.slot => {
                Joypad { up: true, ..Joypad::default() }
            }
            // Yes, then No
            Some(Kind::Load) if choice(wram) != 0 => Joypad { up: true, ..Joypad::default() },
            Some(Kind::Title | Kind::Continue | Kind::Load) => a,
            None if title_runs(wram) => Joypad { start: true, ..Joypad::default() },
            _ => Joypad::default(),
        }
    }

    /// Whether the way was lost: the player goes on from what is on the screen.
    pub(super) const fn lost(self) -> bool {
        self.frames > LONGEST
    }
}
