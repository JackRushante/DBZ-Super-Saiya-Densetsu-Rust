//! The offer to put right the fighters of a loaded save who kept the battle power of a form
//! ([`crate::mods::kept_powers`]): one question over the map for all of them. "Restore" writes the game's memory, so the
//! save on the disk changes when the player saves; "Keep it" is remembered with the options of the save, which is not
//! asked about again; B leaves it for the next time the save is loaded.

use crate::mods::KeptPower;
use ssd_menus::Key;
use ssd_menus::options::Values;
use ssd_menus::screens::power::{PowerLine, PowerView};
use ssd_menus::view::Labels;

/// The key of "Keep it" among the options of a save.
const KEPT: &str = "power.kept";
/// The frames the map is free before the question comes up: the picture has faded in, and the button that loaded the save
/// is up again.
const SETTLE: u8 = 30;

/// The answers of the question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Answer {
    Restore,
    Keep,
    Later,
}

/// Whether the save the run is bound to is still to be looked at, and the question while it is up.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Offer {
    due: bool,
    settled: u8,
    pub(super) kept: Vec<KeptPower>,
    restore: bool,
}

impl Offer {
    /// A save was loaded, with the options `game`.
    pub(super) fn loaded(&mut self, game: &Values) {
        *self = Self { due: game.get(KEPT).is_none(), ..Self::default() };
    }

    /// Whether the fighters are to be looked at now, once a load: `free` says that the map is the player's this frame.
    pub(super) fn ready(&mut self, free: bool) -> bool {
        self.settled = if self.due && free { self.settled + 1 } else { 0 };
        let ready = self.settled == SETTLE;
        self.due &= !ready;
        ready
    }

    /// A key of the question: its cursor moves, or it is answered.
    pub(super) fn key(&mut self, key: Key) -> Option<Answer> {
        match key {
            Key::Left | Key::Right => {
                self.restore = !self.restore;
                None
            }
            Key::Confirm => Some(if self.restore { Answer::Restore } else { Answer::Keep }),
            Key::Cancel => Some(Answer::Later),
            _ => None,
        }
    }

    pub(super) fn view(&self, labels: &Labels) -> PowerView {
        let name = |id: u8| labels.characters.get(usize::from(id)).map(|label| label.name.clone());
        let lines = self.kept.iter().map(|kept| PowerLine {
            name: name(kept.character).unwrap_or_else(|| "?".to_owned()),
            now: kept.now,
            after: kept.after,
        });
        PowerView { lines: lines.collect(), restore: self.restore }
    }
}

/// "Keep it", in the options `game` of a save.
pub(super) fn remember(game: &mut Values) {
    game.set(KEPT, 1);
}
