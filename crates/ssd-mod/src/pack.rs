//! A pack in memory: its manifest and the bytes of the files its `[[data]]`, `[[scene]]`, `[[messages]]`, `[[map]]`,
//! `[[triggers]]` and `[[face]]` entries name, read from a folder (development) or a `.ssdpack` zip (the same layout,
//! `pack.toml` at the root). The pictures that are only drawn (the tiles of the `[[map_art]]` entries and the pictures
//! of the pose variants) can be hundreds of megabytes: opening a pack leaves them where they are, and keeps only the
//! first [`PICTURE_HEAD`] bytes of each, which give a picture's size.

use crate::chapter::{self, Chapter};
use crate::door::{self, Door};
use crate::feature;
use crate::field_set::{self, FieldSet, FieldSetError};
use crate::gravity::{self, Capsule};
use crate::ladder::{self, Ladder};
use crate::manifest::{
    ChaptersEntry, FieldSetEntry, Manifest, MapArtEntry, MapEntry, MessagesEntry, SceneEntry,
    TablesEntry, TriggersEntry, Version,
};
use crate::map::{MapError, PackMap};
use crate::music::{self, Cues};
use crate::names::{safe_id, safe_relative};
use crate::pose;
use crate::scene::{Assembled, SceneError, assemble};
use crate::shop::{self, Shop};
use crate::tables;
use crate::text::{self, Compiled, MessageError};
use crate::trigger::{self, Trigger};
use crate::{PackError, applies, overlaps};
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::path::{Path, PathBuf};

/// The manifest's file name, at the root of a folder or a zip.
pub(crate) const MANIFEST: &str = "pack.toml";

/// The most bytes read of a zip's `pack.toml`.
const MAX_MANIFEST_BYTES: u64 = 4 << 20;

/// The bytes kept of a picture left in its folder or zip: its header, with the size (see
/// [`crate::derive::picture_size`]).
pub const PICTURE_HEAD: usize = 32;

/// The pictures of a pack that stay in its folder or zip until they are read.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeftArt {
    /// The folder or zip they are in; `None` when there are none.
    source: Option<PathBuf>,
    /// The first bytes of each picture the folder or zip holds, by the name the pack gives it.
    heads: BTreeMap<String, Vec<u8>>,
}

/// A pack: its manifest, and the bytes of each file its `[[data]]` and `[[scene]]` entries name (keyed by
/// the name the manifest gives). Only those files are kept; a file the manifest names but the pack does not
/// hold is absent here, and [`crate::check_set`] refuses it. The pictures that are only drawn are in `art`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pack {
    pub manifest: Manifest,
    pub files: BTreeMap<String, Vec<u8>>,
    pub art: LeftArt,
}

impl Pack {
    /// The pack in the folder `path` (with `pack.toml` in it). Its scene files are assembled to check them.
    ///
    /// # Errors
    ///
    /// [`PackError::Read`] if the folder or its manifest cannot be read, [`PackError::Manifest`] if the
    /// manifest is not valid, [`PackError::Scene`] if a scene file does not assemble.
    pub fn from_dir(path: &Path) -> Result<Self, PackError> {
        let shown = path.display().to_string();
        let text = std::fs::read_to_string(path.join(MANIFEST))
            .map_err(|e| PackError::Read { path: shown.clone(), message: e.to_string() })?;
        let manifest = parse_manifest(&shown, &text)?;
        let mut files = BTreeMap::new();
        for file in named_files(&manifest) {
            match std::fs::read(path.join(file)) {
                Ok(bytes) => {
                    files.insert(file.to_owned(), bytes);
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(PackError::Read {
                        path: path.join(file).display().to_string(),
                        message: e.to_string(),
                    });
                }
            }
        }
        let mut pack =
            Self { manifest, files, art: LeftArt::default() }.with_indirect_files(|name| {
                if !safe_relative(name) {
                    return Err(PackError::Read {
                        path: shown.clone(),
                        message: unsafe_name(name),
                    });
                }
                match std::fs::read(path.join(name)) {
                    Ok(bytes) => Ok(Some(bytes)),
                    Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
                    Err(e) => Err(PackError::Read {
                        path: path.join(name).display().to_string(),
                        message: e.to_string(),
                    }),
                }
            })?;
        for name in pack.left_names() {
            if !safe_relative(&name) {
                return Err(PackError::Read { path: shown, message: unsafe_name(&name) });
            }
            let mut head = Vec::new();
            let read = std::fs::File::open(path.join(&name))
                .and_then(|file| file.take(PICTURE_HEAD as u64).read_to_end(&mut head));
            match read {
                Ok(_) => pack.leave(path, name, head),
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => {
                    return Err(PackError::Read {
                        path: path.join(&name).display().to_string(),
                        message: e.to_string(),
                    });
                }
            }
        }
        pack.check_scenes()?;
        pack.check_messages()?;
        pack.check_field_sets()?;
        pack.check_maps()?;
        pack.check_triggers()?;
        pack.check_tables()?;
        pack.check_features()?;
        pack.check_pose_variants()?;
        pack.check_chapters()?;
        pack.check_cues()?;
        Ok(pack)
    }

    /// The pack in the `.ssdpack` zip `path`: `pack.toml` at the root, the data and scene files where the
    /// manifest names them. Its scene files are assembled to check them.
    ///
    /// # Errors
    ///
    /// [`PackError::Read`] if the zip or its manifest cannot be read, [`PackError::Manifest`] if the
    /// manifest is not valid, [`PackError::Scene`] if a scene file does not assemble.
    pub fn from_zip(path: &Path) -> Result<Self, PackError> {
        let shown = path.display().to_string();
        let read_error = |message: String| PackError::Read { path: shown.clone(), message };
        let file = std::fs::File::open(path).map_err(|e| read_error(e.to_string()))?;
        let mut archive = zip::ZipArchive::new(file).map_err(|e| read_error(e.to_string()))?;
        let mut text = String::new();
        archive
            .by_name(MANIFEST)
            .and_then(|entry| Ok(entry.take(MAX_MANIFEST_BYTES).read_to_string(&mut text)?))
            .map_err(|e| read_error(format!("{MANIFEST}: {e}")))?;
        let manifest = parse_manifest(&shown, &text)?;
        let mut files = BTreeMap::new();
        let mut held = 0_u64;
        let mut entry_of = |name: &str| -> Result<Option<Vec<u8>>, PackError> {
            let read = archive.by_name(name).and_then(|file| {
                Ok(read_capped(file, MAX_ENTRY_BYTES.min(MAX_PACK_MEMORY - held))?)
            });
            match read {
                Ok(bytes) => {
                    held += bytes.len() as u64;
                    Ok(Some(bytes))
                }
                Err(zip::result::ZipError::FileNotFound) => Ok(None),
                Err(e) => Err(read_error(format!("{name}: {e}"))),
            }
        };
        for name in named_files(&manifest) {
            if let Some(bytes) = entry_of(name)? {
                files.insert(name.to_owned(), bytes);
            }
        }
        let mut pack =
            Self { manifest, files, art: LeftArt::default() }.with_indirect_files(|name| {
                if safe_relative(name) {
                    entry_of(name)
                } else {
                    Err(read_error(unsafe_name(name)))
                }
            })?;
        for name in pack.left_names() {
            if !safe_relative(&name) {
                return Err(read_error(unsafe_name(&name)));
            }
            let read = archive.by_name(&name).and_then(|file| {
                let mut head = Vec::new();
                file.take(PICTURE_HEAD as u64).read_to_end(&mut head)?;
                Ok(head)
            });
            match read {
                Ok(head) => pack.leave(path, name, head),
                Err(zip::result::ZipError::FileNotFound) => {}
                Err(e) => return Err(read_error(format!("{name}: {e}"))),
            }
        }
        pack.check_scenes()?;
        pack.check_messages()?;
        pack.check_field_sets()?;
        pack.check_maps()?;
        pack.check_triggers()?;
        pack.check_tables()?;
        pack.check_features()?;
        pack.check_pose_variants()?;
        pack.check_chapters()?;
        pack.check_cues()?;
        Ok(pack)
    }

