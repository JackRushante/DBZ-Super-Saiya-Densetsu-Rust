//! The player and the tools must find the same ROM cache, regardless of the launch directory.

use std::path::PathBuf;

/// The player's data directory. An explicit override names the directory itself.
#[must_use]
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("SSD_DATA_DIR") {
        return PathBuf::from(dir);
    }

    #[cfg(target_os = "linux")]
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .filter(|dir| dir.is_absolute())
        .or_else(|| {
            std::env::home_dir().filter(|dir| dir.is_absolute()).map(|dir| dir.join(".local/share"))
        });
    #[cfg(not(target_os = "linux"))]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);

    base.unwrap_or_else(|| PathBuf::from(".")).join("dbz-ssd-recompiled")
}

/// The normalised ROM stored by the game on first launch.
#[must_use]
pub fn cached_rom() -> PathBuf {
    data_dir().join("cache").join("rom").join("canonical.sfc")
}
