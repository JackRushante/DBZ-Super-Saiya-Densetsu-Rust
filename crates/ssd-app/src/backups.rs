//! The automatic copies of the player's save: before `ssd.sav` is written over, the save that is there and the files
//! beside it are copied into a folder of their own, `backups/<number>-<date>-<time>/`, in the folder of the save (the saves
//! folder, or a chapter's). The date is that of the save in it. The newest [`KEPT`] copies stay, each of them once.
//! Nothing here reads them back: a player puts one back by hand (README, "Saves").

use crate::paths;
use crate::screenshot::Stamp;
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// The folder of the copies, in the folder of the save.
const FOLDER: &str = "backups";
/// The folder a copy is made in: it takes its name once it is whole.
const PARTIAL: &str = "partial";
/// How many copies stay.
const KEPT: usize = 10;
/// What a copy holds, as far as it is there: the battery save first, then the files keyed to its slots.
const FILES: [&str; 5] = [SAVE, "ssd.bag", "ssd.cheats", "ssd.mods", "ssd.options"];
const SAVE: &str = "ssd.sav";

/// Copies the save of the folder `dir` as it is now, before it is written over. A copy that cannot be made is told in the
/// log and stops nothing: the save that is about to be written matters more. A run that does not persist makes none.
pub fn keep(dir: &Path) {
    if !paths::persists() {
        return;
    }
    match copy(dir) {
        Ok(Some(made)) => log::info!("the save before this one is kept in {}", made.display()),
        Ok(None) => {}
        Err(error) => {
            log::warn!("no copy was made of the save in {}: {error}", dir.display());
        }
    }
}

/// [`keep`], with the folder it made; `None` when there is no game to keep, or the newest copy is already this one.
fn copy(dir: &Path) -> std::io::Result<Option<PathBuf>> {
    let files = read(dir)?;
    let Some((_, sram)) = files.first().filter(|(name, _)| *name == SAVE) else { return Ok(None) };
    if holds_nothing(sram) {
        return Ok(None);
    }
    let folder = dir.join(FOLDER);
    let mut copies = list(&folder);
    let number = copies.last().map_or(1, |(number, _)| number + 1);
    let written = std::fs::metadata(dir.join(SAVE))?.modified();
    let made = folder.join(name_of(number, written.map_or_else(|_| Stamp::now(), Stamp::of)));
    // The same save again (it was put back by hand, or a state brought it back): its copy becomes the newest.
    let same = copies.iter().position(|(_, copy)| read(copy).is_ok_and(|kept| kept == files));
    match same {
        Some(at) if at + 1 == copies.len() => return Ok(None),
        Some(at) => {
            std::fs::rename(copies.remove(at).1, &made)?;
        }
        None => {
            let partial = folder.join(PARTIAL);
            if partial.exists() {
                std::fs::remove_dir_all(&partial)?;
            }
            std::fs::create_dir_all(&partial)?;
            for (name, bytes) in &files {
                let mut file = std::fs::File::create(partial.join(name))?;
                file.write_all(bytes)?;
                file.sync_all()?;
            }
            std::fs::rename(&partial, &made)?;
        }
    }
    let surplus = (copies.len() + 1).saturating_sub(KEPT);
    for (_, old) in copies.drain(..surplus) {
        if let Err(error) = std::fs::remove_dir_all(&old) {
            log::warn!("the old copy {} was not removed: {error}", old.display());
        }
    }
    Ok(Some(made))
}

