//! The state kept when the app goes to the background on Android. The battery save is flushed as on desktop;
//! on top of it the machine state is written to one dedicated file, so that if the system then kills the
//! process (low memory), the next launch continues exactly where the game was. The file is removed when the
//! app comes back to the foreground, before the game runs its first frame back. Until then Android can stop it
//! again, even after it read the state. It must never replace a newer battery save.
//! A chapter keeps its own state in its folder. Only that chapter loads it when it starts again.

use crate::hd::Hd;
use ssd_oracle::Machine;
use std::path::PathBuf;

/// SDL can wait for a resume inside window creation, or while the loading screen is up.
/// It sends these events directly to watchers, before the game loop can mark the interruption.
#[cfg(target_os = "android")]
pub fn startup_event(event: sdl3::event::Event) {
    use sdl3::event::Event;
    match event {
        Event::AppWillEnterBackground { .. } => crate::logger::background(true),
        Event::AppDidEnterForeground { .. } => crate::logger::background(false),
        _ => {}
    }
}

/// The state file kept in the background (the HD menus' part of it is beside it, `background.hd`).
pub fn path() -> PathBuf {
    crate::chapter::state_dir().join("background.ssdstate")
}

/// Save the game and the last unobstructed picture behind a menu.
pub fn save(machine: &Machine, hd: Option<&Hd>) -> anyhow::Result<()> {
    let path = path();
    let session = hd.and_then(Hd::session_bytes);
    crate::saves::write_state(&path, &machine.save_state(), session.as_deref())?;
    crate::saves::write_field(&path, hd, machine.wram());
    Ok(())
}

/// Removes the state and the HD menus' files beside it.
pub fn discard() {
    let path = path();
    let _ = std::fs::remove_file(&path);
    let _ = std::fs::remove_file(crate::saves::session_path(&path));
    let _ = std::fs::remove_file(path.with_extension("field"));
}

/// What [`restore`] found.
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
/// keeping it until the caller can play again. Discard a refused state and leave the machine as it was.
pub fn restore(machine: &mut Machine, hd: Option<&mut Hd>) -> Kept {
    let path = path();
    let Ok(bytes) = std::fs::read(&path) else { return Kept::None };
    let loaded = machine.load_state(&bytes);
    if loaded.is_ok()
        && let Some(hd) = hd
    {
        hd.load_field(crate::saves::read_field(&path).as_deref());
    }
    match loaded {
        Ok(()) => {
            log::info!("continuing from the state kept when the app went to the background");
            Kept::Loaded
        }
        Err(e) => {
            discard();
            log::warn!("the state kept in the background does not load: {e}");
            Kept::Refused { other_data: crate::chapter::made_with_other_data(&e.to_string()) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Hd, Kept, discard, path, restore, save};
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

        save(&machine(sram_counter_rom(), 30), None).unwrap();
        let mut same = machine(sram_counter_rom(), 1);
        let field = path().with_extension("field");
        std::fs::write(&field, b"damaged").unwrap();
        assert_eq!(restore(&mut same, Some(&mut Hd::for_test())), Kept::Loaded);
        assert_eq!(same.frame_count(), 30);
        // Android can stop this launch too, before its first frame in the foreground.
        let mut next = machine(sram_counter_rom(), 1);
        assert_eq!(restore(&mut next, None), Kept::Loaded);
        assert_eq!(next.frame_count(), 30);
        discard();
        assert!(!path().exists());
        assert!(!field.exists());
        assert_eq!(restore(&mut same, None), Kept::None);

        // The same game with its data packs updated: another image.
        save(&machine(sram_counter_rom(), 30), None).unwrap();
        let mut updated = machine(updated_pack_rom(), 1);
        let sram = updated.sram().unwrap().to_vec();
        assert_eq!(restore(&mut updated, None), Kept::Refused { other_data: true });
        assert_eq!(updated.frame_count(), 1, "the machine is left as it was");
        assert_eq!(updated.sram().unwrap(), sram, "with its battery save");
        assert!(!path().exists());

        std::fs::write(path(), [0xA5_u8; 64]).unwrap();
        assert_eq!(restore(&mut updated, None), Kept::Refused { other_data: false });
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }
}
