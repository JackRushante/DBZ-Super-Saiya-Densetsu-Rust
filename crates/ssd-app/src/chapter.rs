//! The chapter session of a run (`--chapter <id>`, M10 Task 8). A chapter starts the game from a save slot its pack
//! synthesizes (`ssd_mod::chapter::synthesize`): the slot is the battery save of the chapter's own folder,
//! `saves/chapters/<id>/`, beside the sidecars of that save. The main saves are never touched. A folder that has a
//! battery save already continues from it. The game goes past the title into that save (`ssd_game::mods::chapter`). The fresh files are written only by a run that persists (see
//! [`paths::persists`]); any other run keeps them in memory. The save states of a chapter session are in the chapter's folder
//! too (`states/`): a state holds the battery save, so one made in a chapter can never be loaded over the main save.
//! A fresh start takes its levels from the chapter, or from a slot of the main save or another chapter's save, which are
//! only read. "Start again" is a fresh start over the folder's save. A chapter's end (`chapter.end`) writes the folder's `completed` file and its end save (`end.sav`, `end.mods`): the party as it
//! stood, kept apart from the player's saves in `ssd.sav`, and replaced by the next completion. A completed chapter's
//! save, as "From a saved game" reads it, is its end save.

use crate::{hd, paths};
use anyhow::Context as _;
use ssd_catalogue::Game;
use ssd_menus::bag::{Bag, Sidecar};
use ssd_menus::mods_state::ModsSidecar;
use ssd_menus::packs::{LevelsFrom, MainSaves};
use ssd_mod::chapter::Source;
use ssd_mod::home::Moved;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

/// The folder, under the saves folder, that holds the chapters' folders.
const FOLDER: &str = "chapters";
/// The file that records a completion: the game's in the saves folder, a chapter's in its own.
const COMPLETED: &str = "completed";
/// The end save of a completed chapter (a battery save with the party as slot 1) and its mod state.
const END_SAVE: &str = "end.sav";
const END_MODS: &str = "end.mods";
/// The bag beside the end save, keyed to its slot.
const END_BAG: &str = "end.bag";

/// A chapter session: its folder, and the files a fresh start writes (`None` when the folder has its own).
pub struct Session {
    /// The chapter's id: the scope the pack data of the run is built for (`ssd_mod::applies`).
    pub id: String,
    pub dir: PathBuf,
    /// The battery save of a fresh start (`ssd.sav`): the chapter's slot as slot 1.
    pub sram: Option<Vec<u8>>,
    /// The sidecar of that slot (`ssd.mods`), when the chapter sets extended flags.
    pub mods: Option<Vec<u8>>,
    /// The bag of that slot (`ssd.bag`), for a start from a save.
    pub bag: Option<Vec<u8>>,
    /// "Start again": the fresh start replaces the folder's save and what belongs to it (see [`SAVE`]).
    pub replace: bool,
    /// The folder's save had parties the chapter's maps would strand: `sram` is that save with them on the chapter's
    /// start.
    pub returned: Option<Returned>,
}

/// The parties of a chapter's save that were put back on the chapter's start (`ssd_mod::home`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Returned {
    /// The chapter's map, where they are now.
    pub map: u8,
    /// Their slots, with the checksum words the sidecar files follow.
    pub slots: Vec<Moved>,
}

/// Whether `error`, the refusal of a save state, says that the state was made with another image of the game: other data
/// packs, or another version of their data (`ssd_oracle` keys a state on the image's CRC32).
pub fn made_with_other_data(error: &str) -> bool {
    error.contains("save state is for ROM")
}

/// The files of a save that a fresh start writes: the battery save, the mod state and the bags. When it replaces the
/// folder's save ("Start again") those of the old one go, and so does the state Android keeps in the background. What
/// stays: the completion, the options and cheats kept per slot, the player's own save states, and the copies of the saves
/// (see [`crate::backups`]).
const SAVE: &str = "ssd.sav";
const MODS: &str = "ssd.mods";
const BAG: &str = "ssd.bag";
const BACKGROUND: [&str; 3] = ["background.ssdstate", "background.hd", "background.field"];

/// The session of this run, set by `main` before the machine starts. Android runs the game more than once in a process:
/// each run sets its own, or none.
static SESSION: Mutex<Option<Session>> = Mutex::new(None);

/// Sets the session of this run; `None` for a run of the main game.
pub fn configure(session: Option<Session>) {
    *SESSION.lock().unwrap_or_else(PoisonError::into_inner) = session;
}

/// The id of the chapter this run plays, in a chapter session.
pub fn id() -> Option<String> {
    with_session(|session| session.id.clone())
}

/// The folder of the save states: `states/` of the chapter's folder in a chapter session, else the states folder.
pub fn states_dir() -> PathBuf {
    with_session(|session| session.dir.join("states")).unwrap_or_else(paths::states_dir)
}

/// The folder of chapter `id`, under the saves folder.
pub fn folder(id: &str) -> PathBuf {
    paths::saves_dir().join(FOLDER).join(id)
}

/// Whether chapter `id` has its own battery save: it continues from it.
pub fn started(id: &str) -> bool {
    folder(id).join(SAVE).exists()
}

