//! The HD menus in the window (Enhanced mode). The menu driver of `ssd-game` decides what the HD
//! shows and which presses the original menu gets; `ssd-menus` draws the screen as a draw list, and
//! this layer paints it with egui over the game's frame area. The menu logic stays the original's.
//!
//! The names and texts come from the catalogue; the pictures of the objects are decoded from the
//! cached ROM the first time they are drawn and kept as egui textures for the run. The field as it
//! was when the menu opened is kept too: it is the backdrop the HD paints behind its windows.

use crate::canvas::GameView;
use crate::filter::{self, Shape};
use crate::paths;
use crate::saves::Beside;
use crate::theme;
use anyhow::Context;
use ssd_catalogue::{Catalogue, Portrait, RomView, face_portrait, object_portrait, pack_portrait};
use ssd_game::Ruleset;
use ssd_game::cheats::BLOCK;
use ssd_game::data as d;
use ssd_game::menu::driver::{Binding, Curtain, Driver, Frame as HdFrame};
use ssd_game::menu::{SAVE_LIST_STEP, SAVE_SCREEN};
use ssd_hd::world::{SharedHd, WideFrame, WideRun};
use ssd_menus::bag::Sidecar;
use ssd_menus::cheats::{CheatSidecar, MARKER, MARKER_BYTES, SUSPENDED};
use ssd_menus::layout::{self, palette};
use ssd_menus::mods_state::ModsSidecar;
use ssd_menus::options::{SlotOptions, Values, video};
use ssd_menus::saveedit::Sidecars;
use ssd_menus::screens::SlotList;
use ssd_menus::{CardPart, Color, DrawList, Key, Language, Op, Picture, Rect};
use ssd_mod::home::Moved;
use ssd_oracle::{Frame, FrameLog, Joypad};
use std::collections::HashMap;
use std::path::PathBuf;

/// The sidecar file of the bags, beside the battery save.
const SIDECAR: &str = "ssd.bag";
/// The sidecar file of the cheats of the save slots, beside the bags.
const CHEATS_SIDECAR: &str = "ssd.cheats";
/// The sidecar file of the mod state of the save slots (the extended flags and the high parts), beside the bags.
const MODS_SIDECAR: &str = "ssd.mods";
/// The gate of the cheats in work RAM: the suspended byte of the cheat block (nonzero while a scripted fight
/// has the battle cheats off).
const GATE: usize = (BLOCK - 0x7E_0000) as usize + SUSPENDED;
/// Where the block's marker starts in work RAM: before a run writes the block, the power-on fill is no gate.
const BLOCK_MARKER: usize = (BLOCK - 0x7E_0000) as usize + MARKER;
/// The frames a notice of the cheats stays on the field: about two seconds of the game's sixty.
const NOTICE_FRAMES: u32 = 120;
/// The notices: a scripted fight suspends the battle cheats, and the map brings them back.
const OFF_NOTICE: &str = "Cheats off for this fight";
const ON_NOTICE: &str = "Cheats back on";

/// The notices of the cheats on the field, from the gate of the cheat block: one comes when a scripted fight
/// suspends the battle cheats, and one when the map brings them back. A notice stays for [`NOTICE_FRAMES`]
/// frames. A gate that stays up through a fight shows its notice once.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CheatNotice {
    /// Whether the battle cheats were suspended at the last frame.
    suspended: bool,
    /// The notice showing, with the frames it has left.
    shown: Option<(&'static str, u32)>,
}

impl CheatNotice {
    /// Moves the notice on by one frame of `wram`.
    pub fn note(&mut self, wram: &[u8]) {
        let live =
            wram.get(BLOCK_MARKER..BLOCK_MARKER + MARKER_BYTES.len()) == Some(&MARKER_BYTES[..]);
        let suspended = live && wram.get(GATE).is_some_and(|&gate| gate != 0);
        if suspended != self.suspended {
            self.shown = Some((if suspended { OFF_NOTICE } else { ON_NOTICE }, NOTICE_FRAMES));
        }
        self.suspended = suspended;
        if let Some((_, frames)) = self.shown.as_mut() {
            *frames = frames.saturating_sub(1);
            if *frames == 0 {
                self.shown = None;
            }
        }
    }

    /// The text of the notice showing, if one is.
    #[must_use]
    pub fn text(&self) -> Option<&'static str> {
        self.shown.map(|(text, _)| text)
    }
}

/// The frames a note of the app stays on the screen: about eight seconds of the game's sixty.
const NOTE_FRAMES: u32 = 480;
/// The notes of a pack's update: a chapter's party was put back on its start, and a state made with other data packs
/// (or an older version of their data) was not loaded.
pub const MOVED_NOTE: [&str; 2] = ["The chapter was updated.", "The party is back at its start."];
pub const SLOT_STATE_NOTE: [&str; 2] =
    ["Not loaded: this state is from", "another version of the data packs."];
/// "Load game" while a replay plays or records (the machine is the replay's), and when the save file could not be written
/// first (the game goes on, so that nothing saved is lost).
pub const REPLAY_LOAD_NOTE: [&str; 2] = ["Not loaded: a replay", "is playing or recording."];
pub const UNSAVED_LOAD_NOTE: [&str; 2] = ["Not loaded: the save file", "could not be written."];
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub const KEPT_STATE_NOTE: [&str; 2] =
    ["The data packs were updated:", "the game goes on from your save."];
/// The note of a chapter's end: the game goes back into the chapter's save, and this says how to leave it.
pub const CHAPTER_DONE_NOTE: [&str; 2] =
    ["Chapter completed! To leave it:", "Data packs, then Main game."];
/// The note of `chapter.complete`: the party stays on the field.
pub const CHAPTER_ROAM_NOTE: [&str; 2] = ["Chapter completed!", "Explore freely, then save."];

/// When a note's time starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NoteStart {
    AtOnce,
    /// From the first frame on this map.
    OnMap(u8),
    /// Once the game has gone through its boot (the title's work RAM), on the field after it.
    AfterRestart,
    /// The boot was seen: on the field.
    OnField,
}

/// A note of the app over the game, two lines. One that waits for a map starts its time when the game is on that map,
/// so that the title does not use it up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostNote {
    lines: [&'static str; 2],
    frames: u32,
    start: NoteStart,
}

