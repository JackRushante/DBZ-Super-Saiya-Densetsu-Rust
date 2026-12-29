//! The battery save of a machine (`ssd.sav` in the saves folder), and the order in which a save goes to the disk. A run
//! that persists reads the file, and writes it when the game has saved. A run that does not (see [`paths::persists`])
//! reads the file, if there is one, so that a snapshot shows the player's saves, and keeps every write in memory: the
//! file is never written, and the saves folder is never created.
//!
//! The core hands its battery save to the store on its own time (every 30 frames), and a store that fails ends the run.
//! So the store of a run that persists only takes the bytes, and [`Writes`] puts them on the disk: a copy of what is
//! there now ([`crate::backups`]), then the files beside the save (each keeps the entries of the slot's last saves, see
//! [`ssd_menus::KEPT_PER_SLOT`]), then `ssd.sav`. Cut short anywhere, that leaves a save with its own files. What cannot
//! be written waits in memory, the player is told, and it is tried again while the game goes on.

use crate::hd::Hd;
use crate::{backups, paths};
use anyhow::Context as _;
use ssd_oracle::{FsSaveStore, MemorySaveStore, SaveStore};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The battery save's file, and its extension as the core names it.
const FILE: &str = "ssd.sav";
const EXTENSION: &str = "sav";

/// The battery save store of a machine at power-on, for the run's rule (see the module).
///
/// # Errors
///
/// The saves folder cannot be created, in a run that persists.
pub fn battery_saves() -> anyhow::Result<Box<dyn SaveStore>> {
    // A chapter session keeps its battery save in the chapter's folder (see `chapter`).
    let dir = crate::chapter::battery_dir();
    if paths::persists() {
        let files = FsSaveStore::new(dir.clone(), "ssd")?;
        return Ok(Box::new(PlayerSaves { file: dir.join(FILE), files }));
    }
    // A run that does not persist starts a chapter from its fresh slot in memory, and writes nothing.
    let mut written = MemorySaveStore::default();
    if let Some(sram) = crate::chapter::fresh("ssd.sav") {
        written.persist("sav", &sram)?;
    }
    Ok(Box::new(RunSaves { dir, stem: "ssd", written }))
}

/// What waits for a battery save's file.
#[derive(Default)]
struct Waiting {
    /// The save the core handed over, until it is on the disk.
    sram: Option<Vec<u8>>,
    /// The copy of the save it goes over is made (see [`backups`]).
    copied: bool,
}

/// The battery saves that wait to be written, by their file. They outlive the machine that made them: the one that takes
/// its place reads them first.
static WAITING: Mutex<BTreeMap<PathBuf, Waiting>> = Mutex::new(BTreeMap::new());

fn waiting() -> MutexGuard<'static, BTreeMap<PathBuf, Waiting>> {
    WAITING.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The saves of a run that persists: a battery save the machine writes waits for [`Writes`] (see the module), and its
/// later reads see it.
struct PlayerSaves {
    file: PathBuf,
    files: FsSaveStore,
}

impl SaveStore for PlayerSaves {
    fn load(&mut self, ext: &str) -> std::io::Result<Option<Vec<u8>>> {
        if ext == EXTENSION
            && let Some(sram) = waiting().get(&self.file).and_then(|waiting| waiting.sram.clone())
        {
            return Ok(Some(sram));
        }
        self.files.load(ext)
    }

    fn persist(&mut self, ext: &str, bytes: &[u8]) -> std::io::Result<()> {
        if ext != EXTENSION {
            return self.files.persist(ext, bytes);
        }
        waiting().entry(self.file.clone()).or_default().sram = Some(bytes.to_vec());
        Ok(())
    }
}

