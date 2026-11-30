//! The state kept when the app goes to the background on Android. The battery save is flushed as on desktop;
//! on top of it the machine state is written to one dedicated file, so that if the system then kills the
//! process (low memory), the next launch continues exactly where the game was. The file is removed when the
//! app comes back to the foreground, and when it has been loaded: it exists only between a background and the
//! next start, so it can never replace a newer battery save. A chapter keeps its own in its folder: it is loaded when
//! that chapter starts again, and never by the main game.

use ssd_oracle::Machine;
use std::path::PathBuf;

/// The state file kept in the background (the HD menus' part of it is beside it, `background.hd`).
pub fn path() -> PathBuf {
    crate::chapter::state_dir().join("background.ssdstate")
}

/// Writes the state of `machine` (through a temporary file, so a kill never leaves a truncated one).
pub fn save(machine: &Machine) -> anyhow::Result<()> {
    let path = path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    let written =
        std::fs::write(&tmp, machine.save_state()).and_then(|()| std::fs::rename(&tmp, &path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    Ok(written?)
}

/// Removes the file, and the HD menus' part beside it.
pub fn discard() {
    let _ = std::fs::remove_file(path());
    let _ = std::fs::remove_file(path().with_extension("hd"));
}

/// What [`take`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// No state was kept.
    None,
    /// The state was loaded: the game goes on from it.
    Loaded,
    /// The state does not load, and the game starts from its battery save. `other_data`: it was made with other data
    /// packs, or with another version of their data.
    Refused { other_data: bool },
}

/// Loads the file into `machine` if there is one (a launch after the system killed the app in the background),
/// and removes it. A state that does not load leaves the machine as it was.
pub fn take(machine: &mut Machine) -> Kept {
    let path = path();
    let Ok(bytes) = std::fs::read(&path) else { return Kept::None };
    let loaded = machine.load_state(&bytes);
    discard();
    match loaded {
        Ok(()) => {
            log::info!("continuing from the state kept when the app went to the background");
            Kept::Loaded
        }
        Err(e) => {
            log::warn!("the state kept in the background does not load: {e}");
            Kept::Refused { other_data: crate::chapter::made_with_other_data(&e.to_string()) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Kept, path, save, take};
    use crate::paths;
    use crate::test_support::{sram_counter_rom, updated_pack_rom};
    use ssd_oracle::{Joypad, Machine, MemorySaveStore, NullAudio};

    fn machine(rom: Vec<u8>, frames: u32) -> Machine {
        let mut machine = Machine::new(rom, Box::new(MemorySaveStore::default())).unwrap();
        for _ in 0..frames {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        machine
    }

    #[test]
    fn the_kept_state_is_restored_by_the_same_data_and_refused_by_updated_data() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        crate::chapter::configure(None);

        save(&machine(sram_counter_rom(), 30)).unwrap();
        let mut same = machine(sram_counter_rom(), 1);
        assert_eq!(take(&mut same), Kept::Loaded);
        assert_eq!(same.frame_count(), 30);
        assert!(!path().exists(), "a state is loaded once");
        assert_eq!(take(&mut same), Kept::None);

        // The same game with its data packs updated: another image.
        save(&machine(sram_counter_rom(), 30)).unwrap();
        let mut updated = machine(updated_pack_rom(), 1);
        let sram = updated.sram().unwrap().to_vec();
        assert_eq!(take(&mut updated), Kept::Refused { other_data: true });
        assert_eq!(updated.frame_count(), 1, "the machine is left as it was");
        assert_eq!(updated.sram().unwrap(), sram, "with its battery save");
        assert!(!path().exists());

        std::fs::write(path(), [0xA5_u8; 64]).unwrap();
        assert_eq!(take(&mut updated), Kept::Refused { other_data: false });
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }
}
