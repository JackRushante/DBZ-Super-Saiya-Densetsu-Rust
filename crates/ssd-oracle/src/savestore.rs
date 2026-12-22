use bincode::{Decode, Encode};
use jgenesis_common::frontend::SaveWriter;
use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// Writes `bytes` as the file `path`, whole or not at all: beside it (`path` with `.tmp` added), to the disk
/// (`sync_all`), and renamed over it. A crash, a power cut or a full disk leaves the file that was there or the new one,
/// never a part of one; without the sync, a power cut after the rename could leave a file of the right length with
/// nothing in it. The folder is made when it is not there.
///
/// # Errors
///
/// The folder or the file cannot be written; the file that was there is still there.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_atomic_all(&[(path, bytes)])
}

/// [`write_atomic`] for files that belong together. All of them are on the disk beside their places before the first is
/// renamed, in the order given: a disk that is full, or a folder that cannot be written, leaves every old file.
///
/// # Errors
///
/// A folder or a file cannot be written. Only a rename that is refused can leave the files before it replaced.
pub fn write_atomic_all(files: &[(&Path, &[u8])]) -> std::io::Result<()> {
    let partials: Vec<PathBuf> = files
        .iter()
        .map(|(path, _)| {
            let mut partial = path.as_os_str().to_owned();
            partial.push(".tmp");
            PathBuf::from(partial)
        })
        .collect();
    let written = (|| {
        for ((path, bytes), partial) in files.iter().zip(&partials) {
            if let Some(folder) = folder_of(path) {
                std::fs::create_dir_all(folder)?;
            }
            let mut file = std::fs::File::create(partial)?;
            file.write_all(bytes)?;
            file.sync_all()?;
        }
        for ((path, _), partial) in files.iter().zip(&partials) {
            std::fs::rename(partial, path)?;
            sync_folder(path);
        }
        Ok(())
    })();
    if written.is_err() {
        for partial in &partials {
            let _ = std::fs::remove_file(partial);
        }
    }
    written
}

/// The folder `path` is in, when it names one.
fn folder_of(path: &Path) -> Option<&Path> {
    path.parent().filter(|folder| !folder.as_os_str().is_empty())
}

/// A rename is in the folder, which has its own sync where folders are files. A file system without one (the shared
/// storage of Android) refuses it, and the file is in its place all the same.
#[cfg(unix)]
fn sync_folder(path: &Path) {
    if let Some(folder) = folder_of(path) {
        let _ = std::fs::File::open(folder).and_then(|folder| folder.sync_all());
    }
}

#[cfg(not(unix))]
fn sync_folder(_: &Path) {}

/// Battery-backed SRAM and other per-game persistence requested by the core.
pub trait SaveStore: Send {
    /// Returns `Ok(None)` when there is no saved data for `ext`.
    ///
    /// # Errors
    ///
    /// Returns an error if saved data may exist but cannot be read. Callers must not treat that as
    /// "no save", or they would later overwrite the real data with blank data.
    fn load(&mut self, ext: &str) -> std::io::Result<Option<Vec<u8>>>;
    /// # Errors
    ///
    /// Returns an error if the bytes cannot be stored.
    fn persist(&mut self, ext: &str, bytes: &[u8]) -> std::io::Result<()>;
}

#[derive(Default)]
pub struct MemorySaveStore(pub HashMap<String, Vec<u8>>);

impl SaveStore for MemorySaveStore {
    fn load(&mut self, ext: &str) -> std::io::Result<Option<Vec<u8>>> {
        Ok(self.0.get(ext).cloned())
    }
    fn persist(&mut self, ext: &str, bytes: &[u8]) -> std::io::Result<()> {
        self.0.insert(ext.to_owned(), bytes.to_vec());
        Ok(())
    }
}

pub struct FsSaveStore {
    dir: PathBuf,
    stem: String,
}

impl FsSaveStore {
    /// # Errors
    ///
    /// Returns an error if the save directory cannot be created.
    pub fn new(dir: PathBuf, stem: impl Into<String>) -> std::io::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        Ok(Self { dir, stem: stem.into() })
    }
    fn path(&self, ext: &str) -> PathBuf {
        self.dir.join(format!("{}.{ext}", self.stem))
    }
}

impl SaveStore for FsSaveStore {
    fn load(&mut self, ext: &str) -> std::io::Result<Option<Vec<u8>>> {
        match std::fs::read(self.path(ext)) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }
    fn persist(&mut self, ext: &str, bytes: &[u8]) -> std::io::Result<()> {
        write_atomic(&self.path(ext), bytes)
    }
}

/// Adapts a `SaveStore` to jgenesis' `SaveWriter`.
pub(crate) struct SaveWriterAdapter<'a>(pub &'a mut dyn SaveStore);

impl SaveWriter for SaveWriterAdapter<'_> {
    type Err = std::io::Error;

    fn load_bytes(&mut self, extension: &str) -> Result<Vec<u8>, Self::Err> {
        self.0.load(extension)?.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::NotFound))
    }
    fn persist_bytes(&mut self, extension: &str, bytes: &[u8]) -> Result<(), Self::Err> {
        self.0.persist(extension, bytes)
    }
    fn load_serialized<D: Decode<()>>(&mut self, extension: &str) -> Result<D, Self::Err> {
        let bytes = self.load_bytes(extension)?;
        bincode::decode_from_slice(&bytes, bincode::config::standard())
            .map(|(v, _)| v)
            .map_err(std::io::Error::other)
    }
    fn persist_serialized<E: Encode>(&mut self, extension: &str, data: E) -> Result<(), Self::Err> {
        let bytes = bincode::encode_to_vec(data, bincode::config::standard())
            .map_err(std::io::Error::other)?;
        self.persist_bytes(extension, &bytes)
    }
}