    /// The manifest alone of the pack at `path`, a folder or a zip: enough to know which pack it is, without reading
    /// its files.
    ///
    /// # Errors
    ///
    /// [`PackError::Read`] or [`PackError::Manifest`], as [`Pack::open`].
    pub fn read_manifest(path: &Path) -> Result<Manifest, PackError> {
        let shown = path.display().to_string();
        let read_error = |message: String| PackError::Read { path: shown.clone(), message };
        let mut text = String::new();
        if path.is_dir() {
            text = std::fs::read_to_string(path.join(MANIFEST))
                .map_err(|e| read_error(e.to_string()))?;
        } else {
            let file = std::fs::File::open(path).map_err(|e| read_error(e.to_string()))?;
            zip::ZipArchive::new(file)
                .map_err(|e| read_error(e.to_string()))?
                .by_name(MANIFEST)
                .and_then(|entry| Ok(entry.take(MAX_MANIFEST_BYTES).read_to_string(&mut text)?))
                .map_err(|e| read_error(format!("{MANIFEST}: {e}")))?;
        }
        parse_manifest(&shown, &text)
    }

    /// The pack at `path`: a folder with `pack.toml`, or a `.ssdpack` zip.
    ///
    /// # Errors
    ///
    /// As [`Pack::from_dir`] or [`Pack::from_zip`].
    pub fn open(path: &Path) -> Result<Self, PackError> {
        if path.is_dir() { Self::from_dir(path) } else { Self::from_zip(path) }
    }

    /// Whether the pack holds the file `name`, read or left where it is.
    #[must_use]
    pub fn holds(&self, name: &str) -> bool {
        self.files.contains_key(name) || self.art.heads.contains_key(name)
    }

    /// The first bytes of the picture `name`, which give its size: of a file in memory, or kept of one left where it
    /// is. `None` when the pack does not hold it.
    #[must_use]
    pub fn picture_head(&self, name: &str) -> Option<&[u8]> {
        match self.files.get(name) {
            Some(bytes) => Some(&bytes[..bytes.len().min(PICTURE_HEAD)]),
            None => self.art.heads.get(name).map(Vec::as_slice),
        }
    }

    /// Reads the pictures left in the folder or zip, one at a time in the order of their names, and gives each to
    /// `with`.
    ///
    /// # Errors
    ///
    /// [`PackError::Read`] if the folder or zip, or one of the pictures, cannot be read.
    pub fn for_each_left_art(&self, mut with: impl FnMut(&str, &[u8])) -> Result<(), PackError> {
        self.try_each_left_art(|name, bytes| {
            with(name, bytes);
            Ok(())
        })
    }

    fn try_each_left_art(
        &self,
        mut with: impl FnMut(&str, &[u8]) -> Result<(), String>,
    ) -> Result<(), PackError> {
        let Some(source) = &self.art.source else { return Ok(()) };
        let failed =
            |message: String| PackError::Read { path: source.display().to_string(), message };
        let mut archive = if source.is_dir() {
            None
        } else {
            let file = std::fs::File::open(source).map_err(|e| failed(e.to_string()))?;
            Some(zip::ZipArchive::new(file).map_err(|e| failed(e.to_string()))?)
        };
        for name in self.art.heads.keys() {
            let read = match &mut archive {
                Some(archive) => archive
                    .by_name(name)
                    .and_then(|file| Ok(read_capped(file, MAX_ENTRY_BYTES)?))
                    .map_err(|e| e.to_string()),
                None => std::fs::read(source.join(name)).map_err(|e| e.to_string()),
            };
            let bytes = read.map_err(|e| failed(format!("{name}: {e}")))?;
            with(name, &bytes).map_err(failed)?;
        }
        Ok(())
    }

    /// The names of the pictures that opening the pack leaves where they are: those of the `[[map_art]]` tiles and the
    /// pose variants that no other entry names.
    fn left_names(&self) -> Vec<String> {
        let tiles =
            self.manifest.map_art.iter().filter_map(|entry| self.map_art_tiles(entry)).flatten();
        let hd = self
            .manifest
            .field_set
            .iter()
            .filter_map(|entry| self.files.get(&entry.file))
            .filter_map(|bytes| std::str::from_utf8(bytes).ok())
            .flat_map(field_set::hd_files);
        let poses = self.manifest.pose_variant.iter().map(|entry| entry.file.clone());
        let props = self.manifest.map_prop.iter().map(|entry| entry.file.clone());
        let stills = self.manifest.still.iter().map(|entry| entry.file.clone());
        let battles = self.manifest.battle_background.iter().filter_map(|entry| entry.file.clone());
        let tracks = self.manifest.track.iter().map(|entry| entry.file.clone());
        tiles
            .chain(hd)
            .chain(poses)
            .chain(props)
            .chain(stills)
            .chain(battles)
            .chain(tracks)
            .filter(|name| !self.files.contains_key(name))
            .collect()
    }

    /// Keeps `head` of the picture `name`, left in the folder or zip `source`.
    fn leave(&mut self, source: &Path, name: String, head: Vec<u8>) {
        self.art.source = Some(source.to_path_buf());
        self.art.heads.insert(name, head);
    }

    /// Writes the pack as a zip at `path` (`pack.toml`, the files in memory and the pictures left in the pack's folder
    /// or zip, which `path` must not be), the `.ssdpack` form. A picture is compressed already: it is stored as it is.
    ///
    /// # Errors
    ///
    /// [`PackError::Read`] (naming the file) if the zip cannot be written.
    pub fn write_zip(&self, path: &Path) -> Result<(), PackError> {
        let shown = path.display().to_string();
        let write_error = |message: String| PackError::Read { path: shown.clone(), message };
        let manifest = toml::to_string(&self.manifest).map_err(|e| write_error(e.to_string()))?;
        let file = std::fs::File::create(path).map_err(|e| write_error(e.to_string()))?;
        let mut zip = zip::ZipWriter::new(file);
        let mut put = |name: &str, bytes: &[u8]| -> Result<(), String> {
            let picture = [".png", ".webp"].iter().any(|kind| name.ends_with(kind));
            let method = if picture {
                zip::CompressionMethod::Stored
            } else {
                zip::CompressionMethod::Deflated
            };
            let options = zip::write::SimpleFileOptions::default().compression_method(method);
            zip.start_file(name, options).map_err(|e| format!("{name}: {e}"))?;
            zip.write_all(bytes).map_err(|e| format!("{name}: {e}"))
        };
        put(MANIFEST, manifest.as_bytes()).map_err(write_error)?;
        for (name, bytes) in &self.files {
            put(name, bytes).map_err(write_error)?;
        }
        self.try_each_left_art(&mut put)?;
        zip.finish().map_err(|e| write_error(e.to_string()))?;
        Ok(())
    }