/// The main game's save and the mod state beside it, when it has a save: only read, for a chapter that takes its levels
/// from one of its slots.
pub fn main_saves() -> Option<MainSaves> {
    saves_in(&paths::saves_dir())
}

/// The same for the save of chapter `id`: its end save once it is completed (and has one: a chapter completed before the
/// end saves existed has none), else the save the player made, in its own folder.
pub fn saves_of(id: &str) -> Option<MainSaves> {
    let dir = folder(id);
    if completed(id)
        && let Some(end) = saves_named(&dir, END_SAVE, END_MODS)
    {
        return Some(end);
    }
    saves_in(&dir)
}

/// The bags beside the save [`saves_of`] reads.
fn bags_of(id: &str) -> Option<Vec<u8>> {
    let dir = folder(id);
    let ended = completed(id) && dir.join(END_SAVE).exists();
    std::fs::read(dir.join(if ended { END_BAG } else { BAG })).ok()
}

/// The battery save of the folder `saves` and the mod state beside it, when it has a save.
fn saves_in(saves: &Path) -> Option<MainSaves> {
    saves_named(saves, SAVE, MODS)
}

/// The same for the files `sav` and `mods` of the folder.
fn saves_named(saves: &Path, sav: &str, mods: &str) -> Option<MainSaves> {
    let sram = std::fs::read(saves.join(sav)).ok()?;
    Some(MainSaves { sram, mods: std::fs::read(saves.join(mods)).ok() })
}

/// The parties this run put back on the chapter's start, if it did.
pub fn returned() -> Option<Returned> {
    with_session(|session| session.returned.clone()).flatten()
}

/// What `read` finds in the session of this run, in a chapter session.
fn with_session<T>(read: impl FnOnce(&Session) -> T) -> Option<T> {
    SESSION.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(read)
}

/// The folder of the battery save and of the sidecars: the chapter's folder in a chapter session, else the saves folder.
pub fn battery_dir() -> PathBuf {
    with_session(|session| session.dir.clone()).unwrap_or_else(paths::saves_dir)
}

/// The folder of the state Android keeps in the background: the chapter's folder in a chapter session, else the states
/// folder. A run loads only its own, so a chapter's machine, with its battery save, never reaches the main game.
#[cfg(any(target_os = "android", test))]
pub fn state_dir() -> PathBuf {
    with_session(|session| session.dir.clone()).unwrap_or_else(paths::states_dir)
}

/// The fresh file `name` of the session (`ssd.sav` or `ssd.mods`), when this run starts the chapter from it.
pub fn fresh(name: &str) -> Option<Vec<u8>> {
    with_session(|session| match name {
        SAVE => session.sram.clone(),
        MODS => session.mods.clone(),
        BAG => session.bag.clone(),
        _ => None,
    })?
}

/// Writes the fresh files of the session to its folder, over a copy of the save that is there (see [`crate::backups`]).
/// Only a run that persists writes them (see [`hd::write_beside`]).
///
/// # Errors
///
/// The folder or a file cannot be written.
pub fn write_fresh() -> anyhow::Result<()> {
    let Some(sram) = fresh(SAVE).filter(|_| paths::persists()) else { return Ok(()) };
    let id = id().unwrap_or_default();
    let dir = battery_dir();
    let replace = with_session(|session| session.replace) == Some(true);
    let returned = returned();
    crate::backups::keep(&dir);
    if let Some(returned) = &returned {
        // The sidecar files first: a run cut short here brings the same parties home again, to the same checksums.
        crate::hd::follow_moved_files(&returned.slots)?;
    }
    write_set(
        [dir.join(SAVE), dir.join(MODS), dir.join(BAG)],
        &sram,
        fresh(MODS).as_deref(),
        fresh(BAG).as_deref(),
        replace,
    )
    .with_context(|| format!("writing the save of the chapter {id}"))?;
    crate::saves::forget_waiting(&dir);
    // The state kept in the background is of the game as it was before, its party maybe stranded: it goes.
    if replace || returned.is_some() {
        for name in BACKGROUND {
            remove(&dir.join(name))?;
        }
    }
    Ok(())
}

/// Writes the battery save `sram` and, before it, the mod state and the bags that belong to it, at the paths `[save,
/// mods, bag]`. Until the save is there the two files have the entries of the older save too, so that a run cut short
/// anywhere leaves a save with its own files. With `alone`, what was the older save's goes once the new one is there.
///
/// # Errors
///
/// A file cannot be written: the older save is still there, with its own files.
fn write_set(
    [save, mods_file, bag_file]: [PathBuf; 3],
    sram: &[u8],
    mods: Option<&[u8]>,
    bag: Option<&[u8]>,
    alone: bool,
) -> anyhow::Result<()> {
    let older = |path: &Path| std::fs::read(path).ok();
    if let Some(new) = mods {
        let older = older(&mods_file).and_then(|bytes| ModsSidecar::from_bytes(&bytes).ok());
        let both = older.zip(ModsSidecar::from_bytes(new).ok()).map(|(mut both, new)| {
            for saved in new.saves {
                both.store(saved.slot, saved.checksum, saved.state);
            }
            both.to_bytes()
        });
        hd::write_beside(&mods_file, both.as_deref().unwrap_or(new))?;
    }
    if let Some(new) = bag {
        let older = older(&bag_file).and_then(|bytes| Sidecar::from_bytes(&bytes).ok());
        let both = older.zip(Sidecar::from_bytes(new).ok()).map(|(mut both, new)| {
            for saved in new.saves {
                both.store(saved.slot, saved.checksum, &saved.bag);
            }
            both.to_bytes()
        });
        hd::write_beside(&bag_file, both.as_deref().unwrap_or(new))?;
    }
    hd::write_beside(&save, sram)?;
    if alone && paths::persists() {
        for (path, new) in [(&mods_file, mods), (&bag_file, bag)] {
            match new {
                None => remove(path)?,
                Some(new) if older(path).as_deref() != Some(new) => hd::write_beside(path, new)?,
                Some(_) => {}
            }
        }
    }
    Ok(())
}

