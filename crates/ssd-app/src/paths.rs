#[cfg(not(test))]
pub use ssd_rom::paths::{cached_rom, data_dir};
#[cfg(any(target_os = "linux", test))]
use std::path::Path;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

/// Whether this run writes the player's files: the battery save, the bag and cheat files, the save states and the
/// option files. Off until `main` turns it on for a windowed run (see [`set_persistent`]), so nothing a test
/// writes reaches the saves folder unless the test asks for it.
static PERSISTENT: AtomicBool = AtomicBool::new(false);

/// Sets whether this run writes the player's files. `main` sets it once, before anything is read.
pub fn set_persistent(persistent: bool) {
    PERSISTENT.store(persistent, Ordering::Relaxed);
}

/// Whether this run writes the player's files. A run that does not persist (a headless run, a UI snapshot, a
/// benchmark, a replay) reads the files that exist but writes none, and keeps its changes in memory (README,
/// "Data and files").
pub fn persists() -> bool {
    PERSISTENT.load(Ordering::Relaxed)
}

pub fn saves_dir() -> PathBuf {
    data_dir().join("saves")
}

pub fn states_dir() -> PathBuf {
    data_dir().join("states")
}

/// The folder an earlier Linux build left saves in, when the data folder `data` of this run has none: a
/// `dbz-ssd-recompiled` folder with saves in one of `places` (the launch folder, the program's). `None` when the
/// player named the data folder (`named`: `SSD_DATA_DIR`). Only looked at: nothing is moved or written.
#[cfg(any(target_os = "linux", test))]
pub fn earlier_saves(named: bool, data: &Path, places: &[PathBuf]) -> Option<PathBuf> {
    if named || has_saves(data) {
        return None;
    }
    places.iter().map(|place| place.join("dbz-ssd-recompiled")).find(|old| has_saves(old))
}

/// Where the folder of an earlier build may be: the launch folder `cwd`, the folder of the AppImage the game runs from
/// (`appimage`, the file the AppImage's runtime names; the program itself is inside its mount) and the program's.
#[cfg(any(target_os = "linux", test))]
pub fn earlier_places(
    cwd: Option<PathBuf>,
    appimage: Option<PathBuf>,
    program: Option<PathBuf>,
) -> Vec<PathBuf> {
    let beside = |file: Option<PathBuf>| file.and_then(|file| file.parent().map(Path::to_path_buf));
    cwd.into_iter().chain(beside(appimage)).chain(beside(program)).collect()
}

/// Whether the data folder `data` holds progress: a battery save or a save state, of the main game or of a chapter.
/// Settings, logs and caches alone are none.
#[cfg(any(target_os = "linux", test))]
fn has_saves(data: &Path) -> bool {
    fn within(folder: &Path) -> bool {
        std::fs::read_dir(folder).into_iter().flatten().flatten().any(|entry| {
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                within(&path)
            } else {
                path.extension().is_some_and(|ext| ext == "sav" || ext == "ssdstate")
            }
        })
    }
    within(&data.join("saves")) || within(&data.join("states"))
}

/// In the tests the data folder is `SSD_DATA_DIR`, else a folder of the temporary directory: never the player's.
#[cfg(test)]
pub fn data_dir() -> PathBuf {
    std::env::var_os("SSD_DATA_DIR").map_or_else(
        || std::env::temp_dir().join(format!("ssd-app-tests-{}", std::process::id())),
        PathBuf::from,
    )
}

#[cfg(test)]
pub fn cached_rom() -> PathBuf {
    data_dir().join("cache").join("rom").join("canonical.sfc")
}

/// Every test that touches the process-wide `SSD_DATA_DIR` holds this lock.
#[cfg(test)]
pub(crate) static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    #[test]
    fn data_dir_honours_override() {
        let _guard = super::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let dir = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", dir.path()) };
        assert_eq!(ssd_rom::paths::data_dir(), dir.path());
        let cached = dir.path().join("cache").join("rom").join("canonical.sfc");
        assert_eq!(ssd_rom::paths::cached_rom(), cached);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
        assert!(super::data_dir().starts_with(std::env::temp_dir()), "never the player's folder");
    }

    /// A data folder in `place` with the file `file`; the folder.
    fn folder_with(place: &Path, file: &str) -> PathBuf {
        let folder = place.join("dbz-ssd-recompiled");
        let file = folder.join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, [0]).unwrap();
        folder
    }

    #[test]
    fn saves_left_in_the_launch_folder_or_beside_the_program_are_found() {
        for file in [
            "saves/ssd.sav",
            "saves/chapters/one/ssd.sav",
            "states/slot1.ssdstate",
            "saves/chapters/one/states/slot2.ssdstate",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let data = dir.path().join("data");
            let places = [dir.path().join("launch"), dir.path().join("program")];
            for place in &places {
                let old = folder_with(place, file);
                let found = super::earlier_saves(false, &data, &places);
                assert_eq!(found, Some(old.clone()), "{file}");
                std::fs::remove_dir_all(old).unwrap();
            }
            assert!(!data.exists(), "nothing is written");
        }
    }

    #[test]
    fn the_appimage_looks_beside_its_own_file_too() {
        let places = super::earlier_places(
            Some(PathBuf::from("/launch")),
            Some(PathBuf::from("/apps/game.AppImage")),
            Some(PathBuf::from("/mount/usr/bin/game")),
        );
        assert_eq!(places, ["/launch", "/apps", "/mount/usr/bin"].map(PathBuf::from));
        assert_eq!(super::earlier_places(None, None, None), Vec::<PathBuf>::new());
    }

    #[test]
    fn nothing_is_said_without_old_saves_or_when_this_folder_has_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let data = folder_with(&dir.path().join("share"), "logs/ssd.log");
        let launch = dir.path().join("launch");
        let places = [launch.clone()];
        assert_eq!(super::earlier_saves(false, &data, &places), None, "no old folder");
        // Settings and the ROM cache are no saves.
        folder_with(&launch, "saves/settings.toml");
        let old = folder_with(&launch, "cache/rom/canonical.sfc");
        assert_eq!(super::earlier_saves(false, &data, &places), None, "no saves in the old one");
        folder_with(&launch, "saves/ssd.sav");
        assert_eq!(super::earlier_saves(false, &data, &places), Some(old.clone()));
        assert_eq!(super::earlier_saves(true, &data, &places), None, "SSD_DATA_DIR is set");
        assert_eq!(super::earlier_saves(false, &old, &places), None, "it is the data folder");
        folder_with(&dir.path().join("share"), "states/slot1.ssdstate");
        assert_eq!(super::earlier_saves(false, &data, &places), None, "this one has saves");
    }
}