    /// The scene script of `entry`, assembled (see [`crate::scene::assemble`]); `None` when the pack does not
    /// hold its file (the checks of [`crate::check_set`] refuse that).
    ///
    /// # Errors
    ///
    /// [`PackError::Scene`], naming the pack and the file and the line and column of the error, when the file is
    /// not UTF-8 text or does not assemble.
    pub fn scene(&self, entry: &SceneEntry) -> Result<Option<Assembled>, PackError> {
        let Some(bytes) = self.files.get(&entry.file) else { return Ok(None) };
        let refused = |error: SceneError| PackError::Scene {
            pack: self.manifest.pack.id.clone(),
            file: entry.file.clone(),
            error,
        };
        let text = std::str::from_utf8(bytes)
            .map_err(|_| refused(SceneError::whole("the file is not UTF-8 text")))?;
        assemble(text).map(Some).map_err(refused)
    }

    /// The messages of `entry`, compiled (see [`crate::text`]); `None` when the pack does not hold its file (the
    /// checks of [`crate::check_set`] refuse that).
    ///
    /// # Errors
    ///
    /// [`PackError::Message`], naming the pack and the file and the message, page and line of the error.
    pub fn messages(&self, entry: &MessagesEntry) -> Result<Option<Vec<Compiled>>, PackError> {
        let Some(bytes) = self.files.get(&entry.file) else { return Ok(None) };
        let refused = |error: MessageError| PackError::Message {
            pack: self.manifest.pack.id.clone(),
            file: entry.file.clone(),
            error,
        };
        let text = std::str::from_utf8(bytes)
            .map_err(|_| refused(MessageError::File("the file is not UTF-8 text".into())))?;
        text::compile(text).map(Some).map_err(refused)
    }

    /// The messages of the pack in the session of `chapter` (see [`applies`]), in the order its `[[messages]]` files and
    /// their messages give them.
    ///
    /// # Errors
    ///
    /// As [`Pack::messages`].
    pub(crate) fn compiled_messages(
        &self,
        chapter: Option<&str>,
    ) -> Result<Vec<Compiled>, PackError> {
        let mut all = Vec::new();
        let entries = self.manifest.messages.iter();
        for entry in entries.filter(|entry| applies(&entry.chapters, chapter)) {
            all.extend(self.messages(entry)?.unwrap_or_default());
        }
        Ok(all)
    }

    /// Compiles every messages file of the pack, so that a file that is refused is refused at load.
    fn check_messages(&self) -> Result<(), PackError> {
        for entry in &self.manifest.messages {
            self.messages(entry)?;
        }
        Ok(())
    }

    /// The pack map of `entry`, read from its Tiled file and checked (see [`crate::tiled`] and [`crate::map`]); `None` when the
    /// pack does not hold its file (the checks of [`crate::check_set`] refuse that).
    ///
    /// # Errors
    ///
    /// [`PackError::Map`], naming the pack, the file and the part of the map that is refused.
    pub fn map(&self, entry: &MapEntry) -> Result<Option<PackMap>, PackError> {
        let Some(bytes) = self.files.get(&entry.file) else { return Ok(None) };
        let refused = |error: MapError| PackError::Map {
            pack: self.manifest.pack.id.clone(),
            file: entry.file.clone(),
            error,
        };
        let text = std::str::from_utf8(bytes)
            .map_err(|_| refused(MapError::Tiled("the file is not UTF-8 text".into())))?;
        // A field set is read when the map first names a stamp of it: a pack has many sets and a map names one or two,
        // and reading every set for every map was most of the time a large pack took to open.
        let sets: Vec<std::cell::OnceCell<Result<FieldSet, FieldSetError>>> =
            self.manifest.field_set.iter().map(|_| std::cell::OnceCell::new()).collect();
        let stamps = |set: &str, stamp: &str, cell: u16| {
            // (the last entry of a name, as a table of them by name would give)
            let at = self.manifest.field_set.iter().rposition(|entry| entry.id == set);
            let Some(at) = at else {
                return Err(FieldSetError::Invalid(format!(
                    "the map names the field set `{set}`, which the pack does not have"
                )));
            };
            match sets[at].get_or_init(|| self.field_set(&self.manifest.field_set[at])) {
                Err(error) => Err(error.clone()),
                Ok(found) => found.number(stamp, cell),
            }
        };
        crate::tiled::parse_with(text, entry.id, &stamps).map(Some).map_err(refused)
    }

    /// The field set of `entry`, read with its palette and pictures (see [`crate::field_set`]).
    ///
    /// # Errors
    ///
    /// The [`FieldSetError`] naming the set, the stamp and the value that is refused.
    pub fn field_set(&self, entry: &FieldSetEntry) -> Result<FieldSet, FieldSetError> {
        let bytes = self.files.get(&entry.file).ok_or_else(|| {
            FieldSetError::File(format!(
                "field set `{}`: the file `{}` is not in the pack",
                entry.id, entry.file
            ))
        })?;
        let text = std::str::from_utf8(bytes).map_err(|_| {
            FieldSetError::Invalid(format!("field set `{}`: the file is not UTF-8 text", entry.id))
        })?;
        FieldSet::parse(&entry.id, text, &|name| self.files.get(name).cloned())
    }

    /// The field sets of the pack, each read.
    ///
    /// # Errors
    ///
    /// [`PackError::FieldSet`], naming the pack, the set's file and what is refused.
    pub fn field_sets(&self) -> Result<Vec<FieldSet>, PackError> {
        self.manifest
            .field_set
            .iter()
            .map(|entry| {
                self.field_set(entry).map_err(|error| PackError::FieldSet {
                    pack: self.manifest.pack.id.clone(),
                    file: entry.file.clone(),
                    error,
                })
            })
            .collect()
    }

    /// Reads every field set, so that a set that is refused is refused at load.
    fn check_field_sets(&self) -> Result<(), PackError> {
        self.field_sets().map(|_| ())
    }

    /// Reads every map of the pack, so that a map that is refused is refused at load.
    fn check_maps(&self) -> Result<(), PackError> {
        for entry in &self.manifest.map {
            self.map(entry)?;
        }
        Ok(())
    }

    /// The triggers of `entry`, read and checked (see [`crate::trigger`]); `None` when the pack does not hold its file (the
    /// checks of [`crate::check_set`] refuse that).
    ///
    /// # Errors
    ///
    /// [`PackError::Trigger`], naming the pack, the file and the trigger that is refused.
    pub fn triggers(&self, entry: &TriggersEntry) -> Result<Option<Vec<Trigger>>, PackError> {
        let Some(bytes) = self.files.get(&entry.file) else { return Ok(None) };
        let refused = |error: trigger::TriggerError| PackError::Trigger {
            pack: self.manifest.pack.id.clone(),
            file: entry.file.clone(),
            error,
        };
        let text = std::str::from_utf8(bytes).map_err(|_| {
            refused(trigger::TriggerError::File("the file is not UTF-8 text".into()))
        })?;
        trigger::parse(text).map(Some).map_err(refused)
    }