/// Removes the file at `path`, if it is there.
fn remove(path: &Path) -> anyhow::Result<()> {
    match std::fs::remove_file(path) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(error).with_context(|| format!("removing {}", path.display()))
        }
        _ => Ok(()),
    }
}

/// The folder's save with every party the maps of `packs` would strand put back on the chapter's start; `None` when it
/// needs none. A save or a map that cannot be read is left to the run as it is.
fn brought_home(
    chapter: &ssd_mod::chapter::Chapter,
    packs: &[ssd_mod::Pack],
    rom: &[u8],
    dir: &Path,
) -> Option<ssd_mod::home::Home> {
    let sram = std::fs::read(dir.join("ssd.sav")).ok()?;
    // The maps of the chapter's session, as its image holds them.
    let session = Some(chapter.id.as_str());
    let maps: Vec<_> = packs
        .iter()
        .flat_map(|pack| {
            let entries = pack.manifest.map.iter();
            let here = entries.filter(|entry| ssd_mod::applies(&entry.chapters, session));
            here.filter_map(|entry| pack.map(entry).ok().flatten())
        })
        .collect();
    // The walk table of each map that names a field set; a pack whose sets are refused cannot be judged.
    let mut walks = std::collections::BTreeMap::new();
    for pack in packs {
        walks.extend(ssd_mod::session_field_set_walks(rom, pack, session).ok()?);
    }
    ssd_mod::home::bring_home(rom, chapter, &maps, &walks, &sram)
}

/// The session of chapter `id` in `packs`, on `rom` and the packs' image `image`: its folder under the saves folder, and the
/// files of a fresh start (none when the folder has a battery save already; a save whose party the chapter's maps would
/// strand comes back with it on the chapter's start, see [`Returned`]). `from` is the save the fresh start takes its levels
/// from; `None` for a new start. With `again` ("Start again") the folder's save does not
/// continue: the fresh start replaces it.
///
/// # Errors
///
/// A chapter of that id in no pack, no save or no game in the one `from` names, a table the game does not give, or the
/// packs' files cannot be read.
pub fn start(
    id: &str,
    packs: &[ssd_mod::Pack],
    rom: &[u8],
    image: &[u8],
    from: Option<&LevelsFrom>,
    again: bool,
) -> Result<Session, String> {
    let chapter = find(id, packs)?;
    let dir = folder(id);
    if started(id) && !again {
        log::info!("chapter {id}: continues its own saves in {}", dir.display());
        let (sram, returned) = match brought_home(&chapter, packs, rom, &dir) {
            Some(home) => {
                log::warn!(
                    "chapter {id}: its maps changed: a party is back on the chapter's start"
                );
                (Some(home.sram), Some(Returned { map: chapter.map, slots: home.moved }))
            }
            None => (None, None),
        };
        let id = id.to_owned();
        return Ok(Session { id, dir, sram, mods: None, bag: None, replace: false, returned });
    }
    let source = match from {
        None => Source::Fresh,
        Some(&LevelsFrom::Slot(slot)) => {
            let main = main_saves().ok_or_else(|| {
                format!("chapter {id}: the main game has no save to take the levels from")
            })?;
            let bag = std::fs::read(paths::saves_dir().join(BAG)).ok();
            Source::Save { sram: main.sram, mods: main.mods, bag, slot }
        }
        Some(LevelsFrom::Chapter(other)) => {
            let kept = saves_of(other).ok_or_else(|| {
                format!("chapter {id}: the chapter `{other}` has no save to take the levels from")
            })?;
            Source::Chapter { sram: kept.sram, mods: kept.mods, bag: bags_of(other) }
        }
    };
    // The chapter's start items may name the set's new objects; its levels are those of the set's tables.
    let objects = ssd_mod::pack_objects(packs, Some(id)).map_err(|error| error.to_string())?;
    let game = Game::from_rom(rom)
        .map_err(|error| format!("{error:#}"))?
        .with_image(image)
        .with_objects(objects.iter().map(|object| (object.row.id, object.row.attributes)));
    let synthesized = ssd_mod::chapter::synthesize(&game, &chapter, &source)
        .map_err(|error| error.to_string())?;
    let sram = synthesized.save.as_bytes().to_vec();
    let mods = synthesized.sidecar();
    let bag = synthesized.bag_sidecar();
    log::info!("chapter {id}: a fresh start from its slot, in {}", dir.display());
    let id = id.to_owned();
    Ok(Session { id, dir, sram: Some(sram), mods, bag, replace: again, returned: None })
}