/// The files of a save in `dir`, by name: those that are there.
fn read(dir: &Path) -> std::io::Result<Vec<(&'static str, Vec<u8>)>> {
    let mut files = Vec::new();
    for name in FILES {
        match std::fs::read(dir.join(name)) {
            Ok(bytes) => files.push((name, bytes)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    Ok(files)
}

/// Whether the battery save `sram` never had a game in it. One that is damaged is not empty: its copy may be all that is
/// left of it.
fn holds_nothing(sram: &[u8]) -> bool {
    ssd_save::SaveFile::from_bytes(sram).is_ok_and(|file| {
        (0..ssd_save::SLOT_COUNT)
            .all(|slot| matches!(file.status(slot), Ok(ssd_save::SlotStatus::Empty)))
    })
}

/// The copies in `folder` with their numbers, oldest first. Anything else in it is left alone.
fn list(folder: &Path) -> Vec<(u32, PathBuf)> {
    let mut copies: Vec<(u32, PathBuf)> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| {
            let name = entry.file_name();
            let (number, _) = name.to_str()?.split_once('-')?;
            Some((number.parse().ok()?, entry.path()))
        })
        .collect();
    copies.sort();
    copies
}

/// The name of the copy `number` of a save written at `stamp`: `00012-20261222-183005`.
fn name_of(number: u32, stamp: Stamp) -> String {
    let Stamp { year, month, day, hour, minute, second } = stamp;
    format!("{number:05}-{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A battery save with one game, told apart by its money.
    fn save(zeni: u16) -> Vec<u8> {
        let mut file = ssd_save::SaveFile::blank();
        let mut slot = ssd_save::Slot::empty();
        slot.set_zeni(zeni).unwrap();
        file.set_slot(0, &slot).unwrap();
        file.as_bytes().to_vec()
    }

    fn write(dir: &Path, files: &[(&str, &[u8])]) {
        for (name, bytes) in files {
            std::fs::write(dir.join(name), bytes).unwrap();
        }
    }

    /// The money of each copy's save, oldest first.
    fn kept(dir: &Path) -> Vec<u16> {
        let copies = list(&dir.join(FOLDER));
        let zeni = |path: &Path| {
            let bytes = std::fs::read(path.join(SAVE)).unwrap();
            ssd_save::SaveFile::from_bytes(&bytes).unwrap().slot(0).unwrap().zeni()
        };
        copies.iter().map(|(_, path)| zeni(path)).collect()
    }

    #[test]
    fn a_copy_has_the_save_and_every_file_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        assert!(copy(dir.path()).unwrap().is_none(), "no save yet");
        write(dir.path(), &[(SAVE, ssd_save::SaveFile::blank().as_bytes())]);
        assert!(copy(dir.path()).unwrap().is_none(), "a save with no game in it");
        assert!(!dir.path().join(FOLDER).exists());
        let sram = save(7);
        let files: [(&str, &[u8]); 5] = [
            (SAVE, &sram),
            ("ssd.bag", b"bag"),
            ("ssd.cheats", b"cheats"),
            ("ssd.mods", b"mods"),
            ("ssd.options", b"options"),
        ];
        write(dir.path(), &files);
        write(dir.path(), &[("ssd.settings", b"this PC's"), ("completed", b"x")]);
        let made = copy(dir.path()).unwrap().expect("a copy");
        for (name, bytes) in files {
            assert_eq!(std::fs::read(made.join(name)).unwrap(), bytes, "{name}");
        }
        assert_eq!(std::fs::read_dir(&made).unwrap().count(), files.len());
        assert!(made.file_name().unwrap().to_str().unwrap().starts_with("00001-20"));
        assert!(!dir.path().join(FOLDER).join(PARTIAL).exists());
        // Copied back over a later save, it is that save again.
        write(dir.path(), &[(SAVE, &save(8)), ("ssd.bag", b"later")]);
        for (name, _) in files {
            std::fs::copy(made.join(name), dir.path().join(name)).unwrap();
        }
        assert_eq!(read(dir.path()).unwrap(), read(&made).unwrap());
    }

    #[test]
    fn the_newest_ten_copies_stay_and_no_two_are_the_same() {
        let dir = tempfile::tempdir().unwrap();
        for zeni in 1..=13 {
            write(dir.path(), &[(SAVE, &save(zeni))]);
            copy(dir.path()).unwrap().expect("a new save");
            assert!(copy(dir.path()).unwrap().is_none(), "the same save again makes no copy");
        }
        assert_eq!(kept(dir.path()), (4..=13).collect::<Vec<_>>());
        // An older save that is back becomes the newest, once.
        write(dir.path(), &[(SAVE, &save(5))]);
        copy(dir.path()).unwrap().unwrap();
        assert_eq!(kept(dir.path()), [4, 6, 7, 8, 9, 10, 11, 12, 13, 5]);
        // The same save with another bag is another version.
        write(dir.path(), &[("ssd.bag", b"another")]);
        copy(dir.path()).unwrap().unwrap();
        assert_eq!(kept(dir.path()), [6, 7, 8, 9, 10, 11, 12, 13, 5, 5]);
        // What a player keeps there by hand is not touched, nor does a copy that was cut short count.
        let folder = dir.path().join(FOLDER);
        std::fs::create_dir_all(folder.join("mine")).unwrap();
        std::fs::create_dir_all(folder.join(PARTIAL)).unwrap();
        write(&folder.join(PARTIAL), &[("ssd.mods", b"half")]);
        write(dir.path(), &[(SAVE, &save(20))]);
        let made = copy(dir.path()).unwrap().unwrap();
        assert!(!made.join("ssd.mods").exists());
        assert!(folder.join("mine").is_dir());
        assert_eq!(kept(dir.path()), [7, 8, 9, 10, 11, 12, 13, 5, 5, 20]);
    }

    #[test]
    fn a_damaged_save_is_copied_too() {
        let dir = tempfile::tempdir().unwrap();
        let mut damaged = save(7);
        for at in [0, ssd_save::BACKUP_OFFSET] {
            damaged[ssd_save::SLOT_BASES[0] + at + 5] ^= 0xFF;
        }
        write(dir.path(), &[(SAVE, &damaged)]);
        assert!(copy(dir.path()).unwrap().is_some());
        write(dir.path(), &[(SAVE, b"cut short")]);
        assert!(copy(dir.path()).unwrap().is_some());
    }
}