    /// The `[[triggers]]` entries of the pack in the session of `chapter` (see [`applies`]).
    pub fn session_triggers<'a>(
        &'a self,
        chapter: Option<&'a str>,
    ) -> impl Iterator<Item = &'a TriggersEntry> + 'a {
        self.manifest.triggers.iter().filter(move |entry| applies(&entry.chapters, chapter))
    }

    /// The `[[map]]` entry of the pack map `id` in the session of `chapter` (see [`applies`]): the checks let a session
    /// have one at most.
    #[must_use]
    pub fn session_map(&self, id: u8, chapter: Option<&str>) -> Option<&MapEntry> {
        self.manifest.map.iter().find(|map| map.id == id && applies(&map.chapters, chapter))
    }

    /// The `[[map]]` entry of the pack map `id` that an entry limited to `scope` names: the first of that id whose scope
    /// has a session in common with it (the checks refuse an entry that two of them would fit).
    #[must_use]
    pub fn scoped_map(&self, id: u8, scope: &[String]) -> Option<&MapEntry> {
        self.manifest.map.iter().find(|map| map.id == id && overlaps(&map.chapters, scope))
    }

    /// The triggers of the `[[triggers]]` files of the pack in the session of `chapter` (see [`applies`]), in the order its
    /// manifest gives them.
    ///
    /// # Errors
    ///
    /// As [`Pack::triggers`].
    pub(crate) fn compiled_triggers(
        &self,
        chapter: Option<&str>,
    ) -> Result<Vec<Trigger>, PackError> {
        let mut all = Vec::new();
        for entry in self.session_triggers(chapter) {
            all.extend(self.triggers(entry)?.unwrap_or_default());
        }
        Ok(all)
    }

    /// The doors of the `[[door]]` tables of the triggers file `entry`, read and checked (see [`crate::door`]); `None` when
    /// the pack does not hold its file.
    ///
    /// # Errors
    ///
    /// [`PackError::Door`], naming the pack, the file and the door that is refused.
    pub fn doors(&self, entry: &TriggersEntry) -> Result<Option<Vec<Door>>, PackError> {
        let Some(bytes) = self.files.get(&entry.file) else { return Ok(None) };
        let refused = |error: door::DoorError| PackError::Door {
            pack: self.manifest.pack.id.clone(),
            file: entry.file.clone(),
            error,
        };
        let text = std::str::from_utf8(bytes)
            .map_err(|_| refused(door::DoorError::File("the file is not UTF-8 text".into())))?;
        door::parse(text).map(Some).map_err(refused)
    }

    /// The doors of the `[[triggers]]` files of the pack in the session of `chapter`, in the order its manifest gives them.
    ///
    /// # Errors
    ///
    /// As [`Pack::doors`].
    pub(crate) fn compiled_doors(&self, chapter: Option<&str>) -> Result<Vec<Door>, PackError> {
        let mut all = Vec::new();
        for entry in self.session_triggers(chapter) {
            all.extend(self.doors(entry)?.unwrap_or_default());
        }
        Ok(all)
    }

    /// The shops of the `[[shop]]` tables of the triggers file `entry`, read and checked (see [`crate::shop`]); `None` when
    /// the pack does not hold its file.
    ///
    /// # Errors
    ///
    /// [`PackError::Shop`], naming the pack, the file and the shop that is refused.
    pub fn shops(&self, entry: &TriggersEntry) -> Result<Option<Vec<Shop>>, PackError> {
        let Some(bytes) = self.files.get(&entry.file) else { return Ok(None) };
        let refused = |error: shop::ShopError| PackError::Shop {
            pack: self.manifest.pack.id.clone(),
            file: entry.file.clone(),
            error,
        };
        let text = std::str::from_utf8(bytes)
            .map_err(|_| refused(shop::ShopError::File("the file is not UTF-8 text".into())))?;
        shop::parse(text).map(Some).map_err(refused)
    }

    /// The shops of the `[[triggers]]` files of the pack in the session of `chapter`, in the order its manifest gives them.
    ///
    /// # Errors
    ///
    /// As [`Pack::shops`].
    pub(crate) fn compiled_shops(&self, chapter: Option<&str>) -> Result<Vec<Shop>, PackError> {
        let mut all = Vec::new();
        for entry in self.session_triggers(chapter) {
            all.extend(self.shops(entry)?.unwrap_or_default());
        }
        Ok(all)
    }

    /// The capsule (the `[[machine]]` and `[[gravity]]` tables) of the triggers file `entry`, read and checked (see
    /// [`crate::gravity`]); `None` when the pack does not hold its file.
    ///
    /// # Errors
    ///
    /// [`PackError::Gravity`], naming the pack, the file and the table that is refused.
    pub fn capsule(&self, entry: &TriggersEntry) -> Result<Option<Capsule>, PackError> {
        let Some(bytes) = self.files.get(&entry.file) else { return Ok(None) };
        let refused = |error: gravity::GravityError| PackError::Gravity {
            pack: self.manifest.pack.id.clone(),
            file: entry.file.clone(),
            error,
        };
        let text = std::str::from_utf8(bytes).map_err(|_| {
            refused(gravity::GravityError::File("the file is not UTF-8 text".into()))
        })?;
        gravity::parse(text).map(Some).map_err(refused)
    }

    /// The machines and gravities of the `[[triggers]]` files of the pack in the session of `chapter`, in the order its
    /// manifest gives them.
    ///
    /// # Errors
    ///
    /// As [`Pack::capsule`].
    pub(crate) fn compiled_capsule(&self, chapter: Option<&str>) -> Result<Capsule, PackError> {
        let mut all = Capsule::default();
        for entry in self.session_triggers(chapter) {
            if let Some(capsule) = self.capsule(entry)? {
                all.machines.extend(capsule.machines);
                all.gravities.extend(capsule.gravities);
            }
        }
        Ok(all)
    }

    /// The ladders of the triggers file `entry`, read and checked (see [`crate::ladder`]); none when the pack does not hold
    /// its file.
    ///
    /// # Errors
    ///
    /// [`PackError::Ladder`], naming the pack, the file and the ladder that is refused.
    pub(crate) fn ladders(&self, entry: &TriggersEntry) -> Result<Vec<Ladder>, PackError> {
        let Some(bytes) = self.files.get(&entry.file) else { return Ok(Vec::new()) };
        let refused = |error: ladder::LadderError| PackError::Ladder {
            pack: self.manifest.pack.id.clone(),
            file: entry.file.clone(),
            error,
        };
        let text = std::str::from_utf8(bytes)
            .map_err(|_| refused(ladder::LadderError::File("the file is not UTF-8 text".into())))?;
        ladder::parse(text).map_err(refused)
    }

    /// The ladders (the `[[ladder]]` tables, [`crate::ladder`]) of the `[[triggers]]` files of the pack in the session of
    /// `chapter`, each with the file that holds it.
    ///
    /// # Errors
    ///
    /// [`PackError::Ladder`], naming the pack, the file and the ladder that is refused.
    pub(crate) fn compiled_ladders(
        &self,
        chapter: Option<&str>,
    ) -> Result<Vec<(String, Ladder)>, PackError> {
        let mut all = Vec::new();
        for entry in self.session_triggers(chapter) {
            let ladders = self.ladders(entry)?;
            all.extend(ladders.into_iter().map(|ladder| (entry.file.clone(), ladder)));
        }
        Ok(all)
    }

    /// The music cues of the `[[themes]]` files of the pack in the session of `chapter` (see [`crate::music`] and
    /// [`applies`]); a file the pack does not hold is refused by [`crate::check_set`].
    ///
    /// # Errors
    ///
    /// [`PackError::Themes`], naming the pack, the file and what is wrong with it: two files of the session that give a
    /// map, a scene, a group or a fallback differently are refused.
    pub fn compiled_cues(&self, chapter: Option<&str>) -> Result<Cues, PackError> {
        let mut all = Cues::default();
        for entry in self.manifest.themes.iter().filter(|entry| applies(&entry.chapters, chapter)) {
            let Some(bytes) = self.files.get(&entry.file) else { continue };
            let refused = |detail: String| PackError::Themes {
                pack: self.manifest.pack.id.clone(),
                file: entry.file.clone(),
                detail,
            };
            let text = std::str::from_utf8(bytes)
                .map_err(|_| refused("the file is not UTF-8 text".into()))?;
            let cues = music::parse(text).map_err(refused)?;
            all.merge(&cues).map_err(refused)?;
            all.stand_ins().map_err(refused)?;
        }
        Ok(all)
    }

    /// Compiles the cues of every session the `[[themes]]` files tell apart (the main story, and each chapter one of them
    /// names), so that a file that is refused, or two of one session that disagree, are refused at load.
    pub(crate) fn check_cues(&self) -> Result<(), PackError> {
        self.compiled_cues(None)?;
        for entry in &self.manifest.themes {
            for chapter in &entry.chapters {
                self.compiled_cues(Some(chapter))?;
            }
        }
        Ok(())
    }

    /// Reads every triggers file of the pack, so that a file that is refused is refused at load.
    fn check_triggers(&self) -> Result<(), PackError> {
        for entry in &self.manifest.triggers {
            self.triggers(entry)?;
            self.doors(entry)?;
            self.shops(entry)?;
            self.capsule(entry)?;
        }
        Ok(())
    }

    /// The slots of the tables file `entry` (see [`crate::tables`]), compiled and checked; `None` when the pack does not hold
    /// its file (the checks of [`crate::check_set`] refuse that).
    ///
    /// # Errors
    ///
    /// [`PackError::Tables`], naming the pack, the file and the table row that is refused.
    pub fn tables(&self, entry: &TablesEntry) -> Result<Option<Vec<tables::Compiled>>, PackError> {
        let Some(bytes) = self.files.get(&entry.file) else { return Ok(None) };
        let refused = |error: tables::TablesError| PackError::Tables {
            pack: self.manifest.pack.id.clone(),
            file: entry.file.clone(),
            error,
        };
        let text = std::str::from_utf8(bytes).map_err(|_| {
            refused(tables::TablesError::Parse("the file is not UTF-8 text".into()))
        })?;
        tables::compile(text).map(Some).map_err(refused)
    }

    /// Compiles every tables file of the pack, so that a file that is refused is refused at load.
    fn check_tables(&self) -> Result<(), PackError> {
        for entry in &self.manifest.tables {
            self.tables(entry)?;
        }
        Ok(())
    }

    /// The feature slots of the pack in the session of `chapter` (see [`crate::feature`] and [`applies`]), checked: one per
    /// `[[feature]]` entry of the session, its bytes its parameters.
    ///
    /// # Errors
    ///
    /// [`PackError::Feature`], naming the pack and the feature that is refused.
    pub fn features(&self, chapter: Option<&str>) -> Result<Vec<tables::Compiled>, PackError> {
        let entries: Vec<_> = self
            .manifest
            .feature
            .iter()
            .filter(|entry| applies(&entry.chapters, chapter))
            .cloned()
            .collect();
        feature::compile(&entries)
            .map_err(|error| PackError::Feature { pack: self.manifest.pack.id.clone(), error })
    }

    /// The slots of [`Pack::features`] whose entry `keep` takes (it is given the feature's slot id and the entry).
    pub(crate) fn features_where(
        &self,
        chapter: Option<&str>,
        keep: impl Fn(u16, &crate::FeatureEntry) -> bool,
    ) -> Result<Vec<tables::Compiled>, PackError> {
        let mut slots = self.features(chapter)?;
        slots.retain(|slot| {
            self.manifest.feature.iter().filter(|entry| applies(&entry.chapters, chapter)).any(
                |entry| {
                    let own = feature::compile(std::slice::from_ref(entry)).unwrap_or_default();
                    own.iter().any(|one| one.id == slot.id) && keep(slot.id, entry)
                },
            )
        });
        Ok(slots)
    }

    /// Checks the features of the pack in every session a scope names, so that a feature that is refused is refused at
    /// load: a feature is given once per session.
    pub(crate) fn check_features(&self) -> Result<(), PackError> {
        let scoped = self.manifest.feature.iter().flat_map(|entry| &entry.chapters);
        for chapter in std::iter::once(None).chain(scoped.map(|id| Some(id.as_str()))) {
            self.features(chapter)?;
        }
        Ok(())
    }

    /// Checks the pose variants of the pack, so that one that is refused is refused at load (see [`crate::pose`]): each
    /// names a condition the game has and a margin of whole game pixels, and an object's variant for a condition is given once
    /// per session (an object may have one `always` variant and one for each specific condition; see [`applies`]).
    fn check_pose_variants(&self) -> Result<(), PackError> {
        let refused = |file: &str, detail: String| PackError::Art {
            pack: self.manifest.pack.id.clone(),
            file: file.to_owned(),
            detail,
        };
        for (at, entry) in self.manifest.pose_variant.iter().enumerate() {
            if let Some(detail) = pose::refusal(entry) {
                return Err(refused(&entry.file, detail));
            }
            let given = self.manifest.pose_variant[..at].iter().any(|earlier| {
                (&earlier.art, &earlier.when) == (&entry.art, &entry.when)
                    && overlaps(&earlier.chapters, &entry.chapters)
            });
            if given {
                let detail = format!(
                    "the object `{}` has a variant for `{}` already",
                    entry.art, entry.when
                );
                return Err(refused(&entry.file, detail));
            }
        }
        for (at, entry) in self.manifest.pose_stand_in.iter().enumerate() {
            if pose::stand_in_keys(entry).is_none() {
                let detail = "a [[pose_stand_in]] key is 16 hexadecimal digits".to_owned();
                return Err(refused(&entry.key, detail));
            }
            if entry.when.as_deref().is_some_and(|when| pose::Condition::from_name(when).is_none())
            {
                return Err(refused(
                    &entry.key,
                    "a [[pose_stand_in]] names no condition".to_owned(),
                ));
            }
            let given = self.manifest.pose_stand_in[..at].iter().any(|earlier| {
                (&earlier.key, &earlier.when) == (&entry.key, &entry.when)
                    && overlaps(&earlier.chapters, &entry.chapters)
            });
            if given {
                return Err(refused(&entry.key, "the pose has a stand-in already".to_owned()));
            }
        }
        Ok(())
    }

    /// The chapters of `entry`, read and checked (see [`crate::chapter`]); `None` when the pack does not hold its file (the
    /// checks of [`crate::check_set`] refuse that).
    ///
    /// # Errors
    ///
    /// [`PackError::Chapter`], naming the pack, the file and the chapter that is refused.
    pub fn chapters(&self, entry: &ChaptersEntry) -> Result<Option<Vec<Chapter>>, PackError> {
        let Some(bytes) = self.files.get(&entry.file) else { return Ok(None) };
        let refused = |error: chapter::ChapterError| PackError::Chapter {
            pack: self.manifest.pack.id.clone(),
            file: entry.file.clone(),
            error,
        };
        let text = std::str::from_utf8(bytes).map_err(|_| {
            refused(chapter::ChapterError::File("the file is not UTF-8 text".into()))
        })?;
        chapter::parse(text).map(Some).map_err(refused)
    }

    /// Reads every chapters file of the pack, so that a file that is refused is refused at load.
    fn check_chapters(&self) -> Result<(), PackError> {
        for entry in &self.manifest.chapters {
            self.chapters(entry)?;
        }
        Ok(())
    }

    /// The tile files of the `[[map_art]]` entry `entry`: one per tile of its map, in rows, named by the tile's column and
    /// row. `None` when the pack has no `[[map]]` of that id or the map does not read (the checks refuse that).
    #[must_use]
    pub fn map_art_tiles(&self, entry: &MapArtEntry) -> Option<Vec<String>> {
        let map = self.scoped_map(entry.map, &entry.chapters)?;
        let Ok(Some(pack_map)) = self.map(map) else { return None };
        let (width, height) = (usize::from(pack_map.width), usize::from(pack_map.height));
        Some((0..height).flat_map(|y| (0..width).map(move |x| entry.tile_file(x, y))).collect())
    }

    /// Reads the files that other files of the pack name (see [`Pack::indirect_files`]) with `read` (`Ok(None)` for a file
    /// the pack does not hold), once the named files are read: the maps and the tables say which.
    fn with_indirect_files(
        mut self,
        mut read: impl FnMut(&str) -> Result<Option<Vec<u8>>, PackError>,
    ) -> Result<Self, PackError> {
        for name in self.indirect_files() {
            if let Some(bytes) = read(&name)? {
                self.files.insert(name, bytes);
            }
        }
        Ok(self)
    }

    /// The names of the files that other files of the pack name and that are read with it, in a manifest already read
    /// with its files: the pictures of the tables' objects.
    fn indirect_files(&self) -> Vec<String> {
        let pictures = self
            .manifest
            .tables
            .iter()
            .filter_map(|entry| self.files.get(&entry.file))
            .filter_map(|bytes| std::str::from_utf8(bytes).ok())
            .filter_map(|text| tables::objects(text).ok())
            .flatten()
            .map(|object| object.portrait);
        let sets = self
            .manifest
            .field_set
            .iter()
            .filter_map(|entry| self.files.get(&entry.file))
            .filter_map(|bytes| std::str::from_utf8(bytes).ok())
            .filter_map(|text| field_set::named_files(text).ok())
            .flatten();
        pictures.chain(sets).collect()
    }

    /// Assembles every scene of the pack, so that a scene that does not assemble is refused at load.
    fn check_scenes(&self) -> Result<(), PackError> {
        for entry in &self.manifest.scene {
            self.scene(entry)?;
        }
        Ok(())
    }
}