/// Writes the battery saves that wait, each after the copy of the one it goes over. One that is on the disk already is
/// not written again.
///
/// # Errors
///
/// A file cannot be written: its save goes on waiting.
pub fn write_waiting() -> anyhow::Result<()> {
    let mut result = Ok(());
    waiting().retain(|file, waiting| {
        let Some(sram) = &waiting.sram else { return false };
        if std::fs::read(file).is_ok_and(|there| there == *sram) {
            return false;
        }
        if !std::mem::replace(&mut waiting.copied, true)
            && let Some(dir) = file.parent()
        {
            backups::keep(dir);
        }
        let written = ssd_oracle::write_atomic(file, sram)
            .with_context(|| format!("writing {}", file.display()));
        let failed = written.is_err();
        if failed {
            result = written;
        }
        failed
    });
    result
}

/// Forgets the battery save that waits for the folder `dir`: another took its place there.
pub fn forget_waiting(dir: &Path) {
    waiting().remove(&dir.join(FILE));
}

/// The files beside the battery save, by what they keep: which of them are to be written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Beside {
    pub bags: bool,
    /// The cheats, and the options of the slot.
    pub cheats: bool,
    pub mods: bool,
}

impl Beside {
    pub const ALL: Self = Self { bags: true, cheats: true, mods: true };

    #[must_use]
    pub fn any(self) -> bool {
        self != Self::default()
    }

    fn and(self, other: Self) -> Self {
        Self {
            bags: self.bags || other.bags,
            cheats: self.cheats || other.cheats,
            mods: self.mods || other.mods,
        }
    }
}

/// How long a save that could not be written waits for the next try, in seconds.
const RETRY_SECONDS: f64 = 5.0;
/// How many frames a battery save waits at most for the Save screen to finish.
const HELD_FRAMES: u32 = 600;
/// What the player reads once a save that waited is on the disk.
const WRITTEN_NOTICE: &str = "The save is written now.";

/// The writes of the player's save (see the module).
#[derive(Debug, Default)]
pub struct Writes {
    /// The files beside the battery save that are still to be written.
    beside: Beside,
    /// The game finished a save: the core is to hand it over now.
    finished: bool,
    /// The frames the battery save has been held for.
    held: u32,
    /// The last write failed, and why.
    trouble: Option<String>,
    /// The player was told of the trouble: when to try again, in the clock of the window.
    retry_at: Option<f64>,
    /// Another line for the player.
    note: Option<String>,
}

impl Writes {
    /// The game finished a save (or the save editor made one): the save before it is copied and the files `beside` it are
    /// written. The battery save follows them when it is [`Writes::due`].
    pub fn save(&mut self, hd: &Hd, beside: Beside) {
        if paths::persists() {
            // The copy has the files beside the save as they are before this save changes them.
            let dir = crate::chapter::battery_dir();
            let mut waiting = waiting();
            if !std::mem::replace(&mut waiting.entry(dir.join(FILE)).or_default().copied, true) {
                backups::keep(&dir);
            }
        }
        (self.beside, _) = hd.write_files(self.beside.and(beside));
        self.finished = true;
    }

    /// After each frame: whether the battery save is to be written now ([`Writes::write`], once the core has handed it
    /// over). While the original's Save screen is up it waits for the end of the Save, for a while at most: neither half a
    /// save nor one whose bag is still to come goes to the disk. In Remastered (`remastered`) the menus' driver tells the
    /// end ([`Writes::save`]), in Classic the screen does.
    pub fn due(&mut self, remastered: bool, wram: &[u8]) -> bool {
        let handed_over =
            self.trouble.is_none() && waiting().values().any(|waiting| waiting.sram.is_some());
        if !self.finished && !handed_over {
            return false;
        }
        if self.held < HELD_FRAMES && saving(remastered && !self.finished, wram) {
            self.held += 1;
            return false;
        }
        true
    }

    /// Writes what waits. The battery save is tried whatever happens to the files beside it: the game's own save is worth
    /// more than they are.
    pub fn write(&mut self, hd: Option<&Hd>) {
        let mut error = None;
        if self.beside.any()
            && let Some(hd) = hd
        {
            (self.beside, error) = hd.write_files(self.beside);
        }
        let error = write_waiting().err().or(error);
        if let Some(error) = &error {
            log::warn!("the save is not on the disk: {error:#}");
        }
        self.trouble = error.map(|error| error.root_cause().to_string());
        (self.finished, self.held) = (false, 0);
    }

