//! The HD pack of a ROM: `convert` builds the base pack from the ROM alone, `import` puts an art
//! store (or a shared HD art pack, `public`) into it, and `install` does both for a player on the
//! first launch. Nothing the ROM holds is written anywhere but under the data directory's cache.

pub mod convert;
pub mod import;
pub mod install;
pub mod public;
pub mod tiles;

/// The canonical ROM of the data directory's cache, for the tests that need the game.
#[cfg(test)]
pub(crate) fn cached_rom() -> anyhow::Result<Vec<u8>> {
    Ok(std::fs::read(ssd_rom::paths::cached_rom())?)
}
