//! The Game page: loading another save and starting the game again without going through the title or the desktop. Where
//! the platform has the setup to open (Android; see [`super::offer_setup`]) it also has the mode and the HD pack, which
//! the setup screens change: a button restarts the game into the setup page, and the two lines say what is now. There the
//! touch MENU has the restart.

use super::{Kind, Opens, RowDef, Source};

const LOAD: RowDef = RowDef {
    key: "game.load",
    label: "Load game",
    group: "Game",
    help: "Go on from the game saved in a slot, as Continue on the title does. What you have not saved is lost.",
    kind: Kind::Button("Load..."),
    source: Source::Opens(Opens::Load),
};

/// The rows of the page.
pub const ROWS: &[RowDef] = &[
    LOAD,
    RowDef {
        key: "game.restart",
        label: "Restart game",
        group: "Game",
        help: "Start the game again, for a change that needs it, such as a new HD pack. What you have not saved is lost.",
        kind: Kind::Button("Restart..."),
        source: Source::Opens(Opens::Restart),
    },
];

/// The rows of the page where the platform has the setup.
pub const ROWS_WITH_SETUP: &[RowDef] = &[
    RowDef {
        key: "game.mode",
        label: "Current mode",
        group: "Mode",
        help: "The mode the game starts in.",
        kind: Kind::Info,
        source: Source::Info,
    },
    RowDef {
        key: "game.change_mode",
        label: "Change mode",
        group: "Mode",
        help: "Choose Classic or Enhanced. The game restarts into the choice; your saves stay.",
        kind: Kind::Button("Change..."),
        source: Source::Opens(Opens::Mode),
    },
    RowDef {
        key: "game.pack",
        label: "HD pack",
        group: "HD pack",
        help: "The art pack the Enhanced mode draws from.",
        kind: Kind::Info,
        source: Source::Info,
    },
    RowDef {
        key: "game.install_pack",
        label: "Install the HD pack",
        group: "HD pack",
        help: "Pick hd-pack.zip to install or update the art (about 0.9 GB). The game restarts into the install.",
        kind: Kind::Button("Install..."),
        source: Source::Opens(Opens::Pack),
    },
    LOAD,
];

/// A line under the rows, where the platform has the setup.
pub const NOTE_OF_SETUP: Option<&str> =
    Some("The game restarts when a button here opens the setup.");

/// The text of the read-only row `key`.
#[must_use]
pub fn info_text(key: &str) -> String {
    let info = super::GAME_INFO.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match key {
        "game.mode" => info.0.clone(),
        "game.pack" => info.1.clone(),
        _ => String::new(),
    }
}