    /// Tries again what could not be written, if anything.
    pub fn retry(&mut self, hd: Option<&Hd>) {
        if self.trouble.is_some() {
            self.write(hd);
        }
    }

    /// Once per window frame, at `now` in the window's clock: tries again what could not be written when it is time.
    /// Returns what the player is to read, if anything.
    pub fn tick(&mut self, hd: Option<&Hd>, now: f64) -> Option<String> {
        if self.retry_at.is_some_and(|at| at <= now) {
            self.retry(hd);
        }
        match (&self.trouble, self.retry_at) {
            (Some(_), Some(at)) if now < at => self.note.take(),
            (Some(error), _) => {
                self.retry_at = Some(now + RETRY_SECONDS);
                Some(format!(
                    "The save could not be written ({error}). The game tries again: keep it open."
                ))
            }
            (None, Some(_)) => {
                self.retry_at = None;
                Some(WRITTEN_NOTICE.to_owned())
            }
            (None, None) => self.note.take(),
        }
    }

    /// A line for the player at the next [`Writes::tick`].
    pub fn tell(&mut self, note: String) {
        self.note = Some(note);
    }
}

/// Whether the original's Save screen is still at work: until its last step, which follows the save routine (the slot, then
/// its backup). With `told`, until the menus' driver has seen that step.
fn saving(told: bool, wram: &[u8]) -> bool {
    let step = wram.get((ssd_game::data::MENU_STEP - 0x7E_0000) as usize).copied();
    slot_being_saved(wram).is_some() && (told || step != Some(ssd_game::menu::SAVE_DONE_STEP))
}

/// Whether `slot` of the battery save `sram` and its backup differ. The game writes the slot, then the backup: they do
/// only while its save routine runs.
fn half_saved(sram: &[u8], slot: usize) -> bool {
    let copy = |offset: usize| {
        let base = ssd_save::SLOT_BASES.get(slot)? + offset;
        sram.get(base..base + ssd_save::SLOT_LEN)
    };
    copy(0) != copy(ssd_save::BACKUP_OFFSET)
}

/// The file beside a state file that keeps the HD menus' part of the state (`slot1.hd` beside `slot1.ssdstate`).
#[must_use]
pub fn session_path(state: &Path) -> PathBuf {
    state.with_extension("hd")
}

/// Only a menu that covers the field needs the last unobstructed picture. Write it after the state
/// so running out of space for the picture cannot cost the player the save.
pub fn write_field(state: &Path, hd: Option<&Hd>, wram: &[u8]) {
    let path = state.with_extension("field");
    let _ = std::fs::remove_file(&path);
    if let Some(bytes) = hd.filter(|hd| hd.covers(wram)).and_then(Hd::field_bytes)
        && let Err(error) = ssd_oracle::write_atomic(&path, &bytes)
    {
        log::warn!("saving the menu backdrop failed: {error}");
    }
}

/// The picture behind the menu, absent in older states and when no menu covered the field.
pub fn read_field(state: &Path) -> Option<Vec<u8>> {
    std::fs::read(state.with_extension("field")).ok()
}

/// Writes the machine state `bytes` as the file `path`, and the HD menus' part of it beside it. The two go together: both
/// are on the disk before either takes its place, so a full disk leaves the older state with the older part. A state of
/// Classic has no such part, and an older one goes.
///
/// # Errors
///
/// A file cannot be written: the state that was there is still there.
pub fn write_state(path: &Path, bytes: &[u8], session: Option<&[u8]>) -> anyhow::Result<()> {
    let beside = session_path(path);
    let mut files = vec![(path, bytes)];
    if let Some(session) = session {
        files.insert(0, (&beside, session));
    }
    ssd_oracle::write_atomic_all(&files).with_context(|| format!("writing {}", path.display()))?;
    if session.is_none()
        && let Err(error) = std::fs::remove_file(&beside)
        && error.kind() != std::io::ErrorKind::NotFound
    {
        log::warn!("{} is of an older state and was not removed: {error}", beside.display());
    }
    Ok(())
}

