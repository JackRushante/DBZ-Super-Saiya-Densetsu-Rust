//! The data packs of a run (M10, batch 5b): the packs installed in the `mods` folder of the data folder, the set the run uses
//! (the `--mods` packs, else the set `mods/mods.toml` enables in a run that persists), the list the Data packs screen shows,
//! and what the screen's requests do. A change of the set, and a chapter's start, restart the game: the new run reads the
//! set it asks for, and its image is built at its start.

use crate::file_picker::{self, Choice};
use crate::{hd, loading, paths};
use ssd_menus::packs::{Catalog, ChapterInfo, LevelsFrom, PackInfo, Request};
use std::ffi::{CString, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError, mpsc};

/// The catalog of this run, the list of the Data packs screen (set by `main` in an Enhanced run), and its ROM, which the
/// checks of a set the screen applies read. Android runs the game more than once in a process: each run sets its own.
static RUN: Mutex<Option<(Catalog, Vec<u8>)>> = Mutex::new(None);

/// The new objects of the run's data packs, in its session: the HD menus show their names, texts and pictures. Set for
/// every run, as [`RUN`].
static OBJECTS: Mutex<Vec<ssd_mod::PackObject>> = Mutex::new(Vec::new());

/// Keeps the new objects of this run.
pub fn configure_objects(objects: Vec<ssd_mod::PackObject>) {
    *OBJECTS.lock().unwrap_or_else(PoisonError::into_inner) = objects;
}

