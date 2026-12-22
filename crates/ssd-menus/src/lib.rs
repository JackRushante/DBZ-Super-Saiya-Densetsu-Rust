//! The HD menus (`Enhanced` mode, milestone M4): the layout and palette of the approved design, the
//! draw lists the screens build, and the view they show. Pure Rust: no emulator, no egui, no ROM.
//!
//! The data flows one way. `ssd-game`'s `MenuProbe` reads the menu state from the game's memory
//! and joins it with [`Labels`] into a [`MenuView`]; [`nav`] keeps the HD cursors and says what a
//! key chose; [`screens::scene`] turns the view into a [`DrawList`]; `ssd-app` paints the list with
//! egui. The menu logic stays the original's: this crate only draws what the game's state says and
//! moves the HD cursors.

pub mod bag;
pub mod cheats;
mod controls_page;
pub mod draw;
pub mod language;
pub mod layout;
pub mod levels;
pub mod mods_state;
pub mod nav;
pub mod numbers;
pub mod options;
pub mod packs;
pub mod saveedit;
pub mod screens;
pub mod setup;
pub mod style;
pub mod ui_text;
pub mod view;

/// How many entries of one save slot a file beside the battery save keeps, the newest: the one of the save in the slot and
/// those of the saves before it. The file is written before `ssd.sav`, so a run cut short between the two leaves the
/// older save there, and the older save still finds its entry.
pub const KEPT_PER_SLOT: usize = 4;

/// Drops the oldest entries of `slot` (the first in `saves`) until it has [`KEPT_PER_SLOT`].
fn keep_newest<T>(saves: &mut Vec<T>, slot: u8, slot_of: impl Fn(&T) -> u8) {
    let count = saves.iter().filter(|saved| slot_of(saved) == slot).count();
    let mut surplus = count.saturating_sub(KEPT_PER_SLOT);
    saves.retain(|saved| {
        let drop = surplus > 0 && slot_of(saved) == slot;
        surplus -= usize::from(drop);
        !drop
    });
}

pub use draw::{Align, CardPart, Color, DrawList, Op, Rect};
pub use language::Language;
pub use nav::{Action, Entry, Key, Nav};
pub use style::Style;
pub use view::{
    CharacterLabel, CommandLabel, Growth, Labels, Member, MenuView, ObjectLabel, Picture, Screen,
    Selected, Slot, StatusLabels,
};
