//! The Data packs screen's model (M10, batch 5b): the installed packs and the set the run uses, the chapters the packs offer,
//! and the request the screen makes when the player applies the set or starts a chapter. Pure data: `ssd-app` reads the
//! packs and fills a [`Catalog`]; the menu driver keeps the list as the player changes it.

/// One installed pack, as the screen lists it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PackInfo {
    /// The pack's id, which `mods.toml` names; empty when its manifest cannot be read.
    pub id: String,
    /// The pack's name, or its file name when its manifest cannot be read.
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    /// What the pack needs: "nothing", or the packs it depends on with their versions.
    pub needs: String,
    /// The pack's size in bytes.
    pub size: u64,
    /// Whether the pack is in the set the run uses.
    pub on: bool,
    /// Why the pack cannot be used (its checks refuse it): such a pack stays off.
    pub refusal: Option<String>,
    /// The chapters the pack offers, in the order of its file.
    pub chapters: Vec<ChapterInfo>,
}

/// One chapter a pack offers.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChapterInfo {
    /// The chapter's id, which `--chapter` names.
    pub id: String,
    pub name: String,
    pub description: String,
    /// Whether the chapter waits for the game to be completed (`needs_completed`).
    pub waits: bool,
    /// Whether the chapter has a save of its own, which it continues from: the levels are not asked again.
    pub started: bool,
    /// Whether the chapter was completed (its own `completed` file): it has a tick, and "Start again".
    pub completed: bool,
    /// The chapter that must be completed before this one is offered (`needs_chapter`).
    pub needs: Option<String>,
    /// The chapter's own save and its mod state, if it has one, as the run found them: another start can take its levels
    /// from it. Only read.
    pub save: Option<MainSaves>,
}

/// A battery save and the mod state beside it, as the files hold them: the main game's, whose slots a chapter can take its
/// levels from in a run whose own save is not the main game's (a chapter session), or a chapter's. Only read.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MainSaves {
    /// `saves/ssd.sav`.
    pub sram: Vec<u8>,
    /// `saves/ssd.mods`, when there is one.
    pub mods: Option<Vec<u8>>,
}

/// What the Data packs screen lists, as the run found it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Catalog {
    /// Every installed pack: the packs of the run's set first, in the set's order, then the others.
    pub packs: Vec<PackInfo>,
    /// Whether the game was completed (the `completed` file of the saves): the chapters that wait are open.
    pub completed: bool,
    /// The name of the chapter this run plays (a chapter session), which the Chapters part answers with "Main game".
    pub playing: Option<String>,
    /// A line for the screen's foot: why the run's set is not in use, or why a change was refused.
    pub notice: Option<String>,
    /// The main game's save, if it has one. A run of the main game shows its own save instead, as it is now.
    pub main_saves: Option<MainSaves>,
}

/// A pack of the list as the player leaves it: its place in [`Catalog::packs`] and whether it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Listed {
    pub pack: usize,
    pub on: bool,
}

/// Where a chapter's start takes the party's levels from, when it is not a new start. Its text is the value of
/// `--chapter-from`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LevelsFrom {
    /// Slot 0 to 2 of the main game's save; the text counts them from 1.
    Slot(u8),
    /// The save of the chapter with this id.
    Chapter(String),
}

impl std::fmt::Display for LevelsFrom {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Slot(slot) => write!(f, "{}", slot + 1),
            Self::Chapter(id) => f.write_str(id),
        }
    }
}

impl std::str::FromStr for LevelsFrom {
    type Err = String;

    /// A number is a slot (1 to 3); anything else with a letter or `_` in it is a chapter's id (1 to 32 of a-z, 0-9
    /// and _), which also keeps it a plain folder name.
    fn from_str(text: &str) -> Result<Self, String> {
        let id = (1..=32).contains(&text.len())
            && text.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
        match text.parse::<u32>() {
            Ok(number @ 1..=3) => Ok(Self::Slot(number as u8 - 1)),
            Err(_) if id && !text.bytes().all(|b| b.is_ascii_digit()) => {
                Ok(Self::Chapter(text.to_owned()))
            }
            _ => Err(format!("`{text}` is not a slot (1 to 3) or a chapter's id")),
        }
    }
}

/// What the screen asks the host to do once the player has chosen it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// Apply the set: these packs' ids, in their load order. The game restarts to the title with them.
    Apply(Vec<String>),
    /// Start the chapter with this id: the game restarts into its own saves. A chapter without a save takes its party's
    /// levels `from` a slot of the main save or a chapter's save, or starts anew (`None`). With `again` its save, if it
    /// has one, is replaced by such a start. `apply` is the set to apply first, as [`Request::Apply`] gives it, when the
    /// chapter is chosen while the list is not the set in use: one restart does both.
    Chapter { id: String, from: Option<LevelsFrom>, again: bool, apply: Option<Vec<String>> },
    /// Back to the main game: the game restarts into the main saves.
    Main,
    /// Install a pack: the host opens the file picker, copies the pack chosen into the mods folder and gives the screen its
    /// line (the run goes on).
    Install,
    /// Uninstall a pack: the host removes its file and installed files and gives the screen the list without it (the run
    /// goes on). `id` is empty for a pack whose manifest cannot be read, and `name` is then its file's name. `used`: the
    /// run has the pack loaded.
    Uninstall { id: String, name: String, used: bool },
}

#[cfg(test)]
mod tests {
    use super::LevelsFrom;

    #[test]
    fn the_levels_come_from_a_slot_counted_from_1_or_from_a_chapter_by_its_id() {
        for (text, from) in [
            ("1", LevelsFrom::Slot(0)),
            ("3", LevelsFrom::Slot(2)),
            ("trunks", LevelsFrom::Chapter("trunks".to_owned())),
            ("part_2", LevelsFrom::Chapter("part_2".to_owned())),
        ] {
            assert_eq!(text.parse(), Ok(from.clone()), "{text}");
            assert_eq!(from.to_string(), text, "and back");
        }
        let long = "a".repeat(33);
        for text in ["0", "4", "256", "", "Trunks", "../saves", long.as_str()] {
            assert!(text.parse::<LevelsFrom>().is_err(), "{text}");
        }
    }
}