/// The files the manifest names: the data files, the scene files, the messages files, the map files, the triggers files, the
/// tables files and the face pictures (the files that these name are read by [`Pack::with_indirect_files`]; the pose
/// variants' pictures are left where they are, see [`LeftArt`]).
fn named_files(manifest: &Manifest) -> impl Iterator<Item = &str> {
    manifest
        .data
        .iter()
        .map(|entry| entry.file.as_str())
        .chain(manifest.scene.iter().map(|entry| entry.file.as_str()))
        .chain(manifest.messages.iter().map(|entry| entry.file.as_str()))
        .chain(manifest.map.iter().map(|entry| entry.file.as_str()))
        .chain(manifest.triggers.iter().map(|entry| entry.file.as_str()))
        .chain(manifest.tables.iter().map(|entry| entry.file.as_str()))
        .chain(manifest.chapters.iter().map(|entry| entry.file.as_str()))
        .chain(manifest.field_set.iter().map(|entry| entry.file.as_str()))
        .chain(manifest.face.iter().map(|entry| entry.hd.as_str()))
        .chain(manifest.themes.iter().map(|entry| entry.file.as_str()))
}

fn parse_manifest(shown: &str, text: &str) -> Result<Manifest, PackError> {
    // Read before the rest: a pack for a later game may hold tables and keys this one does not know.
    let needed = toml::from_str::<toml::Table>(text)
        .ok()
        .and_then(|table| Version::parse(table.get("pack")?.get("needs_game")?.as_str()?));
    if let Some(version) = needed
        && game_version().is_some_and(|game| version > game)
    {
        return Err(PackError::NeedsGame { path: shown.to_owned(), version });
    }
    let manifest: Manifest = toml::from_str(text)
        .map_err(|e| PackError::Manifest { path: shown.to_owned(), message: e.to_string() })?;
    // The id and the version name files and folders of the player's disk: nothing uses them before this.
    let info = &manifest.pack;
    if !safe_id(&info.id) {
        return Err(PackError::BadId { pack: info.id.clone(), id: info.id.clone() });
    }
    if Version::parse(&info.version).is_none() {
        return Err(PackError::BadVersion { pack: info.id.clone(), text: info.version.clone() });
    }
    let art = manifest.map_art.iter().map(|entry| entry.tiles.as_str());
    let poses = manifest.pose_variant.iter().map(|entry| entry.file.as_str());
    let props = manifest.map_prop.iter().map(|entry| entry.file.as_str());
    let stills = manifest.still.iter().map(|entry| entry.file.as_str());
    let battles = manifest.battle_background.iter().filter_map(|entry| entry.file.as_deref());
    let tracks = manifest.track.iter().map(|entry| entry.file.as_str());
    let mut names = named_files(&manifest)
        .chain(art)
        .chain(poses)
        .chain(props)
        .chain(stills)
        .chain(battles)
        .chain(tracks);
    let outside = names.find(|name| !safe_relative(name)).map(str::to_owned);
    drop(names);
    if let Some(name) = outside {
        return Err(PackError::Manifest { path: shown.to_owned(), message: unsafe_name(&name) });
    }
    Ok(manifest)
}