/// The chapter `id` of the packs.
fn find(id: &str, packs: &[ssd_mod::Pack]) -> Result<ssd_mod::chapter::Chapter, String> {
    for pack in packs {
        for entry in &pack.manifest.chapters {
            let chapters = pack.chapters(entry).map_err(|error| error.to_string())?;
            if let Some(chapter) = chapters.unwrap_or_default().into_iter().find(|c| c.id == id) {
                return Ok(chapter);
            }
        }
    }
    Err(format!("no chapter `{id}` in the data packs of this run"))
}

/// Writes the `completed` file of the saves folder when the game is completed: one line, the UTC date of the first completion
/// (`YYYY-MM-DD`). A file that exists keeps its date. Only a run that persists writes it (see [`hd::write_beside`]).
///
/// # Errors
///
/// The file cannot be written.
pub fn write_completed() -> anyhow::Result<()> {
    write_date(paths::saves_dir().join(COMPLETED))
}

/// Whether chapter `id` was completed: its folder has its `completed` file.
pub fn completed(id: &str) -> bool {
    folder(id).join(COMPLETED).is_file()
}

/// Records the end of the chapter this run plays (`chapter.end`): the `completed` file of its folder, as the game's. The
/// chapter's id; `None` in a run that plays no chapter.
///
/// # Errors
///
/// The file cannot be written.
pub fn write_chapter_completed() -> anyhow::Result<Option<String>> {
    let Some((id, dir)) = with_session(|session| (session.id.clone(), session.dir.clone())) else {
        return Ok(None);
    };
    write_date(dir.join(COMPLETED))?;
    Ok(Some(id))
}

/// Writes the end save of the chapter this run plays from the work RAM `wram` of the frame its end was reported and the
/// Enhanced bag of that frame: `end.sav`, `end.mods` and `end.bag` of its folder, over the ones of an earlier completion. A run with no party, and a run that does not persist
/// (see [`hd::write_beside`]), write none. `false` when there is no chapter session or no party; the player's own saves
/// are not touched.
///
/// # Errors
///
/// A file cannot be written.
pub fn write_end_save(wram: &[u8], bag: Option<&Bag>) -> anyhow::Result<bool> {
    let Some(dir) = with_session(|session| session.dir.clone()) else { return Ok(false) };
    let Some(end) = ssd_game::mods::chapter::end_save(wram) else { return Ok(false) };
    let bag = bag.map(|bag| {
        let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
        let checksum = u16::from_le_bytes([end.sram[at], end.sram[at + 1]]);
        let mut sidecar = Sidecar::empty();
        sidecar.store(0, checksum, bag);
        sidecar.to_bytes()
    });
    // An older completion's mod state and bag do not belong to this save.
    let files = [dir.join(END_SAVE), dir.join(END_MODS), dir.join(END_BAG)];
    write_set(files, &end.sram, end.mods.as_deref(), bag.as_deref(), true)?;
    Ok(true)
}

/// A `completed` file at `path` (see [`write_completed`]).
fn write_date(path: PathBuf) -> anyhow::Result<()> {
    if path.exists() {
        return Ok(());
    }
    let seconds = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    hd::write_beside(&path, format!("{}\n", date_of(seconds)).as_bytes())
}