impl HostNote {
    /// The note of `lines`, from the next frame on the field of a loaded game.
    #[must_use]
    pub fn on_field(lines: [&'static str; 2]) -> Self {
        Self { lines, frames: NOTE_FRAMES, start: NoteStart::OnField }
    }

    /// The note of `lines`, from the first frame on `map`, or at once.
    #[must_use]
    pub fn new(lines: [&'static str; 2], map: Option<u8>) -> Self {
        let start = map.map_or(NoteStart::AtOnce, NoteStart::OnMap);
        Self { lines, frames: NOTE_FRAMES, start }
    }

    /// The note of `lines`, from the first frame on the field after the game's next boot.
    #[must_use]
    pub fn after_restart(lines: [&'static str; 2]) -> Self {
        Self { lines, frames: NOTE_FRAMES, start: NoteStart::AfterRestart }
    }

    /// The lines to draw over the frame of `wram`.
    #[must_use]
    pub fn shown(&self, wram: &[u8]) -> Option<[&'static str; 2]> {
        let byte = |address: u32| wram.get((address - 0x7E_0000) as usize).copied();
        let there = match self.start {
            NoteStart::AtOnce => true,
            NoteStart::OnMap(map) => byte(d::MAP_ID) == Some(map),
            NoteStart::AfterRestart => false,
            // The field's mode is 0, and a loaded game has a party.
            NoteStart::OnField => {
                byte(d::GAME_MODE) == Some(0)
                    && wram.get(TITLE_PARTY_COUNT).is_some_and(|&count| count != 0)
            }
        };
        (self.frames > 0 && there).then_some(self.lines)
    }

    /// Moves the note on by one frame of `wram`: only a frame that shows it counts.
    pub fn tick(&mut self, wram: &[u8]) {
        if self.start == NoteStart::AfterRestart && on_title(wram) {
            self.start = NoteStart::OnField;
        }
        if self.shown(wram).is_some() {
            self.frames -= 1;
        }
    }
}

/// The entries of the sidecar files of the slots that moved, taken to their new checksum words.
fn follow_moved(sidecars: &mut Sidecars<'_>, moved: &[Moved]) {
    for slot in moved {
        sidecars.follow(slot.slot, slot.old, slot.new);
    }
}

/// [`follow_moved`] on the sidecar files beside the battery save: each file that is there is written again. A run that
/// does not persist writes none.
///
/// # Errors
///
/// A file cannot be read or written.
pub fn follow_moved_files(moved: &[Moved]) -> anyhow::Result<()> {
    let mut bags = read_sidecar()?;
    let mut cheats = read_cheats_sidecar()?;
    let mut mods = read_mods_sidecar()?;
    let mut options = crate::options::read_slots()?;
    let mut sidecars =
        Sidecars { bags: &mut bags, cheats: &mut cheats, mods: &mut mods, options: &mut options };
    follow_moved(&mut sidecars, moved);
    if sidecar_path().exists() {
        write_beside(&sidecar_path(), &bags.to_bytes())?;
    }
    if cheats_sidecar_path().exists() {
        write_beside(&cheats_sidecar_path(), &cheats.to_bytes())?;
    }
    if mods_sidecar_path().exists() {
        write_beside(&mods_sidecar_path(), &mods.to_bytes())?;
    }
    if options != SlotOptions::empty() {
        crate::options::write_slots(&options)?;
    }
    Ok(())
}

/// The game mode of the title's "Which slot?" list (the Continue's slot list).
const TITLE_SLOTS_MODE: u8 = 0x0E;

/// The save-slot list the original shows, from work RAM: the title's Continue list by the game mode, and the Save's
/// slot list by the menu's screen and step. Other steps of the Save (its question and its completion) show none.
#[must_use]
pub fn slot_list(wram: &[u8]) -> Option<SlotList> {
    let byte = |address: u32| wram.get((address - 0x7E_0000) as usize).copied();
    if byte(d::GAME_MODE) == Some(TITLE_SLOTS_MODE) {
        return Some(SlotList::Continue);
    }
    (byte(d::MENU_SCREEN) == Some(SAVE_SCREEN) && byte(d::MENU_STEP) == Some(SAVE_LIST_STEP))
        .then_some(SlotList::Save)
}

/// The rect the picture of `aspect` takes in `area`: as large as fits, in the middle.
fn picture_in(area: egui::Rect, aspect: video::Aspect) -> egui::Rect {
    let ratio = match aspect {
        video::Aspect::Original => 256.0 * 8.0 / 7.0 / ORIGINAL_LINES,
        video::Aspect::Wide | video::Aspect::Fill => 16.0 / 9.0,
    };
    let width = area.width().min(area.height() * ratio);
    egui::Rect::from_center_size(area.center(), egui::vec2(width, width / ratio))
}

/// Whether a battery save holds at least one game (a good slot, or one the backup restores).
fn holds_a_game(sram: &[u8]) -> bool {
    ssd_save::SaveFile::from_bytes(sram).is_ok_and(|file| {
        (0..ssd_save::SLOT_COUNT).any(|slot| {
            matches!(
                file.status(slot),
                Ok(ssd_save::SlotStatus::Good | ssd_save::SlotStatus::FromBackup)
            )
        })
    })
}

/// The HD layer of a run: the menu driver, with the names it shows and the textures it paints, and
/// the 16:9 view of the game's frames the menus are drawn over.
pub struct Hd {
    driver: Driver,
    art: Art,
    wide: WideRun,
    /// The cheats' notices on the field.
    notice: CheatNotice,
    /// The app's own note over the game, while one shows.
    note: Option<HostNote>,
    /// The scouter's readings the picture shows.
    scouter: std::cell::Cell<ssd_game::mods::ScouterWatch>,
    /// The names and texts of the menus in English, as the catalogue has them: a translation is made from them.
    labels: ssd_menus::Labels,
    /// The cast of the chapter session, laid over the labels and over their translations.
    cast: Vec<ssd_mod::ImageCast>,
    /// The language the PC file held when it was last seen: a change of the Options' row is measured from it, so
    /// another row's change does not undo `--lang`.
    language_saved: Option<Language>,
    /// Whether the cards show western digits, as the drawing was last told (the Accessibility page's row).
    card_numbers: bool,
    /// An HD screen covers the original's at the last frame: the frame is not the field a menu opens over.
    covered: bool,
    /// The translation of the game's text in use (`None`: English), and the shops of the run's data packs: for the
    /// words of the HD screens over the original.
    table: Option<std::sync::Arc<ssd_catalogue::translation::Translation>>,
    shops: Vec<ssd_game::mods::PackShop>,
    /// The menus' words in the language of the text (`None`: English).
    ui_text: Option<std::sync::Arc<ssd_menus::ui_text::UiText>>,
    /// The canonical ROM: the names a translation draws over the tile maps are read from it.
    rom: std::sync::Arc<[u8]>,
    /// The save editor, while it is open (the title's Select opens it, see [`Hd::key`]).
    editor: Option<ssd_menus::saveedit::Editor>,
    /// Select was pressed on the title: the editor opens at the next frame, which has the cartridge save.
    editor_wanted: bool,
    /// Whether the editor may open: not while a replay plays or records (the cartridge save is the replay's). The Data
    /// packs over the game wait for the same: what they start restarts the run.
    editor_allowed: bool,
    /// The run plays a chapter: its title only passes by while the game reloads, and offers nothing.
    chapter_session: bool,
    /// The level cap of the enabled packs (see [`Hd::set_level_cap`]).
    level_cap: Option<u16>,
}

/// Change a setting outside the Options screen. Without the HD menus the file is the only copy.
pub fn updated_settings(hd: Option<&mut Hd>, update: impl Fn(&mut Values)) -> Values {
    if let Some(hd) = hd {
        return hd.driver.update_pc_options(update).clone();
    }
    let mut values = crate::options::read_settings().unwrap_or_default();
    update(&mut values);
    values
}

/// The game mode the boot code sets before it calls the title routine, which runs inside the boot code until the player starts
/// (`docs/re/data/title-chapters.md`, "Boot"): the mode stays `$87` for the whole title, with no party yet (the first record's flags
/// and the party size at `$01BB` are zero, as the boot code clears them), and the main loop changes it as soon as the title returns.
const TITLE_MODE: u8 = 0x87;
const TITLE_PARTY_FLAGS: usize = 0x0B00;
const TITLE_PARTY_COUNT: usize = 0x01BB;
/// The flag the Start handler at `00:A9A5` tests is zero during the demo and nonzero on the title itself.
const TITLE_SHOWN: usize = 0x007C;

/// Whether the title screen is what the game runs: the title's mode and no party.
#[must_use]
pub fn on_title(wram: &[u8]) -> bool {
    let byte = |at: usize| wram.get(at).copied();
    byte((d::GAME_MODE - 0x7E_0000) as usize) == Some(TITLE_MODE)
        && byte(TITLE_PARTY_FLAGS) == Some(0)
        && byte(TITLE_PARTY_COUNT) == Some(0)
}

/// The editor's key of an HD key (the Start button arrives as [`Hd::close_menu`]).
fn editor_key(key: Key) -> Option<ssd_menus::saveedit::Key> {
    use ssd_menus::saveedit::Key as E;
    Some(match key {
        Key::Up => E::Up,
        Key::Down => E::Down,
        Key::Left => E::Left,
        Key::Right => E::Right,
        Key::Confirm => E::A,
        Key::Cancel => E::B,
        Key::Tab => E::R,
        Key::TabBack => E::L,
        Key::ResetPage => E::Y,
        Key::Apply => E::X,
        Key::ResetAll => return None,
    })
}

/// A unit the packs give a face of its own is portrayed by it in a battle, not by its cast slot's face (as the
/// game's own portraits are, `ssd_game::mods`).
fn own_faces(labels: &mut ssd_menus::Labels, faces: &[ssd_mod::FaceArt]) {
    labels.unit_faces.retain(|&(unit, _)| !faces.iter().any(|face| face.id == u16::from(unit)));
}

impl Hd {
    /// The HD layer for the canonical ROM `rom`: its catalogue gives the names and texts, the bag (of the
    /// ruleset's rules) binds to the saves with the sidecar file of the saves directory, and the cheats of the
    /// ruleset are kept in their sidecar file the same way. The mod state of the saves is kept in its own file.
    ///
    /// # Errors
    ///
    /// The catalogue cannot be read from the ROM (it is not the canonical image), or a sidecar file
    /// exists and cannot be read.
    pub fn new(rom: &[u8], ruleset: Ruleset) -> anyhow::Result<Self> {
        let catalogue = Catalogue::from_rom(rom)?;
        log_missing_files();
        let sidecar = read_sidecar()?;
        let (faces, mut cast) = crate::hd_art::pack_faces_and_cast();
        let objects = crate::packs::objects();
        let originals = ssd_catalogue::with_pack_commands(
            ssd_catalogue::menu_labels(&catalogue),
            &crate::hd_art::pack_commands(),
        );
        let mut labels = ssd_catalogue::with_pack_objects(originals, &objects);
        // A cast unit the chapter gives no row is an original one, with its class.
        for entry in &mut cast {
            let unit = entry.slot.unit;
            let original = || catalogue.enemies.iter().find(|enemy| enemy.id == unit);
            entry.class = entry.class.or_else(|| original().map(|enemy| enemy.unknown_00));
        }
        ssd_catalogue::apply_cast(&mut labels, &cast, |_| None);
        own_faces(&mut labels, &faces);
        labels.launch_failed = ssd_catalogue::launch_failed_line(rom);
        let driver = Driver::with_bag(labels.clone(), ruleset.bag(), sidecar);
        let driver =
            if ruleset.cheats() { driver.with_cheats(read_cheats_sidecar()?) } else { driver };
        // Read whatever the ruleset: a Save writes the file either way, and a driver without the entries would
        // write the file with the one slot's entry only.
        let driver = driver.with_mods(read_mods_sidecar()?);
        // The data packs the Data packs screen lists (empty outside an Enhanced run).
        let driver = driver.with_packs(crate::packs::catalog());
        let given = crate::hd_art::pack_commands();
        let shops = ssd_game::mods::pack_shops(&given.shops);
        let shops = ssd_game::mods::with_shop_lines(shops, &given.shop_lines);
        let driver = driver.with_shops(shops.clone());
        let driver =
            driver.with_options(crate::options::read_slots()?, crate::options::read_settings()?);
        let language_saved = Language::from_values(&driver.options().pc);
        let language = crate::lang::effective(&driver.options().pc);
        let mut hd = Self {
            driver,
            art: Art {
                rom: rom.to_vec(),
                objects: objects
                    .into_iter()
                    .map(|object| (object.row.id, object.picture))
                    .collect(),
                pack: crate::hd_art::pack(rom),
                cards: card_art(
                    crate::hd_art::pack(rom).as_ref().map(|pack| pack.dir.as_path()),
                    rom,
                ),
                card_textures: HashMap::new(),
                symbol_textures: HashMap::new(),
                hand_textures: HashMap::new(),
                textures: HashMap::new(),
                faces,
                field: None,
                shape: Shape::default(),
                backdrop: None,
            },
            wide: {
                let mut wide = WideRun::new(&crate::hd_art::world(rom));
                wide.set_art(crate::hd_art::pack(rom));
                wide.set_stills(crate::hd_art::stills());
                wide.set_font(crate::hd_art::font(rom));
                wide
            },
            notice: CheatNotice::default(),
            note: None,
            scouter: std::cell::Cell::default(),
            labels,
            cast,
            language_saved,
            card_numbers: false,
            covered: false,
            table: None,
            shops,
            ui_text: None,
            rom: std::sync::Arc::from(rom),
            editor: None,
            editor_wanted: false,
            editor_allowed: true,
            chapter_session: crate::packs::catalog().playing.is_some(),
            level_cap: None,
        };
        hd.set_aspect(video::aspect(&hd.driver.options().pc));
        hd.set_language(language);
        hd.apply_card_numbers();
        // A chapter's save with a party put back on its start: the slots' entries follow (a run that persists has
        // written them so already), and the player is told.
        if let Some(returned) = crate::chapter::returned() {
            follow_moved(&mut hd.driver.sidecars_mut(), &returned.slots);
            hd.note = Some(HostNote::new(MOVED_NOTE, Some(returned.map)));
        }
        Ok(hd)
    }

    /// Tells the drawing of the cards (the menus' and the battle's) what the Accessibility page says of their
    /// numbers, when that has changed.
    fn apply_card_numbers(&mut self) {
        let on = ssd_menus::options::accessibility::western_card_numbers(&self.driver.options().pc);
        // (the font is shared by the runs of a process: it is told each time)
        let font = crate::hd_art::font(&self.rom);
        if let Some(font) = &font {
            font.set_western_card_numbers(on);
        }
        if std::mem::replace(&mut self.card_numbers, on) != on {
            self.art.set_western_card_numbers(on);
            // The pictures kept are drawn again
            self.wide.set_font(font);
        }
    }

    /// Draws the game's text in `language` from the next frame on.
    pub fn set_language(&mut self, language: Language) {
        let table = crate::lang::translation(language);
        let mut labels = match &table {
            Some(table) => ssd_catalogue::translated_labels(&self.labels, table),
            None => self.labels.clone(),
        };
        // The translation's words are for the original characters: a cast slot keeps the cast's name.
        ssd_catalogue::apply_cast(&mut labels, &self.cast, |_| None);
        own_faces(&mut labels, &self.art.faces);
        self.driver.set_labels(labels);
        self.wide.set_overlay(crate::lang::overlay(language, &self.rom));
        self.table = table;
        self.ui_text = crate::lang::ui_text(language);
        crate::lang::choose_font(language);
    }

    /// The PC file now holds `values` (the Options changed a row): a new choice of the Language row takes effect at
    /// once, and wins over `--lang` from then on.
    pub fn follow_language(&mut self, values: &Values) {
        let saved = Language::from_values(values);
        if saved != self.language_saved {
            self.language_saved = saved;
            self.set_language(saved.unwrap_or_default());
        }
    }

    /// The chapter `id` was completed: see [`Driver::chapter_completed`]. The note of its end shows once the game is back
    /// on the field; with `roams` the party never left it (`chapter.complete`), and the note says to save.
    pub fn chapter_completed(&mut self, id: &str, roams: bool) {
        self.driver.chapter_completed(id);
        self.note = Some(if roams {
            HostNote::on_field(CHAPTER_ROAM_NOTE)
        } else {
            HostNote::after_restart(CHAPTER_DONE_NOTE)
        });
    }

    /// The machine's state was replaced (a state loaded): see [`Driver::reset`].
    pub fn reset(&mut self) {
        self.driver.reset();
    }

    /// The Enhanced bag of the run, once bound.
    pub fn bag(&self) -> Option<&ssd_menus::bag::Bag> {
        self.driver.bag()
    }

    /// A replay plays: the bag is bound by the replay's recorded events, not by the saves.
    pub fn set_replaying(&mut self) {
        self.driver.set_binding(Binding::Recorded);
    }

    /// No replay plays (any more): the menu's cursor is the player's.
    pub fn stop_replaying(&mut self) {
        self.driver.stop_replaying();
    }

    /// Writes the files beside the battery save that `files` names. Every one is tried: what is returned is those that
    /// could not be written, and the last error.
    pub fn write_files(&self, files: Beside) -> (Beside, Option<anyhow::Error>) {
        let mut failed = None;
        let mut write = |wanted: bool, write: &dyn Fn() -> anyhow::Result<()>| {
            let error = if wanted { write().err() } else { None };
            let left = error.is_some();
            failed = error.or(failed.take());
            left
        };
        let left = Beside {
            bags: write(files.bags, &|| self.save_sidecar()),
            cheats: write(files.cheats, &|| {
                self.save_options_sidecar().and(self.save_cheats_sidecar())
            }),
            mods: write(files.mods, &|| self.save_mods_sidecar()),
        };
        (left, failed)
    }

    /// Writes the sidecar file of the bags (after a save changed one).
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    fn save_sidecar(&self) -> anyhow::Result<()> {
        write_beside(&sidecar_path(), &self.driver.sidecar().to_bytes())
    }

    /// Writes the sidecar file of the cheats (after a save changed one).
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    fn save_cheats_sidecar(&self) -> anyhow::Result<()> {
        write_beside(&cheats_sidecar_path(), &self.driver.cheat_sidecar().to_bytes())
    }

    /// Writes the sidecar file of the mod state (after a save wrote one).
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    fn save_mods_sidecar(&self) -> anyhow::Result<()> {
        write_beside(&mods_sidecar_path(), &self.driver.mods_sidecar().to_bytes())
    }

    /// Writes the options of the save slots (after a save changed one).
    ///
    /// # Errors
    ///
    /// The file cannot be written.
    fn save_options_sidecar(&self) -> anyhow::Result<()> {
        crate::options::write_slots(self.driver.option_slots())
    }

    /// The cheats' notices, from the gate of the cheat block (see [`CheatNotice::note`]), once a frame.
    pub fn note_cheats(&mut self, wram: &[u8]) {
        self.notice.note(wram);
        if let Some(note) = self.note.as_mut() {
            note.tick(wram);
        }
    }

    /// Shows the two lines of `lines` over the game for a while, in place of an earlier note.
    pub fn show_note(&mut self, lines: [&'static str; 2]) {
        self.note = Some(HostNote::new(lines, None));
    }

    /// The HD's picture over the game while no menu of the driver is up: its screen over one the original keeps in
    /// charge of (the shop, the radar, the wishes, the title and Continue: [`Driver::skin`]), the cheats' notice, while
    /// one shows, the CHEATS badges of the original's Save list (see [`slot_list`]), for the slots saved with a cheat
    /// on, and the hints of the title.
    #[must_use]
    pub fn overlay(
        &self,
        wram: &[u8],
        vram: &[u16],
        sram: Option<&[u8]>,
        aspect: video::Aspect,
        touch: Option<&crate::touch::Touch>,
    ) -> Option<DrawList> {
        let mut list = DrawList::new();
        if self.editor.is_none()
            && self.driver.skinned(wram)
            && let Some(skin) = self.driver.skin(wram, vram, sram, &self.skin_text(wram), aspect)
        {
            list.append(skin);
        }
        if let Some(lines) = self.note.as_ref().and_then(|note| note.shown(wram)) {
            list.append(ssd_menus::screens::note(lines));
        } else if let Some(text) = self.notice.text() {
            list.append(ssd_menus::screens::notice(text));
        }
        // The HD Save screen and the HD Continue list have their own badges: the original's lists run unseen under them.
        let hd_save = self.driver.screen() == Some(ssd_menus::view::Screen::Save);
        if let (Some(which @ SlotList::Save), Some(sram), false) = (slot_list(wram), sram, hd_save)
        {
            list.append(ssd_menus::screens::slot_badges(
                which,
                self.driver.marked_slots(sram),
                aspect,
            ));
        }
        let mut scouter = self.scouter.get();
        for reading in scouter.see(wram, vram) {
            let ssd_game::mods::ScouterReading { column, row, bp } = reading;
            list.append(ssd_menus::screens::scouter_reading(column, row, bp, aspect));
        }
        self.scouter.set(scouter);
        if self.title_offers(wram) {
            // The touch controls on screen, and how the hints map onto the picture under them. The picture is
            // centred in the layout's area, which can be taller or wider than it
            let touch = touch
                .filter(|touch| touch.visible())
                .map(|touch| (touch, Fit::title(picture_in(touch.geometry().picture, aspect))));
            // At the top, the hints go under the Show FPS line
            let top_edge = touch
                .and_then(|(touch, fit)| Some((touch.stats_bottom()? - fit.origin.y) / fit.scale))
                .map_or(0.0, |y| (y + layout::CAP_OVERHANG).max(0.0));
            let fits = |rect| {
                let Some((touch, fit)) = touch else { return true };
                let (geometry, area) = (touch.geometry(), fit.rect(rect));
                !geometry.items.iter().any(|button| button.shape.bounds().intersects(area))
                    && !geometry.stick_zone.is_some_and(|zone| zone.intersects(area))
            };
            let edit_saves = sram.is_some_and(holds_a_game);
            list.append(ssd_menus::saveedit::title_strip(edit_saves, top_edge, fits));
        }
        (!list.ops().is_empty()).then(|| {
            crate::options::access::restyle(&self.driver.options().pc, self.translated(list, None))
        })
    }

    /// The words an HD screen over the original takes from the cartridge: the message the original shows, in the
    /// language of the text, and the name of a pack shop's keeper.
    fn skin_text(&self, wram: &[u8]) -> ssd_game::menu::skin::SkinText {
        // A pack shop's own line is not a string of the cartridge: it is read from the shop.
        let own = ssd_game::mods::own_line(wram, &self.shops).map(|(string, question)| {
            ssd_catalogue::engine::own_page_text(&self.rom, wram, string, question)
        });
        let is_own = own.is_some();
        let message = own
            .or_else(|| ssd_catalogue::engine::page_text(&self.rom, wram, self.table.as_deref()));
        let keeper = ssd_game::mods::open_shop(wram, &self.shops).and_then(|shop| {
            let (length, tiles) = shop.name()?.split_first()?;
            Some(ssd_catalogue::engine::tile_text(tiles.get(..usize::from(*length))?))
        });
        ssd_game::menu::skin::SkinText { message: message.unwrap_or_default(), keeper, own: is_own }
    }

    /// `list` with the menus' words in the language of the text, on the screen `context` (see [`UiText::get_in`]).
    ///
    /// [`UiText::get_in`]: ssd_menus::ui_text::UiText::get_in
    fn translated(&self, mut list: DrawList, context: Option<&str>) -> DrawList {
        if let Some(table) = &self.ui_text {
            list.map_text(|text| table.get_in(context, text));
        }
        list
    }

    /// The Item screen shows `tab` of the bag.
    pub fn set_tab(&mut self, tab: ssd_menus::view::Tab) {
        self.driver.set_tab(tab);
    }

    /// What the picture of the next frame is drawn from (see [`Driver::see`]).
    pub fn see(&mut self, wram: &[u8], vram: &[u16]) {
        self.driver.see(wram, vram);
    }

    /// The HD's frame: the joypad and the host events of the frame, given the work RAM and the
    /// battery save (see [`Driver::frame`]).
    pub fn frame(&mut self, wram: &[u8], sram: Option<&[u8]>, live: Joypad) -> HdFrame {
        if std::mem::take(&mut self.editor_wanted)
            && let Some(sram) = sram
        {
            match ssd_menus::saveedit::Editor::open(
                sram,
                &self.labels,
                self.driver.sidecar(),
                self.driver.marked_slots(sram),
            ) {
                Ok(mut editor) => {
                    editor.set_progression(self.level_cap, self.driver.mods_sidecar());
                    self.editor = Some(editor);
                }
                Err(error) => log::warn!("the save editor does not open: {error}"),
            }
        }
        if let Some(editor) = self.editor.as_mut() {
            if let Some(sram) = sram {
                editor.observe(sram);
            }
            editor.tick();
            editor.held(i8::from(live.right) - i8::from(live.left));
            if editor.finished() {
                self.editor = None;
            }
            // The game sees no button while the editor is open, nor on the frame that closes it.
            return HdFrame {
                pad: Joypad::default(),
                events: Vec::new(),
                saved: None,
                saved_cheats: None,
                saved_mods: None,
                saved_options: false,
                settings: None,
                video: None,
            };
        }
        let frame = self.driver.frame(wram, sram, live);
        self.apply_card_numbers();
        self.covered = self.driver.skinned(wram);
        frame
    }

    /// Whether the save editor may open now: not while a replay plays or records.
    pub fn allow_editor(&mut self, allowed: bool) {
        self.editor_allowed = allowed;
    }

    /// Tells the HD screens which level cap the enabled packs give (`ssd_game::mods::level_cap_in` on the machine's image): the
    /// Status screen reaches the levels past the game's own with it, and the save editor, when it opens, sets them.
    pub fn set_level_cap(&mut self, cap: Option<u16>) {
        self.level_cap = cap;
        self.driver.set_level_cap(cap);
    }

    /// Tells the HD screens the EXP curve of the chapter that runs (the EXP level 48 begins at;
    /// `ssd_game::mods::chapter_levels_in` on the machine's image): the Status screen counts the next level on it.
    pub fn set_level_curve(&mut self, at_48: Option<u32>) {
        self.driver.set_level_curve(at_48);
    }

    /// Asks once about the fighters of a loaded save who kept a form's battle power (see [`Driver::offer_powers`]): not
    /// under the save editor, nor while a replay records.
    pub fn offer_powers(&mut self, wram: &[u8], read: impl Fn(u32) -> u8) {
        if self.free_for_the_host() {
            self.driver.offer_powers(wram, read);
        }
    }

    /// The write the editor made, once: the host stores `commit.sram` in the machine's cartridge save (the editor's copy is
    /// ahead of it), and the sidecar entries of the slot are re-keyed here. Returns the commit for the host's write.
    pub fn take_editor_commit(&mut self) -> Option<ssd_menus::saveedit::Commit> {
        let commit = self.editor.as_mut()?.take_commit()?;
        commit.rekey(&mut self.driver.sidecars_mut());
        Some(commit)
    }

    /// A replay's recorded application event, applied to the bag (see [`Driver::replay_event`]).
    ///
    /// # Errors
    ///
    /// The payload is not what the event holds.
    pub fn replay_event(&mut self, tag: u8, payload: &[u8], wram: &[u8]) -> anyhow::Result<()> {
        self.driver.replay_event(tag, payload, wram).map(|_| ()).map_err(anyhow::Error::msg)
    }

    /// The driver of the menus: the curtain, the presses and the HD's screens.
    #[must_use]
    pub fn driver(&self) -> &Driver {
        &self.driver
    }

    /// The live options the HD menus hold, including a video preview.
    pub fn pc_options_mut(&mut self) -> &mut Values {
        self.driver.pc_options_mut()
    }

    /// Both wide views keep the map in place until the battle or room actually appears.
    pub fn set_aspect(&mut self, aspect: video::Aspect) {
        self.wide.set_wide_field_fades(aspect != video::Aspect::Original);
    }

    /// The phone turned. Put the new orientation's choice on the Video page.
    pub fn turn_screen(&mut self) {
        self.driver.cancel_video_preview();
        crate::options::video::swap_aspects(self.pc_options_mut());
    }

    /// Whether a choice of the HD runs its presses now (see [`Driver::busy`]).
    #[must_use]
    pub fn busy(&self) -> bool {
        self.driver.busy()
    }

    /// Whether the running HD plan should run at `crate::app::HD_BURST` speed (see [`Driver::bursts`]).
    #[must_use]
    pub fn bursts(&self) -> bool {
        self.driver.bursts()
    }

    /// Whether the field is free: no menu has the curtain and no press is under way. Then the picture the window shows
    /// is the game's own and may be drawn a frame late.
    #[must_use]
    pub fn field_free(&self) -> bool {
        self.driver.curtain() == Curtain::Down && !self.driver.busy()
    }

    /// Whether an HD screen hides windows of the original (see [`Driver::covers`]).
    #[must_use]
    pub fn covers(&self, wram: &[u8]) -> bool {
        self.driver.covers(wram)
    }

    /// Opens the Cheats screen over a battle (see [`Driver::open_battle_cheats`]).
    pub fn open_battle_cheats(&mut self) -> bool {
        self.driver.open_battle_cheats()
    }

    /// A navigation key of the HD on the menu of `wram` (see [`Driver::key`]).
    pub fn key(&mut self, key: Key, wram: &[u8]) {
        if let Some(editor) = self.editor.as_mut() {
            if let Some(key) = editor_key(key) {
                editor.key(key);
            }
            return;
        }
        // Select on the title opens the save editor, and Y the Data packs.
        if self.accepts_title_keys(wram) {
            match key {
                Key::ResetAll => {
                    self.editor_wanted = true;
                    return;
                }
                Key::ResetPage => {
                    self.open_packs(wram);
                    return;
                }
                _ => {}
            }
        }
        self.driver.key(key, wram);
    }

    /// Show the shortcuts on the title itself. They also work during the demo, where the strip would cover the story.
    fn title_offers(&self, wram: &[u8]) -> bool {
        self.accepts_title_keys(wram) && wram.get(TITLE_SHOWN).is_some_and(|&shown| shown != 0)
    }

    /// A chapter has its own saves, so its title must ignore the main game's shortcuts.
    fn accepts_title_keys(&self, wram: &[u8]) -> bool {
        on_title(wram) && !self.chapter_session && self.free_for_the_host()
    }

    /// Whether no screen of the HD is up or under way, and no replay holds the run.
    fn free_for_the_host(&self) -> bool {
        self.editor.is_none()
            && !self.editor_wanted
            && self.editor_allowed
            && self.driver.curtain() == Curtain::Down
            && !self.driver.busy()
    }

    /// The Data packs can open on the title (see [`Hd::accepts_title_keys`]) or on the free field
    /// outside a battle, menu or message of the game.
    #[must_use]
    pub fn can_open_packs(&self, wram: &[u8]) -> bool {
        if on_title(wram) {
            return self.accepts_title_keys(wram);
        }
        let field = wram.get((d::FIELD_STATE - 0x7E_0000) as usize) == Some(&0);
        field && !ssd_game::gameplay::in_battle(wram) && self.free_for_the_host()
    }

    /// Opens the Data packs over the game (the title's Y, the touch MENU), if they can (see [`Hd::can_open_packs`]).
    pub fn open_packs(&mut self, wram: &[u8]) {
        if self.can_open_packs(wram) {
            self.driver.open_packs_over(on_title(wram));
        }
    }

    /// Start on the Cards screen closes the menu (see [`Driver::close_menu`]).
    pub fn close_menu(&mut self) {
        if let Some(editor) = self.editor.as_mut() {
            editor.key(ssd_menus::saveedit::Key::Start);
            return;
        }
        self.driver.close_menu();
    }

    /// Whether the Controls page waits for a key or button, and for which device (see [`Driver::listening`]).
    #[must_use]
    pub fn listening(&self) -> Option<ssd_menus::options::controls::Device> {
        self.driver.listening()
    }

    /// A raw press for the key box that waits for one (see [`Driver::capture`]).
    pub fn capture(&mut self, capture: ssd_menus::options::controls::Capture) {
        self.driver.capture(capture);
    }

    /// What a button of the Options asked of the program, once: the log, or (Android) a page of the setup.
    pub fn take_setup_request(&mut self) -> Option<ssd_menus::options::Opens> {
        self.driver.take_setup_request()
    }

    /// The slot "Load game" of the Options was answered Yes for, once (see [`Driver::take_load_request`]).
    pub fn take_load_request(&mut self) -> Option<u8> {
        self.driver.take_load_request()
    }

    /// The machine was started again for the save of `slot` (see [`Driver::load_slot`]).
    pub fn load_slot(&mut self, slot: u8) {
        self.driver.load_slot(slot);
    }

    /// Whether the way to a save is under way, behind its cover (see [`Driver::loading`]).
    #[must_use]
    pub fn loading(&self) -> bool {
        self.driver.loading()
    }

    /// The request the Data packs screen made, once (see [`Driver::take_mods_request`]).
    pub fn take_mods_request(&mut self) -> Option<ssd_menus::packs::Request> {
        self.driver.take_mods_request()
    }

    /// Whether Y is held this frame (see [`Driver::set_moving`]).
    pub fn set_y_held(&mut self, held: bool) {
        self.driver.set_moving(held);
    }

    /// The HD menus' part of a save state (see [`Driver::session_bytes`]).
    pub fn session_bytes(&self) -> Option<Vec<u8>> {
        self.driver.session_bytes()
    }

    /// Puts back the HD menus' part of a state just loaded into `machine` (see [`Driver::restore_session`]).
    ///
    /// # Errors
    ///
    /// The bytes are not a session, or its writes do not fit in work RAM.
    pub fn restore_session(
        &mut self,
        bytes: &[u8],
        machine: &mut ssd_oracle::Machine,
    ) -> anyhow::Result<()> {
        let events = self
            .driver
            .restore_session(bytes, machine.wram(), machine.sram())
            .map_err(anyhow::Error::msg)?;
        ssd_oracle::apply_events(machine, &events)?;
        Ok(())
    }

    /// A pack installed while the run goes on joins the Data packs screen's list (see [`Driver::add_pack`]).
    pub fn add_pack(&mut self, info: ssd_menus::packs::PackInfo) {
        self.driver.add_pack(info);
    }

    /// A pack uninstalled while the run goes on leaves the Data packs screen's list (see [`Driver::remove_pack`]).
    pub fn remove_pack(&mut self, id: &str, name: &str, off: &[String]) {
        self.driver.remove_pack(id, name, off);
    }

    /// What the host is doing for the Data packs screen (see [`Driver::set_mods_busy`]).
    pub fn set_mods_busy(&mut self, work: Option<&'static str>) {
        self.driver.set_mods_busy(work);
    }

    /// A line the Data packs screen shows until the next key (see [`Driver::set_mods_alert`]).
    pub fn set_mods_alert(&mut self, text: String) {
        self.driver.set_mods_alert(text);
    }

    /// The player's press on the field opens the menu (see [`Driver::open`]).
    pub fn open(&mut self) {
        self.driver.open();
    }

    /// The HD's picture of the menu now, if the curtain is up.
    #[must_use]
    pub fn scene(&self, wram: &[u8]) -> Option<DrawList> {
        if let Some(editor) = self.editor.as_ref() {
            return Some(self.translated(ssd_menus::saveedit::scene(editor), None));
        }
        let context = match self.driver.screen() {
            Some(ssd_menus::view::Screen::Options) => Some("options"),
            _ => None,
        };
        self.driver.scene(wram).map(|list| self.translated(list, context))
    }

    /// The 16:9 view of the frame that just ran (see [`WideRun::note`]); `None` when the frame has no
    /// render log or the view refuses it, and the window shows the PPU's own frame.
    pub fn note_frame(&mut self, wram: &[u8], log: Option<&FrameLog>) -> Option<WideFrame> {
        self.wide.note(wram, log)
    }

    /// The 16:9 view of the frame that just ran as the Enhanced picture (see [`WideRun::note_hd_shared`]): a frame whose inputs
    /// are those of the picture before is not drawn again.
    pub fn note_frame_hd_shared(
        &mut self,
        wram: &[u8],
        log: Option<&FrameLog>,
        options: ssd_hd::HdOptions,
    ) -> Option<SharedHd> {
        self.wide.note_hd_shared(wram, log, options)
    }

    /// A frame that ran and is not drawn (a fast-forward's frame the window never shows): the 16:9
    /// view only follows its work RAM, so the frame drawn next starts from the right state.
    pub fn skip_frame(&mut self, wram: &[u8]) {
        self.wide.skip(wram);
    }

    /// Start the 16:9 view at a restored state.
    pub fn rebase_frame(&mut self, wram: &[u8]) {
        self.wide.rebase(wram);
    }

    /// The system is low on memory: the HD art read so far is let go.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
    pub fn low_memory(&mut self) {
        self.wide.drop_art_pictures();
    }

    /// The Enhanced picture for a fast-forward, which shows its pictures a window frame late:
    /// the frame is drawn in the background and the picture returned is the one drawn for the
    /// call before (see [`WideRun::redraw_hd_pipelined`]).
    pub fn redraw_frame_hd_pipelined(
        &mut self,
        log: Option<&FrameLog>,
        options: ssd_hd::HdOptions,
    ) -> Option<SharedHd> {
        self.wide.redraw_hd_pipelined(log, options)
    }

    /// The Enhanced picture for a run at its own speed that shows its pictures a window frame late: as
    /// [`Hd::redraw_frame_hd_pipelined`], but a picture still being drawn is waited for, so none is dropped (see
    /// [`WideRun::redraw_hd_next`]).
    pub fn redraw_frame_hd_next(
        &mut self,
        log: Option<&FrameLog>,
        options: ssd_hd::HdOptions,
    ) -> Option<SharedHd> {
        self.wide.redraw_hd_next(log, options)
    }

    /// Whether a picture is being drawn in the background (or is done and not taken).
    #[must_use]
    pub fn drawing(&self) -> bool {
        self.wide.drawing()
    }

    /// Waits for the picture being drawn in the background and returns it: the picture of the last frame handed over.
    pub fn finish_drawing(&mut self) -> Option<SharedHd> {
        self.wide.finish_pipelined()
    }

    /// Starts the thread that draws the pictures in the background now, and returns its id for the Performance Hint
    /// session (Android; `None` elsewhere): the session has to name the threads that work for the frame.
    pub fn start_draw_worker(&mut self) -> Option<i32> {
        let (tx, rx) = std::sync::mpsc::channel();
        self.wide.set_worker_start(std::sync::Arc::new(move || {
            // (the window loop is waiting for this on the other end; a send to a gone receiver is nothing)
            let _ = tx.send(crate::perf_hint::current_thread());
        }));
        self.wide.start_worker();
        rx.recv().ok().flatten()
    }

    /// The 16:9 view of the frame last skipped ([`Hd::skip_frame`]), after all.
    pub fn redraw_frame(&mut self, log: Option<&FrameLog>) -> Option<WideFrame> {
        self.wide.redraw(log)
    }

    /// The Enhanced picture of the frame last skipped, sharing its picture (see [`WideRun::redraw_hd_shared`]).
    pub fn redraw_frame_hd_shared(
        &mut self,
        log: Option<&FrameLog>,
        options: ssd_hd::HdOptions,
    ) -> Option<SharedHd> {
        self.wide.redraw_hd_shared(log, options)
    }

    /// [`Hd::note_field`] for an Enhanced picture: the backdrop is the picture as it is drawn (kept, not copied).
    pub fn note_field_picture(&mut self, picture: &SharedHd) {
        if self.driver.curtain() == Curtain::Down && !self.driver.busy() && !self.covered {
            self.art.note_field_shared(picture);
        }
    }

    /// Keeps the frame just rendered as the backdrop, while the field is free and no menu press is
    /// under way: the menu opens over it, and the field does not move while the menu is open.
    pub fn note_field(&mut self, frame: &Frame<'_>) {
        if self.driver.curtain() == Curtain::Down && !self.driver.busy() && !self.covered {
            self.art.note_field(frame);
        }
    }

    /// The field hidden by the original's windows when the player saves a state. Keep the
    /// original window's rectangle (all zero for a PPU frame) and the pixels before any filters.
    pub fn field_bytes(&self) -> Option<Vec<u8>> {
        let view = self.art.field.as_ref()?.view()?;
        let mut bytes = Vec::new();
        if self.art.bordered() {
            bytes.extend_from_slice(BORDERED_FIELD);
        }
        bytes.extend_from_slice(bytemuck::bytes_of(&view.logical.unwrap_or_default()));
        bytes.extend(ssd_hd::png::encode_rgba_compressed(view.width, view.height, view.rgba));
        Some(bytes)
    }

    /// Drop the previous scene even if the loaded state has no picture or its picture is damaged.
    pub fn load_field(&mut self, bytes: Option<&[u8]>) {
        self.art.field = None;
        if let Some(bytes) = bytes
            && let Err(error) = self.restore_field(bytes)
        {
            log::warn!("the menu backdrop was not restored: {error}");
        }
    }

    /// Puts back the backdrop kept by [`Hd::field_bytes`] if the rectangle and the picture are intact.
    fn restore_field(&mut self, bytes: &[u8]) -> anyhow::Result<()> {
        let (bordered, bytes) = match bytes.strip_prefix(BORDERED_FIELD) {
            Some(rest) => (true, rest),
            None => (false, bytes),
        };
        let (rect, png) =
            bytes.split_at_checked(size_of::<[u32; 4]>()).context("missing field rectangle")?;
        let rect: [u32; 4] = bytemuck::pod_read_unaligned(rect);
        let (width, height, rgba) = ssd_hd::png::read_rgba(png).map_err(anyhow::Error::msg)?;
        let logical = (rect != [0; 4]).then_some(rect);
        if let Some([x, y, w, h]) = logical {
            anyhow::ensure!(
                w > 0 && h > 0 && w <= width && h <= height && x <= width - w && y <= height - h,
                "invalid field rectangle"
            );
        }
        let source = FieldSource::Pixels { width, height, rgba, logical };
        self.art.keep_field(ssd_hd::world::next_serial(), source, bordered);
        Ok(())
    }

    /// The textures of the pictures and of the backdrop, for painting.
    #[must_use]
    pub fn art(&mut self) -> &mut Art {
        &mut self.art
    }

    #[cfg(test)]
    pub(crate) fn for_test() -> Self {
        let rom = crate::test_support::sram_counter_rom();
        let labels = ssd_menus::Labels::default();
        Self {
            driver: Driver::new(labels.clone()),
            art: Art::empty(),
            wide: WideRun::new(&rom),
            notice: CheatNotice::default(),
            note: None,
            scouter: std::cell::Cell::default(),
            labels,
            cast: Vec::new(),
            language_saved: None,
            card_numbers: false,
            covered: false,
            table: None,
            shops: Vec::new(),
            ui_text: None,
            rom: std::sync::Arc::from(rom),
            editor: None,
            editor_wanted: false,
            editor_allowed: false,
            chapter_session: false,
            level_cap: None,
        }
    }
}

/// Only one-screen rooms need this prefix. Older backdrops start with the window rectangle.
const BORDERED_FIELD: &[u8] = b"bordered";

/// The frame the menu opens over: the Enhanced picture it was drawn as (kept by reference, not copied), or the
/// pixels of the PPU or a restored backdrop. `generation` names it (serials of [`ssd_hd::world::next_serial`]).
struct FieldImage {
    generation: u64,
    source: FieldSource,
    bordered: bool,
}

enum FieldSource {
    Pixels { width: u32, height: u32, rgba: Vec<u8>, logical: Option<[u32; 4]> },
    Picture(SharedHd),
}

impl FieldImage {
    fn view(&self) -> Option<GameView<'_>> {
        let (width, height, rgba, logical) = match &self.source {
            FieldSource::Pixels { width, height, rgba, logical } => {
                (*width, *height, rgba.as_slice(), *logical)
            }
            FieldSource::Picture(shared) => {
                let picture = &shared.picture.picture;
                let logical = picture.logical;
                (
                    picture.width,
                    picture.height,
                    picture.rgba.as_slice(),
                    Some([logical.x, logical.y, logical.width, logical.height]),
                )
            }
        };
        (width > 0 && height > 0).then_some(GameView {
            rgba,
            width,
            height,
            pixel_aspect: 1.0,
            smooth: false,
            fill: None,
            logical,
            serial: None,
        })
    }
}

/// The art the menus draw the cards from: the HD pack's (its folder `pack`), and without one (no pack, "HD art"
/// off, or a pack with no card art) the cartridge's own tiles.
fn card_art(pack: Option<&std::path::Path>, rom: &[u8]) -> Option<ssd_hd::CardArt> {
    let of_pack = pack.and_then(|dir| match ssd_hd::CardArt::load(dir) {
        Ok(cards) => cards,
        Err(error) => {
            log::warn!("the HD card art: {error}");
            None
        }
    });
    of_pack.or_else(|| ssd_hd::CardArt::from_cartridge(rom))
}

/// The pictures of the objects, and the backdrop, as egui textures decoded on first use.
pub struct Art {
    rom: Vec<u8>,
    /// The HD picture (a PNG) of each new object of the run's data packs, by its id.
    objects: HashMap<u8, Vec<u8>>,
    /// The HD pack whose art stands for the pictures of the objects, when there is one.
    pack: Option<std::sync::Arc<ssd_hd::pack::Pack>>,
    /// The art of the cards the menus draw (hand, parts, class kanji, Cheats preview): see [`card_art`].
    cards: Option<ssd_hd::CardArt>,
    /// The preview card as a texture, by its Z corners (attack, defence), made on first use.
    card_textures: HashMap<(bool, bool), Option<egui::TextureHandle>>,
    /// The class kanji of the Status screen as textures, by symbol number, made on first use from the card art.
    symbol_textures: HashMap<u8, Option<egui::TextureHandle>>,
    /// The cards of the Cards screen's hand (and their parts) as textures, by their tile words and the part, made on
    /// first use.
    hand_textures: HashMap<(Vec<u16>, CardPart), Option<egui::TextureHandle>>,
    textures: HashMap<Picture, Option<egui::TextureHandle>>,
    /// The faces of the data packs of the run: they stand for the ROM's faces of their indexes.
    faces: Vec<ssd_mod::FaceArt>,
    field: Option<FieldImage>,
    /// What the window does to the game's picture (the 4:3 crop, the filters): the backdrop gets the same.
    shape: Shape,
    /// The texture of the field at a generation and in a shape, uploaded when it is first painted.
    backdrop: Option<(u64, Shape, egui::TextureHandle)>,
}

impl Art {
    /// An art with no ROM and no pack: it paints what needs no picture (the first-launch screens).
    #[must_use]
    pub fn empty() -> Self {
        Self {
            rom: Vec::new(),
            objects: HashMap::new(),
            pack: None,
            cards: None,
            card_textures: HashMap::new(),
            symbol_textures: HashMap::new(),
            hand_textures: HashMap::new(),
            textures: HashMap::new(),
            faces: Vec::new(),
            field: None,
            shape: Shape::default(),
            backdrop: None,
        }
    }

    /// Draws the cards' defence values as western digits, or as their own numerals.
    fn set_western_card_numbers(&mut self, on: bool) {
        if let Some(cards) = &self.cards {
            cards.set_western_numbers(on);
        }
        self.card_textures.clear();
        self.hand_textures.clear();
    }

    /// Forgets the textures made so far: the interface they were made on is gone (the graphics device was lost).
    pub fn forget_textures(&mut self) {
        self.card_textures.clear();
        self.symbol_textures.clear();
        self.hand_textures.clear();
        self.textures.clear();
        self.backdrop = None;
    }

    /// A one-screen room or a fixed picture has no extra scenery beside the original window.
    pub fn bordered(&self) -> bool {
        self.field.as_ref().is_some_and(|field| field.bordered)
    }

    /// The shape the window gives the game's picture from now on: the backdrop is painted in the same rect, so it is
    /// cropped and filtered the same way.
    pub fn set_shape(&mut self, shape: Shape) {
        self.shape = shape;
    }

    /// Copies the frame as the backdrop (a new generation each time).
    fn note_field(&mut self, frame: &Frame<'_>) {
        let mut rgba = Vec::with_capacity(frame.pixels.len() * 4);
        for color in frame.pixels {
            rgba.extend_from_slice(&[color.r, color.g, color.b, 255]);
        }
        let source = FieldSource::Pixels {
            width: frame.size.width,
            height: frame.size.height,
            rgba,
            logical: None,
        };
        self.keep_field(ssd_hd::world::next_serial(), source, false);
    }

    /// Keeps an Enhanced picture as the backdrop: nothing is copied, and a picture that is the backdrop already
    /// is not kept again (its texture stays).
    fn note_field_shared(&mut self, picture: &SharedHd) {
        if self.field.as_ref().is_some_and(|field| field.generation == picture.serial) {
            return;
        }
        self.keep_field(
            picture.serial,
            FieldSource::Picture(picture.clone()),
            picture.picture.bordered,
        );
    }

    fn keep_field(&mut self, generation: u64, source: FieldSource, bordered: bool) {
        self.field = Some(FieldImage { generation, source, bordered });
    }

    /// The texture of the backdrop, uploaded if the field changed since it was last painted; `None`
    /// before any field was copied. It is painted over the game picture, in the same rect.
    fn backdrop(&mut self, ctx: &egui::Context) -> Option<egui::TextureId> {
        let field = self.field.as_ref()?;
        let stale = self.backdrop.as_ref().is_none_or(|(generation, shape, _)| {
            *generation != field.generation || *shape != self.shape
        });
        if stale {
            let mut shaped = filter::Buffer::default();
            let view = filter::shape(field.view()?, self.shape, &mut shaped);
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [view.width as usize, view.height as usize],
                view.rgba,
            );
            let texture = ctx.load_texture("field backdrop", image, egui::TextureOptions::NEAREST);
            self.backdrop = Some((field.generation, self.shape, texture));
        }
        self.backdrop.as_ref().map(|(_, _, texture)| texture.id())
    }

    /// Where the original's pixels (left, top, right, bottom) are in the backdrop, in parts of its width and height: an
    /// Enhanced picture tells where it has the original's window (in the middle, but at an edge of the map nearer to that
    /// side), and the 4:3 view is cut to it.
    fn patch(&self, [left, top, right, bottom]: [f32; 4]) -> egui::Rect {
        let (start, across) = match self.field.as_ref().and_then(FieldImage::view) {
            Some(GameView { width, logical: Some([x, _, w, _]), .. }) if !self.shape.crop => {
                (x as f32 / width as f32, w as f32 / width as f32)
            }
            Some(GameView { width, height, logical: None, .. }) => {
                let across = part_of_original(width, height);
                ((1.0 - across) / 2.0, across)
            }
            _ => (0.0, 1.0),
        };
        let point = |x: f32, y: f32| egui::pos2(start + across * x / 256.0, y / ORIGINAL_LINES);
        let whole = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        egui::Rect::from_min_max(point(left, top), point(right, bottom)).intersect(whole)
    }

    /// The texture of the preview card with the Z corners given and its size in pixels, drawn from the
    /// card art on first use; `None` without card art (or when it lacks a tile of the card).
    fn card(
        &mut self,
        ctx: &egui::Context,
        attack_z: bool,
        defence_z: bool,
    ) -> Option<(egui::TextureId, egui::Vec2)> {
        let cards = self.cards.as_ref()?;
        let entry = self.card_textures.entry((attack_z, defence_z)).or_insert_with(|| {
            let card = cards.preview(attack_z, defence_z)?;
            let image =
                egui::ColorImage::from_rgba_unmultiplied([card.width, card.height], &card.rgba);
            Some(ctx.load_texture(
                format!("preview card {attack_z} {defence_z}"),
                image,
                egui::TextureOptions::LINEAR,
            ))
        });
        entry.as_ref().map(|texture| (texture.id(), texture.size_vec2()))
    }

    /// The texture of the card symbol `symbol` (a class kanji), from the card art on first use; `None` without card
    /// art or a picture of it.
    fn symbol(&mut self, ctx: &egui::Context, symbol: u8) -> Option<egui::TextureId> {
        let cards = self.cards.as_ref();
        let entry = self.symbol_textures.entry(symbol).or_insert_with(|| {
            let (side, rgba) = cards?.symbol(symbol)?;
            let image = egui::ColorImage::from_rgba_unmultiplied([side, side], rgba);
            Some(ctx.load_texture(format!("symbol {symbol}"), image, egui::TextureOptions::LINEAR))
        });
        entry.as_ref().map(egui::TextureHandle::id)
    }

    /// The texture of `part` of the card of the Cards screen's hand with the tile words `tiles`, drawn from the card
    /// art on first use; `None` without card art or when none of the part's tiles has art.
    fn hand_card(
        &mut self,
        ctx: &egui::Context,
        tiles: &[u16],
        part: CardPart,
    ) -> Option<egui::TextureId> {
        let cards = self.cards.as_ref()?;
        // A hand is five cards: a long run of dealt hands does not pile textures up
        if self.hand_textures.len() > 96 {
            self.hand_textures.clear();
        }
        let entry = self.hand_textures.entry((tiles.to_vec(), part)).or_insert_with(|| {
            let card = cards.compose(tiles, hd_part(part))?;
            let image =
                egui::ColorImage::from_rgba_unmultiplied([card.width, card.height], &card.rgba);
            Some(ctx.load_texture("hand card", image, egui::TextureOptions::LINEAR))
        });
        entry.as_ref().map(egui::TextureHandle::id)
    }

    /// The texture of `picture` (an object's, or a corner face), decoded on first use; `None` when the ROM has no
    /// picture for it.
    fn texture(&mut self, ctx: &egui::Context, picture: Picture) -> Option<egui::TextureId> {
        let rom = &self.rom;
        let pack = self.pack.as_deref();
        let faces = &self.faces;
        let objects = &self.objects;
        let entry = self.textures.entry(picture).or_insert_with(|| {
            // A new object of a data pack has no picture in the ROM: its HD picture is the pack's.
            if let Picture::Object(object) = picture
                && let Some(png) = objects.get(&object)
            {
                let hd = ssd_mod::derive::read_png(png).ok()?;
                let image =
                    egui::ColorImage::from_rgba_unmultiplied([hd.width, hd.height], &hd.rgba);
                return Some(ctx.load_texture(
                    format!("object {object} (pack)"),
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
            let view = RomView::new(rom).ok()?;
            let (portrait, name) = match picture {
                Picture::Object(object) => {
                    (object_portrait(view, object).ok()?, format!("object {object}"))
                }
                Picture::Face(face) => {
                    let of_pack = faces.iter().find(|one| one.id == u16::from(face));
                    let portrait = match of_pack {
                        Some(one) => pack_portrait(&one.tiles, one.palette)?,
                        None => face_portrait(view, face).ok()?,
                    };
                    (portrait, format!("face {face:02X}"))
                }
            };
            // The approved art of the picture itself (found by its characters), when the pack
            // has it: never another picture's art
            if let Some(image) = pack.and_then(|pack| hd_picture(pack, &portrait)) {
                return Some(ctx.load_texture(
                    format!("{name} (HD)"),
                    image,
                    egui::TextureOptions::LINEAR,
                ));
            }
            let image = egui::ColorImage::from_rgba_unmultiplied(
                [ssd_catalogue::art::SIDE; 2],
                &rgba(&portrait),
            );
            Some(ctx.load_texture(name, image, egui::TextureOptions::NEAREST))
        });
        entry.as_ref().map(egui::TextureHandle::id)
    }
}

/// The HD art of the picture `portrait` (the object's own half of its set, in the object's
/// palette), as an egui image: the pack's art for those very characters, recoloured to the
/// object's palette when it was made for another.
fn hd_picture(pack: &ssd_hd::pack::Pack, portrait: &Portrait) -> Option<egui::ColorImage> {
    let row: [[u8; 3]; 16] = std::array::from_fn(|index| snes_rgb(portrait.palette[index]));
    let picture = pack.menu_picture(&portrait.characters, &row)?;
    Some(egui::ColorImage::from_rgba_unmultiplied([picture.width, picture.height], &picture.rgba))
}

/// The sidecar file's path: `ssd.bag` beside the battery save (the saves directory, or a chapter's folder).
fn sidecar_path() -> PathBuf {
    crate::chapter::battery_dir().join(SIDECAR)
}

/// The sidecar file of the cheats' path: `ssd.cheats` beside the battery save.
fn cheats_sidecar_path() -> PathBuf {
    crate::chapter::battery_dir().join(CHEATS_SIDECAR)
}

/// The sidecar file of the mod state's path: `ssd.mods` beside the battery save.
fn mods_sidecar_path() -> PathBuf {
    crate::chapter::battery_dir().join(MODS_SIDECAR)
}

/// Writes `bytes` to `path`, whole or not at all (see [`ssd_oracle::write_atomic`]). The writer of the player's sidecar
/// and option files: a run that does not persist writes nothing (see [`paths::persists`]).
pub(crate) fn write_beside(path: &std::path::Path, bytes: &[u8]) -> anyhow::Result<()> {
    if !paths::persists() {
        return Ok(());
    }
    ssd_oracle::write_atomic(path, bytes).with_context(|| format!("writing {}", path.display()))
}

/// Says in the log which files are not beside a battery save that has a game in it, and what stands in for them. (An entry
/// that is missing in a file that is there is told when its save is loaded, by the menus' driver.)
fn log_missing_files() {
    let dir = crate::chapter::battery_dir();
    if !std::fs::read(dir.join("ssd.sav")).is_ok_and(|sram| holds_a_game(&sram)) {
        return;
    }
    for (name, instead) in [
        (SIDECAR, "each bag is made again from the game's own item list"),
        (CHEATS_SIDECAR, "the cheats of every save are off"),
        (crate::options::SLOTS_FILE, "every save has the default game options"),
        (MODS_SIDECAR, "no save has the state of data packs"),
    ] {
        if !dir.join(name).exists() {
            log::warn!("{name} is not beside the saves in {}: {instead}", dir.display());
        }
    }
}

/// The cheats' sidecar: empty when the file does not exist yet. A file that is not a cheats file (damaged,
/// or of another version) is kept aside as `ssd.cheats.bad`, and the cheats of every save start off.
fn read_cheats_sidecar() -> anyhow::Result<CheatSidecar> {
    let path = cheats_sidecar_path();
    match std::fs::read(&path) {
        Ok(bytes) => Ok(CheatSidecar::from_bytes(&bytes).unwrap_or_else(|error| {
            keep_damaged(&path, &path.with_extension("cheats.bad"), &error);
            CheatSidecar::empty()
        })),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(CheatSidecar::empty()),
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

/// The mod state's sidecar: empty when the file does not exist yet, as for the saves made before it existed. A file
/// that is not a mod state file (damaged, or of another version) is kept aside as `ssd.mods.bad`, and the mod state of
/// every save starts neutral.
fn read_mods_sidecar() -> anyhow::Result<ModsSidecar> {
    let path = mods_sidecar_path();
    match std::fs::read(&path) {
        Ok(bytes) => Ok(ModsSidecar::from_bytes(&bytes).unwrap_or_else(|error| {
            keep_damaged(&path, &path.with_extension("mods.bad"), &error);
            ModsSidecar::empty()
        })),
        // A chapter that starts fresh carries the sidecar of its slot, kept in memory by a run that does not persist.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(crate::chapter::fresh("ssd.mods")
                .and_then(|bytes| ModsSidecar::from_bytes(&bytes).ok())
                .unwrap_or_else(ModsSidecar::empty))
        }
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

/// The sidecar of the bags: empty when the file does not exist yet. A file that is not a bag file
/// (damaged, or of another version) is kept aside as `ssd.bag.bad` and the run starts with none:
/// every bag is then rebuilt from the original's list, and the run is not refused.
fn read_sidecar() -> anyhow::Result<Sidecar> {
    let path = sidecar_path();
    match std::fs::read(&path) {
        Ok(bytes) => Ok(Sidecar::from_bytes(&bytes).unwrap_or_else(|error| {
            keep_damaged(&path, &path.with_extension("bag.bad"), &error);
            Sidecar::empty()
        })),
        // As for the mod state: a chapter that starts from a save carries the bag of its slot.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Ok(crate::chapter::fresh(SIDECAR)
                .and_then(|bytes| Sidecar::from_bytes(&bytes).ok())
                .unwrap_or_else(Sidecar::empty))
        }
        Err(error) => Err(error).with_context(|| format!("reading {}", path.display())),
    }
}

/// A damaged sidecar, read as none: a run that persists keeps the file aside as `aside`; a run that does not persist
/// leaves it as it is, since it writes nothing.
fn keep_damaged(path: &std::path::Path, aside: &std::path::Path, error: impl std::fmt::Display) {
    if !paths::persists() {
        log::warn!("{}: {error}; read as none, the file is left as it is", path.display());
        return;
    }
    log::warn!("{}: {error}; kept as {}", path.display(), aside.display());
    if let Err(error) = std::fs::rename(path, aside) {
        log::warn!("{}: {error}", aside.display());
    }
}

/// The picture as RGBA pixels: index 0 transparent, the other colours as the SNES shows them (each
/// 5-bit channel widened to 8 bits by repeating its top bits).
#[must_use]
pub fn rgba(portrait: &Portrait) -> Vec<u8> {
    let mut out = Vec::with_capacity(portrait.pixels.len() * 4);
    for &index in &portrait.pixels {
        if index == 0 {
            out.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let [red, green, blue] = snes_rgb(portrait.palette[usize::from(index)]);
        out.extend_from_slice(&[red, green, blue, 255]);
    }
    out
}

/// A 15-bit SNES colour (`0BBBBBGGGGGRRRRR`) as 8-bit red, green and blue.
#[must_use]
pub fn snes_rgb(colour: u16) -> [u8; 3] {
    let channel = |shift: u16| {
        let value = ((colour >> shift) & 0x1F) as u8;
        (value << 3) | (value >> 2)
    };
    [channel(0), channel(5), channel(10)]
}

/// The navigation keys of the HD that were pressed between two frames of the host's joypad: the
/// d-pad, A to confirm, B to cancel, the shoulders to change the bag's tab or the options page (L goes back), Y and
/// Select to reset an options page or all of them (the keyboard and the
/// gamepad alike). A held button counts once, when it goes down.
#[must_use]
pub fn keys_pressed(previous: Joypad, now: Joypad) -> Vec<Key> {
    [
        (now.up && !previous.up, Key::Up),
        (now.down && !previous.down, Key::Down),
        (now.left && !previous.left, Key::Left),
        (now.right && !previous.right, Key::Right),
        (now.a && !previous.a, Key::Confirm),
        (now.b && !previous.b, Key::Cancel),
        (now.l && !previous.l, Key::TabBack),
        (now.y && !previous.y, Key::ResetPage),
        (now.select && !previous.select, Key::ResetAll),
        (now.x && !previous.x, Key::Apply),
        (now.r && !previous.r, Key::Tab),
    ]
    .into_iter()
    .filter_map(|(pressed, key)| pressed.then_some(key))
    .collect()
}

/// The egui colour of a draw list colour.
fn colour(color: Color) -> egui::Color32 {
    let [red, green, blue, alpha] = color.0;
    egui::Color32::from_rgba_unmultiplied(red, green, blue, alpha)
}

/// Where a logical point lies in the picture the menu is painted over: the logical space is scaled
/// uniformly to fit the picture and centred in it, so it never leaves the picture.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// Points per logical pixel.
    pub scale: f32,
    /// The point of the logical origin.
    pub origin: egui::Pos2,
}

impl Fit {
    /// The fit of the logical space in `picture`.
    #[must_use]
    pub fn new(picture: egui::Rect) -> Self {
        Self::sized(picture, layout::WIDTH, layout::HEIGHT)
    }

    /// The title menu covers the original's labels. Its windows fit within the
    /// original picture, so they follow its height even in the 4:3 view.
    #[must_use]
    pub fn title(picture: egui::Rect) -> Self {
        let scale = picture.height() / layout::HEIGHT;
        let left = picture.center().x - layout::WIDTH * scale / 2.0;
        Self { scale, origin: egui::pos2(left, picture.top()) }
    }

    /// The fit of a logical space of `width` x `height` in `picture` (the first-launch screens have their own).
    #[must_use]
    pub fn sized(picture: egui::Rect, width: f32, height: f32) -> Self {
        let scale = (picture.width() / width).min(picture.height() / height).max(0.0);
        let size = egui::vec2(width, height) * scale;
        Self { scale, origin: picture.center() - size / 2.0 }
    }

    /// The point of a logical point.
    #[must_use]
    pub fn point(&self, x: f32, y: f32) -> egui::Pos2 {
        self.origin + egui::vec2(x, y) * self.scale
    }

    /// The egui rectangle of a logical rectangle.
    #[must_use]
    pub fn rect(&self, rect: Rect) -> egui::Rect {
        egui::Rect::from_min_size(
            self.point(rect.x, rect.y),
            egui::vec2(rect.w, rect.h) * self.scale,
        )
    }
}

/// Paints a draw list over `picture`, the rect the game's frame is drawn in, with the textures of
/// `art`. The backdrop covers the picture; the logical layout is fitted to it (see [`Fit`]). The
/// painting is clipped to the picture as well, so nothing can be drawn over the letterbox.
pub fn paint(ui: &egui::Ui, picture: egui::Rect, list: &DrawList, art: &mut Art) {
    paint_fit(ui, picture, &Fit::new(picture), list, art);
}

/// [`paint`] with the logical layout kept inside `clear`, the part of the screen no touch control is over: the backdrop
/// still covers the whole picture, so the picture does not change size when such a menu opens. So does every ground or
/// veil that covers the picture when the layout is not made smaller.
pub fn paint_clear(
    ui: &egui::Ui,
    picture: egui::Rect,
    clear: Option<egui::Rect>,
    list: &DrawList,
    art: &mut Art,
) {
    // A custom layout can leave no room at all. Keep the menu usable even then.
    let within = clear
        .map(|area| picture.intersect(area))
        .filter(egui::Rect::is_positive)
        .unwrap_or(picture);
    let unshrunk = (within != picture).then(|| Fit::new(picture));
    paint_ops(ui, picture, &Fit::new(within), unshrunk, list, art);
}

/// The lines of the original's picture as the Enhanced view shows it.
const ORIGINAL_LINES: f32 = 239.0;

/// The part of the width of a `width` x `height` picture that the original's 256 pixels are.
fn part_of_original(width: u32, height: u32) -> f32 {
    (height as f32 * 256.0 / ORIGINAL_LINES / width.max(1) as f32).min(1.0)
}

/// [`paint`] with the fit of the list's own logical space.
pub fn paint_fit(ui: &egui::Ui, picture: egui::Rect, fit: &Fit, list: &DrawList, art: &mut Art) {
    paint_ops(ui, picture, fit, None, list, art);
}

/// [`paint_fit`]; `unshrunk` is the fit the list would have had, when `fit` is a smaller one (see [`paint_clear`]).
fn paint_ops(
    ui: &egui::Ui,
    picture: egui::Rect,
    fit: &Fit,
    unshrunk: Option<Fit>,
    list: &DrawList,
    art: &mut Art,
) {
    let fit = *fit;
    let painter = ui.painter_at(picture);
    for op in list.ops() {
        match op {
            Op::Backdrop => {
                if let Some(id) = art.backdrop(ui.ctx()) {
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    painter.image(id, picture, uv, egui::Color32::WHITE);
                }
            }
            Op::FieldPatch { pixels } => {
                if let Some(id) = art.backdrop(ui.ctx()) {
                    let uv = art.patch(*pixels);
                    let at = |point: egui::Pos2| picture.min + point.to_vec2() * picture.size();
                    let rect = egui::Rect::from_min_max(at(uv.min), at(uv.max));
                    painter.image(id, rect, uv, egui::Color32::WHITE);
                }
            }
            Op::Fill { rect, color } => {
                // (a point or two of tolerance: the wide picture is a hair wider than the logical space)
                let covers = |full: Fit| full.rect(*rect).expand(2.0).contains_rect(picture);
                let area = if unshrunk.is_some_and(covers) { picture } else { fit.rect(*rect) };
                painter.rect_filled(area, 0.0, colour(*color));
            }
            Op::Disc { rect, color } => {
                let area = fit.rect(*rect);
                painter.circle_filled(area.center(), area.width() / 2.0, colour(*color));
            }
            Op::Outline { rect, width, color } => {
                let stroke = egui::Stroke::new(width * fit.scale, colour(*color));
                painter.rect_stroke(fit.rect(*rect), 0.0, stroke, egui::StrokeKind::Inside);
            }
            Op::Window { rect } => window(&painter, &fit, *rect),
            Op::WindowHc { rect } => window_contrast(&painter, &fit, *rect),
            Op::Pointer { rect, left, fill, edge, ring } => {
                let (tip, base) =
                    if *left { (rect.x, rect.right()) } else { (rect.right(), rect.x) };
                let points = [(base, rect.y), (tip, rect.middle_y()), (base, rect.bottom())]
                    .map(|(x, y)| fit.point(x, y));
                for (colour_of, width) in [(edge, POINTER_EDGE), (ring, POINTER_RING)] {
                    let stroke = egui::Stroke::new(width * fit.scale, colour(*colour_of));
                    painter.add(egui::Shape::convex_polygon(
                        points.to_vec(),
                        colour(*fill),
                        stroke,
                    ));
                }
            }
            Op::Line { from, to, width, color } => {
                let stroke = egui::Stroke::new(width * fit.scale, colour(*color));
                painter.line_segment([fit.point(from.0, from.1), fit.point(to.0, to.1)], stroke);
            }
            Op::Text { x, y, text, size, color, align } => {
                let anchor = match align {
                    ssd_menus::Align::Left => egui::Align2::LEFT_CENTER,
                    ssd_menus::Align::Centre => egui::Align2::CENTER_CENTER,
                    ssd_menus::Align::Right => egui::Align2::RIGHT_CENTER,
                };
                let font = theme::game(size * fit.scale);
                painter.text(fit.point(*x, *y), anchor, text, font, colour(*color));
            }
            Op::Cursor { x, y } => {
                let points =
                    [(0.0, 0.0), (layout::CURSOR_WIDTH, 9.0), (0.0, layout::CURSOR_HEIGHT)]
                        .map(|(dx, dy)| fit.point(x + dx, y + dy));
                let stroke = egui::Stroke::new(2.0 * fit.scale, colour(palette::DARK_RED));
                painter.add(egui::Shape::convex_polygon(
                    points.to_vec(),
                    colour(palette::ORANGE),
                    stroke,
                ));
            }
            Op::Arrow { x, y, left } => {
                let (tip, base) =
                    if *left { (0.0, layout::CURSOR_WIDTH) } else { (layout::CURSOR_WIDTH, 0.0) };
                let points = [(base, 0.0), (tip, 9.0), (base, layout::CURSOR_HEIGHT)]
                    .map(|(dx, dy)| fit.point(x + dx, y + dy));
                let stroke = egui::Stroke::new(2.0 * fit.scale, colour(palette::DARK_RED));
                painter.add(egui::Shape::convex_polygon(
                    points.to_vec(),
                    colour(palette::ORANGE),
                    stroke,
                ));
            }
            Op::Portrait { rect, picture } => portrait(ui, &painter, &fit, art, *rect, *picture),
            Op::Card { rect, attack_z, defence_z } => {
                match art.card(ui.ctx(), *attack_z, *defence_z) {
                    Some((id, size)) => {
                        // The card's art keeps its proportions, centred in the rect
                        let area = fit.rect(*rect);
                        let scale = (area.width() / size.x).min(area.height() / size.y);
                        let drawn = egui::Rect::from_center_size(area.center(), size * scale);
                        let uv =
                            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                        painter.image(id, drawn, uv, egui::Color32::WHITE);
                    }
                    None => paint_fit(
                        ui,
                        picture,
                        &fit,
                        &ssd_menus::screens::pixel_card(*rect, *attack_z, *defence_z),
                        art,
                    ),
                }
            }
            Op::Symbol { rect, symbol } => {
                if let Some(id) = art.symbol(ui.ctx(), *symbol) {
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    painter.image(id, fit.rect(*rect), uv, egui::Color32::WHITE);
                }
            }
            Op::HandCard { rect, tiles, part } => match art.hand_card(ui.ctx(), tiles, *part) {
                Some(id) => {
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    painter.image(id, fit.rect(*rect), uv, egui::Color32::WHITE);
                }
                None => paint_fit(
                    ui,
                    picture,
                    &fit,
                    &ssd_menus::screens::cards::flat_part(*rect, *part),
                    art,
                ),
            },
            Op::CursorDown { x, y } | Op::CursorUp { x, y } => {
                let corners = if matches!(op, Op::CursorUp { .. }) {
                    [(9.0, 0.0), (18.0, 16.0), (0.0, 16.0)]
                } else {
                    [(0.0, 0.0), (18.0, 0.0), (9.0, 16.0)]
                };
                let points = corners.map(|(dx, dy)| fit.point(x + dx, y + dy));
                let stroke = egui::Stroke::new(2.0 * fit.scale, colour(palette::DARK_RED));
                painter.add(egui::Shape::convex_polygon(
                    points.to_vec(),
                    colour(palette::ORANGE),
                    stroke,
                ));
            }
            Op::Bar { rect, fraction, color } => {
                painter.rect_filled(fit.rect(*rect), 0.0, colour(palette::WHITE));
                let well = rect.grow(-layout::BAR_BORDER);
                painter.rect_filled(fit.rect(well), 0.0, colour(palette::BLACK));
                let filled = Rect::new(well.x, well.y, well.w * fraction.clamp(0.0, 1.0), well.h);
                painter.rect_filled(fit.rect(filled), 0.0, colour(*color));
            }
        }
    }
}

/// The card art's part of a draw list's [`CardPart`].
fn hd_part(part: CardPart) -> ssd_hd::CardPart {
    match part {
        CardPart::Whole => ssd_hd::CardPart::WHOLE,
        CardPart::Attack => ssd_hd::CardPart::ATTACK,
        CardPart::Symbol => ssd_hd::CardPart::SYMBOL,
        CardPart::Defence => ssd_hd::CardPart::DEFENCE,
    }
}

/// The stroke widths of a [`Op::Pointer`]: the wide outline and the narrower line on it.
const POINTER_EDGE: f32 = 5.0;
const POINTER_RING: f32 = 2.0;

/// A menu window in high contrast: a white line outside a black frame, and white paper.
fn window_contrast(painter: &egui::Painter, fit: &Fit, rect: Rect) {
    let black = colour(palette::BLACK);
    let white = colour(palette::WHITE);
    painter.rect_filled(fit.rect(rect.grow(layout::LINE)), 0.0, white);
    painter.rect_filled(fit.rect(rect), 0.0, black);
    painter.rect_filled(fit.rect(rect.grow(-layout::FRAME)), 0.0, white);
}

/// A menu window: the dark-red line outside the orange frame, the frame, the dark-red line inside
/// it, the cream paper, and a corner cap on each corner.
fn window(painter: &egui::Painter, fit: &Fit, rect: Rect) {
    let dark = colour(palette::DARK_RED);
    painter.rect_filled(fit.rect(rect.grow(layout::LINE)), 0.0, dark);
    painter.rect_filled(fit.rect(rect), 0.0, colour(palette::ORANGE));
    painter.rect_filled(fit.rect(rect.grow(-layout::FRAME)), 0.0, dark);
    painter.rect_filled(
        fit.rect(rect.grow(-(layout::FRAME + layout::LINE))),
        0.0,
        colour(palette::CREAM),
    );
    let overhang = layout::CAP_OVERHANG;
    let corners = [
        (rect.x - overhang, rect.y - overhang),
        (rect.right() - layout::CAP + overhang, rect.y - overhang),
        (rect.x - overhang, rect.bottom() - layout::CAP + overhang),
        (rect.right() - layout::CAP + overhang, rect.bottom() - layout::CAP + overhang),
    ];
    for (x, y) in corners {
        let cap = Rect::new(x, y, layout::CAP, layout::CAP);
        painter.rect_filled(fit.rect(cap), 0.0, dark);
        painter.rect_filled(fit.rect(cap.grow(-layout::LINE)), 0.0, colour(palette::CAP));
    }
}

/// A square portrait frame: white line, black border, and the picture of the object at the largest
/// whole scale that fits (or the empty box with its label).
fn portrait(
    ui: &egui::Ui,
    painter: &egui::Painter,
    fit: &Fit,
    art: &mut Art,
    rect: Rect,
    picture: Option<Picture>,
) {
    painter.rect_filled(fit.rect(rect.grow(2.0)), 0.0, colour(palette::WHITE));
    painter.rect_filled(fit.rect(rect), 0.0, colour(palette::BLACK));
    let inner = rect.grow(-layout::PORTRAIT_FRAME);
    let texture = picture.and_then(|picture| art.texture(ui.ctx(), picture));
    // Nothing to show (an empty list, or a face with no picture): the box stays empty, never a
    // stand-in text
    if let Some(id) = texture {
        // A box under two pictures wide (the favoured row of the Cards screen) shows its picture the box's size
        let whole = (inner.w / layout::PICTURE).floor().max(1.0);
        let side = if whole < 2.0 { inner.w.min(inner.h) } else { layout::PICTURE * whole };
        let picture = Rect::new(
            inner.x + (inner.w - side) / 2.0,
            inner.y + (inner.h - side) / 2.0,
            side,
            side,
        );
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        painter.image(id, fit.rect(picture), uv, egui::Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::filter::Filters;
    use ssd_menus::Style;
    use std::sync::Arc;

    #[test]
    fn a_patch_of_the_field_is_at_the_originals_pixels_in_every_picture() {
        let mut art = Art::empty();
        let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
        for (width, left, right) in
            [(256, 16.0 / 256.0, 80.0 / 256.0), (372, 74.0 / 372.0, 138.0 / 372.0)]
        {
            let rgba = vec![0; width as usize * 239 * 4];
            art.keep_field(
                1,
                FieldSource::Pixels { width, height: 239, rgba, logical: None },
                false,
            );
            let patch = art.patch([16.0, 0.0, 80.0, 239.0]);
            assert!(near(patch.min.x, left) && near(patch.max.x, right), "{width}: {patch:?}");
            assert!(near(patch.min.y, 0.0) && near(patch.max.y, 1.0));
        }
        // An Enhanced picture says where the original's window is: not in the middle at an edge of the map
        art.note_field_shared(&a_wide_picture_with_the_window_at(1));
        let patch = art.patch([0.0, 0.0, 128.0, 239.0]);
        assert!(near(patch.min.x, 1.0 / 12.0) && near(patch.max.x, 4.0 / 12.0), "{patch:?}");
        art.set_shape(Shape { crop: true, filters: Filters::default() });
        let patch = art.patch([0.0, 0.0, 128.0, 239.0]);
        assert!(near(patch.min.x, 0.0) && near(patch.max.x, 0.5), "{patch:?}");
    }

    #[test]
    fn the_cards_come_from_the_cartridge_without_the_packs_card_art() {
        // A blank cartridge image, long enough for the UI tiles
        let rom = vec![0_u8; 0x11 * 0x8000 + 0x36 + 384 * 16];
        let hand = [0x96_u16; ssd_hd::CARD_WORDS];
        let drawn =
            |cards: ssd_hd::CardArt| cards.compose(&hand, ssd_hd::CardPart::WHOLE).is_some();
        assert!(drawn(card_art(None, &rom).expect("no pack")));
        let pack = tempfile::tempdir().unwrap();
        assert!(drawn(card_art(Some(pack.path()), &rom).expect("a pack with no card art")));
        // The pack's card art (here with no tile at all) is the one used
        std::fs::create_dir_all(pack.path().join("art/cards")).unwrap();
        std::fs::write(pack.path().join(ssd_hd::cards::INDEX), "tile = []\n").unwrap();
        assert!(!drawn(card_art(Some(pack.path()), &rom).expect("the pack's")));
    }

    /// An Enhanced 16:9 picture whose pixels are all different, with the original window in its middle.
    fn a_wide_picture() -> SharedHd {
        a_wide_picture_with_the_window_at(3)
    }

    fn a_wide_picture_with_the_window_at(x: u32) -> SharedHd {
        let (width, height) = (12_u32, 4_u32);
        let rgba = (0..width * height).flat_map(|n| [n as u8, 200 - n as u8, 7, 255]).collect();
        let logical = ssd_hd::Rect { x, y: 0, width: 6, height: 4 };
        SharedHd::new(ssd_hd::world::WideHd {
            picture: ssd_hd::HdFrame { rgba, width, height, scale: 1, logical },
            scene: ssd_hd::world::Scene::Field,
            bordered: false,
            logical: ssd_hd::world::Rect::default(),
            hud: ssd_hd::world::Rect::default(),
            stats: ssd_hd::world::WideStats::default(),
        })
    }

    /// The pixels and the size of the backdrop as the menus paint it.
    fn painted_backdrop(art: &mut Art) -> ([usize; 2], Vec<u8>) {
        let ctx = egui::Context::default();
        let id = art.backdrop(&ctx).expect("a field is kept");
        let textures = ctx.tex_manager();
        let mut delta = textures.write().take_delta();
        let deltas = delta.set.remove(&id).expect("the backdrop is uploaded");
        delta.clear();
        let image = match &deltas.last().expect("one upload").image {
            egui::ImageData::Color(image) => Arc::clone(image),
        };
        (image.size, image.pixels.iter().flat_map(egui::Color32::to_array).collect())
    }

    #[test]
    fn a_backgrounded_menu_keeps_the_field_and_its_off_centre_window() {
        let mut hd = Hd::for_test();
        hd.note_field_picture(&a_wide_picture_with_the_window_at(1));
        let bytes = hd.field_bytes().unwrap();
        let mut resumed = Hd::for_test();
        resumed.restore_field(&bytes).unwrap();
        assert!(!resumed.art.bordered());
        for crop in [false, true] {
            let shape = Shape { crop, filters: Filters { scanlines: 2, crt: 1 } };
            hd.art.set_shape(shape);
            resumed.art.set_shape(shape);
            let patch = [16.0, 0.0, 80.0, 239.0];
            assert_eq!(resumed.art.patch(patch), hd.art.patch(patch));
            assert_eq!(painted_backdrop(&mut resumed.art), painted_backdrop(&mut hd.art));
        }
        let mut damaged = bytes;
        damaged[..size_of::<u32>()].fill(0xff);
        assert!(resumed.restore_field(&damaged).is_err(), "the window is outside the picture");
    }

    #[test]
    fn fill_still_recognises_a_one_screen_room_after_a_restart() {
        let mut room = a_wide_picture();
        Arc::get_mut(&mut room.picture).unwrap().bordered = true;
        let mut hd = Hd::for_test();
        hd.note_field_picture(&room);
        assert!(hd.art.bordered());
        let mut resumed = Hd::for_test();
        resumed.restore_field(&hd.field_bytes().unwrap()).unwrap();
        assert!(resumed.art.bordered());
    }

    #[test]
    fn the_backdrop_of_a_menu_is_the_picture_the_window_shows_in_every_shape() {
        let picture = a_wide_picture();
        for crop in [false, true] {
            for filters in [Filters::default(), Filters { scanlines: 2, crt: 1 }] {
                let shape = Shape { crop, filters };
                let mut art = Art::empty();
                art.note_field_shared(&picture);
                art.set_shape(shape);
                let (size, pixels) = painted_backdrop(&mut art);

                let hd = &picture.picture.picture;
                let logical = hd.logical;
                let live = GameView {
                    rgba: &hd.rgba,
                    width: hd.width,
                    height: hd.height,
                    pixel_aspect: 1.0,
                    smooth: false,
                    fill: None,
                    logical: Some([logical.x, logical.y, logical.width, logical.height]),
                    serial: None,
                };
                let mut buffer = filter::Buffer::default();
                let live = filter::shape(live, shape, &mut buffer);
                assert_eq!(size, [live.width as usize, live.height as usize], "{shape:?}");
                assert_eq!(pixels, live.rgba, "{shape:?}");
            }
        }
    }

    #[test]
    fn a_menu_kept_clear_of_the_touch_controls_leaves_the_picture_as_it_is() {
        let at = |x: f32, y: f32, w: f32, h: f32| {
            egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
        };
        let picture = at(85.0, 0.0, 754.0, 424.0);
        let clear = at(170.0, 0.0, 600.0, 380.0);
        let mut list = DrawList::new();
        list.push(Op::Backdrop);
        // The layout: all of the logical space but its rim (a fill of the whole space is a ground, and covers).
        let rim = 10.0;
        let inside = Rect::new(rim, rim, layout::WIDTH - 2.0 * rim, layout::HEIGHT - 2.0 * rim);
        list.fill(inside, palette::ORANGE);
        let mut art = Art::empty();
        art.note_field_shared(&a_wide_picture());
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(at(0.0, 0.0, 924.0, 424.0)),
            ..egui::RawInput::default()
        };
        let mut output =
            ctx.run_ui(raw, |ui| paint_clear(ui, picture, Some(clear), &list, &mut art));
        output.textures_delta.clear();
        let bounds: Vec<egui::Rect> = output
            .shapes
            .iter()
            .map(|clipped| clipped.shape.visual_bounding_rect())
            .filter(egui::Rect::is_positive)
            .collect();
        assert_eq!(bounds.first(), Some(&picture), "the backdrop covers the whole picture");
        let layout = bounds.last().expect("the layout");
        assert!(clear.contains_rect(*layout), "{layout:?} is out of {clear:?}");
    }

    #[test]
    fn a_veil_over_a_menu_kept_clear_of_the_touch_controls_still_covers_the_picture() {
        let at = |x: f32, y: f32, w: f32, h: f32| {
            egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))
        };
        let picture = at(85.0, 0.0, 754.0, 424.0);
        let clear = at(170.0, 0.0, 600.0, 380.0);
        let window = Rect::new(340.0, 220.0, 600.0, 270.0);
        let mut list = DrawList::new();
        list.fill(layout::COVER, palette::BLACK);
        list.fill(Rect::new(0.0, 0.0, layout::WIDTH, layout::HEIGHT), palette::ORANGE);
        list.fill(window, palette::BLACK);
        let mut art = Art::empty();
        let ctx = egui::Context::default();
        let raw = egui::RawInput {
            screen_rect: Some(at(0.0, 0.0, 924.0, 424.0)),
            ..egui::RawInput::default()
        };
        let mut output =
            ctx.run_ui(raw, |ui| paint_clear(ui, picture, Some(clear), &list, &mut art));
        output.textures_delta.clear();
        let bounds: Vec<egui::Rect> = output
            .shapes
            .iter()
            .map(|clipped| clipped.shape.visual_bounding_rect())
            .filter(egui::Rect::is_positive)
            .collect();
        assert_eq!(bounds, [picture, picture, Fit::new(clear).rect(window)]);
    }

    #[test]
    fn the_cards_screen_names_each_kanji_as_the_battles_tooltip_does() {
        use ssd_menus::screens::cards::Card;
        let words = ssd_hd::symbol_words();
        for (symbol, expected) in words.into_iter().enumerate() {
            let card = Card { attack: 1, defence: 1, symbol: symbol as u8, tiles: Vec::new() };
            assert_eq!(card.words(), expected, "symbol {symbol}");
        }
    }

    /// Work RAM as the title has it (see [`on_title`]).
    fn title_wram() -> Vec<u8> {
        let mut wram = vec![0_u8; 0x20000];
        wram[(d::GAME_MODE - 0x7E_0000) as usize] = TITLE_MODE;
        wram[TITLE_SHOWN] = 1;
        wram
    }

    /// A battery save with a game in it, which the title's "Edit saves" needs.
    fn a_saved_game() -> Vec<u8> {
        let mut save = ssd_save::SaveFile::blank();
        save.set_slot(0, &ssd_save::Slot::empty()).unwrap();
        save.as_bytes().to_vec()
    }

    #[test]
    fn the_title_shortcuts_fit_below_the_last_credit_in_both_aspects() {
        let list = ssd_menus::saveedit::title_strip(true, 0.0, |_| true);
        let Op::Window { rect } = list.ops()[0] else { panic!("missing title hints") };
        for width in [1280.0, 960.0] {
            let picture = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 720.0));
            let bounds = Fit::title(picture).rect(rect.grow(layout::CAP_OVERHANG));
            assert!(bounds.top() >= 668.0, "the strip must leave the last credit visible");
            assert!(picture.contains_rect(bounds));
        }
    }

    #[test]
    fn the_title_hints_clear_start_and_select_in_full_screen() {
        use crate::touch::settings::{Group, Picture, Settings};

        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(914.0, 412.0));
        let settings = Settings { picture: Picture::Full, ..Settings::default() };
        let mut touch = crate::touch::Touch::new(true, settings, screen);
        let buttons = touch.geometry().group_bounds(Group::StartSelect).unwrap();
        let mut hd = Hd::for_test();
        hd.allow_editor(true);
        let hints = |touch: &crate::touch::Touch| {
            let save = a_saved_game();
            let list = hd
                .overlay(&title_wram(), &[], Some(&save), video::Aspect::Wide, Some(touch))
                .unwrap();
            let Op::Window { rect } = list.ops()[0] else { panic!("missing title hints") };
            Fit::title(screen).rect(rect)
        };
        assert!(!hints(&touch).intersects(buttons));
        touch.hidden = true;
        assert!(hints(&touch).intersects(buttons), "the hints are back at the bottom");
    }

    #[test]
    fn the_title_hints_are_placed_by_the_picture_not_by_the_area_around_it() {
        use crate::touch::settings::{Picture, Settings};

        // A 16:10 tablet: the area the layout gives the picture has a band above and below the 16:9 picture
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0));
        let settings = Settings { picture: Picture::Full, ..Settings::default() };
        let touch = crate::touch::Touch::new(true, settings, screen);
        let mut hd = Hd::for_test();
        hd.allow_editor(true);
        let save = a_saved_game();
        let list =
            hd.overlay(&title_wram(), &[], Some(&save), video::Aspect::Wide, Some(&touch)).unwrap();
        let Op::Window { rect } = list.ops()[0] else { panic!("missing title hints") };
        assert!(rect.y > layout::HEIGHT / 2.0, "Start and Select are below the picture's hints");
    }

    #[test]
    fn the_title_hints_never_cover_the_frame_rate_line() {
        use crate::touch::STATS_BOTTOM;
        use crate::touch::settings::{Picture, Settings};

        let mut hd = Hd::for_test();
        hd.allow_editor(true);
        let save = a_saved_game();
        // Phones, a 16:9 handheld, a 16:10 tablet and a nearly square foldable screen, both ways up.
        let sizes = [(914.0, 412.0), (832.0, 468.0), (1280.0, 800.0), (841.0, 673.0)];
        let screens = sizes.into_iter().flat_map(|(long, short)| [(long, short), (short, long)]);
        for (width, height) in screens {
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, height));
            for picture in [Picture::Standard, Picture::Large, Picture::Full] {
                let settings = Settings { picture, show_fps: true, ..Settings::default() };
                let touch = crate::touch::Touch::new(true, settings, screen);
                for aspect in [video::Aspect::Original, video::Aspect::Wide, video::Aspect::Fill] {
                    let list =
                        hd.overlay(&title_wram(), &[], Some(&save), aspect, Some(&touch)).unwrap();
                    let Op::Window { rect } = list.ops()[0] else { panic!("missing title hints") };
                    let geometry = touch.geometry();
                    let fit = Fit::title(picture_in(geometry.picture, aspect));
                    let case = format!("{width}x{height} {picture:?} {aspect:?}");
                    let drawn = fit.rect(rect.grow(layout::CAP_OVERHANG));
                    // Half a point of slack for the rounding of the two scales
                    assert!(
                        drawn.top() >= STATS_BOTTOM - 0.5,
                        "{case}: on the frame rate, {drawn:?}"
                    );
                    let window = fit.rect(rect);
                    assert!(
                        !geometry.items.iter().any(|b| b.shape.bounds().intersects(window)),
                        "{case}: on a button, {window:?}"
                    );
                }
            }
        }
    }

    /// The words the HD draws over the game.
    fn over_the_game(hd: &Hd, wram: &[u8]) -> Vec<String> {
        let list = hd.overlay(wram, &[], Some(&a_saved_game()), video::Aspect::Wide, None);
        list.map_or_else(Vec::new, |list| {
            list.texts().map(|(_, _, text)| text.to_owned()).collect()
        })
    }

    #[test]
    fn y_on_the_title_opens_the_data_packs_and_the_hint_bar_says_so() {
        let mut hd = Hd::for_test();
        hd.allow_editor(true);
        let wram = title_wram();
        let shown = over_the_game(&hd, &wram);
        for text in ["Select", "Edit saves", "Y", "Data packs"] {
            assert!(shown.iter().any(|t| t == text), "{text}: {shown:?}");
        }
        // Without a save there is nothing to edit; the packs are there all the same.
        let list = hd.overlay(&wram, &[], None, video::Aspect::Wide, None).expect("the hint bar");
        let alone: Vec<&str> = list.texts().map(|(_, _, text)| text).collect();
        assert_eq!(alone, ["Y", "Data packs"]);
        assert!(hd.can_open_packs(&wram));
        hd.key(Key::ResetPage, &wram);
        assert_eq!(hd.driver().screen(), Some(ssd_menus::view::Screen::Mods));
        assert!(!hd.can_open_packs(&wram), "it is open");
        assert!(over_the_game(&hd, &wram).is_empty(), "no hint over the screen");
        hd.key(Key::Cancel, &wram);
        assert_eq!(hd.driver().curtain(), Curtain::Down);
    }

    #[test]
    fn the_title_shortcuts_stay_available_without_covering_the_scrolling_intro() {
        let mut hd = Hd::for_test();
        hd.allow_editor(true);
        let mut wram = title_wram();
        wram[TITLE_SHOWN] = 0;
        assert!(over_the_game(&hd, &wram).is_empty(), "no hint over the story");
        hd.key(Key::ResetPage, &wram);
        assert_eq!(hd.driver().screen(), Some(ssd_menus::view::Screen::Mods));
    }

    #[test]
    fn in_a_chapter_session_the_title_offers_nothing() {
        let mut hd = Hd::for_test();
        hd.allow_editor(true);
        hd.chapter_session = true;
        let wram = title_wram();
        assert!(over_the_game(&hd, &wram).is_empty(), "the title passes by while it reloads");
        hd.key(Key::ResetAll, &wram);
        assert!(!hd.editor_wanted, "Select edits no save");
        hd.key(Key::ResetPage, &wram);
        assert_eq!(hd.driver().curtain(), Curtain::Down);
        assert!(!hd.can_open_packs(&wram));
        // On the chapter's field the packs open from the touch MENU: that is where Main game is.
        let mut field = vec![0_u8; 0x20000];
        field[(d::GAME_MODE - 0x7E_0000) as usize] = 1;
        assert!(hd.can_open_packs(&field));
    }

    #[test]
    fn no_data_packs_while_a_replay_records_or_a_menu_of_the_game_holds_the_field() {
        let mut hd = Hd::for_test();
        let wram = title_wram();
        assert!(!hd.can_open_packs(&wram), "not while the editor is not allowed (a replay)");
        hd.allow_editor(true);
        let mut menu = vec![0_u8; 0x20000];
        menu[(d::FIELD_STATE - 0x7E_0000) as usize] = 2;
        assert!(!hd.can_open_packs(&menu), "a battle holds the field");
    }

    #[test]
    fn a_run_that_does_not_persist_writes_no_sidecar_and_leaves_a_damaged_one_as_it_is() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        let bag = sidecar_path();
        paths::set_persistent(false);
        write_beside(&bag, b"bags").unwrap();
        assert!(!bag.exists() && !paths::saves_dir().exists(), "no sidecar, no saves folder");
        // A damaged sidecar is read as none, and the file stays where it is.
        std::fs::create_dir_all(paths::saves_dir()).unwrap();
        std::fs::write(&bag, b"garbage").unwrap();
        assert!(read_sidecar().is_ok());
        assert_eq!(std::fs::read(&bag).unwrap(), b"garbage", "the damaged file is unchanged");
        assert!(!bag.with_extension("bag.bad").exists());
        // A windowed run writes the sidecar, and keeps a damaged one aside.
        paths::set_persistent(true);
        write_beside(&bag, b"bags").unwrap();
        assert_eq!(std::fs::read(&bag).unwrap(), b"bags");
        std::fs::write(&bag, b"garbage").unwrap();
        read_sidecar().unwrap();
        assert!(bag.with_extension("bag.bad").exists(), "the damaged file was moved aside");
        assert!(!bag.exists());
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn the_colours_widen_five_bits_to_eight_by_repeating_their_top_bits() {
        assert_eq!(snes_rgb(0x0000), [0, 0, 0]);
        assert_eq!(snes_rgb(0x7FFF), [255, 255, 255]);
        // 26 (0b11010) widens to 0b11010110 = 214, as the console shows it.
        assert_eq!(snes_rgb(26 << 5), [0, 214, 0]);
        assert_eq!(snes_rgb(0x001F), [255, 0, 0]);
    }

    #[test]
    fn index_zero_is_transparent_and_the_others_take_the_palette() {
        let mut palette = [0_u16; 16];
        palette[1] = 0x001F;
        let portrait = Portrait { half: 0, characters: Vec::new(), pixels: vec![0, 1], palette };
        let pixels = rgba(&portrait);
        assert_eq!(pixels, [0, 0, 0, 0, 255, 0, 0, 255]);
    }

    #[test]
    fn the_scene_fits_the_area_and_keeps_its_proportions() {
        let area = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1440.0, 900.0));
        let fit = Fit::new(area);
        assert!((fit.scale - 1.125).abs() < 1e-6, "width is the limit: 1440 / 1280");
        assert_eq!(fit.point(0.0, 0.0), egui::pos2(0.0, 45.0), "centred vertically");
        let square = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(640.0, 720.0));
        assert!((Fit::new(square).scale - 0.5).abs() < 1e-6);
    }

    /// The egui context the menus' text is measured with: the theme's fonts, laid out once. The
    /// first pass uploads the font atlas, which nothing paints here, so its delta is cleared (epaint
    /// asserts in debug builds that a delta is handled before it is dropped).
    fn measuring_context() -> egui::Context {
        let ctx = egui::Context::default();
        theme::install(&ctx);
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
        output.textures_delta.clear();
        ctx
    }

    /// The boxes, in points, of what `list` paints over `fit`'s picture: a window with its frame and
    /// its corner caps, a portrait with its white line, the bars, the cursors and arrows, the text
    /// runs (measured in the font they are painted in). The backdrop is the picture itself: left out.
    fn painted_boxes(ctx: &egui::Context, fit: &Fit, list: &DrawList) -> Vec<egui::Rect> {
        let logical = |rect: Rect| fit.rect(rect);
        let mut boxes = Vec::new();
        for op in list.ops() {
            match op {
                Op::Backdrop | Op::FieldPatch { .. } => {}
                Op::Fill { rect, .. }
                | Op::Disc { rect, .. }
                | Op::Outline { rect, .. }
                | Op::Bar { rect, .. }
                | Op::Card { rect, .. }
                | Op::HandCard { rect, .. }
                | Op::Symbol { rect, .. } => {
                    boxes.push(logical(*rect));
                }
                Op::Window { rect } | Op::WindowHc { rect } => {
                    boxes.push(logical(rect.grow(layout::CAP_OVERHANG.max(layout::LINE))));
                }
                Op::Portrait { rect, .. } => boxes.push(logical(rect.grow(2.0))),
                Op::CursorDown { x, y } | Op::CursorUp { x, y } => {
                    boxes.push(logical(Rect::new(*x, *y, 18.0, 16.0)));
                }
                Op::Pointer { rect, .. } => boxes.push(logical(rect.grow(POINTER_EDGE / 2.0))),
                Op::Cursor { x, y } | Op::Arrow { x, y, .. } => {
                    boxes.push(logical(Rect::new(
                        *x,
                        *y,
                        layout::CURSOR_WIDTH,
                        layout::CURSOR_HEIGHT,
                    )));
                }
                Op::Line { from, to, width, .. } => {
                    let (x0, x1) = (from.0.min(to.0), from.0.max(to.0));
                    let (y0, y1) = (from.1.min(to.1), from.1.max(to.1));
                    boxes.push(logical(Rect::new(x0, y0, x1 - x0, y1 - y0).grow(width / 2.0)));
                }
                Op::Text { x, y, text, size, align, .. } => {
                    boxes.push(text_box(ctx, fit, (*x, *y), text, *size, *align));
                }
            }
        }
        boxes
    }

    /// The box, in points, of a text run of `text` at `size` logical pixels, anchored at `at` in logical pixels,
    /// measured in the font it is painted in.
    fn text_box(
        ctx: &egui::Context,
        fit: &Fit,
        at: (f32, f32),
        text: &str,
        size: f32,
        align: ssd_menus::Align,
    ) -> egui::Rect {
        let galley = ctx.fonts_mut(|fonts| {
            fonts.layout_no_wrap(
                text.to_owned(),
                theme::game(size * fit.scale),
                egui::Color32::WHITE,
            )
        });
        let anchor = match align {
            ssd_menus::Align::Left => egui::Align2::LEFT_CENTER,
            ssd_menus::Align::Centre => egui::Align2::CENTER_CENTER,
            ssd_menus::Align::Right => egui::Align2::RIGHT_CENTER,
        };
        anchor.anchor_size(fit.point(at.0, at.1), galley.size())
    }

    /// The screens of the menus in their worst cases: every command and row, the longest names, a
    /// party of nine (the most the records hold), a full bag of 24 stacks, and each sheet.
    fn every_screen() -> Vec<DrawList> {
        let mut plain = plain_screens();
        plain.extend(shop_screens());
        let styles = [
            Style { large_text: true, ..Style::default() },
            Style { contrast: true, safe_cursor: true, ..Style::default() },
            Style { large_text: true, contrast: true, safe_cursor: true },
        ];
        let mut screens = plain.clone();
        for style in styles {
            screens.extend(plain.iter().map(|list| style.apply(list.clone())));
        }
        screens
    }

    /// An Order view of `count` members of the longest names.
    fn order_view(
        count: usize,
        cursor: usize,
        held: Option<usize>,
        changed: bool,
    ) -> ssd_menus::screens::OrderView {
        use ssd_menus::screens::{OrderMember, OrderView};
        OrderView {
            members: (0..count)
                .map(|i| OrderMember { name: format!("Tsumuri Maima {i}"), face: Some(28) })
                .collect(),
            cursor,
            held,
            changed,
            can_undo: changed,
        }
    }

    /// A Status view of `count` members of the worst figures: the longest name, six-digit figures, five techniques.
    fn status_view(count: usize, cursor: usize) -> ssd_menus::screens::StatusView {
        use ssd_menus::screens::{StatusMember, StatusView, Technique};
        let member = |i: usize| StatusMember {
            name: format!("Tien Shinhan {i}"),
            level: 999,
            hp: 65_535,
            max_hp: 65_535,
            ki: 65_535,
            max_ki: 65_535,
            bp: 16_777_215,
            pla: 99,
            exp: 16_777_215,
            to_next: 16_777_215,
            class: 2,
            face: Some(28),
            techniques: (0..5)
                .map(|n| Technique { name: format!("Dragon Thunder {n}"), cost: 255 })
                .collect(),
        };
        StatusView { members: (0..count).map(member).collect(), cursor }
    }

    /// The screens in the design as drawn: see [`every_screen`].
    /// The shop with its keeper and with nobody in it, on its Buy list and at its first question.
    fn shop_screens() -> Vec<DrawList> {
        use ssd_menus::screens::shop::{Count, Entry, Message, ShopView, Trade, shop_screen};
        let entry =
            |object, name: &str| Entry { object, name: name.into(), price: Some(30), units: None };
        let entries: Vec<Entry> = (0..8).map(|k| entry(k, "Senzu Bean")).collect();
        let view = |keeper: &str, face, list: Option<Trade>| ShopView {
            keeper: keeper.into(),
            face,
            zeni: 999,
            list,
            entries: if list.is_some() { entries.clone() } else { Vec::new() },
            cursor: 1,
            help: vec!["Heals the party.".into()],
            held: 2,
            count: None,
            message: Message {
                text: "Nobody is here. A note says to leave the money.".into(),
                more: false,
                question: list.is_none().then_some((["Buy", "Sell"], 0)),
            },
        };
        let mut screens = Vec::new();
        for (keeper, face) in [("Clerk", Some(1)), ("", None)] {
            for list in [Some(Trade::Buy), None] {
                screens.push(shop_screen(&view(keeper, face, list)));
            }
        }
        for list in [Trade::Buy, Trade::Sell] {
            let count = Count { units: 10, max: 99, zeni: 999, after: 999, full: true };
            screens.push(shop_screen(&ShopView {
                count: Some(count),
                ..view("Clerk", None, Some(list))
            }));
        }
        screens
    }

    fn plain_screens() -> Vec<DrawList> {
        use ssd_menus::cheats::{Cheats, Row, Setting, ZMode, ZTarget};
        use ssd_menus::view::{
            BagView, Member, MenuView, Screen, Selected, Sheet, Slot, StackView, Tab,
        };
        let member = |name: &str, face| Member {
            name: name.into(),
            level: 99,
            hp: 999,
            max_hp: 999,
            ki: 999,
            max_ki: 999,
            bp: 16_777_215,
            face,
        };
        let party: Vec<Member> =
            (0..9).map(|i| member(&format!("Tien Shinhan {i}"), Some(28))).collect();
        let base = MenuView {
            screen: Screen::Command,
            bag: None,
            town: false,
            flying: false,
            cursor: 0,
            page: 0,
            zeni: 999,
            party: party.clone(),
            items: Vec::new(),
            selected: None,
        };
        let mut screens = Vec::new();
        for cursor in 0..5 {
            screens.push(ssd_menus::screens::command(&MenuView { cursor, ..base.clone() }));
        }
        for cursor in 0..4 {
            screens.push(ssd_menus::screens::command(&MenuView {
                town: true,
                cursor,
                ..base.clone()
            }));
        }
        for cursor in 0..3 {
            screens.push(ssd_menus::screens::command(&MenuView {
                flying: true,
                cursor,
                ..base.clone()
            }));
        }
        for cursor in 0..7 {
            screens.push(ssd_menus::screens::scene(&MenuView {
                screen: Screen::Menu,
                cursor,
                ..base.clone()
            }));
        }
        let items: Vec<Slot> = (0..24)
            .map(|i| Slot { object: i, attribute: 0xC0, name: "Dragon Radar Plus".into() })
            .collect();
        let stacks: Vec<StackView> = (0..24)
            .map(|i| StackView {
                id: i,
                object: i as u8,
                name: "Dragon Radar Plus".into(),
                count: 99,
                usable: i % 2 == 0,
                droppable: true,
                ally: i % 3 == 0,
            })
            .collect();
        let selected = Selected {
            object: 2,
            name: "Dragon Radar Plus".into(),
            price: Some(255),
            help: vec!["Restores 25".into(), "HP and KI at once.".into(), "A third line.".into()],
            battle: true,
            field: true,
        };
        let bag = |sheet, notice| BagView {
            tab: Tab::All,
            stacks: stacks.clone(),
            used: 24,
            slots: 60,
            full: true,
            usable_here: true,
            droppable_here: true,
            sheet,
            choice: 1,
            notice,
        };
        for sheet in [Sheet::Browse, Sheet::Choose, Sheet::Confirm] {
            for page in 0..3 {
                for cursor in [0, 7] {
                    let view = MenuView {
                        screen: Screen::Items,
                        bag: Some(bag(sheet, Some("Bag full: nothing more can be taken."))),
                        items: items.clone(),
                        page,
                        cursor,
                        selected: Some(selected.clone()),
                        ..base.clone()
                    };
                    screens.push(ssd_menus::screens::items(&view));
                }
            }
        }
        screens.push(ssd_menus::screens::items(&MenuView {
            screen: Screen::Items,
            items,
            selected: None,
            ..base
        }));
        // The Status screen: a full party of the longest names and figures with the cursor on each member, and a short one.
        for cursor in 0..9 {
            screens.push(ssd_menus::screens::status_screen(&status_view(9, cursor)));
        }
        screens.push(ssd_menus::screens::status_screen(&status_view(1, 0)));
        // The Order screen: the longest names, the cursor on each slot and on Apply, a member held at each slot, a
        // changed order, and a party of nine (the most the records hold).
        for (count, changed) in [(5, false), (5, true), (9, true)] {
            for cursor in 0..=count {
                for held in [None, Some(cursor).filter(|&slot| slot < count)] {
                    screens.push(ssd_menus::screens::order_screen(&order_view(
                        count, cursor, held, changed,
                    )));
                }
            }
        }
        // The cheats screen: each row under the cursor, with nothing on and with every setting on (the longest
        // On list, the longest names), and the notice of a scripted fight.
        let names: Vec<String> = (0..12).map(|id| format!("Tsumuri Maima {id}")).collect();
        let mut busy = Cheats::neutral();
        for setting in Setting::ALL {
            busy.set_index(setting, setting.steps().len() - 1);
        }
        busy.set_random_battles_off(true);
        busy.set_z_mode(ZMode::Both);
        busy.set_z_target(ZTarget::Fighter(11));
        busy.set_zeni(true);
        busy.set_endless(true);
        for row in Row::ALL {
            for cheats in [Cheats::neutral(), busy] {
                let view = ssd_menus::view::CheatsView {
                    cheats,
                    row,
                    names: names.clone(),
                    spawner: None,
                };
                screens.push(ssd_menus::screens::cheats_screen(&view));
            }
        }
        // The Options screen: each page with the cursor on each of its rows (the two questions lie over the page they ask about, which
        // the text check cannot take).
        for category in ssd_menus::options::Category::ALL {
            for row in 0..category.rows().len().max(1) {
                let view = ssd_menus::view::OptionsView {
                    category,
                    row,
                    values: vec![1; category.rows().len()],
                    confirm: None,
                    restart: None,
                    video: None,
                    controls: None,
                };
                screens.push(ssd_menus::screens::options_screen(&view));
            }
        }
        screens.push(ssd_menus::screens::notice("Cheats off for this fight"));
        for lines in [
            MOVED_NOTE,
            SLOT_STATE_NOTE,
            REPLAY_LOAD_NOTE,
            UNSAVED_LOAD_NOTE,
            KEPT_STATE_NOTE,
            CHAPTER_DONE_NOTE,
            CHAPTER_ROAM_NOTE,
        ] {
            screens.push(ssd_menus::screens::note(lines));
        }
        for which in [SlotList::Continue, SlotList::Save] {
            screens.push(ssd_menus::screens::slot_badges(which, [true; 3], video::Aspect::Wide));
        }
        // Load game of the Options: a slot of a full party, one that cannot be read and an empty one, and the question.
        let saved = ssd_menus::screens::Summary {
            faces: vec![Some(1); 5],
            place: Some("King Kai's planet"),
            level: 99,
            zeni: 9999,
            items: 60,
        };
        for cursor in 0..3 {
            let view = ssd_menus::screens::ContinueView {
                slots: [
                    ssd_menus::screens::SlotState::Used(Some(saved.clone())),
                    ssd_menus::screens::SlotState::Used(None),
                    ssd_menus::screens::SlotState::Empty,
                ],
                badges: [true, true, false],
                cursor,
            };
            for ask in [None, Some(1)] {
                screens.push(ssd_menus::screens::load_list(&view, ask));
            }
        }
        screens
    }

    #[test]
    fn the_note_of_a_moved_party_waits_for_its_map_and_then_goes() {
        let mut wram = vec![0_u8; 0x2_0000];
        let mut note = HostNote::new(MOVED_NOTE, Some(64));
        for _ in 0..2 * NOTE_FRAMES {
            note.tick(&wram);
        }
        assert_eq!(note.shown(&wram), None, "the title is not the chapter's map");
        wram[0x01A0] = 64;
        for _ in 0..NOTE_FRAMES {
            assert_eq!(note.shown(&wram), Some(MOVED_NOTE));
            note.tick(&wram);
        }
        assert_eq!(note.shown(&wram), None, "then it goes");
        let at_once = HostNote::new(SLOT_STATE_NOTE, None);
        assert_eq!(at_once.shown(&[]), Some(SLOT_STATE_NOTE));
    }

    #[test]
    fn the_note_of_a_chapters_end_waits_for_the_restart_and_the_field() {
        let mut wram = vec![0_u8; 0x2_0000];
        let mode = (d::GAME_MODE - 0x7E_0000) as usize;
        wram[TITLE_PARTY_COUNT] = 7;
        let mut note = HostNote::after_restart(CHAPTER_DONE_NOTE);
        // The scene that ended the chapter is still on the field: nothing yet.
        for _ in 0..2 * NOTE_FRAMES {
            assert_eq!(note.shown(&wram), None, "before the game goes to its boot");
            note.tick(&wram);
        }
        (wram[mode], wram[TITLE_PARTY_COUNT]) = (TITLE_MODE, 0);
        note.tick(&wram);
        assert_eq!(note.shown(&wram), None, "not over the boot");
        // The save is loading: a party, another mode.
        (wram[mode], wram[TITLE_PARTY_COUNT]) = (0x0E, 7);
        note.tick(&wram);
        assert_eq!(note.shown(&wram), None, "not over the loading");
        wram[mode] = 0;
        for _ in 0..NOTE_FRAMES {
            assert_eq!(note.shown(&wram), Some(CHAPTER_DONE_NOTE));
            note.tick(&wram);
        }
        assert_eq!(note.shown(&wram), None, "then it goes");
    }

    #[test]
    fn every_element_of_every_hd_screen_lies_inside_the_game_picture() {
        let ctx = measuring_context();
        // A cover is larger than the picture on purpose, and the painting cuts it there.
        let covers = |op: &Op| matches!(op, Op::Fill { rect, .. } if *rect == layout::COVER);
        let screens: Vec<DrawList> = every_screen()
            .iter()
            .map(|list| {
                let mut rest = DrawList::new();
                list.ops().iter().filter(|op| !covers(op)).for_each(|op| rest.push(op.clone()));
                rest
            })
            .collect();
        // A picture of the Classic frame (256 x 224 at 8:7), a square one, a widescreen one, at the
        // sizes the window takes with the panel open and closed, and at display scales of 1.25 and 1.5.
        let areas = [
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1040.0, 800.0)),
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1280.0, 720.0)),
            egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(640.0, 480.0)),
            egui::Rect::from_min_size(egui::pos2(24.0, 40.0), egui::vec2(2560.0, 1360.0)),
        ];
        // ... the Classic frame (256 x 239 at 8:7), and the 16:9 frame of the widescreen view
        // (372 x 239 at 8:7), both in the live picture's rect.
        let frames = [
            (256, 224, 8.0 / 7.0),
            (256, 239, 8.0 / 7.0),
            (372, 239, 8.0 / 7.0),
            (256, 224, 1.0),
            (320, 180, 1.0),
        ];
        for ppp in [1.0, 1.25, 1.5] {
            for area in areas {
                for ((width, height, aspect), whole) in
                    frames.into_iter().flat_map(|frame| [(frame, true), (frame, false)])
                {
                    let picture =
                        crate::layout::picture_rect(ppp, area, width, height, aspect, whole);
                    assert!(area.contains_rect(picture), "{picture:?} in {area:?}");
                    let fit = Fit::new(picture);
                    let canvas = fit.rect(Rect::new(0.0, 0.0, layout::WIDTH, layout::HEIGHT));
                    assert!(picture.expand(0.01).contains_rect(canvas), "the logical space fits");
                    for (index, list) in screens.iter().enumerate() {
                        for boxed in painted_boxes(&ctx, &fit, list) {
                            assert!(
                                picture.expand(0.01).contains_rect(boxed),
                                "screen {index} at {ppp} ppp, {width}x{height} in {area:?}: \
                                 {boxed:?} is outside the picture {picture:?}"
                            );
                            assert!(
                                canvas.expand(0.01).contains_rect(boxed),
                                "screen {index}: {boxed:?}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn no_text_leaves_its_window_and_no_two_runs_share_their_capitals() {
        let ctx = measuring_context();
        let screens = every_screen();
        // The logical space at one point a pixel, so the sizes are the design's.
        let fit = Fit::new(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(layout::WIDTH, layout::HEIGHT),
        ));
        for (index, list) in screens.iter().enumerate() {
            let windows: Vec<Rect> = list
                .ops()
                .iter()
                .filter_map(|op| match op {
                    Op::Window { rect } | Op::WindowHc { rect } => Some(*rect),
                    _ => None,
                })
                .collect();
            // Each run with its capitals' band: the cap height centred on the run's box, which two runs must not share.
            let mut runs: Vec<(String, egui::Rect)> = Vec::new();
            for op in list.ops() {
                let Op::Text { x, y, text, size, align, .. } = op else { continue };
                let boxed = text_box(&ctx, &fit, (*x, *y), text, *size, *align);
                // The innermost window the run starts in: the run lies inside its cream paper.
                let innermost = windows
                    .iter()
                    .filter(|w| w.x <= *x && *x <= w.right() && w.y <= *y && *y <= w.bottom())
                    .min_by(|a, b| (a.w * a.h).total_cmp(&(b.w * b.h)));
                if let Some(window) = innermost {
                    let paper = fit.rect(window.grow(-(layout::FRAME + layout::LINE)));
                    assert!(
                        paper.expand(0.01).contains_rect(boxed),
                        "screen {index}: {text:?} at {boxed:?} leaves its window's paper {paper:?}"
                    );
                }
                let cap = 0.7 * size * fit.scale;
                let band =
                    egui::Rect::from_center_size(boxed.center(), egui::vec2(boxed.width(), cap));
                runs.push((text.clone(), band));
            }
            for (i, (a_text, a_band)) in runs.iter().enumerate() {
                for (b_text, b_band) in &runs[i + 1..] {
                    // A shadow is the same text drawn twice, so two equal runs may share their place.
                    if a_text == b_text {
                        continue;
                    }
                    let shared = a_band.intersect(*b_band);
                    assert!(
                        shared.width() <= 0.5 || shared.height() <= 0.5,
                        "screen {index}: {a_text:?} at {a_band:?} and {b_text:?} at {b_band:?} share {shared:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_scripted_fight_shows_the_off_notice_and_the_map_the_on_notice_for_two_seconds() {
        let mut wram = vec![0_u8; 0x2_0000];
        let mut notice = CheatNotice::default();
        notice.note(&wram);
        assert_eq!(notice.text(), None, "no cheat block: no notice");
        wram[GATE] = 1;
        notice.note(&wram);
        assert_eq!(
            notice.text(),
            None,
            "a gate byte without the block's marker is the power-on fill"
        );
        wram[BLOCK_MARKER..BLOCK_MARKER + MARKER_BYTES.len()].copy_from_slice(&MARKER_BYTES);
        notice.note(&wram);
        assert_eq!(notice.text(), Some(OFF_NOTICE), "the fight suspends the cheats");
        for _ in 1..NOTICE_FRAMES - 1 {
            notice.note(&wram);
        }
        assert_eq!(notice.text(), Some(OFF_NOTICE), "it shows for two seconds");
        notice.note(&wram);
        assert_eq!(notice.text(), None, "then it goes");
        for _ in 0..NOTICE_FRAMES {
            notice.note(&wram);
        }
        assert_eq!(notice.text(), None, "a gate that stays up shows its notice once");
        wram[GATE] = 0;
        notice.note(&wram);
        assert_eq!(notice.text(), Some(ON_NOTICE), "the map brings the cheats back");
    }

    #[test]
    fn the_original_slot_lists_are_found_from_the_game_mode_and_the_menu_step() {
        let mut wram = vec![0_u8; 0x2_0000];
        assert_eq!(slot_list(&wram), None);
        wram[0x24] = TITLE_SLOTS_MODE;
        assert_eq!(slot_list(&wram), Some(SlotList::Continue), "the title's Which slot?");
        wram[0x24] = 0x87;
        assert_eq!(slot_list(&wram), None, "the title's menu is not a slot list");
        let screen = (d::MENU_SCREEN - 0x7E_0000) as usize;
        let step = (d::MENU_STEP - 0x7E_0000) as usize;
        wram[screen] = SAVE_SCREEN;
        assert_eq!(slot_list(&wram), None, "the Save's step 0 is its question");
        wram[step] = SAVE_LIST_STEP;
        assert_eq!(slot_list(&wram), Some(SlotList::Save), "the Save's Which slot?");
        wram[screen] = 4;
        assert_eq!(slot_list(&wram), None, "the Menu list is no slot list");
    }

    #[test]
    fn the_font_of_the_menus_is_registered_in_the_theme() {
        let _ = theme::game(32.0);
    }

    #[test]
    fn a_button_is_a_key_when_it_goes_down_and_the_menu_reads_the_d_pad_and_a_b() {
        let none = Joypad::default();
        let down = Joypad { down: true, ..Joypad::default() };
        let down_and_a = Joypad { down: true, a: true, ..Joypad::default() };
        assert_eq!(keys_pressed(none, down), [Key::Down]);
        assert_eq!(keys_pressed(down, down), [], "held, not pressed again");
        assert_eq!(keys_pressed(down, down_and_a), [Key::Confirm]);
        let b = Joypad { b: true, ..Joypad::default() };
        assert_eq!(keys_pressed(none, b), [Key::Cancel]);
        assert_eq!(keys_pressed(none, Joypad { start: true, ..Joypad::default() }), []);
        let l = Joypad { l: true, ..Joypad::default() };
        let r = Joypad { r: true, ..Joypad::default() };
        assert_eq!(
            (keys_pressed(none, l), keys_pressed(none, r)),
            (vec![Key::TabBack], vec![Key::Tab])
        );
        let y = Joypad { y: true, ..Joypad::default() };
        let select = Joypad { select: true, ..Joypad::default() };
        assert_eq!(keys_pressed(none, y), [Key::ResetPage]);
        assert_eq!(keys_pressed(none, select), [Key::ResetAll]);
        let cross = Joypad { x: true, ..Joypad::default() };
        assert_eq!(keys_pressed(none, cross), [Key::Apply], "X applies the data packs");
        assert_eq!(keys_pressed(cross, cross), [], "a held X counts once");
    }
}