/// The new objects of this run (none without packs).
#[must_use]
pub fn objects() -> Vec<ssd_mod::PackObject> {
    OBJECTS.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

/// Keeps the catalog of this run and its ROM.
pub fn configure(catalog: Catalog, rom: &[u8]) {
    *RUN.lock().unwrap_or_else(PoisonError::into_inner) = Some((catalog, rom.to_vec()));
}

/// The catalog of this run: the list the Data packs screen shows (empty without one).
#[must_use]
pub fn catalog() -> Catalog {
    let run = RUN.lock().unwrap_or_else(PoisonError::into_inner);
    run.as_ref().map(|(catalog, _)| catalog.clone()).unwrap_or_default()
}

/// The ROM of this run (empty without one).
fn rom() -> Vec<u8> {
    let run = RUN.lock().unwrap_or_else(PoisonError::into_inner);
    run.as_ref().map(|(_, rom)| rom.clone()).unwrap_or_default()
}

/// The folder of the installed packs, under the data folder.
#[must_use]
pub fn mods_dir() -> PathBuf {
    paths::data_dir().join(ssd_mod::set::FOLDER)
}

/// The folder, under the mods folder, where a pack being installed is checked before it takes its place.
const STAGING: &str = "staging";
/// The copy of a pack being installed, in the mods folder.
const COPY: &str = "install.tmp";
/// The largest file of a zipped pack that is unpacked, and the most one pack may unpack to.
const MAX_UNPACKED_FILE: u64 = 512 << 20;
const MAX_UNPACKED: u64 = 4 << 30;

/// Copies `entry` to `out`, up to `limit` bytes and to what is `left` of the pack's room.
fn copy_within(
    entry: impl std::io::Read,
    out: &mut impl std::io::Write,
    limit: u64,
    left: &mut u64,
) -> anyhow::Result<()> {
    let room = limit.min(*left);
    let copied = std::io::copy(&mut std::io::Read::take(entry, room + 1), out)?;
    anyhow::ensure!(copied <= room, "the pack unpacks to more than a data pack may hold");
    *left -= copied;
    Ok(())
}

/// The marker of an unpacked folder that is complete.
const UNPACKED: &str = ".unpacked";

/// The files of the zipped pack at `path` unpacked into a folder of the cache, once per pack version and zip size, for the
/// HD art its entries name (the Enhanced picture reads pictures from a folder). The files are written to a `.part` folder
/// beside it, which gets its name only once they are all there and marked complete: a run cut short leaves nothing a later
/// run would trust, and a folder without the marker is unpacked again.
///
/// # Errors
///
/// The zip cannot be read or the folder written.
pub fn unpacked(path: &Path, pack: &ssd_mod::Pack) -> anyhow::Result<PathBuf> {
    let info = &pack.manifest.pack;
    let size = std::fs::metadata(path)?.len();
    let cache = installed_cache();
    let name = installed_name(info, size);
    let dir = cache.join(&name);
    if dir.join(UNPACKED).is_file() {
        return Ok(dir);
    }
    let part = cache.join(format!("{name}.part"));
    for stale in [&part, &dir] {
        if stale.exists() {
            std::fs::remove_dir_all(stale)?;
        }
    }
    let unpack = || -> anyhow::Result<()> {
        std::fs::create_dir_all(&part)?;
        let mut archive = zip::ZipArchive::new(std::fs::File::open(path)?)?;
        let files = archive.len();
        let step = format!("Unpacking {} (first time only)...", info.name);
        let mut left = MAX_UNPACKED;
        for index in 0..files {
            loading::step(&step, u8::try_from(index * 100 / files).ok());
            let mut entry = archive.by_index(index)?;
            let Some(name) = entry.enclosed_name() else { continue };
            let out = part.join(name);
            if entry.is_dir() {
                std::fs::create_dir_all(&out)?;
                continue;
            }
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let mut file = std::fs::File::create(&out)?;
            copy_within(&mut entry, &mut file, MAX_UNPACKED_FILE, &mut left)?;
        }
        std::fs::write(part.join(UNPACKED), b"")?;
        std::fs::rename(&part, &dir)?;
        Ok(())
    };
    if let Err(error) = unpack() {
        let _ = std::fs::remove_dir_all(&part);
        return Err(error);
    }
    Ok(dir)
}

/// The folder under the data folder's cache that holds the installed (unpacked) files of the packs.
fn installed_cache() -> PathBuf {
    paths::data_dir().join("cache").join("mods")
}

/// The name of the folder of a pack's installed files: its id, version and zip size, so a new one installs once.
fn installed_name(info: &ssd_mod::PackInfo, size: u64) -> String {
    format!("{}-{}-{size}", info.id, info.version)
}

/// Installs every zipped pack of the mods folder that is not installed yet, on or off: its files are unpacked (with the
/// percent on the loading screen) and it is checked by itself, once. An installed pack costs one read of its manifest, so
/// switching it on or off later installs nothing. What fails here is said when the pack is loaded or listed.
pub fn install_all(rom: &[u8]) {
    for path in packs_of_folder() {
        if path.is_dir() {
            continue;
        }
        let Ok(manifest) = ssd_mod::Pack::read_manifest(&path) else { continue };
        let Ok(size) = std::fs::metadata(&path).map(|file| file.len()) else { continue };
        if installed_cache().join(installed_name(&manifest.pack, size)).join(UNPACKED).is_file() {
            continue;
        }
        let name = manifest.pack.name;
        let started = std::time::Instant::now();
        loading::step(&format!("Installing {name}..."), None);
        log::info!("pack install: {name} {} ({size} bytes)", manifest.pack.version);
        let outcome =
            ssd_mod::Pack::open(&path).map_err(|error| error.to_string()).and_then(|pack| {
                unpacked(&path, &pack).map_err(|error| format!("{error:#}"))?;
                loading::step(&format!("Checking {name} (first time only)..."), None);
                own_refusal(rom, &path, &pack).map_or(Ok(()), Err)
            });
        match outcome {
            Ok(()) => log::info!("pack install: {name} done in {:?}", started.elapsed()),
            Err(why) => log::warn!("pack install: {name} failed: {why}"),
        }
    }
}

/// Removes what the cache holds for no pack of the mods folder (nor of `also`, the packs a run was given): the files of a
/// pack that was removed or updated, an unpack cut short, and the checks remembered of files that are gone or changed.
/// Called at a start, before anything of the cache is in use. When a pack's manifest does not read, no installed folder
/// is removed: its folder cannot be told.
pub fn clean_cache(also: &[PathBuf]) {
    clean_install();
    let mut wanted = Vec::new();
    let mut stamps = Vec::new();
    let mut known = true;
    for path in ssd_mod::set::installed(&mods_dir()).into_iter().chain(also.iter().cloned()) {
        if path.is_dir() {
            continue;
        }
        stamps.extend(stamp(&path));
        let size = std::fs::metadata(&path).map_or(0, |file| file.len());
        match ssd_mod::Pack::read_manifest(&path) {
            Ok(manifest) => wanted.push(installed_name(&manifest.pack, size)),
            Err(_) => known = false,
        }
    }
    let entries = |dir: PathBuf| std::fs::read_dir(dir).into_iter().flatten().flatten();
    if known {
        for entry in entries(installed_cache()) {
            if !wanted.iter().any(|name| entry.file_name() == name.as_str()) {
                log::info!("pack cache: removing {}", entry.path().display());
                if let Err(error) = std::fs::remove_dir_all(entry.path()) {
                    log::warn!("pack cache: {} stays: {error}", entry.path().display());
                }
            }
        }
    }
    let game = program().and_then(|path| stamp(&path)).map(|stamp| format!("game {stamp}"));
    for entry in entries(paths::data_dir().join("cache").join("checked")) {
        let current = std::fs::read_to_string(entry.path()).is_ok_and(|key| {
            let mut lines = key.lines();
            lines.next() == game.as_deref()
                && lines.skip(2).all(|line| stamps.iter().any(|stamp| stamp == line))
        });
        if !current {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Removes what an install cut short left in the mods folder.
fn clean_install() {
    let _ = std::fs::remove_file(mods_dir().join(COPY));
    let _ = std::fs::remove_dir_all(mods_dir().join(STAGING));
}

/// The packs of the mods folder, one for each id: of two files of one pack (a download kept beside the old one) the later
/// version counts, at one version the file under the id's name, else the first. What cannot be read is all there.
fn packs_of_folder() -> Vec<PathBuf> {
    let mut found: Vec<(PathBuf, Option<ssd_mod::PackInfo>)> = Vec::new();
    for path in ssd_mod::set::installed(&mods_dir()) {
        let info = ssd_mod::Pack::read_manifest(&path).ok().map(|manifest| manifest.pack);
        let same = info.as_ref().and_then(|info| {
            found.iter().position(|(_, other)| other.as_ref().is_some_and(|o| o.id == info.id))
        });
        match (same, &info) {
            (Some(at), Some(new)) => {
                let rank = |info: &ssd_mod::PackInfo, path: &Path| {
                    (ssd_mod::Version::parse(&info.version), named_after(path, &info.id))
                };
                let kept = &found[at];
                if kept.1.as_ref().is_some_and(|old| rank(new, &path) > rank(old, &kept.0)) {
                    found[at] = (path, info);
                }
            }
            _ => found.push((path, info)),
        }
    }
    let mut paths: Vec<PathBuf> = found.into_iter().map(|(path, _)| path).collect();
    paths.sort();
    paths
}

/// Whether the file at `path` has the name the install gives the pack `id`.
fn named_after(path: &Path, id: &str) -> bool {
    path.file_name()
        .is_some_and(|file| file == format!("{id}.{}", ssd_mod::set::ZIP_EXTENSION).as_str())
}

/// Removes every other zip of the pack `id` once it is installed at `keep`. A folder pack is someone's work and stays.
pub(crate) fn remove_other_copies(id: &str, keep: &Path) {
    for path in ssd_mod::set::installed(&mods_dir()) {
        if path == keep
            || path.is_dir()
            || !ssd_mod::Pack::read_manifest(&path).is_ok_and(|manifest| manifest.pack.id == id)
        {
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => log::info!("pack install: removed the other copy {}", path.display()),
            Err(error) => log::warn!("pack install: {} stays: {error}", path.display()),
        }
    }
}

/// A file's name, size and time of writing.
fn stamp(path: &Path) -> Option<String> {
    let file = std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file)?;
    let time = file.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?;
    let name = path.file_name()?.to_string_lossy();
    Some(format!("{name} {} {}", file.len(), time.as_nanos()))
}

/// [`ssd_mod::check_set`] of the packs at `paths`, skipped when this build of the game has accepted the same files for the
/// same ROM and chapter already: the check of a large pack takes longer than the rest of the start. A set with a folder
/// pack (development) is always checked, and only a run that persists remembers an answer.
///
/// # Errors
///
/// As [`ssd_mod::check_set`].
pub fn check_set(
    rom: &[u8],
    paths: &[PathBuf],
    packs: &[ssd_mod::Pack],
    chapter: Option<&str>,
) -> Result<(), Vec<ssd_mod::PackError>> {
    let known = check_key(rom, paths, chapter).map(|key| {
        let name = format!("{:08x}", ssd_rom::crc32(key.as_bytes()));
        (paths::data_dir().join("cache").join("checked").join(name), key)
    });
    if let Some((file, key)) = &known
        && std::fs::read_to_string(file).is_ok_and(|kept| kept == *key)
    {
        return Ok(());
    }
    let options =
        ssd_mod::CheckOptions { chapter: chapter.map(str::to_owned), ..Default::default() };
    ssd_mod::check_set(rom, packs, options)?;
    if let Some((file, key)) = &known
        && let Err(error) = hd::write_beside(file, key.as_bytes())
    {
        log::warn!("the check of the data packs is not remembered: {error:#}");
    }
    Ok(())
}

/// What a check's answer depends on: this build of the game, the ROM, the chapter and each zip (name, size, time of
/// writing). `None` when something of it cannot be known.
fn check_key(rom: &[u8], paths: &[PathBuf], chapter: Option<&str>) -> Option<String> {
    let mut key = format!(
        "game {}\nrom {:08X}\nchapter {}\n",
        stamp(&program()?)?,
        ssd_rom::crc32(rom),
        chapter.unwrap_or("-")
    );
    for path in paths {
        key.push_str(&stamp(path)?);
        key.push('\n');
    }
    Some(key)
}

/// The file this code runs from: the program, or on Android the library (or the APK that holds it), which an update of
/// the app writes again.
#[cfg(not(target_os = "android"))]
fn program() -> Option<PathBuf> {
    std::env::current_exe().ok()
}

#[cfg(target_os = "android")]
fn program() -> Option<PathBuf> {
    let here = program as *const () as usize;
    std::fs::read_to_string("/proc/self/maps").ok()?.lines().find_map(|line| {
        let (start, end) = line.split_whitespace().next()?.split_once('-')?;
        let range = usize::from_str_radix(start, 16).ok()?..usize::from_str_radix(end, 16).ok()?;
        let at = line.find('/')?;
        range.contains(&here).then(|| PathBuf::from(&line[at..]))
    })
}

/// The start's step while the pack file `file` is read.
pub fn say_reading(file: &str) {
    loading::step(&format!("Reading {file}..."), None);
}

/// The path of the file that names the enabled packs.
fn set_path() -> PathBuf {
    mods_dir().join(ssd_mod::set::FILE)
}

/// The ids the set file enables, in their order: none when the file does not exist. A file that cannot be read says so, and
/// the run starts without packs.
///
/// # Errors
///
/// The file exists and is not a set file, or cannot be read.
pub fn read_set() -> Result<Vec<String>, String> {
    match std::fs::read_to_string(set_path()) {
        Ok(text) => {
            ssd_mod::set::parse(&text).map_err(|error| format!("mods.toml cannot be read: {error}"))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(format!("mods.toml cannot be read: {error}")),
    }
}

/// Writes the set file: the packs `ids` enables, in their order. A run that does not persist writes nothing.
///
/// # Errors
///
/// The file cannot be written.
pub fn write_set(ids: &[String]) -> anyhow::Result<()> {
    hd::write_beside(&set_path(), ssd_mod::set::text(ids).as_bytes())
}

/// The installed packs by id, with their paths, from their manifests alone (opening a large pack takes seconds).
fn installed() -> Vec<(String, PathBuf)> {
    packs_of_folder()
        .into_iter()
        .filter_map(|path| {
            let manifest = ssd_mod::Pack::read_manifest(&path).ok()?;
            Some((manifest.pack.id, path))
        })
        .collect()
}

/// The paths of the packs `ids` names, in their order.
///
/// # Errors
///
/// An id the mods folder does not hold.
pub fn resolve(ids: &[String]) -> Result<Vec<PathBuf>, String> {
    let installed = installed();
    ids.iter().map(|id| find(&installed, id)).collect()
}

/// The path of the pack `id`. A zip under the id's name whose manifest does not read (a copy cut short) counts, so that
/// opening it says what is wrong with it.
fn find(installed: &[(String, PathBuf)], id: &str) -> Result<PathBuf, String> {
    let named = || {
        let file = mods_dir().join(format!("{id}.{}", ssd_mod::set::ZIP_EXTENSION));
        (ssd_mod::set::valid_name(id) && file.is_file()).then_some(file)
    };
    installed
        .iter()
        .find(|(pack, _)| pack == id)
        .map(|(_, path)| path.clone())
        .or_else(named)
        .ok_or_else(|| format!("mods.toml enables `{id}`, which is not in the mods folder"))
}

/// The packs the set file enables that the mods folder holds, in their order, and why each other one is left out.
///
/// # Errors
///
/// The set file cannot be read.
pub fn set_found() -> Result<(Vec<PathBuf>, Vec<String>), String> {
    let ids = read_set()?;
    let installed = installed();
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for id in &ids {
        match find(&installed, id) {
            Ok(path) => found.push(path),
            Err(why) => missing.push(why),
        }
    }
    Ok((found, missing))
}

/// Whether the packs at `paths` are a set the checks accept on `rom`.
///
/// # Errors
///
/// Why the set is refused, in plain words, one reason per line.
pub fn check(paths: &[PathBuf], rom: &[u8]) -> Result<(), String> {
    let mut packs = Vec::new();
    let mut errors = Vec::new();
    for path in paths {
        match ssd_mod::Pack::open(path) {
            Ok(pack) => packs.push(pack),
            Err(error) => errors.push(error),
        }
    }
    if errors.is_empty()
        && let Err(refused) = check_set(rom, paths, &packs, None)
    {
        errors = refused;
    }
    if errors.is_empty() { Ok(()) } else { Err(refusal_text(&errors)) }
}

/// Why packs are refused, in plain words, one reason after the other.
#[must_use]
pub fn refusal_text(errors: &[ssd_mod::PackError]) -> String {
    errors.iter().map(plain).collect::<Vec<_>>().join(" ")
}

/// One refusal in plain words: a pack made for another ROM says which, the other refusals are the checks' own words.
fn plain(error: &ssd_mod::PackError) -> String {
    match error {
        ssd_mod::PackError::GameMismatch { game, rom, .. } => {
            format!("This pack was made for another ROM (CRC {game}). Your game is {rom:08X}.")
        }
        ssd_mod::PackError::NeedsGame { version, .. } => {
            format!("This pack needs version {version} of the game or later: update the game.")
        }
        other => other.to_string(),
    }
}

/// Why a file picked for "Install a pack..." is not read as a pack.
pub(crate) fn unread_text(error: &ssd_mod::PackError) -> String {
    use ssd_mod::PackError as E;
    match error {
        E::NeedsGame { .. } => plain(error),
        E::Manifest { .. } | E::BadId { .. } | E::BadVersion { .. } => {
            format!("This pack cannot be used (it may need a newer version of the game): {error}")
        }
        _ => format!("This file is not a data pack (a .ssdpack file): {error}"),
    }
}

/// The name of chapter `id` in the packs of the run's set, if one of them offers it.
#[must_use]
pub fn chapter_name(id: &str, applied: &[(PathBuf, ssd_mod::Pack)]) -> Option<String> {
    applied.iter().find_map(|(_, pack)| {
        pack.manifest.chapters.iter().find_map(|entry| {
            pack.chapters(entry).ok().flatten()?.into_iter().find(|c| c.id == id).map(|c| c.name)
        })
    })
}

/// The chapters of a pack, as the Data packs screen lists them.
fn chapters_of(pack: &ssd_mod::Pack) -> Vec<ChapterInfo> {
    pack.manifest
        .chapters
        .iter()
        .flat_map(|entry| pack.chapters(entry).ok().flatten().unwrap_or_default())
        .map(|chapter| ChapterInfo {
            started: crate::chapter::started(&chapter.id),
            completed: crate::chapter::completed(&chapter.id),
            save: crate::chapter::saves_of(&chapter.id),
            needs: chapter.needs_chapter,
            id: chapter.id,
            name: chapter.name,
            description: chapter.description,
            waits: chapter.needs_completed,
        })
        .collect()
}

/// What a pack needs, as the details window says it.
fn needs_of(depends: &[ssd_mod::Dependency]) -> String {
    if depends.is_empty() {
        return "nothing".to_owned();
    }
    depends
        .iter()
        .map(|dependency| format!("{} {} or later", dependency.id, dependency.version))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The list of the Data packs screen: every pack of the mods folder and each pack of the run's set (`applied`, with its path)
/// the folder does not hold. The packs of the set come first, in its order; a pack the checks refuse is listed with the reason
/// and stays off. `notice` is the line the screen shows for the run (why the set is not in use); `playing` the name of the
/// chapter the run plays, if it is a chapter session.
#[must_use]
pub fn build(
    rom: &[u8],
    applied: &[(PathBuf, ssd_mod::Pack)],
    notice: Option<String>,
    playing: Option<String>,
) -> Catalog {
    let mut found: Vec<(PathBuf, ssd_mod::Pack)> = Vec::new();
    let mut unreadable: Vec<(PathBuf, ssd_mod::PackError)> = Vec::new();
    for path in packs_of_folder() {
        // The run's own packs are open already, and its check has accepted them.
        let superseded = ssd_mod::Pack::read_manifest(&path)
            .is_ok_and(|m| applied.iter().any(|(_, own)| own.manifest.pack.id == m.pack.id));
        if superseded || applied.iter().any(|(own, _)| *own == path) {
            continue;
        }
        loading::step("Listing the data packs...", None);
        match ssd_mod::Pack::open(&path) {
            Ok(pack) => found.push((path, pack)),
            Err(error) => unreadable.push((path, error)),
        }
    }
    found.extend(applied.iter().cloned());
    found.sort_by(|a, b| a.0.cmp(&b.0));
    let applied_ids: Vec<&str> =
        applied.iter().map(|(_, pack)| pack.manifest.pack.id.as_str()).collect();
    let rank = |id: &str| applied_ids.iter().position(|applied| *applied == id);
    let mut packs: Vec<(Option<usize>, PackInfo)> = Vec::new();
    for (path, pack) in &found {
        let mut info = if applied.iter().any(|(own, _)| own == path) {
            line_of(path, pack, None)
        } else {
            pack_info(rom, path, pack)
        };
        let place = rank(&info.id);
        info.on = place.is_some();
        packs.push((place, info));
    }
    for (path, error) in &unreadable {
        let info = PackInfo {
            name: path
                .file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned()),
            size: ssd_mod::set::size(path),
            refusal: Some(plain(error)),
            ..PackInfo::default()
        };
        packs.push((None, info));
    }
    packs.sort_by_key(|(rank, _)| rank.unwrap_or(usize::MAX));
    Catalog {
        packs: packs.into_iter().map(|(_, info)| info).collect(),
        completed: paths::saves_dir().join("completed").is_file(),
        playing,
        notice,
        main_saves: crate::chapter::main_saves(),
    }
}

/// The list of a run that reads no pack (see `Cli::safe_start`): each pack by its manifest alone, so that it can be
/// uninstalled.
#[must_use]
pub fn unread(notice: Option<String>) -> Catalog {
    let packs = packs_of_folder()
        .into_iter()
        .map(|path| {
            let file =
                path.file_name().map_or_else(String::new, |f| f.to_string_lossy().into_owned());
            let size = ssd_mod::set::size(&path);
            match ssd_mod::Pack::read_manifest(&path) {
                Ok(manifest) => PackInfo {
                    id: manifest.pack.id,
                    name: manifest.pack.name,
                    version: manifest.pack.version,
                    author: manifest.pack.author,
                    description: manifest.pack.description,
                    size,
                    ..PackInfo::default()
                },
                Err(error) => PackInfo {
                    name: file,
                    size,
                    refusal: Some(plain(&error)),
                    ..PackInfo::default()
                },
            }
        })
        .collect();
    Catalog {
        packs,
        completed: paths::saves_dir().join("completed").is_file(),
        playing: None,
        notice,
        main_saves: crate::chapter::main_saves(),
    }
}

/// The list line of one pack: its manifest, its size, and why the checks refuse it, if they do.
fn pack_info(rom: &[u8], path: &Path, pack: &ssd_mod::Pack) -> PackInfo {
    line_of(path, pack, own_refusal(rom, path, pack))
}

/// Why the checks refuse `pack` (at `path`) by itself, if they do. The set-level refusals (a dependency missing, a
/// collision) are the set's, not the pack's, and are left out.
#[must_use]
pub fn own_refusal(rom: &[u8], path: &Path, pack: &ssd_mod::Pack) -> Option<String> {
    let paths = [path.to_path_buf()];
    let errors = check_set(rom, &paths, std::slice::from_ref(pack), None).err()?;
    let own: Vec<ssd_mod::PackError> = errors
        .into_iter()
        .filter(|error| {
            !matches!(
                error,
                ssd_mod::PackError::Dependency { .. }
                    | ssd_mod::PackError::Cycle { .. }
                    | ssd_mod::PackError::Collision { .. }
                    | ssd_mod::PackError::DuplicateId { .. }
                    | ssd_mod::PackError::Scope { .. }
            )
        })
        .collect();
    (!own.is_empty()).then(|| refusal_text(&own))
}

/// The list line of a pack whose refusal is known.
fn line_of(path: &Path, pack: &ssd_mod::Pack, refusal: Option<String>) -> PackInfo {
    let info = &pack.manifest.pack;
    PackInfo {
        id: info.id.clone(),
        name: info.name.clone(),
        version: info.version.clone(),
        author: info.author.clone(),
        description: info.description.clone(),
        needs: needs_of(&pack.manifest.depends),
        size: ssd_mod::set::size(path),
        on: false,
        refusal,
        chapters: chapters_of(pack),
    }
}

/// The arguments of this run for a restart: its own, as [`restart_args`] gives them.
#[cfg(not(target_os = "android"))]
#[must_use]
pub fn run_args(chapter: Option<&str>, from: Option<&LevelsFrom>, again: bool) -> Vec<OsString> {
    restart_args(own_args(), chapter, from, again)
}

/// Windows: the arguments the setup gave a start with no option. They are not on the command line.
#[cfg(windows)]
static LAUNCH_ARGS: std::sync::OnceLock<Vec<OsString>> = std::sync::OnceLock::new();

/// Keeps the arguments the setup decided: a later restart or a chapter has them, and does not open the setup again.
#[cfg(windows)]
pub fn set_launch_args(args: Vec<OsString>) {
    let _ = LAUNCH_ARGS.set(args);
}

/// The arguments of this run.
fn own_args() -> Vec<OsString> {
    #[cfg(windows)]
    if let Some(args) = LAUNCH_ARGS.get() {
        return args.clone();
    }
    std::env::args_os().skip(1).collect()
}

/// `own`, the arguments of a run, for a restart: without the set's options (`--mods`, `--no-mods`, `--chapter`,
/// `--chapter-from`), which the restart gives, and with `--chapter id` when a chapter starts; `from` is the save its levels
/// come from, the value of `--chapter-from`. `again` adds `--chapter-again`, which is this one start's: no later restart
/// keeps it.
fn restart_args(
    own: impl IntoIterator<Item = OsString>,
    chapter: Option<&str>,
    from: Option<&LevelsFrom>,
    again: bool,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = own.into_iter().collect();
    drop_option(&mut args, "--mods");
    drop_chapter(&mut args);
    args.retain(|arg| arg != "--no-mods");
    if let Some(id) = chapter {
        args.push(OsString::from("--chapter"));
        args.push(OsString::from(id));
        if let Some(from) = from {
            args.push(OsString::from("--chapter-from"));
            args.push(OsString::from(from.to_string()));
        }
        if again {
            args.push(OsString::from(AGAIN));
        }
    }
    args
}

/// The option of "Start again", which takes no value.
const AGAIN: &str = "--chapter-again";

/// Takes the option `name` and its value out of `args`, in both forms (`name value` and `name=value`).
fn drop_option(args: &mut Vec<OsString>, name: &str) {
    let mut value = false;
    args.retain(|arg| {
        if std::mem::take(&mut value) {
            return false;
        }
        let text = arg.to_string_lossy();
        value = text == name;
        !(value || text.strip_prefix(name).is_some_and(|rest| rest.starts_with('=')))
    });
}

/// Takes the chapter's options out of `args`: for a run of the main game (a chapter is Enhanced only, so also a run the setup
/// turned to Classic).
pub fn drop_chapter(args: &mut Vec<OsString>) {
    drop_option(args, "--chapter");
    drop_option(args, "--chapter-from");
    args.retain(|arg| arg != AGAIN);
}

/// `args`, the arguments of a run, for the same run again: a chapter continues from its own save, so without the save its
/// levels came from and without "Start again"; a pack of HD art to install is installed.
fn same_args(mut args: Vec<OsString>) -> Vec<OsString> {
    drop_option(&mut args, "--chapter-from");
    drop_option(&mut args, "--install-hd-pack");
    args.retain(|arg| arg != AGAIN);
    args
}

/// What was asked of the next run on Android.
#[cfg(any(target_os = "android", test))]
enum AndroidRun {
    /// The Data packs screen's request: the chapter it starts (none for a set applied and for the main game), and the save
    /// its levels come from; `again` when it replaces the chapter's save.
    Asked { chapter: Option<String>, from: Option<LevelsFrom>, again: bool },
    /// This run again: a restart inside a chapter session, which stays in the chapter.
    Same,
}

/// The arguments of the launch loop's last run (Android), for a run asked to be the same again.
#[cfg(any(target_os = "android", test))]
static ANDROID_LAST: Mutex<Vec<OsString>> = Mutex::new(Vec::new());

/// The request for the next run, until the launch loop takes it.
#[cfg(any(target_os = "android", test))]
static ANDROID_NEXT: Mutex<Option<AndroidRun>> = Mutex::new(None);

/// Asks the launch loop's next run for `chapter` (with its levels `from` a save), or for no chapter.
#[cfg(any(target_os = "android", test))]
pub(crate) fn ask_android_run(chapter: Option<&str>, from: Option<&LevelsFrom>, again: bool) {
    let run = AndroidRun::Asked { chapter: chapter.map(str::to_owned), from: from.cloned(), again };
    *ANDROID_NEXT.lock().unwrap_or_else(PoisonError::into_inner) = Some(run);
}

/// Asks the launch loop's next run to be this one again: the same chapter, which continues from its own save (so without
/// the slot its levels came from).
#[cfg(any(target_os = "android", test))]
pub fn ask_android_same_run() {
    *ANDROID_NEXT.lock().unwrap_or_else(PoisonError::into_inner) = Some(AndroidRun::Same);
}

/// The arguments of the launch loop's next run (Android), from `launch`, the arguments every run of the app starts from
/// (the program's name and those of `android-args.txt`). A request of the Data packs screen gives the next run its own set
/// and chapter (see [`restart_args`]), for that run only; without one, they are `launch` as it is.
#[cfg(any(target_os = "android", test))]
#[must_use]
pub fn android_run_args(launch: &[OsString]) -> Vec<OsString> {
    let mut last = ANDROID_LAST.lock().unwrap_or_else(PoisonError::into_inner);
    let args = match ANDROID_NEXT.lock().unwrap_or_else(PoisonError::into_inner).take() {
        Some(AndroidRun::Asked { chapter, from, again }) => {
            restart_args(launch.iter().cloned(), chapter.as_deref(), from.as_ref(), again)
        }
        Some(AndroidRun::Same) => same_args(last.clone()),
        None => launch.to_vec(),
    };
    last.clone_from(&args);
    args
}

/// The arguments of the run that starts once this run has ended (a set applied, a chapter or the main game asked for).
#[cfg(not(target_os = "android"))]
static NEXT_RUN: Mutex<Option<Vec<OsString>>> = Mutex::new(None);

/// Asks for a new run with `args` once this one has ended: `main` starts it then, after this run has written its files, so
/// the new run never reads files this one is still writing.
#[cfg(not(target_os = "android"))]
fn ask_next_run(args: Vec<OsString>) {
    *NEXT_RUN.lock().unwrap_or_else(PoisonError::into_inner) = Some(args);
}

/// Asks for this run again once it has ended: "Restart game" of the Options. The new run starts at the title with the same
/// arguments and the set the set file has by then; a chapter's stays in the chapter (see [`same_args`]).
#[cfg(not(target_os = "android"))]
pub fn ask_same_run() {
    ask_next_run(same_args(own_args()));
}

/// Starts the run asked for, if one was asked for (see [`ask_next_run`]): `main` calls it when the window's run has ended and
/// has written its files. The game starts again at the title, with the arguments asked for.
///
/// # Errors
///
/// The program's file cannot be found, or the new run cannot start.
#[cfg(not(target_os = "android"))]
pub fn start_next_run() -> std::io::Result<()> {
    let Some(args) = NEXT_RUN.lock().unwrap_or_else(PoisonError::into_inner).take() else {
        return Ok(());
    };
    #[cfg(target_os = "linux")]
    return replace_run(&args);
    #[cfg(not(target_os = "linux"))]
    std::process::Command::new(std::env::current_exe()?).args(args).spawn().map(|_| ())
}

/// Set in the environment of a run this one starts in its place.
#[cfg(target_os = "linux")]
const RESTARTED: &str = "SSD_RESTARTED";

/// Keep the process the launcher is waiting for when starting a chapter or restarting the game.
#[cfg(target_os = "linux")]
pub(crate) fn replace_run(args: &[OsString]) -> std::io::Result<()> {
    use std::os::unix::process::CommandExt;

    crate::logger::flush();
    let mut next = std::process::Command::new(std::env::current_exe()?);
    Err(next.args(args).env(RESTARTED, "1").exec())
}

/// Whether this run took the place of an earlier one of the same launch (the setup, a restart, a chapter): what a
/// launch says once is not said again.
#[cfg(target_os = "linux")]
pub(crate) fn restarted() -> bool {
    std::env::var_os(RESTARTED).is_some()
}

/// Android starts its game again through the launch loop, so there is no run to start here.
///
/// # Errors
///
/// None.
#[cfg(target_os = "android")]
pub fn start_next_run() -> std::io::Result<()> {
    Ok(())
}

/// Checks the set `ids` on `rom` and writes it to the set file, which the next run reads.
///
/// # Errors
///
/// A set the checks refuse (the reasons, for the screen), or a set file that cannot be written.
fn apply_set(ids: &[String], rom: &[u8]) -> Result<(), String> {
    check(&resolve(ids)?, rom)?;
    write_set(ids).map_err(|error| format!("mods.toml was not written: {error:#}"))
}

/// A set being checked and written: the answer to come, and the request carried out once it is written.
type Applying = (mpsc::Receiver<Result<(), String>>, Request);

/// The set being checked and written, while "Apply" runs.
static APPLYING: Mutex<Option<Applying>> = Mutex::new(None);

/// Takes up a request of the Data packs screen. "Install a pack..." opens the picker, and a set to apply (Apply, or a
/// chapter chosen while the list is not the set in use) is checked and written while the window goes on: `None`, and
/// [`poll_install`] or [`poll_apply`] gives the outcome. Anything else restarts the game at once (see [`carry_out`]).
pub fn take_up(request: Request) -> Option<Result<(), String>> {
    match request {
        Request::Install => pick_install(),
        Request::Uninstall { id, name, used } => start_uninstall(id, name, used),
        Request::Apply(ids) => start_apply(ids, Request::Main),
        Request::Chapter { id, from, again, apply: Some(ids) } => {
            // One restart for both: the new run has the set, and goes straight into the chapter.
            start_apply(ids, Request::Chapter { id, from, again, apply: None });
        }
        request => return Some(carry_out(request)),
    }
    None
}

/// Checks and writes the set `ids` on a thread of its own, so the window goes on and says so; once it is written, `then`
/// is carried out. [`poll_apply`] gives the outcome.
fn start_apply(ids: Vec<String>, then: Request) {
    let (sender, answer) = mpsc::channel();
    *APPLYING.lock().unwrap_or_else(PoisonError::into_inner) = Some((answer, then));
    let rom = rom();
    std::thread::spawn(move || {
        let _ = sender.send(apply_set(&ids, &rom));
    });
}

/// The outcome of "Apply", once. After `Ok` a new run with the set has been asked for, and the window ends this one.
///
/// # Errors
///
/// Why the set was not applied, in words for the screen.
pub fn poll_apply() -> Option<Result<(), String>> {
    let mut applying = APPLYING.lock().unwrap_or_else(PoisonError::into_inner);
    let answer = match applying.as_ref()?.0.try_recv() {
        Ok(answer) => answer,
        Err(mpsc::TryRecvError::Disconnected) => Err("The set was not applied.".to_owned()),
        Err(mpsc::TryRecvError::Empty) => return None,
    };
    let (_, then) = applying.take()?;
    Some(answer.and_then(|()| carry_out(then)))
}

/// A pack that was uninstalled, for the Data packs screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Uninstalled {
    /// As the request named it (see [`Request::Uninstall`]).
    pub id: String,
    pub name: String,
    /// The packs the set file enabled that needed it: they are switched off.
    pub off: Vec<String>,
    /// The run has the pack loaded: it goes on with it until a restart.
    pub used: bool,
}

impl Uninstalled {
    /// The line the Data packs screen shows.
    #[must_use]
    pub fn line(&self) -> String {
        let mut line = format!("{} is uninstalled.", self.name);
        if !self.off.is_empty() {
            let others = self.off.join(", ");
            line = format!("{line} Switched off, as they need it: {others}.");
        }
        if self.used {
            line.push_str(" The game keeps using it until X applies the change.");
        }
        line
    }
}

/// The uninstall under way: its answer to come.
static UNINSTALLING: Mutex<Option<mpsc::Receiver<Result<Uninstalled, String>>>> = Mutex::new(None);

/// Uninstalls a pack on a thread of its own (removing the files of a large one takes seconds on a phone).
fn start_uninstall(id: String, name: String, used: bool) {
    let (sender, answer) = mpsc::channel();
    *UNINSTALLING.lock().unwrap_or_else(PoisonError::into_inner) = Some(answer);
    std::thread::spawn(move || {
        let _ = sender.send(uninstall(&id, &name, used));
    });
}

/// The outcome of "Uninstall", once. The run's own list ([`catalog`]) no longer holds the pack.
///
/// # Errors
///
/// Why the pack was not uninstalled, in words for the screen.
pub fn poll_uninstall() -> Option<Result<Uninstalled, String>> {
    let mut uninstalling = UNINSTALLING.lock().unwrap_or_else(PoisonError::into_inner);
    let answer = match uninstalling.as_ref()?.try_recv() {
        Ok(answer) => answer,
        Err(mpsc::TryRecvError::Disconnected) => Err("The pack was not uninstalled.".to_owned()),
        Err(mpsc::TryRecvError::Empty) => return None,
    };
    *uninstalling = None;
    if let Ok(gone) = &answer
        && let Some((catalog, _)) = RUN.lock().unwrap_or_else(PoisonError::into_inner).as_mut()
    {
        catalog.packs.retain(|info| {
            if gone.id.is_empty() {
                !info.id.is_empty() || info.name != gone.name
            } else {
                info.id != gone.id
            }
        });
    }
    Some(answer)
}

/// Removes the pack `id` (a pack whose manifest cannot be read: the file `name`) from the mods folder: its zip files,
/// then its place in the set file and the places of the packs that need it, then its installed files. A run cut short in
/// between leaves nothing the next start does not clean up. The installed files of a pack the run has loaded (`used`)
/// are read as the game goes: the next start removes them. A folder pack is someone's work in progress and is not
/// removed. Saves are never touched. A run that does not persist removes nothing.
///
/// # Errors
///
/// A folder pack, a pack that is not in the mods folder, or a file that cannot be removed.
fn uninstall(id: &str, name: &str, used: bool) -> Result<Uninstalled, String> {
    let mut gone = Uninstalled { id: id.to_owned(), name: name.to_owned(), off: Vec::new(), used };
    if !paths::persists() {
        return Ok(gone);
    }
    let failed = |why: &dyn std::fmt::Display| format!("{name} was not uninstalled: {why}");
    let installed = ssd_mod::set::installed(&mods_dir());
    let found: Vec<(PathBuf, Option<ssd_mod::Manifest>)> = installed
        .iter()
        .map(|path| (path.clone(), ssd_mod::Pack::read_manifest(path).ok()))
        .filter(|(path, manifest)| match manifest {
            _ if id.is_empty() => path.file_name().is_some_and(|file| file == name),
            Some(manifest) => manifest.pack.id == id,
            // A zip cut short, under the name the install gave it.
            None => path.file_name().is_some_and(|file| {
                file == format!("{id}.{}", ssd_mod::set::ZIP_EXTENSION).as_str()
            }),
        })
        .collect();
    if found.is_empty() {
        return Err(failed(&"it is not in the mods folder"));
    }
    if found.iter().any(|(path, _)| path.is_dir()) {
        return Err(failed(&"it is a folder; delete it yourself"));
    }
    let mut cached = Vec::new();
    for (path, manifest) in &found {
        let size = std::fs::metadata(path).map_or(0, |file| file.len());
        std::fs::remove_file(path).map_err(|error| failed(&error))?;
        log::info!("pack uninstall: removed {}", path.display());
        cached.extend(manifest.as_ref().map(|manifest| installed_name(&manifest.pack, size)));
    }
    if !id.is_empty() {
        gone.off = leave_set(id).map_err(|error| failed(&error))?;
    }
    if !used {
        for folder in cached {
            for folder in
                [installed_cache().join(&folder), installed_cache().join(folder + ".part")]
            {
                if folder.is_dir()
                    && let Err(error) = std::fs::remove_dir_all(&folder)
                {
                    log::warn!("pack uninstall: {} stays: {error}", folder.display());
                }
            }
        }
    }
    log::info!("pack uninstall: {name} done");
    Ok(gone)
}

/// Takes `id`, and every pack that needs it, out of the set file; the ids of those others. A set file that cannot be
/// read is left as it is.
fn leave_set(id: &str) -> anyhow::Result<Vec<String>> {
    let Ok(mut ids) = read_set() else { return Ok(Vec::new()) };
    let before = ids.clone();
    ids.retain(|known| known != id);
    let installed = installed();
    let mut off: Vec<String> = Vec::new();
    loop {
        let needs = |known: &String| {
            find(&installed, known)
                .ok()
                .and_then(|path| ssd_mod::Pack::read_manifest(&path).ok())
                .is_some_and(|manifest| {
                    manifest.depends.iter().any(|need| need.id == id || off.contains(&need.id))
                })
        };
        let Some(at) = ids.iter().position(needs) else { break };
        off.push(ids.remove(at));
    }
    if ids != before {
        write_set(&ids)?;
    }
    Ok(off)
}

/// What the host is doing for the Data packs screen, in the words the screen shows; `None` when it is idle (also while the
/// file picker is open).
#[must_use]
pub fn busy() -> Option<&'static str> {
    if APPLYING.lock().unwrap_or_else(PoisonError::into_inner).is_some() {
        return Some("Applying...");
    }
    if UNINSTALLING.lock().unwrap_or_else(PoisonError::into_inner).is_some() {
        return Some("Uninstalling...");
    }
    INSTALLING.lock().unwrap_or_else(PoisonError::into_inner).is_some().then(installing_line)
}

/// "Installing..." with the percent of the step under way (the screen takes words that live as long as the program, so
/// each of the hundred lines is made once).
fn installing_line() -> &'static str {
    static LINES: [OnceLock<String>; 101] = [const { OnceLock::new() }; 101];
    loading::percent().map_or("Installing...", |percent| {
        let percent = percent.min(100);
        LINES[usize::from(percent)].get_or_init(|| format!("Installing... {percent}%"))
    })
}

/// Carries out a request of the Data packs screen that restarts the game (Apply goes through [`start_apply`]): a chapter
/// asks for a new run into its own saves; Main game for one into the main saves. The window ends this run when this
/// returns `Ok`, and `main` starts the new run after that.
///
/// # Errors
///
/// A set the checks refuse (the reasons, to the screen), or a set file that cannot be written.
#[cfg(not(target_os = "android"))]
pub fn carry_out(request: Request) -> Result<(), String> {
    match request {
        Request::Chapter { id, from, again, apply: None } => {
            ask_next_run(run_args(Some(&id), from.as_ref(), again));
            Ok(())
        }
        Request::Main => {
            ask_next_run(run_args(None, None, false));
            Ok(())
        }
        // The picker, an uninstall and a set to apply are [`take_up`]'s: nothing restarts here.
        Request::Install
        | Request::Uninstall { .. }
        | Request::Apply(_)
        | Request::Chapter { .. } => Err(String::new()),
    }
}

/// Carries out a request of the Data packs screen on Android, through the launch loop: the window ends this run when this
/// returns `Ok`, and the loop starts the next one with the arguments the request asks for (see [`android_run_args`]).
/// An applied set is written already (see [`start_apply`]): the next run reads it.
///
/// # Errors
///
/// A request the window handles itself.
#[cfg(target_os = "android")]
pub fn carry_out(request: Request) -> Result<(), String> {
    let (chapter, from, again) = match request {
        Request::Chapter { id, from, again, apply: None } => (Some(id), from, again),
        Request::Main => (None, None, false),
        // The picker, an uninstall and a set to apply are [`take_up`]'s: nothing restarts here.
        Request::Install
        | Request::Uninstall { .. }
        | Request::Apply(_)
        | Request::Chapter { .. } => return Err(String::new()),
    };
    ask_android_run(chapter.as_deref(), from.as_ref(), again);
    crate::setup::request(crate::setup::Forced::Relaunch);
    Ok(())
}

/// Installs the pack file at `path` as the picker's answer, on this thread (a UI script's `install` line, which has no
/// picker).
///
/// # Errors
///
/// As [`poll_install`].
pub fn install_picked(path: &str) -> Result<PackInfo, String> {
    install_from(path, &rom())
}

/// The line the Data packs screen shows for a pack just installed (`info`): what to press next.
#[must_use]
pub fn installed_line(info: &PackInfo) -> String {
    let name = &info.name;
    if info.refusal.is_some() {
        format!("{name} is installed, but cannot be used.")
    } else if info.chapters.is_empty() {
        format!("{name} is installed and on: X applies it.")
    } else {
        format!("{name} is installed: A on its chapter plays it.")
    }
}

/// The file picker of "Install a pack...", while it is open.
static PICKING: Mutex<Option<mpsc::Receiver<Choice>>> = Mutex::new(None);
/// The copy of the pack chosen, while it runs.
static INSTALLING: Mutex<Option<mpsc::Receiver<Result<PackInfo, String>>>> = Mutex::new(None);
/// The largest file "Install a pack..." copies: a pack with the HD art of a large map is over a hundred megabytes, and
/// the first ones were over 800. The limit only stops a file picked by mistake from filling the device.
const MAX_PACK_BYTES: i64 = 2 << 30;

/// "Install a pack...": opens the system file picker (on Android the Storage Access Framework, elsewhere the desktop's
/// dialog), unless a pick or a copy is under way. [`poll_install`] gives the outcome.
pub fn pick_install() {
    let mut picking = PICKING.lock().unwrap_or_else(PoisonError::into_inner);
    let busy = INSTALLING.lock().unwrap_or_else(PoisonError::into_inner).is_some();
    if picking.is_some() || busy {
        return;
    }
    *picking = Some(file_picker::open());
}

/// The outcome of "Install a pack...", once: the pack's line for the Data packs screen, or why the file was not installed. A
/// file chosen in the picker is copied on a thread of its own; a cancelled pick gives nothing.
pub fn poll_install() -> Option<Result<PackInfo, String>> {
    let mut picking = PICKING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut installing = INSTALLING.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(receiver) = picking.as_ref() {
        match receiver.try_recv() {
            Ok(Choice::File(address)) => {
                *picking = None;
                let (sender, answer) = mpsc::channel();
                *installing = Some(answer);
                let rom = rom();
                std::thread::spawn(move || {
                    let _ = sender.send(install_from(&address, &rom));
                });
            }
            Ok(Choice::Cancelled) => *picking = None,
            Ok(Choice::Unavailable) | Err(mpsc::TryRecvError::Disconnected) => {
                *picking = None;
                return Some(Err(file_picker::UNAVAILABLE.to_owned()));
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
    let answer = installing.as_ref()?.try_recv();
    match answer {
        Ok(result) => {
            *installing = None;
            Some(result)
        }
        Err(mpsc::TryRecvError::Disconnected) => {
            *installing = None;
            None
        }
        Err(mpsc::TryRecvError::Empty) => None,
    }
}

/// Copies the file at `address` (a path, or an Android `content://` address) into the mods folder as `<id>.ssdpack` when it
/// is a pack, and gives its line for the Data packs screen (checked against `rom`).
///
/// # Errors
///
/// The file cannot be read or is not a pack, or the mods folder cannot be written; the text is for the screen.
fn install_from(address: &str, rom: &[u8]) -> Result<PackInfo, String> {
    let mods = mods_dir();
    std::fs::create_dir_all(&mods).map_err(|e| format!("The mods folder cannot be made: {e}"))?;
    clean_install();
    let copy = mods.join(COPY);
    let result = copy_file(address, &copy).and_then(|()| install_copy(&copy, rom));
    clean_install();
    result
}

/// Installs the pack copied to `copy`: it is unpacked and checked in [`STAGING`], under the name it will have, and takes
/// its place only once that went well. Until then the installed pack of the same id stays as it is.
fn install_copy(copy: &Path, rom: &[u8]) -> Result<PackInfo, String> {
    let mods = mods_dir();
    let id = ssd_mod::Pack::read_manifest(copy).map_err(|e| unread_text(&e))?.pack.id;
    let failed = |why: &dyn std::fmt::Display| format!("The pack was not installed: {why}");
    let file = format!("{id}.{}", ssd_mod::set::ZIP_EXTENSION);
    let staged = mods.join(STAGING).join(&file);
    std::fs::create_dir_all(mods.join(STAGING))
        .and_then(|()| std::fs::rename(copy, &staged))
        .map_err(|e| failed(&e))?;
    let pack = ssd_mod::Pack::from_zip(&staged).map_err(|e| unread_text(&e))?;
    unpacked(&staged, &pack).map_err(|e| failed(&format!("{e:#}")))?;
    loading::step(&format!("Checking {}...", pack.manifest.pack.name), None);
    let refusal = own_refusal(rom, &staged, &pack);
    if let Some(why) = &refusal
        && installed().iter().any(|(known, _)| *known == id)
    {
        return Err(failed(&format!("{why} The installed one stays.")));
    }
    let dest = mods.join(file);
    std::fs::rename(&staged, &dest).map_err(|e| failed(&e))?;
    remove_other_copies(&id, &dest);
    Ok(line_of(&dest, &pack, refusal))
}

/// Copies the file at `address` to `dest` through SDL's streams, which open a path and an Android `content://` address alike.
fn copy_file(address: &str, dest: &Path) -> Result<(), String> {
    use sdl3::sys::iostream::{SDL_CloseIO, SDL_GetIOSize, SDL_IOFromFile, SDL_ReadIO};
    let name = CString::new(address).map_err(|e| e.to_string())?;
    // SAFETY: plain SDL calls on a stream this function opens and closes.
    let stream = unsafe { SDL_IOFromFile(name.as_ptr(), c"rb".as_ptr()) };
    if stream.is_null() {
        return Err(format!("The file cannot be opened: {}", sdl3::get_error()));
    }
    let result = (|| {
        // SAFETY: `stream` is open.
        if unsafe { SDL_GetIOSize(stream) } > MAX_PACK_BYTES {
            return Err("This file is too big to be a data pack.".to_owned());
        }
        // SAFETY: `stream` is open.
        let size = u64::try_from(unsafe { SDL_GetIOSize(stream) }).unwrap_or(0);
        let mut copied = 0_u64;
        let mut out = std::fs::File::create(dest).map_err(|e| e.to_string())?;
        let mut block = vec![0_u8; 1 << 20];
        loop {
            // SAFETY: `block` is valid for its length.
            let read = unsafe { SDL_ReadIO(stream, block.as_mut_ptr().cast(), block.len()) };
            if read == 0 {
                break;
            }
            std::io::Write::write_all(&mut out, &block[..read]).map_err(|e| e.to_string())?;
            copied += read as u64;
            let percent = (copied * 100).checked_div(size).and_then(|p| u8::try_from(p).ok());
            loading::step("Copying the pack...", percent);
        }
        Ok(())
    })();
    // SAFETY: the stream is open and not used again.
    unsafe { SDL_CloseIO(stream) };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(not(target_os = "android"))]
    fn the_restart_keeps_the_run_and_gives_its_own_set_and_chapter() {
        // The test process's own arguments carry none of the set's options: they pass through, and the chapter is added.
        let plain = run_args(None, None, false);
        assert!(plain.iter().all(|arg| arg.to_string_lossy() != "--chapter"));
        let from = run_args(Some("androids"), Some(&LevelsFrom::Slot(2)), false);
        let n = from.len();
        assert_eq!(
            from[n - 4..],
            ["--chapter", "androids", "--chapter-from", "3"].map(OsString::from)
        );
        let chapter = run_args(Some("androids"), None, false);
        let n = chapter.len();
        assert_eq!(chapter[n - 2], OsString::from("--chapter"));
        assert_eq!(chapter[n - 1], OsString::from("androids"));
    }

    #[test]
    fn the_restart_names_the_chapter_whose_save_gives_the_levels() {
        let from = LevelsFrom::Chapter("trunks".to_owned());
        let args = restart_args(Vec::new(), Some("androids"), Some(&from), false);
        assert_eq!(args, ["--chapter", "androids", "--chapter-from", "trunks"].map(OsString::from));
    }

    #[test]
    fn start_again_is_for_one_run_only() {
        let args = |words: &[&str]| words.iter().map(OsString::from).collect::<Vec<_>>();
        let launch = args(&["ssd-recompiled", "--touch-ui"]);
        ask_android_run(Some("trunks"), None, true);
        assert_eq!(
            android_run_args(&launch),
            args(&["ssd-recompiled", "--touch-ui", "--chapter", "trunks", "--chapter-again"])
        );
        // A restart inside the chapter must not replace the save a second time.
        ask_android_same_run();
        assert_eq!(
            android_run_args(&launch),
            args(&["ssd-recompiled", "--touch-ui", "--chapter", "trunks"])
        );
        // Nor does any other restart keep it, and the option takes no value with it.
        let own = args(&["--chapter", "c1", "--chapter-again", "--touch-ui"]);
        assert_eq!(restart_args(own, None, None, false), args(&["--touch-ui"]));
        assert_eq!(android_run_args(&launch), launch);
    }

    #[test]
    fn a_restarted_game_has_the_arguments_of_its_run_but_for_what_was_for_one_start() {
        let args = |words: &[&str]| words.iter().map(OsString::from).collect::<Vec<_>>();
        let run = args(&["--mode", "enhanced", "--mods=a", "--hd-pack", "art"]);
        assert_eq!(same_args(run.clone()), run);
        let own = ["--chapter", "c1", "--chapter-from", "2", "--chapter-again", "--lang", "it"];
        assert_eq!(same_args(args(&own)), args(&["--chapter", "c1", "--lang", "it"]));
        let install = args(&["--install-hd-pack", "pack.zip", "--mode", "enhanced"]);
        assert_eq!(same_args(install), args(&["--mode", "enhanced"]));
    }

    #[test]
    fn the_next_android_run_carries_the_chapter() {
        let args = |words: &[&str]| words.iter().map(OsString::from).collect::<Vec<_>>();
        let launch = args(&["ssd-recompiled", "--touch-ui"]);
        assert_eq!(android_run_args(&launch), launch, "no request: the launch's arguments");
        ask_android_run(Some("trunks"), None, false);
        assert_eq!(
            android_run_args(&launch),
            args(&["ssd-recompiled", "--touch-ui", "--chapter", "trunks"])
        );
        assert_eq!(android_run_args(&launch), launch, "a following plain restart has no chapter");
        // The arguments file may give a set or a chapter of its own: the request's run has the request's.
        let file =
            args(&["ssd-recompiled", "--chapter", "old", "--mods=a", "--no-mods", "--touch-ui"]);
        ask_android_run(Some("trunks"), None, false);
        assert_eq!(
            android_run_args(&file),
            args(&["ssd-recompiled", "--touch-ui", "--chapter", "trunks"])
        );
        ask_android_run(None, None, false);
        assert_eq!(android_run_args(&file), launch, "Main game and Apply leave them out");
        // Levels from a save: the slot is the run's only, and a restart of that chapter does not carry it.
        ask_android_run(Some("trunks"), Some(&LevelsFrom::Slot(0)), false);
        assert_eq!(
            android_run_args(&launch),
            args(&["ssd-recompiled", "--touch-ui", "--chapter", "trunks", "--chapter-from", "1"])
        );
        // Restart, the language and the setup pages in a chapter session: the same chapter again.
        ask_android_same_run();
        assert_eq!(
            android_run_args(&launch),
            args(&["ssd-recompiled", "--touch-ui", "--chapter", "trunks"])
        );
        ask_android_same_run();
        assert_eq!(
            android_run_args(&launch),
            args(&["ssd-recompiled", "--touch-ui", "--chapter", "trunks"]),
            "and again"
        );
        // The same run keeps what the launch gave it, the set's options too.
        let given = args(&["ssd-recompiled", "--mods=a", "--chapter", "c1", "--chapter-from=2"]);
        assert_eq!(android_run_args(&given), given);
        ask_android_same_run();
        assert_eq!(
            android_run_args(&launch),
            args(&["ssd-recompiled", "--mods=a", "--chapter", "c1"])
        );
        // A setup that ends in Classic leaves the chapter out: a chapter is Enhanced.
        let mut classic =
            args(&["ssd-recompiled", "--chapter", "c1", "--touch-ui", "--chapter=c1"]);
        drop_chapter(&mut classic);
        assert_eq!(classic, args(&["ssd-recompiled", "--touch-ui"]));
    }

    #[test]
    fn a_chapter_chosen_before_apply_applies_the_set_and_starts_in_the_one_restart() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let rom = vec![0_u8; ssd_mod::ROM_LEN];
        let game = format!("{:08X}", ssd_rom::crc32(&rom));
        write_pack(&mods_dir(), "story", "story.pack", &game);
        configure(Catalog::default(), &rom);
        paths::set_persistent(true);
        let chapter = |apply| Request::Chapter {
            id: "trunks".to_owned(),
            from: Some(LevelsFrom::Slot(1)),
            again: false,
            apply,
        };
        let asked = take_up(chapter(Some(vec!["story.pack".to_owned()])));
        assert_eq!(asked, None, "the set is applied first");
        let answer = loop {
            if let Some(answer) = poll_apply() {
                break answer;
            }
            std::thread::yield_now();
        };
        assert_eq!(answer, Ok(()));
        assert_eq!(read_set(), Ok(vec!["story.pack".to_owned()]), "written for the next run");
        let next = NEXT_RUN.lock().unwrap().take().expect("a new run is asked for");
        let tail = ["--chapter", "trunks", "--chapter-from", "2"].map(OsString::from);
        assert_eq!(next[next.len() - 4..], tail, "straight into the chapter");
        // With the set in use already, the chapter restarts at once.
        assert_eq!(take_up(chapter(None)), Some(Ok(())));
        assert!(NEXT_RUN.lock().unwrap().take().is_some());
        // A set the checks refuse starts nothing, and says why.
        assert_eq!(take_up(chapter(Some(vec!["gone.pack".to_owned()]))), None);
        let answer = loop {
            if let Some(answer) = poll_apply() {
                break answer;
            }
            std::thread::yield_now();
        };
        assert!(answer.is_err_and(|why| why.contains("gone.pack")));
        assert!(NEXT_RUN.lock().unwrap().is_none());
        paths::set_persistent(false);
        configure(Catalog::default(), &[]);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn the_line_of_an_installed_pack_says_the_next_press() {
        let mut info = PackInfo { name: "Story".to_owned(), ..PackInfo::default() };
        assert_eq!(installed_line(&info), "Story is installed and on: X applies it.");
        info.chapters = vec![ChapterInfo::default()];
        assert_eq!(installed_line(&info), "Story is installed: A on its chapter plays it.");
        info.refusal = Some("made for another ROM".to_owned());
        assert_eq!(installed_line(&info), "Story is installed, but cannot be used.");
    }

    #[test]
    fn a_later_run_has_its_own_list_of_data_packs() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let list = |playing: Option<&str>| Catalog {
            playing: playing.map(str::to_owned),
            ..Catalog::default()
        };
        configure(list(None), &[1]);
        configure(list(Some("The Androids")), &[2]);
        assert_eq!(catalog().playing.as_deref(), Some("The Androids"));
        assert_eq!(rom(), [2]);
        configure(Catalog::default(), &[]);
    }

    /// A pack folder under `mods` with the id, for `rom` (or for another ROM when `game` is given).
    fn write_pack(mods: &Path, folder: &str, id: &str, game: &str) {
        let dir = mods.join(folder);
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = format!(
            "[pack]\nid = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\ngame = \"{game}\"\n\
             author = \"A player\"\ndescription = \"Does nothing.\"\n"
        );
        std::fs::write(dir.join("pack.toml"), manifest).unwrap();
    }

    #[test]
    fn install_a_pack_copies_a_pack_file_into_the_mods_folder_and_refuses_other_files() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let source = data.path().join("source");
        write_pack(&source, "kk", "kk.pack", "00000000");
        let pack = ssd_mod::Pack::from_dir(&source.join("kk")).unwrap();
        let file = data.path().join("Download").join("kk.ssdpack");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        pack.write_zip(&file).unwrap();
        let info = install_from(&file.to_string_lossy(), &[]).unwrap();
        assert_eq!((info.id.as_str(), info.on), ("kk.pack", false));
        assert!(mods_dir().join("kk.pack.ssdpack").is_file(), "copied under the pack's id");
        assert!(!mods_dir().join("install.tmp").exists(), "no copy is left over");
        let other = data.path().join("Download").join("photo.jpg");
        std::fs::write(&other, b"not a zip").unwrap();
        let refused = install_from(&other.to_string_lossy(), &[]).unwrap_err();
        assert!(refused.contains("not a data pack"), "{refused}");
        assert!(!mods_dir().join("install.tmp").exists());
    }

    #[test]
    fn apply_works_off_the_window_s_thread_and_says_why_a_set_is_refused() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        assert_eq!((busy(), poll_apply()), (None, None));
        start_apply(vec!["not.there".to_owned()], Request::Main);
        assert_eq!(busy(), Some("Applying..."), "until the answer is taken");
        let answer = loop {
            if let Some(answer) = poll_apply() {
                break answer;
            }
            std::thread::yield_now();
        };
        let refused = answer.unwrap_err();
        assert!(refused.contains("not.there"), "{refused}");
        assert_eq!(busy(), None);
        assert!(!set_path().exists(), "a refused set is not written");
    }

    #[test]
    fn a_zipped_music_pack_is_a_pack_of_the_list_and_its_tracks_are_unpacked() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let rom = vec![0_u8; ssd_mod::ROM_LEN];
        let source = data.path().join("source");
        write_pack(&source, "music", "music.test", &format!("{:08X}", ssd_rom::crc32(&rom)));
        let manifest = source.join("music").join("pack.toml");
        let mut text = std::fs::read_to_string(&manifest).unwrap();
        text.push_str(
            "[[track]]
theme = \"boss\"
file = \"boss.ogg\"
",
        );
        std::fs::write(&manifest, text).unwrap();
        let tone = crate::music::tests::tone(16_000, &[(440.0, 200)]);
        std::fs::write(source.join("music").join("boss.ogg"), &tone).unwrap();
        let file = data.path().join("music.test.ssdpack");
        ssd_mod::Pack::from_dir(&source.join("music")).unwrap().write_zip(&file).unwrap();

        let pack = ssd_mod::Pack::open(&file).unwrap();
        let info = pack_info(&rom, &file, &pack);
        assert_eq!((info.id.as_str(), info.refusal), ("music.test", None));
        let folder = unpacked(&file, &pack).unwrap();
        assert_eq!(std::fs::read(folder.join("boss.ogg")).unwrap(), tone);
        let library = crate::music::Library::new([(folder.as_path(), &pack.manifest)]);
        assert_eq!(library.mask(), 1 << (ssd_mod::music::code("boss").unwrap() - 1));
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_zipped_pack_is_unpacked_once_into_the_cache() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let source = data.path().join("source");
        write_pack(&source, "art", "art.pack", "00000000");
        std::fs::create_dir_all(source.join("art/art/hd")).unwrap();
        std::fs::write(source.join("art/art/hd/pose.png"), b"picture").unwrap();
        let pack = ssd_mod::Pack::from_dir(&source.join("art")).unwrap();
        // The zip with the picture beside the manifest, as a player's `.ssdpack` holds it.
        let zip_path = data.path().join("art.ssdpack");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&zip_path).unwrap());
        for (name, bytes) in [
            ("pack.toml", std::fs::read(source.join("art/pack.toml")).unwrap()),
            ("art/hd/pose.png", b"picture".to_vec()),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut zip, &bytes).unwrap();
        }
        zip.finish().unwrap();
        let dir = unpacked(&zip_path, &pack).unwrap();
        assert_eq!(std::fs::read(dir.join("art/hd/pose.png")).unwrap(), b"picture");
        std::fs::remove_file(dir.join("art/hd/pose.png")).unwrap();
        assert_eq!(unpacked(&zip_path, &pack).unwrap(), dir, "the second run finds it unpacked");
        assert!(!dir.join("art/hd/pose.png").exists(), "and does not unpack it again");
    }

    #[test]
    fn an_unpack_cut_short_is_done_again_and_leaves_nothing_to_trust() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let source = data.path().join("source");
        write_pack(&source, "art", "art.pack", "00000000");
        let pack = ssd_mod::Pack::from_dir(&source.join("art")).unwrap();
        let zip = data.path().join("art.ssdpack");
        pack.write_zip(&zip).unwrap();
        let size = std::fs::metadata(&zip).unwrap().len();
        let cache = data.path().join("cache").join("mods");
        let dir = cache.join(format!("art.pack-1.0.0-{size}"));
        let part = cache.join(format!("art.pack-1.0.0-{size}.part"));
        // What a killed run leaves: files of it in both places, and no marker.
        for left in [&dir, &part] {
            std::fs::create_dir_all(left).unwrap();
            std::fs::write(left.join("half.png"), b"ha").unwrap();
        }
        assert_eq!(unpacked(&zip, &pack).unwrap(), dir);
        assert!(dir.join("pack.toml").is_file() && dir.join(UNPACKED).is_file());
        assert!(!dir.join("half.png").exists() && !part.exists(), "nothing of the old run");
        // An unpack that fails leaves neither folder.
        std::fs::remove_dir_all(&dir).unwrap();
        std::fs::write(&zip, vec![0_u8; usize::try_from(size).unwrap()]).unwrap();
        assert!(unpacked(&zip, &pack).is_err());
        assert!(!dir.exists() && !part.exists());
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn an_accepted_check_is_remembered_until_the_pack_changes() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let rom = vec![0_u8; ssd_mod::ROM_LEN];
        let source = data.path().join("source");
        write_pack(&source, "a", "a.pack", &format!("{:08X}", ssd_rom::crc32(&rom)));
        let pack = ssd_mod::Pack::from_dir(&source.join("a")).unwrap();
        let zip = [data.path().join("a.ssdpack")];
        pack.write_zip(&zip[0]).unwrap();
        let checked = data.path().join("cache").join("checked");
        let packs = std::slice::from_ref(&pack);
        assert!(check_set(&rom, &zip, packs, None).is_ok());
        assert!(!checked.exists(), "a run that does not persist remembers nothing");
        paths::set_persistent(true);
        assert!(check_set(&rom, &zip, packs, None).is_ok());
        assert_eq!(std::fs::read_dir(&checked).unwrap().count(), 1);
        // Remembered: the same file is not checked again (a pack in memory that would be refused passes).
        write_pack(&source, "bad", "a.pack", "00000001");
        let bad = ssd_mod::Pack::from_dir(&source.join("bad")).unwrap();
        let refused = std::slice::from_ref(&bad);
        assert!(check_set(&rom, &zip, refused, None).is_ok());
        // Another chapter, another ROM or a file written again is checked.
        assert!(check_set(&rom, &zip, refused, Some("c1")).is_err());
        assert!(check_set(&vec![1_u8; ssd_mod::ROM_LEN], &zip, packs, None).is_err());
        bad.write_zip(&zip[0]).unwrap();
        let written = std::fs::File::options().write(true).open(&zip[0]).unwrap();
        written.set_modified(std::time::SystemTime::UNIX_EPOCH).unwrap();
        assert!(check_set(&rom, &zip, refused, None).is_err());
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_pack_is_installed_once_on_or_off_and_its_old_files_go() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let rom = vec![0_u8; ssd_mod::ROM_LEN];
        let game = format!("{:08X}", ssd_rom::crc32(&rom));
        let source = data.path().join("source");
        write_pack(&source, "a", "a.pack", &game);
        std::fs::create_dir_all(mods_dir()).unwrap();
        let zip = mods_dir().join("a.pack.ssdpack");
        ssd_mod::Pack::from_dir(&source.join("a")).unwrap().write_zip(&zip).unwrap();
        let cache = installed_cache();
        std::fs::create_dir_all(cache.join("a.pack-0.9.0-5")).unwrap();
        std::fs::create_dir_all(cache.join("gone.pack-1.0.0-5.part")).unwrap();
        paths::set_persistent(true);
        // Dropped in the folder and not enabled: installed all the same.
        clean_cache(&[]);
        install_all(&rom);
        let dir = cache.join(format!("a.pack-1.0.0-{}", std::fs::metadata(&zip).unwrap().len()));
        let marker = dir.join(UNPACKED);
        assert!(marker.is_file());
        let names: Vec<_> = std::fs::read_dir(&cache).unwrap().flatten().collect();
        assert_eq!(names.len(), 1, "the old version and the cut unpack are gone");
        // The next start installs nothing and keeps what is there.
        std::fs::write(dir.join("kept"), b"").unwrap();
        clean_cache(&[]);
        install_all(&rom);
        assert!(dir.join("kept").is_file());
        let checked = data.path().join("cache").join("checked");
        assert_eq!(std::fs::read_dir(&checked).unwrap().count(), 1);
        // Removed from the folder: its files go.
        std::fs::remove_file(&zip).unwrap();
        clean_cache(&[]);
        assert!(!dir.exists());
        assert_eq!(std::fs::read_dir(&checked).unwrap().count(), 0);
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn uninstall_removes_the_zip_the_installed_files_and_the_set_entry_and_keeps_the_saves() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let rom = vec![0_u8; ssd_mod::ROM_LEN];
        let game = format!("{:08X}", ssd_rom::crc32(&rom));
        let source = data.path().join("source");
        write_pack(&source, "a", "a.pack", &game);
        write_pack(&source, "b", "b.pack", &game);
        std::fs::create_dir_all(mods_dir()).unwrap();
        for (folder, id) in [("a", "a.pack"), ("b", "b.pack")] {
            ssd_mod::Pack::from_dir(&source.join(folder))
                .unwrap()
                .write_zip(&mods_dir().join(format!("{id}.ssdpack")))
                .unwrap();
        }
        std::fs::write(mods_dir().join("broken.ssdpack"), b"not a zip").unwrap();
        let save = paths::saves_dir().join("chapters").join("one").join("ssd.sav");
        std::fs::create_dir_all(save.parent().unwrap()).unwrap();
        std::fs::write(&save, b"save").unwrap();
        paths::set_persistent(true);
        write_set(&["a.pack".to_owned(), "b.pack".to_owned()]).unwrap();
        install_all(&rom);
        let installed = |id: &str| {
            std::fs::read_dir(installed_cache())
                .unwrap()
                .flatten()
                .any(|entry| entry.file_name().to_string_lossy().starts_with(id))
        };
        assert!(installed("a.pack") && installed("b.pack"));

        let gone = uninstall("a.pack", "A", false).unwrap();
        assert_eq!(gone.off, Vec::<String>::new());
        assert!(!mods_dir().join("a.pack.ssdpack").exists());
        assert!(!installed("a.pack") && installed("b.pack"));
        assert_eq!(read_set().unwrap(), ["b.pack"]);
        assert!(save.is_file());
        // Loaded by the run: its installed files wait for the next start.
        uninstall("b.pack", "B", true).unwrap();
        assert!(installed("b.pack") && read_set().unwrap().is_empty());
        clean_cache(&[]);
        // The broken file keeps the cache from telling whose folder is whose, until it goes too.
        uninstall("", "broken.ssdpack", false).unwrap();
        clean_cache(&[]);
        assert!(!installed("b.pack"));
        assert!(uninstall("a.pack", "A", false).is_err(), "not there any more");
        // A folder pack is not removed.
        write_pack(&mods_dir(), "dev", "dev.pack", &game);
        assert!(uninstall("dev.pack", "Dev", false).is_err());
        assert!(mods_dir().join("dev").is_dir());
        paths::set_persistent(false);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn the_set_file_names_the_packs_in_order_and_a_missing_pack_is_named() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let rom = vec![0_u8; ssd_mod::ROM_LEN];
        let game = format!("{:08X}", ssd_rom::crc32(&rom));
        write_pack(&mods_dir(), "alpha", "alpha.pack", &game);
        assert_eq!(read_set(), Ok(Vec::new()), "no file: none enabled");
        paths::set_persistent(true);
        write_set(&["alpha.pack".to_owned()]).unwrap();
        paths::set_persistent(false);
        assert_eq!(read_set(), Ok(vec!["alpha.pack".to_owned()]));
        assert_eq!(set_found(), Ok((vec![mods_dir().join("alpha")], Vec::new())));
        assert_eq!(
            resolve(&["gone.pack".to_owned()]),
            Err("mods.toml enables `gone.pack`, which is not in the mods folder".to_owned())
        );
        assert!(check(&[mods_dir().join("alpha")], &rom).is_ok());
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn the_list_checks_each_installed_pack_and_names_a_refusal_in_plain_words() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let rom = vec![0_u8; ssd_mod::ROM_LEN];
        let game = format!("{:08X}", ssd_rom::crc32(&rom));
        write_pack(&mods_dir(), "good", "good.pack", &game);
        write_pack(&mods_dir(), "old", "old.pack", "00000001");
        // An entry limited to a chapter of another pack is the set's business, not a fault of this pack alone.
        write_pack(&mods_dir(), "scoped", "scoped.pack", &game);
        let manifest = mods_dir().join("scoped").join("pack.toml");
        let mut text = std::fs::read_to_string(&manifest).unwrap();
        text.push_str(
            "[[feature]]\nname = \"ssj_kaioken\"\nmax_factor = 10\nhp_cost_percent = 10\nchapters = [\"elsewhere\"]\n",
        );
        std::fs::write(&manifest, text).unwrap();
        let catalog = build(&rom, &[], None, Some("The Androids".to_owned()));
        assert_eq!(catalog.playing.as_deref(), Some("The Androids"));
        let good = catalog.packs.iter().find(|p| p.id == "good.pack").expect("the good pack");
        assert_eq!(
            (good.refusal.clone(), good.on, good.author.as_str()),
            (None, false, "A player")
        );
        assert_eq!((good.needs.as_str(), good.description.as_str()), ("nothing", "Does nothing."));
        let old = catalog.packs.iter().find(|p| p.id == "old.pack").expect("the old pack");
        assert_eq!(
            old.refusal.as_deref(),
            Some(
                format!("This pack was made for another ROM (CRC 00000001). Your game is {game}.")
                    .as_str()
            )
        );
        let scoped = catalog.packs.iter().find(|p| p.id == "scoped.pack").expect("the scoped pack");
        assert_eq!(scoped.refusal, None);
        // The pack of the set comes first, and is on.
        let applied =
            [(mods_dir().join("good"), ssd_mod::Pack::open(&mods_dir().join("good")).unwrap())];
        let catalog = build(&rom, &applied, None, None);
        assert_eq!(catalog.packs[0].id, "good.pack");
        assert!(catalog.packs[0].on, "the set's pack is on");
        assert!(!catalog.packs[1].on);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_pack_made_for_another_rom_is_named_in_plain_words() {
        let error = ssd_mod::PackError::GameMismatch {
            pack: "old".to_owned(),
            game: "1A2B3C4D".to_owned(),
            rom: 0xA8CF_4F2A,
        };
        assert_eq!(
            plain(&error),
            "This pack was made for another ROM (CRC 1A2B3C4D). Your game is A8CF4F2A."
        );
    }

    /// A pack zip at `file`: the pack `id` at `version`, for the ROM `game`, with `more` in its manifest.
    fn zip_pack(source: &Path, file: &Path, id: &str, version: &str, game: &str, more: &str) {
        write_pack(source, id, id, game);
        let manifest = source.join(id).join("pack.toml");
        let text = std::fs::read_to_string(&manifest).unwrap().replace("1.0.0", version);
        std::fs::write(&manifest, format!("{text}{more}")).unwrap();
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        ssd_mod::Pack::from_dir(&source.join(id)).unwrap().write_zip(file).unwrap();
    }

    fn zips_in_mods() -> Vec<String> {
        ssd_mod::set::installed(&mods_dir())
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect()
    }

    #[test]
    fn two_files_of_one_pack_are_one_pack_and_the_later_version_is_it() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let rom = vec![0_u8; ssd_mod::ROM_LEN];
        let game = format!("{:08X}", ssd_rom::crc32(&rom));
        let source = data.path().join("source");
        // As a browser names a download: the old file sorts first.
        zip_pack(&source, &mods_dir().join("a.ssdpack"), "up.pack", "1.9.0", &game, "");
        zip_pack(&source, &mods_dir().join("b (1).ssdpack"), "up.pack", "1.10.0", &game, "");
        assert_eq!(resolve(&["up.pack".to_owned()]).unwrap(), [mods_dir().join("b (1).ssdpack")]);
        let lines = build(&rom, &[], None, None).packs;
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert_eq!(lines[0].version, "1.10.0");
        // An install leaves the one file of its pack, whatever the others were called.
        let file = data.path().join("Download").join("new.ssdpack");
        zip_pack(&source, &file, "up.pack", "1.11.0", &game, "");
        assert_eq!(install_from(&file.to_string_lossy(), &rom).unwrap().version, "1.11.0");
        assert_eq!(zips_in_mods(), ["up.pack.ssdpack"]);
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn an_install_that_fails_keeps_the_installed_pack_and_leaves_nothing() {
        let _guard = paths::ENV_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let data = tempfile::tempdir().unwrap();
        // SAFETY: serialised by ENV_LOCK.
        unsafe { std::env::set_var("SSD_DATA_DIR", data.path()) };
        let rom = vec![0_u8; ssd_mod::ROM_LEN];
        let game = format!("{:08X}", ssd_rom::crc32(&rom));
        let source = data.path().join("source");
        let installed = mods_dir().join("up.pack.ssdpack");
        zip_pack(&source, &installed, "up.pack", "1.0.0", &game, "");
        let before = std::fs::read(&installed).unwrap();
        let file = data.path().join("Download").join("new.ssdpack");
        // Refused: made for another ROM.
        zip_pack(&source, &file, "up.pack", "2.0.0", "00000001", "");
        let why = install_from(&file.to_string_lossy(), &rom).unwrap_err();
        assert!(why.contains("another ROM") && why.contains("stays"), "{why}");
        // For a later game.
        std::fs::remove_dir_all(source.join("up.pack")).unwrap();
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&file).unwrap());
        zip.start_file("pack.toml", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut zip, b"[pack]\nneeds_game = \"99.0.0\"\n").unwrap();
        zip.finish().unwrap();
        let why = install_from(&file.to_string_lossy(), &rom).unwrap_err();
        assert!(why.contains("update the game") && !why.contains("not a data pack"), "{why}");
        assert_eq!(std::fs::read(&installed).unwrap(), before);
        let left: Vec<_> = std::fs::read_dir(mods_dir()).unwrap().flatten().collect();
        assert_eq!(left.len(), 1, "{left:?}");
        // What a run cut short left goes at the next start.
        std::fs::write(mods_dir().join("install.tmp"), b"half").unwrap();
        std::fs::create_dir_all(mods_dir().join("staging")).unwrap();
        std::fs::write(mods_dir().join("staging").join("up.pack.ssdpack"), b"half").unwrap();
        clean_cache(&[]);
        assert!(!mods_dir().join("install.tmp").exists() && !mods_dir().join("staging").exists());
        unsafe { std::env::remove_var("SSD_DATA_DIR") };
    }

    #[test]
    fn a_file_that_unpacks_past_its_room_is_refused() {
        let mut left = 10;
        let mut out = Vec::new();
        copy_within(&b"abcdef"[..], &mut out, 8, &mut left).unwrap();
        assert_eq!((out.as_slice(), left), (&b"abcdef"[..], 4));
        assert!(copy_within(&b"abcdef"[..], &mut out, 8, &mut left).is_err(), "no room");
        assert!(copy_within(&b"abcdef"[..], &mut out, 3, &mut 100).is_err(), "too large");
    }
}