/// The day the `completed` file names: the UTC date of `seconds` since the Unix epoch, as `YYYY-MM-DD`.
#[must_use]
pub fn date_of(seconds: u64) -> String {
    // Howard Hinnant's civil-from-days, for the days since 1970-01-01.
    let z = (seconds / 86_400) as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::{
        Session, battery_dir, completed, configure, date_of, folder, fresh, id, main_saves,
        saves_of, start, started, state_dir, states_dir, write_chapter_completed, write_completed,
        write_end_save, write_fresh,
    };
    use crate::paths;
    use ssd_menus::bag::{Bag, Sidecar};
    use ssd_menus::mods_state::{ModState, ModsSidecar};
    use ssd_menus::packs::{LevelsFrom, MainSaves};

    /// A pack folder with one chapter `id` (the chapters are all `start` reads: the manifest's game is not checked here).
    fn pack_with_chapter(dir: &std::path::Path, id: &str) -> ssd_mod::Pack {
        let manifest = "[pack]\nid = \"chapter.test\"\nname = \"Chapter test\"\nversion = \"1.0.0\"\ngame = \"A8CF4F2A\"\n\
                        [[chapters]]\nfile = \"chapters.toml\"\n";
        let chapter = format!(
            "[[chapter]]\nid = \"{id}\"\nname = \"Test\"\nmap = 64\nleader = [1, 2]\nfollower = [1, 2]\n\
             party = [{{ character = 0, level = 1 }}]\n"
        );
        std::fs::write(dir.join("pack.toml"), manifest).unwrap();
        std::fs::write(dir.join("chapters.toml"), chapter).unwrap();
        ssd_mod::Pack::open(dir).unwrap()
    }

    #[test]
    fn a_folder_with_a_save_continues_it_and_an_unknown_id_is_named() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        let pack_dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let packs = [pack_with_chapter(pack_dir.path(), "androids")];
        let folder = paths::saves_dir().join("chapters").join("androids");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("ssd.sav"), [0xFF_u8; 8192]).unwrap();
        // The folder has its battery save: the chapter continues it, and no fresh file is made (no ROM is read).
        let session =
            start("androids", &packs, &[], &[], Some(&LevelsFrom::Slot(0)), false).unwrap();
        assert_eq!((session.id.as_str(), &session.dir), ("androids", &folder));
        assert!(session.sram.is_none() && session.mods.is_none());
        // An id no pack has is named, before any file is read.
        let unknown = start("nope", &packs, &[], &[], None, false).err().unwrap();
        assert_eq!(unknown, "no chapter `nope` in the data packs of this run");
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    /// A ROM whose block 0 is open ground and has metatile 1 for a wall: what the walk of a pack map reads.
    fn walk_rom() -> Vec<u8> {
        let mut rom = vec![0_u8; 0x10_0000];
        // The definition of block 0 is bank 1, middle byte $80: zeros, so metatile 0 everywhere.
        let table = 0x06 * 0x8000 + 0x71EE;
        rom[table..table + 2].copy_from_slice(&0x0180_u16.to_le_bytes());
        rom
    }

    /// [`pack_with_chapter`] with a pack map 64 of 2 x 2 blocks of block 0, which the chapter starts on.
    fn pack_with_map(dir: &std::path::Path) -> ssd_mod::Pack {
        let manifest = "[pack]\nid = \"chapter.test\"\nname = \"Chapter test\"\nversion = \"1.1.0\"\ngame = \"A8CF4F2A\"\n\
                        [[map]]\nid = 64\nfile = \"map.tmj\"\n[[chapters]]\nfile = \"chapters.toml\"\n";
        let chapter = "[[chapter]]\nid = \"androids\"\nname = \"Test\"\nmap = 64\nleader = [128, 128]\n\
                       follower = [0, 8]\nparty = [{ character = 0 }]\n";
        let map = r#"{ "orientation": "orthogonal", "width": 2, "height": 2, "tilewidth": 256, "tileheight": 256,
            "properties": [ { "name": "music_like", "type": "int", "value": 0 },
                            { "name": "palette_like", "type": "int", "value": 0 } ],
            "tilesets": [ { "firstgid": 1, "name": "blocks", "tilecount": 120, "tilewidth": 256, "tileheight": 256 } ],
            "layers": [ { "type": "tilelayer", "name": "blocks", "width": 2, "height": 2, "data": [1, 1, 1, 1] },
                        { "type": "objectgroup", "name": "objects", "objects": [] },
                        { "type": "objectgroup", "name": "zones", "objects": [] },
                        { "type": "objectgroup", "name": "start", "objects": [ { "name": "s", "x": 0, "y": 8 } ] } ] }"#;
        std::fs::write(dir.join("pack.toml"), manifest).unwrap();
        std::fs::write(dir.join("chapters.toml"), chapter).unwrap();
        std::fs::write(dir.join("map.tmj"), map).unwrap();
        ssd_mod::Pack::open(dir).unwrap()
    }

    /// A save whose slot 1 stands at (`x`, `y`) of map 64, and its checksum word.
    fn save_at(x: u16, y: u16) -> (Vec<u8>, u16) {
        let mut slot = ssd_save::Slot::empty();
        slot.set_page_byte(0xA0, 64);
        slot.set_position(ssd_save::Position { x, y }, ssd_save::Position { x, y });
        slot.set_zeni(77).unwrap();
        let mut file = ssd_save::SaveFile::blank();
        file.set_slot(0, &slot).unwrap();
        (file.as_bytes().to_vec(), checksum(file.as_bytes()))
    }

    fn checksum(sram: &[u8]) -> u16 {
        let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
        u16::from_le_bytes([sram[at], sram[at + 1]])
    }

    #[test]
    fn a_save_from_an_older_map_comes_back_to_the_chapters_start_with_its_flags() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        let pack_dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let packs = [pack_with_map(pack_dir.path())];
        let dir = folder("androids");
        std::fs::create_dir_all(dir.join("states")).unwrap();
        // The save of an older, larger map: the place is outside this one.
        let (old, old_sum) = save_at(3000, 5000);
        let mut sidecar = ModsSidecar::empty();
        let flags = ModState { flags: Some(vec![2; 256]), ..ModState::default() };
        sidecar.store(0, old_sum, flags.clone());
        std::fs::write(dir.join("ssd.sav"), &old).unwrap();
        std::fs::write(dir.join("ssd.mods"), sidecar.to_bytes()).unwrap();
        for name in
            ["background.ssdstate", "background.hd", "background.field", "states/slot1.ssdstate"]
        {
            std::fs::write(dir.join(name), b"old").unwrap();
        }

        let session = start("androids", &packs, &walk_rom(), &[], None, false).unwrap();
        let returned = session.returned.clone().expect("the party is brought home");
        assert_eq!((returned.map, returned.slots.len()), (64, 1));
        let new = session.sram.clone().unwrap();
        configure(Some(session));
        paths::set_persistent(false);
        write_fresh().unwrap();
        assert_eq!(std::fs::read(dir.join("ssd.sav")).unwrap(), old, "nothing is written");
        assert!(dir.join("background.ssdstate").exists());
        assert_eq!(fresh("ssd.sav"), Some(new.clone()), "the run plays the moved save, in memory");

        paths::set_persistent(true);
        write_fresh().unwrap();
        assert_eq!(std::fs::read(dir.join("ssd.sav")).unwrap(), new);
        let slot = ssd_save::SaveFile::from_bytes(&new).unwrap().slot(0).unwrap();
        assert_eq!((slot.leader().x, slot.leader().y, slot.zeni()), (128, 128, 77));
        let sidecar =
            ModsSidecar::from_bytes(&std::fs::read(dir.join("ssd.mods")).unwrap()).unwrap();
        assert_eq!(sidecar.entry_for(0, checksum(&new)), Some(&flags), "the story goes on");
        assert!(!dir.join("background.ssdstate").exists(), "the older game's state goes");
        assert!(!dir.join("background.hd").exists());
        assert!(!dir.join("background.field").exists());
        assert!(dir.join("states/slot1.ssdstate").exists(), "the player's own states stay");

        // The next run continues it as it is: so does a save whose party can walk.
        configure(None);
        let session = start("androids", &packs, &walk_rom(), &[], None, false).unwrap();
        assert!(session.sram.is_none() && session.returned.is_none());
        let (good, _) = save_at(400, 300);
        std::fs::write(dir.join("ssd.sav"), &good).unwrap();
        std::fs::write(dir.join("background.ssdstate"), b"mine").unwrap();
        let session = start("androids", &packs, &walk_rom(), &[], None, false).unwrap();
        assert!(session.sram.is_none() && session.returned.is_none());
        configure(Some(session));
        write_fresh().unwrap();
        assert_eq!(std::fs::read(dir.join("ssd.sav")).unwrap(), good);
        assert!(dir.join("background.ssdstate").exists(), "a good save keeps its state");
        paths::set_persistent(false);
        configure(None);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn levels_from_a_save_need_the_main_save_which_is_only_read() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        let pack_dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let packs = [pack_with_chapter(pack_dir.path(), "androids")];
        let missing =
            start("androids", &packs, &[], &[], Some(&LevelsFrom::Slot(1)), false).err().unwrap();
        assert!(missing.contains("the main game has no save"), "{missing}");
        assert!(!paths::saves_dir().exists(), "nothing is written");
        assert_eq!(main_saves(), None);
        std::fs::create_dir_all(paths::saves_dir()).unwrap();
        std::fs::write(paths::saves_dir().join("ssd.sav"), [7_u8; 4]).unwrap();
        assert_eq!(main_saves(), Some(MainSaves { sram: vec![7; 4], mods: None }));
        std::fs::write(paths::saves_dir().join("ssd.mods"), [8_u8; 4]).unwrap();
        assert_eq!(main_saves().unwrap().mods, Some(vec![8; 4]));
        assert!(!started("androids"));
        std::fs::create_dir_all(folder("androids")).unwrap();
        std::fs::write(folder("androids").join("ssd.sav"), [0_u8; 4]).unwrap();
        assert!(started("androids"));
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn levels_from_a_chapter_need_its_save_which_is_only_read() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        let pack_dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let packs = [pack_with_chapter(pack_dir.path(), "androids")];
        let from = LevelsFrom::Chapter("trunks".to_owned());
        let missing = start("androids", &packs, &[], &[], Some(&from), false).err().unwrap();
        assert!(missing.contains("the chapter `trunks` has no save"), "{missing}");
        assert!(!paths::saves_dir().exists(), "nothing is written");
        assert_eq!(saves_of("trunks"), None);
        std::fs::create_dir_all(folder("trunks")).unwrap();
        std::fs::write(folder("trunks").join("ssd.sav"), [7_u8; 4]).unwrap();
        assert_eq!(saves_of("trunks"), Some(MainSaves { sram: vec![7; 4], mods: None }));
        std::fs::write(folder("trunks").join("ssd.mods"), [8_u8; 4]).unwrap();
        assert_eq!(saves_of("trunks").unwrap().mods, Some(vec![8; 4]));
        assert_eq!(main_saves(), None, "the main game's are others");
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn the_completed_file_holds_the_date_of_the_first_completion_and_only_a_persisting_run_writes_it()
     {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let file = paths::saves_dir().join("completed");
        paths::set_persistent(false);
        write_completed().unwrap();
        assert!(!file.exists(), "a run that does not persist writes no file");
        paths::set_persistent(true);
        write_completed().unwrap();
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.len() == 11 && text.ends_with('\n'), "one line, the date: {text:?}");
        std::fs::write(&file, "2020-01-02\n").unwrap();
        write_completed().unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            "2020-01-02\n",
            "the first date is kept"
        );
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn start_again_replaces_the_chapters_save_and_keeps_its_completion() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        let pack_dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let packs = [pack_with_chapter(pack_dir.path(), "androids")];
        let dir = folder("androids");
        std::fs::create_dir_all(&dir).unwrap();
        let old = [
            "ssd.sav",
            "ssd.mods",
            "ssd.bag",
            "background.ssdstate",
            "background.hd",
            "completed",
            "ssd.options",
        ];
        for name in old {
            std::fs::write(dir.join(name), b"old").unwrap();
        }
        // "Start again" does not continue the folder's save: it makes a fresh start, which here needs the ROM.
        assert!(start("androids", &packs, &[], &[], None, true).is_err());
        configure(Some(Session {
            id: "androids".to_owned(),
            dir: dir.clone(),
            sram: Some(b"new".to_vec()),
            mods: None,
            bag: None,
            replace: true,
            returned: None,
        }));
        paths::set_persistent(false);
        write_fresh().unwrap();
        for name in old {
            assert!(dir.join(name).exists(), "a run that does not persist touches nothing: {name}");
        }
        paths::set_persistent(true);
        write_fresh().unwrap();
        assert_eq!(std::fs::read(dir.join("ssd.sav")).unwrap(), b"new");
        for gone in ["ssd.mods", "ssd.bag", "background.ssdstate", "background.hd"] {
            assert!(!dir.join(gone).exists(), "the old save's {gone} goes with it");
        }
        for kept in ["completed", "ssd.options"] {
            assert!(dir.join(kept).exists(), "{kept} stays");
        }
        paths::set_persistent(false);
        configure(None);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_start_again_that_cannot_write_its_files_leaves_the_old_save_and_what_is_beside_it() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let dir = folder("androids");
        std::fs::create_dir_all(&dir).unwrap();
        let old = ["ssd.sav", "ssd.mods", "ssd.bag", "background.ssdstate", "background.hd"];
        for name in old {
            std::fs::write(dir.join(name), b"old").unwrap();
        }
        configure(Some(Session {
            id: "androids".to_owned(),
            dir: dir.clone(),
            sram: Some(b"new".to_vec()),
            mods: None,
            bag: None,
            replace: true,
            returned: None,
        }));
        paths::set_persistent(true);
        // A folder in the place of the temporary file: the save cannot be written, as on a full disk.
        std::fs::create_dir(dir.join("ssd.sav.tmp")).unwrap();
        assert!(write_fresh().is_err());
        for name in old {
            let kept = std::fs::read(dir.join(name)).ok();
            assert_eq!(kept.as_deref(), Some(&b"old"[..]), "{name} is as it was");
        }
        // The same with a mod state and a bag of its own for the new save: cut short before the save is there, the old one
        // still finds what it had.
        let (old, old_sum) = save_at(400, 300);
        let (new, new_sum) = save_at(128, 128);
        let state = |value| ModState { flags: Some(vec![value; 256]), ..ModState::default() };
        let of = |sum, value| {
            let (mut mods, mut bags) = (ModsSidecar::empty(), Sidecar::empty());
            mods.store(0, sum, state(value));
            bags.store(0, sum, &Bag::new(ssd_menus::bag::Rules::default()));
            (mods.to_bytes(), bags.to_bytes())
        };
        let ((old_mods, old_bag), (new_mods, new_bag)) = (of(old_sum, 1), of(new_sum, 2));
        std::fs::write(dir.join("ssd.sav"), &old).unwrap();
        std::fs::write(dir.join("ssd.mods"), old_mods).unwrap();
        std::fs::write(dir.join("ssd.bag"), old_bag).unwrap();
        configure(Some(Session {
            id: "androids".to_owned(),
            dir: dir.clone(),
            sram: Some(new.clone()),
            mods: Some(new_mods.clone()),
            bag: Some(new_bag.clone()),
            replace: true,
            returned: None,
        }));
        assert!(write_fresh().is_err());
        let read = |name: &str| std::fs::read(dir.join(name)).unwrap();
        assert_eq!(read("ssd.sav"), old);
        let mods = ModsSidecar::from_bytes(&read("ssd.mods")).unwrap();
        assert_eq!(mods.entry_for(0, old_sum), Some(&state(1)));
        assert!(Sidecar::from_bytes(&read("ssd.bag")).unwrap().bag_for(0, old_sum).is_some());
        std::fs::remove_dir(dir.join("ssd.sav.tmp")).unwrap();
        write_fresh().unwrap();
        assert_eq!(read("ssd.sav"), new);
        assert_eq!(
            (read("ssd.mods"), read("ssd.bag")),
            (new_mods, new_bag),
            "the new save's alone"
        );
        // What was there before is in a copy, with the files it had.
        let copies =
            std::fs::read_dir(dir.join("backups")).unwrap().map(|copy| copy.unwrap().path());
        let last = copies.max().unwrap();
        assert_eq!(std::fs::read(last.join("ssd.sav")).unwrap(), old);
        let mods = ModsSidecar::from_bytes(&std::fs::read(last.join("ssd.mods")).unwrap()).unwrap();
        assert_eq!(mods.entry_for(0, old_sum), Some(&state(1)));
        paths::set_persistent(false);
        configure(None);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_chapters_end_writes_the_chapters_own_completed_file() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        paths::set_persistent(true);
        configure(None);
        assert_eq!(write_chapter_completed().unwrap(), None, "no chapter plays");
        configure(Some(Session {
            id: "androids".to_owned(),
            dir: folder("androids"),
            sram: None,
            mods: None,
            bag: None,
            replace: false,
            returned: None,
        }));
        assert!(!completed("androids"));
        assert_eq!(write_chapter_completed().unwrap().as_deref(), Some("androids"));
        assert!(completed("androids"));
        assert!(!paths::saves_dir().join("completed").exists(), "not the game's completion");
        paths::set_persistent(false);
        configure(None);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    /// Work RAM with one party member of character 0 at level 70.
    fn party_wram() -> Vec<u8> {
        let mut wram = vec![0_u8; 0x2_0000];
        wram[0x0B00] = 0xC0;
        wram[0x0B02] = 70;
        wram
    }

    #[test]
    fn a_completed_chapters_save_is_its_end_save_which_the_players_slots_never_touch() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let dir = folder("androids");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("ssd.sav"), [1_u8; 4]).unwrap();
        std::fs::write(dir.join("ssd.mods"), [2_u8; 4]).unwrap();
        let session = || Session {
            id: "androids".to_owned(),
            dir: dir.clone(),
            sram: None,
            mods: None,
            bag: None,
            replace: false,
            returned: None,
        };
        paths::set_persistent(false);
        configure(Some(session()));
        assert!(!write_end_save(&party_wram(), None).unwrap() || !dir.join("end.sav").exists());
        paths::set_persistent(true);
        // No party, no end save; no chapter session, none either.
        assert!(!write_end_save(&vec![0_u8; 0x2_0000], None).unwrap());
        configure(None);
        assert!(!write_end_save(&party_wram(), None).unwrap());
        configure(Some(session()));
        // Not completed yet: the player's own save is what "From a saved game" reads.
        assert!(write_end_save(&party_wram(), None).unwrap());
        assert_eq!(saves_of("androids").unwrap().sram, vec![1; 4]);
        write_chapter_completed().unwrap();
        let end = saves_of("androids").unwrap();
        let file = ssd_save::SaveFile::from_bytes(&end.sram).unwrap();
        assert_eq!(file.slot(0).unwrap().record(0).unwrap().level(), 70);
        assert_eq!(end.mods, None, "no mod state: the player's sidecar is not the end save's");
        assert_eq!(std::fs::read(dir.join("ssd.sav")).unwrap(), [1; 4], "the player's save stays");
        assert_eq!(std::fs::read(dir.join("ssd.mods")).unwrap(), [2; 4]);
        // The next completion replaces it.
        let mut later = party_wram();
        later[0x0B02] = 80;
        assert!(write_end_save(&later, None).unwrap());
        let file = ssd_save::SaveFile::from_bytes(&saves_of("androids").unwrap().sram).unwrap();
        assert_eq!(file.slot(0).unwrap().record(0).unwrap().level(), 80);
        // A chapter completed before end saves existed reads its own save.
        std::fs::remove_file(dir.join("end.sav")).unwrap();
        assert_eq!(saves_of("androids").unwrap().sram, vec![1; 4]);
        paths::set_persistent(false);
        configure(None);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_later_run_has_its_own_chapter_session_or_none() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let session = |dir: &str| Session {
            id: "c1".to_owned(),
            dir: dir.into(),
            sram: Some(dir.as_bytes().to_vec()),
            mods: None,
            bag: None,
            replace: false,
            returned: None,
        };
        configure(Some(session("first")));
        configure(Some(session("second")));
        assert_eq!(battery_dir(), std::path::Path::new("second"));
        assert_eq!(fresh("ssd.sav"), Some(b"second".to_vec()));
        // The state kept in the background is the chapter's own: another run never loads it.
        assert_eq!(state_dir(), std::path::Path::new("second"));
        // So are its save states, and the options kept for its save slots.
        assert_eq!(states_dir(), std::path::Path::new("second").join("states"));
        assert_eq!(
            crate::hotkeys::state_path(2),
            std::path::Path::new("second").join("states").join("slot2.ssdstate")
        );
        assert_eq!(id().as_deref(), Some("c1"));
        configure(None);
        assert_eq!(states_dir(), paths::states_dir());
        assert_eq!(id(), None);
        assert_eq!(battery_dir(), paths::saves_dir(), "the main game has the main saves");
        assert_eq!(fresh("ssd.sav"), None);
        assert_eq!(state_dir(), paths::states_dir());
    }

    #[test]
    fn the_date_of_a_second_is_its_utc_day() {
        assert_eq!(date_of(0), "1970-01-01");
        assert_eq!(date_of(951_782_400), "2000-02-29", "a leap day");
        assert_eq!(date_of(1_792_540_800), "2026-10-21", "today's date");
        assert_eq!(date_of(1_792_540_800 + 86_399), "2026-10-21", "the last second of the day");
        assert_eq!(date_of(1_792_540_800 + 86_400), "2026-10-22");
    }
}