fn unsafe_name(name: &str) -> String {
    format!("`{name}` is not a file inside the pack")
}

/// The version of the game this build is, the one of the Android package (it follows the releases).
fn game_version() -> Option<Version> {
    include_str!("../../../android/app/build.gradle")
        .lines()
        .find_map(|line| line.trim().strip_prefix("versionName "))
        .and_then(|name| Version::parse(name.trim_matches(['\'', '"'])))
}

/// The largest file of a pack read into memory, and the most all of them may hold together: a zip says little with few
/// bytes, and the game must refuse it before the memory is full.
const MAX_ENTRY_BYTES: u64 = 256 << 20;
const MAX_PACK_MEMORY: u64 = 1 << 30;

/// The whole of `reader`, up to `limit` bytes.
fn read_capped(reader: impl Read, limit: u64) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(std::io::Error::other(format!("larger than {} MB", limit >> 20)));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{messages_pack, pack, scene_pack, triggers_pack};
    use crate::text::MessageError;

    /// A scratch folder for one test, removed by the test itself.
    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("ssd-mod-{name}-{}", std::process::id()))
    }

    #[test]
    fn a_pose_variant_is_refused_at_load_when_its_condition_is_unknown_and_needs_no_file() {
        let dir = scratch("pose-variant");
        std::fs::create_dir_all(&dir).unwrap();
        let mut original = pack("example.room", "1.0.0", &[]);
        let entry = crate::PoseVariantEntry {
            art: "battle-goku-ssj-000".into(),
            when: "bloom".into(),
            file: "art/hd/variants/battle-goku-ssj-000.png".into(),
            margin: 24,
            chapters: Vec::new(),
        };
        original.manifest.pose_variant.push(entry.clone());
        let zip_path = dir.join("example.ssdpack");
        original.write_zip(&zip_path).unwrap();
        let refused = Pack::open(&zip_path).unwrap_err();
        assert!(
            matches!(&refused, PackError::Art { detail, .. } if detail.contains("bloom")),
            "{refused:?}"
        );
        // Known condition, no picture in the pack: the pack is read, the variant is not drawn
        original.manifest.pose_variant =
            vec![crate::PoseVariantEntry { when: "kaioken".into(), ..entry.clone() }];
        original.write_zip(&zip_path).unwrap();
        assert_eq!(Pack::open(&zip_path).unwrap(), original);
        // Two variants of one object for one condition
        original.manifest.pose_variant = vec![entry.clone(), entry.clone()];
        original.write_zip(&zip_path).unwrap();
        assert!(Pack::open(&zip_path).is_err(), "a second variant for the same condition");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_object_may_have_one_always_variant_and_one_kaioken_variant() {
        let dir = scratch("pose-variant-always");
        std::fs::create_dir_all(&dir).unwrap();
        let mut original = pack("example.room", "1.0.0", &[]);
        let variant = |when: &str, file: &str| crate::PoseVariantEntry {
            art: "battle-goku-ssj-000".into(),
            when: when.into(),
            file: file.into(),
            margin: 24,
            chapters: Vec::new(),
        };
        let always = variant("always", "art/hd/variants/always.png");
        let kaioken = variant("kaioken", "art/hd/variants/kaioken.png");
        original.manifest.pose_variant = vec![always.clone(), kaioken];
        let zip_path = dir.join("example.ssdpack");
        original.write_zip(&zip_path).unwrap();
        assert_eq!(Pack::open(&zip_path).unwrap(), original, "one for each condition");
        // A second `always` variant of the object, with another picture
        original.manifest.pose_variant.push(variant("always", "art/hd/variants/other.png"));
        original.write_zip(&zip_path).unwrap();
        let refused = Pack::open(&zip_path).unwrap_err();
        assert!(
            matches!(&refused, PackError::Art { detail, .. } if detail.contains("for `always` already")),
            "{refused:?}"
        );
        // Another object's `always` variant is its own
        original.manifest.pose_variant = vec![
            always,
            crate::PoseVariantEntry {
                art: "battle-goku-ssj-001".into(),
                ..variant("always", "b.png")
            },
        ];
        original.write_zip(&zip_path).unwrap();
        assert!(Pack::open(&zip_path).is_ok(), "two objects, one `always` each");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_zip_and_a_folder_hold_the_pictures_the_tables_objects_name() {
        let dir = scratch("object-picture");
        std::fs::create_dir_all(&dir).unwrap();
        let mut original = pack("example.room", "1.0.0", &[]);
        original
            .manifest
            .tables
            .push(crate::TablesEntry { file: "tables.toml".into(), chapters: Vec::new() });
        let text = "[[object]]\nid = 40\nname = \"A\"\nattributes = 192\nhelp = [\"a\"]\n\
                    portrait = \"art/a.png\"\neffect_like = 0\n";
        original.files.insert("tables.toml".into(), text.as_bytes().to_vec());
        original.files.insert("art/a.png".into(), vec![1, 2, 3]);
        let zip_path = dir.join("example.ssdpack");
        original.write_zip(&zip_path).unwrap();
        assert_eq!(Pack::open(&zip_path).unwrap(), original, "the zip");
        let folder = dir.join("folder");
        std::fs::create_dir_all(folder.join("art")).unwrap();
        std::fs::write(folder.join("pack.toml"), toml::to_string(&original.manifest).unwrap())
            .unwrap();
        for (name, bytes) in &original.files {
            std::fs::write(folder.join(name), bytes).unwrap();
        }
        assert_eq!(Pack::open(&folder).unwrap(), original, "the folder");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_zip_and_a_folder_read_back_the_pack_they_hold() {
        let dir = scratch("roundtrip");
        std::fs::create_dir_all(&dir).unwrap();
        let original =
            pack("example.room", "1.0.0", &[("script", 82, b"hello"), ("face", 3, &[7; 99])]);
        let zip_path = dir.join("example.ssdpack");
        original.write_zip(&zip_path).unwrap();
        assert_eq!(Pack::open(&zip_path).unwrap(), original, "the zip");
        let folder = dir.join("folder");
        std::fs::create_dir_all(folder.join("data")).unwrap();
        std::fs::write(folder.join("pack.toml"), toml::to_string(&original.manifest).unwrap())
            .unwrap();
        for (name, bytes) in &original.files {
            std::fs::write(folder.join(name), bytes).unwrap();
        }
        assert_eq!(Pack::open(&folder).unwrap(), original, "the folder");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_data_file_the_folder_lacks_is_left_out_for_the_check_to_name() {
        let dir = scratch("missing");
        std::fs::create_dir_all(&dir).unwrap();
        let original = pack("example.room", "1.0.0", &[("script", 82, b"hello")]);
        std::fs::write(dir.join("pack.toml"), toml::to_string(&original.manifest).unwrap())
            .unwrap();
        let read = Pack::from_dir(&dir).unwrap();
        assert_eq!(read.manifest, original.manifest);
        assert!(read.files.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn opening_a_pack_leaves_the_map_art_and_the_pose_pictures_where_they_are() {
        let dir = scratch("map-art");
        std::fs::create_dir_all(&dir).unwrap();
        let tiny = r#"{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 1, "tilewidth": 256, "tileheight": 256,
          "properties": [ { "name": "music_like", "type": "int", "value": 34 }, { "name": "palette_like", "type": "int", "value": 34 } ],
          "tilesets": [ { "firstgid": 1, "name": "blocks", "tilecount": 120 } ],
          "layers": [ { "type": "tilelayer", "name": "blocks", "width": 2, "height": 1, "data": [1, 1] },
            { "type": "objectgroup", "name": "objects", "objects": [] },
            { "type": "objectgroup", "name": "zones", "objects": [] },
            { "type": "objectgroup", "name": "start", "objects": [ { "name": "start", "x": 256, "y": 128 } ] } ] }"#;
        let mut original = crate::testing::map_pack("example.room", "1.0.0", 64, tiny);
        original.manifest.map_art.push(crate::MapArtEntry {
            map: 64,
            tiles: "art/hd/maps/64/t{x}_{y}.webp".into(),
            chapters: Vec::new(),
        });
        original.manifest.pose_variant.push(crate::PoseVariantEntry {
            art: "battle-goku-ssj-000".into(),
            when: "kaioken".into(),
            file: "art/pose.png".into(),
            margin: 24,
            chapters: Vec::new(),
        });
        let art = ["art/hd/maps/64/t0_0.webp", "art/hd/maps/64/t1_0.webp", "art/pose.png"];
        // A picture is longer than the start of it a pack keeps
        let picture: Vec<u8> = (0..4000_u32).map(|i| (i % 251) as u8).collect();
        for name in art {
            original.files.insert(name.into(), picture.clone());
        }
        let zip_path = dir.join("map-art.ssdpack");
        original.write_zip(&zip_path).unwrap();
        let folder = dir.join("folder");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(MANIFEST), toml::to_string(&original.manifest).unwrap())
            .unwrap();
        for (name, bytes) in &original.files {
            std::fs::create_dir_all(folder.join(name).parent().unwrap()).unwrap();
            std::fs::write(folder.join(name), bytes).unwrap();
        }
        for path in [&zip_path, &folder] {
            let read = Pack::open(path).unwrap();
            for name in art {
                assert!(!read.files.contains_key(name), "{name} is not read at the opening");
                assert!(read.holds(name), "{name} is in the pack");
                assert_eq!(read.picture_head(name), Some(&picture[..PICTURE_HEAD]));
            }
            assert!(!read.holds("art/hd/maps/64/t2_0.webp"));
            let mut seen = Vec::new();
            read.for_each_left_art(|name, bytes| {
                assert_eq!(bytes, picture, "{name}");
                seen.push(name.to_owned());
            })
            .unwrap();
            assert_eq!(seen, art);
            // Written again as a zip, the pack has its pictures
            let again = dir.join("again.ssdpack");
            read.write_zip(&again).unwrap();
            assert_eq!(Pack::open(&again).unwrap().picture_head(art[0]), Some(&picture[..32]));
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_scene_file_is_read_from_a_zip_and_assembled_at_load() {
        let dir = scratch("scene-zip");
        std::fs::create_dir_all(&dir).unwrap();
        let original = scene_pack("scene.pack", "1.0.0", &[(82, "scene s:\n    end\n")]);
        let zip_path = dir.join("scene.ssdpack");
        original.write_zip(&zip_path).unwrap();
        let read = Pack::open(&zip_path).unwrap();
        assert_eq!(read, original, "the scene file is in the zip");
        let entry = &read.manifest.scene[0];
        assert_eq!(read.scene(entry).unwrap().unwrap().bytes, [0x01]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_scene_that_does_not_assemble_is_refused_at_load_with_its_line() {
        let dir = scratch("scene-bad");
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        let bad = scene_pack("scene.pack", "1.0.0", &[(82, "scene s:\n    end\n    jmp 3\n")]);
        std::fs::write(dir.join("pack.toml"), toml::to_string(&bad.manifest).unwrap()).unwrap();
        std::fs::write(dir.join("scenes/82.scene"), &bad.files["scenes/82.scene"]).unwrap();
        match Pack::from_dir(&dir) {
            Err(PackError::Scene { pack, file, error }) => {
                assert_eq!(pack, "scene.pack");
                assert_eq!(file, "scenes/82.scene");
                assert_eq!((error.line, error.column), (3, 5), "{error}");
            }
            other => panic!("{other:?}"),
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_messages_file_is_read_from_a_zip_and_compiled() {
        let dir = scratch("messages-zip");
        std::fs::create_dir_all(&dir).unwrap();
        let text = "[[message]]\nid = 400\nwindow = \"dialogue\"\npages = [[\"ok.\"]]\n";
        let original = messages_pack("example.room", "1.0.0", text);
        let zip_path = dir.join("messages.ssdpack");
        original.write_zip(&zip_path).unwrap();
        let read = Pack::open(&zip_path).unwrap();
        assert_eq!(read, original, "the messages file is in the zip");
        let compiled = read.compiled_messages(None).unwrap();
        assert_eq!(compiled.len(), 1);
        assert_eq!(
            (compiled[0].id, compiled[0].string.as_slice()),
            (400, &[0x1B, 0x17, 0x7C, 0xFF, 0xFF][..])
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_chapters_file_that_is_refused_is_refused_at_load_with_its_chapter() {
        let dir = scratch("chapters-bad");
        std::fs::create_dir_all(&dir).unwrap();
        let text = "[[chapter]]\nid = \"Bad\"\nname = \"x\"\nmap = 0\nleader = [1, 1]\nfollower = [1, 1]\nparty = [{ character = 0, level = 1 }]\n";
        let mut bad = pack("example.room", "1.0.0", &[]);
        bad.manifest.chapters.push(crate::manifest::ChaptersEntry { file: "chapters.toml".into() });
        bad.files.insert("chapters.toml".into(), text.as_bytes().to_vec());
        std::fs::write(dir.join("pack.toml"), toml::to_string(&bad.manifest).unwrap()).unwrap();
        std::fs::write(dir.join("chapters.toml"), text).unwrap();
        match Pack::from_dir(&dir) {
            Err(PackError::Chapter { pack, file, error }) => {
                assert_eq!((pack.as_str(), file.as_str()), ("example.room", "chapters.toml"));
                assert!(error.to_string().starts_with("chapter 1: the id `Bad`"), "{error}");
            }
            other => panic!("{other:?}"),
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_triggers_file_that_is_refused_is_refused_at_load_with_its_trigger() {
        let dir = scratch("triggers-bad");
        std::fs::create_dir_all(&dir).unwrap();
        let text = "[[trigger]]\nmap = 64\nrect = [0, 0, 8, 8]\nscene = 1\n\
                    [[trigger]]\nmap = 64\nrect = [0, 0, 8, 8]\nwhen = [\"flag 128\"]\nscene = 1\n";
        let bad = triggers_pack("example.room", "1.0.0", text);
        std::fs::write(dir.join("pack.toml"), toml::to_string(&bad.manifest).unwrap()).unwrap();
        std::fs::write(dir.join("triggers.toml"), &bad.files["triggers.toml"]).unwrap();
        match Pack::from_dir(&dir) {
            Err(PackError::Trigger { pack, file, error }) => {
                assert_eq!((pack.as_str(), file.as_str()), ("example.room", "triggers.toml"));
                assert!(
                    error.to_string().starts_with("trigger 2: the condition \"flag 128\""),
                    "{error}"
                );
            }
            other => panic!("{other:?}"),
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_messages_file_that_does_not_compile_is_refused_at_load_with_its_line() {
        let dir = scratch("messages-bad");
        std::fs::create_dir_all(dir.join("text")).unwrap();
        let bad = messages_pack(
            "example.room",
            "1.0.0",
            "[[message]]\nid = 5\nwindow = \"narration\"\npages = [[\"ok\", \"a;b\"]]\n",
        );
        std::fs::write(dir.join("pack.toml"), toml::to_string(&bad.manifest).unwrap()).unwrap();
        std::fs::write(dir.join("text/messages.toml"), &bad.files["text/messages.toml"]).unwrap();
        match Pack::from_dir(&dir) {
            Err(PackError::Message { pack, file, error }) => {
                assert_eq!((pack.as_str(), file.as_str()), ("example.room", "text/messages.toml"));
                assert_eq!(
                    error,
                    MessageError::Character { id: 5, page: 1, line: 2, ch: ';', column: 2 }
                );
            }
            other => panic!("{other:?}"),
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