/// The saves of a run that does not persist: a file of the saves folder is read as [`FsSaveStore`] reads it, and a
/// write goes to `written`, which the machine's later reads see first. The store lives as long as its machine.
struct RunSaves {
    dir: PathBuf,
    stem: &'static str,
    written: MemorySaveStore,
}

impl SaveStore for RunSaves {
    fn load(&mut self, ext: &str) -> std::io::Result<Option<Vec<u8>>> {
        if let Some(bytes) = self.written.load(ext)? {
            return Ok(Some(bytes));
        }
        match std::fs::read(self.dir.join(format!("{}.{ext}", self.stem))) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn persist(&mut self, ext: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.written.persist(ext, bytes)
    }
}

/// The battery save a run goes on with after a state is loaded over it in Remastered: `kept`, the one the cartridge had
/// before the load, and not `state`, the one inside the state. A state goes back in the game, never in the saves: with the
/// state's own, the next write of `ssd.sav` would put every slot back to what it was when the state was made.
///
/// One slot is the state's: the one the game is writing in it (`saving`, the slot of the Save screen), when the state was
/// made in the middle of the game's save routine. The routine goes on from there over the bytes it has already written,
/// so it finds them.
#[must_use]
pub fn kept_battery(kept: &[u8], state: &[u8], saving: Option<usize>) -> Vec<u8> {
    let mut battery = kept.to_vec();
    if state.len() != kept.len() {
        return battery;
    }
    let Some(&base) = saving.and_then(|slot| ssd_save::SLOT_BASES.get(slot)) else {
        return battery;
    };
    if saving.is_some_and(|slot| half_saved(state, slot)) {
        for base in [base, base + ssd_save::BACKUP_OFFSET] {
            let copy = base..base + ssd_save::SLOT_LEN;
            if let (Some(battery), Some(state)) = (battery.get_mut(copy.clone()), state.get(copy)) {
                battery.copy_from_slice(state);
            }
        }
    }
    battery
}

/// The slot the original's Save screen is on in work RAM, if that screen is up.
#[must_use]
pub fn slot_being_saved(wram: &[u8]) -> Option<usize> {
    let byte = |address: u32| wram.get((address - 0x7E_0000) as usize).copied();
    (byte(ssd_game::data::MENU_SCREEN) == Some(ssd_game::menu::SAVE_SCREEN))
        .then(|| byte(ssd_game::data::MAP_ENTRY_VALUE).map(usize::from))
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::sram_counter_rom;
    use ssd_oracle::{Joypad, Machine, NullAudio};

    #[test]
    fn a_run_that_does_not_persist_reads_the_save_file_and_writes_none() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        let file = paths::saves_dir().join("ssd.sav");
        paths::set_persistent(false);
        // No file yet: nothing is read, and a write stays in memory, with no folder made for it.
        let mut store = battery_saves().unwrap();
        assert_eq!(store.load("sav").unwrap(), None);
        store.persist("sav", &[1; 8]).unwrap();
        assert_eq!(store.load("sav").unwrap(), Some(vec![1; 8]), "the run sees its own write");
        assert!(!paths::saves_dir().exists(), "the saves folder is not created");
        // The player's file is read by a later store, and never written.
        std::fs::create_dir_all(paths::saves_dir()).unwrap();
        std::fs::write(&file, [7_u8; 8192]).unwrap();
        let mut store = battery_saves().unwrap();
        assert_eq!(store.load("sav").unwrap(), Some(vec![7; 8192]), "the file is read");
        store.persist("sav", &[9; 8192]).unwrap();
        assert_eq!(store.load("sav").unwrap(), Some(vec![9; 8192]), "the run sees its write");
        assert_eq!(std::fs::read(&file).unwrap(), vec![7; 8192], "the file is byte-identical");
        assert_eq!(std::fs::read_dir(paths::saves_dir()).unwrap().count(), 1, "no other file");
        // A windowed run writes the file.
        paths::set_persistent(true);
        let mut store = battery_saves().unwrap();
        store.persist("sav", &[9; 8192]).unwrap();
        assert_eq!(battery_saves().unwrap().load("sav").unwrap(), Some(vec![9; 8192]));
        write_waiting().unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), vec![9; 8192], "a windowed run writes it");
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    /// The save in the only copy of `dir`, and the bag file beside it.
    fn only_copy(dir: &Path) -> (Vec<u8>, Option<Vec<u8>>) {
        let copies: Vec<_> = std::fs::read_dir(dir.join("backups")).unwrap().flatten().collect();
        assert_eq!(copies.len(), 1);
        let file = |name: &str| std::fs::read(copies[0].path().join(name));
        (file("ssd.sav").unwrap(), file("ssd.bag").ok())
    }

    #[test]
    fn a_save_is_copied_then_the_files_beside_it_are_written_then_the_save_itself() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        crate::chapter::configure(None);
        paths::set_persistent(true);
        let dir = paths::saves_dir();
        let mut store = battery_saves().unwrap();
        let game = |zeni: u16| {
            let mut slot = ssd_save::Slot::empty();
            slot.set_zeni(zeni).unwrap();
            let mut file = ssd_save::SaveFile::blank();
            file.set_slot(0, &slot).unwrap();
            file.as_bytes().to_vec()
        };
        let (old, new) = (game(1), game(2));
        std::fs::write(dir.join("ssd.sav"), &old).unwrap();
        std::fs::write(dir.join("ssd.bag"), b"old").unwrap();
        let hd = Hd::for_test();
        // The save itself cannot be written, as if the run was cut short there: the old one is on the disk, the files
        // beside it are written, and what was there is in the copy.
        std::fs::create_dir(dir.join("ssd.sav.tmp")).unwrap();
        store.persist("sav", &new).unwrap();
        let mut writes = Writes::default();
        writes.save(&hd, Beside::ALL);
        writes.write(Some(&hd));
        assert_eq!(std::fs::read(dir.join("ssd.sav")).unwrap(), old);
        assert_ne!(std::fs::read(dir.join("ssd.bag")).unwrap(), b"old");
        assert_eq!(only_copy(&dir), (old.clone(), Some(b"old".to_vec())));
        assert!(writes.tick(Some(&hd), 0.0).is_some());
        // Tried again: the same save is not copied twice.
        assert!(writes.tick(Some(&hd), 10.0).is_some());
        assert_eq!(only_copy(&dir), (old.clone(), Some(b"old".to_vec())));
        std::fs::remove_dir(dir.join("ssd.sav.tmp")).unwrap();
        assert_eq!(writes.tick(Some(&hd), 20.0).as_deref(), Some(WRITTEN_NOTICE));
        assert_eq!(std::fs::read(dir.join("ssd.sav")).unwrap(), new);
        assert_eq!(only_copy(&dir), (old, Some(b"old".to_vec())));

        // A file beside the save that cannot be written does not hold the save back, and is tried again.
        std::fs::create_dir(dir.join("ssd.bag.tmp")).unwrap();
        std::fs::write(dir.join("ssd.bag"), b"older").unwrap();
        store.persist("sav", &[3; 8192]).unwrap();
        writes.save(&hd, Beside { bags: true, ..Beside::default() });
        writes.write(Some(&hd));
        assert_eq!(std::fs::read(dir.join("ssd.sav")).unwrap(), [3; 8192]);
        assert!(writes.tick(Some(&hd), 30.0).is_some_and(|told| told != WRITTEN_NOTICE));
        std::fs::remove_dir(dir.join("ssd.bag.tmp")).unwrap();
        assert_eq!(writes.tick(Some(&hd), 40.0).as_deref(), Some(WRITTEN_NOTICE));
        assert_ne!(std::fs::read(dir.join("ssd.bag")).unwrap(), b"older");
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_battery_save_waits_for_the_save_screen_to_finish_but_not_for_ever() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        crate::chapter::configure(None);
        paths::set_persistent(true);
        let mut store = battery_saves().unwrap();
        let mut writes = Writes::default();
        let hd = Hd::for_test();
        let (mut wram, sram) = (vec![0_u8; 0x2_0000], vec![0_u8; ssd_save::SRAM_SIZE]);
        let at = |address: u32| (address - 0x7E_0000) as usize;
        let (screen, step) = (at(ssd_game::data::MENU_SCREEN), at(ssd_game::data::MENU_STEP));
        assert!(!writes.due(false, &wram), "nothing was handed over");
        store.persist("sav", &sram).unwrap();
        assert!(writes.due(false, &wram) && writes.due(true, &wram), "on the field");
        // The Save screen at work: not yet.
        wram[screen] = ssd_game::menu::SAVE_SCREEN;
        wram[step] = ssd_game::menu::SAVE_LIST_STEP;
        assert!(!writes.due(false, &wram) && !writes.due(true, &wram));
        wram[step] = ssd_game::menu::SAVE_DONE_STEP;
        assert!(writes.due(false, &wram), "the end, for Classic");
        assert!(!writes.due(true, &wram), "in Remastered the driver tells it");
        writes.save(&hd, Beside::ALL);
        assert!(writes.due(true, &wram));
        writes.write(Some(&hd));
        assert_eq!(std::fs::read(paths::saves_dir().join("ssd.sav")).unwrap().len(), sram.len());
        assert!(!writes.due(true, &wram), "written");
        // A screen that never finishes does not keep the save in memory.
        store.persist("sav", &sram).unwrap();
        let held = (0..2 * HELD_FRAMES).take_while(|_| !writes.due(true, &wram)).count();
        assert_eq!(held as u32, HELD_FRAMES);
        writes.write(Some(&hd));
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_loaded_state_keeps_every_slot_but_the_one_it_was_writing() {
        let slot = |sram: &mut [u8], base: usize, value: u8| {
            for base in [base, base + ssd_save::BACKUP_OFFSET] {
                sram[base..base + ssd_save::SLOT_LEN].fill(value);
            }
        };
        let (mut kept, mut state) =
            (vec![0_u8; ssd_save::SRAM_SIZE], vec![0_u8; ssd_save::SRAM_SIZE]);
        for (k, &base) in ssd_save::SLOT_BASES.iter().enumerate() {
            slot(&mut kept, base, 0x10 + k as u8);
            slot(&mut state, base, 0x20 + k as u8);
        }
        assert_eq!(kept_battery(&kept, &state, None), kept);
        assert_eq!(kept_battery(&kept, &state, Some(1)), kept, "the Save screen, before the Save");
        // In the middle of the Save of slot 2: half of its first copy is written.
        let base = ssd_save::SLOT_BASES[1];
        state[base..base + 0x100].fill(0x55);
        let battery = kept_battery(&kept, &state, Some(1));
        assert_eq!(battery[base..base + ssd_save::SLOT_LEN], state[base..][..ssd_save::SLOT_LEN]);
        for other in [ssd_save::SLOT_BASES[0], ssd_save::SLOT_BASES[2]] {
            assert_eq!(battery[other..][..ssd_save::SLOT_LEN], kept[other..][..ssd_save::SLOT_LEN]);
        }
        assert_eq!(kept_battery(&kept, &state[..16], Some(1)), kept);
    }

    #[test]
    fn a_machine_that_saves_writes_no_save_file_in_a_run_that_does_not_persist() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        let file = paths::saves_dir().join("ssd.sav");
        paths::set_persistent(false);
        let mut machine = Machine::new(sram_counter_rom(), battery_saves().unwrap()).unwrap();
        for _ in 0..60 {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        machine.flush_saves().unwrap();
        assert_ne!(machine.sram().unwrap()[0], 0, "the game changed its SRAM, in memory");
        assert!(!paths::saves_dir().exists(), "no save file, and no saves folder");
        // The same game in a windowed run writes its SRAM.
        paths::set_persistent(true);
        let mut machine = Machine::new(sram_counter_rom(), battery_saves().unwrap()).unwrap();
        for _ in 0..60 {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        machine.flush_saves().unwrap();
        write_waiting().unwrap();
        assert!(file.exists(), "a windowed run writes the save file");
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }
}
