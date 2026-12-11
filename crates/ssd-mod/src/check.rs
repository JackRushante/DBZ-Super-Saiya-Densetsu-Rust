//! The checks of a set of packs against the ROM. Every refusal is collected: a set is
//! either accepted, or refused with the whole list of what is wrong with it.

use crate::chapter;
use crate::derive::{self, MAP_ART_TILE};
use crate::feature;
use crate::image::{self, ROM_LEN};
use crate::loot;
use crate::manifest::{Manifest, Version, valid_id};
use crate::map::{self, MapError};
use crate::shop::{MAX_STOCK, MIN_STOCK, Shop};
use crate::tables;
use crate::{Family, Pack, PackError, applies, overlaps};
use std::collections::{BTreeMap, HashSet};

/// The largest file a pack may carry: 32 768 bytes.
pub const MAX_FILE_LEN: usize = 0x8000;
/// The most a Tiled map file (`.tmj`) of a pack may hold: it is the author's text, every new block lists its 256
/// metatiles by name, so a varied town needs far more than one bank of text. What the map compiles to has its own limits
/// (a bank for the grid and the definitions).
pub const MAX_MAP_FILE_LEN: usize = 0x10_0000;
/// The length of a run of ROM bytes a pack file may not hold (the same scan as `publish-check`).
pub const RUN_LEN: usize = 16;

/// What [`check_set`] allows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CheckOptions {
    /// Lets a file hold runs of the ROM's bytes. Only for a local build, whose output is never
    /// tracked; the default refuses them.
    pub allow_rom_bytes: bool,
    /// The chapter session whose data must fit the image; `None` for the main story. Every other check reads every
    /// entry, whatever its scope.
    pub chapter: Option<String>,
}

/// An entry that fills a slot: its pack (the place in the set, and the id) and its scope.
type Filler<'a> = (usize, &'a str, Vec<String>);

/// What fills each slot so far.
#[derive(Default)]
struct Slots<'a>(BTreeMap<(Family, u16), Vec<Filler<'a>>>);

/// The objects of the game's own tables: ids 0 to 39.
const GAME_OBJECTS: u8 = loot::GAME_OBJECTS;
/// The face the original's shop window shows (the `{portrait:74}` of its messages).
const ORIGINAL_SHOP_PORTRAIT: u8 = 0x74;

/// The packs that give each object's pose variant for each condition so far, each with the scope of its entry.
type Variants<'a> = BTreeMap<(&'a str, &'a str), Vec<(&'a str, &'a [String])>>;

impl<'a> Slots<'a> {
    /// Fills a slot for the sessions of `scope`. Refused: an entry of the same pack, or of another pack, that fills the
    /// slot in one of those sessions already. But a pack's feature limited to chapters and another pack's global one do
    /// not collide: in those chapters the limited one replaces the global one ([`crate::image::build`]).
    fn fill(
        &mut self,
        (family, slot): (Family, u16),
        (index, pack): (usize, &'a str),
        scope: &[String],
        errors: &mut Vec<PackError>,
    ) {
        let filled = self.0.entry((family, slot)).or_default();
        let replaces = |at: usize, earlier: &[String]| {
            family == Family::Feature && at != index && earlier.is_empty() != scope.is_empty()
        };
        let shared = || {
            filled
                .iter()
                .filter(|(at, _, earlier)| overlaps(earlier, scope) && !replaces(*at, earlier))
        };
        if shared().any(|(at, _, _)| *at == index) {
            errors.push(PackError::DuplicateEntry { pack: pack.to_owned(), family, id: slot });
        } else if let Some(&(_, first, _)) = shared().find(|(_, first, _)| *first != pack) {
            errors.push(PackError::Collision {
                family,
                id: slot,
                first: first.to_owned(),
                second: pack.to_owned(),
            });
        }
        filled.push((index, pack, scope.to_vec()));
    }

    /// Whether an entry fills `slot` in the sessions of `chapter`.
    fn filled_in(&self, slot: (Family, u16), chapter: &str) -> bool {
        self.0
            .get(&slot)
            .is_some_and(|filled| filled.iter().any(|(_, _, scope)| applies(scope, Some(chapter))))
    }
}

/// The most props of one map, and the longest side of a prop's picture (in its own pixels: 512 game pixels).
const MAX_MAP_PROPS: usize = 64;
const MAX_PROP_SIDE: usize = 2048;

/// The props of a pack's maps: each on a map of the pack that has HD art, its picture in the pack and of a prop's size (its
/// header says), its place inside the map, and its conditions flags.
fn check_map_props(pack: &Pack) -> Vec<PackError> {
    let id = pack.manifest.pack.id.as_str();
    let mut errors = Vec::new();
    for (index, entry) in pack.manifest.map_prop.iter().enumerate() {
        let refused = |detail: String| PackError::Art {
            pack: id.to_owned(),
            file: entry.file.clone(),
            detail,
        };
        let before = pack.manifest.map_prop[..index].iter().filter(|e| e.map == entry.map).count();
        if before == MAX_MAP_PROPS {
            errors.push(refused(format!("map {} has more than {MAX_MAP_PROPS} props", entry.map)));
        }
        if let Err(problem) = crate::trigger::flag_conditions(&entry.when) {
            errors.push(refused(problem));
        }
        let Some(map) = pack.scoped_map(entry.map, &entry.chapters) else {
            errors.push(refused(format!("map {} has no [[map]] entry in this pack", entry.map)));
            continue;
        };
        let drawn = |art: &crate::MapArtEntry| {
            art.map == entry.map && overlaps(&art.chapters, &entry.chapters)
        };
        if !pack.manifest.map_art.iter().any(drawn) {
            errors.push(refused(format!(
                "map {} has no [[map_art]]: a prop is drawn on the map's HD art",
                entry.map
            )));
        }
        // (a map that does not read is refused by its own entry)
        if let Ok(Some(read)) = pack.map(map) {
            let size = [u32::from(read.width) * 256, u32::from(read.height) * 256];
            let [x, y] = entry.at.map(u32::from);
            if x > size[0] || y > size[1] {
                errors.push(refused(format!(
                    "at [{x}, {y}] is outside the map's {} x {} pixels",
                    size[0], size[1]
                )));
            }
        }
        let Some(head) = pack.picture_head(&entry.file) else {
            errors.push(PackError::MissingFile { pack: id.to_owned(), file: entry.file.clone() });
            continue;
        };
        match derive::picture_size(head) {
            Ok((width, height))
                if [width, height].iter().all(|&side| {
                    side > 0 && side <= MAX_PROP_SIDE && side % derive::SCALE == 0
                }) => {}
            Ok((width, height)) => errors.push(refused(format!(
                "the picture is {width} x {height} pixels: a prop's sides are multiples of {} up to {MAX_PROP_SIDE}",
                derive::SCALE
            ))),
            Err(error) => errors.push(refused(error.to_string())),
        }
    }
    errors
}

/// The entries of a manifest that a scope limits, each with the name a refusal gives it and its scope.
fn scoped_entries(manifest: &Manifest) -> impl Iterator<Item = (String, &[String])> {
    let named = |table: &str, name: &str| format!("the [[{table}]] entry `{name}`");
    let tables = manifest.tables.iter().map(move |e| (named("tables", &e.file), &e.chapters[..]));
    let messages =
        manifest.messages.iter().map(move |e| (named("messages", &e.file), &e.chapters[..]));
    let map_art =
        manifest.map_art.iter().map(move |e| (named("map_art", &e.tiles), &e.chapters[..]));
    let face = manifest.face.iter().map(move |e| (named("face", &e.hd), &e.chapters[..]));
    let feature =
        manifest.feature.iter().map(move |e| (named("feature", &e.name), &e.chapters[..]));
    let pose = manifest
        .pose_variant
        .iter()
        .map(move |e| (named("pose_variant", &e.file), &e.chapters[..]));
    let prop = manifest.map_prop.iter().map(move |e| (named("map_prop", &e.file), &e.chapters[..]));
    let still = manifest.still.iter().map(move |e| (named("still", &e.file), &e.chapters[..]));
    let battle = manifest.battle_background.iter().map(move |e| {
        let name = e.file.as_deref().or(e.replaces.as_deref()).unwrap_or("like");
        (named("battle_background", name), &e.chapters[..])
    });
    let scene = manifest.scene.iter().map(move |e| (named("scene", &e.file), &e.chapters[..]));
    let map = manifest.map.iter().map(move |e| (named("map", &e.file), &e.chapters[..]));
    let triggers =
        manifest.triggers.iter().map(move |e| (named("triggers", &e.file), &e.chapters[..]));
    let themes = manifest.themes.iter().map(move |e| (named("themes", &e.file), &e.chapters[..]));
    let first = tables.chain(messages).chain(map_art).chain(face).chain(feature).chain(pose);
    first
        .chain(prop)
        .chain(still)
        .chain(battle)
        .chain(scene)
        .chain(map)
        .chain(triggers)
        .chain(themes)
}

/// Checks `packs` for the ROM `rom`: the ids and versions, the game's CRC32, the file sizes, the
/// slots (within a pack and across packs), the dependencies and their cycles, the ROM bytes in the
/// files in memory (unless `options` allows them; [`art_rom_bytes`] looks at the pictures left in the packs) and
/// whether the data fits the banks and the directory. No pixel of the pictures left in a pack is read, so that a pack
/// with hundreds of megabytes of them is checked at once.
///
/// # Errors
///
/// Every refusal found, in the order the checks run: the ROM's size, then per pack (in the given
/// order) its identity, files and entries, then the set (duplicate ids, collisions, dependencies,
/// cycles), the ROM bytes, and the fit.
pub fn check_set(rom: &[u8], packs: &[Pack], options: CheckOptions) -> Result<(), Vec<PackError>> {
    let mut errors = Vec::new();
    if rom.len() != ROM_LEN {
        errors.push(PackError::RomSize { len: rom.len() });
    }
    let rom_crc32 = ssd_rom::crc32(rom);
    let mut first_by_id: BTreeMap<&str, usize> = BTreeMap::new();
    let mut slots = Slots::default();
    let mut variants = Variants::new();
    let mut all_chapters: Vec<(String, String, chapter::Chapter)> = Vec::new();
    // The zones of the pack maps, checked against the groups of the whole set after the packs.
    let mut zones: Vec<(&str, &str, usize, u8)> = Vec::new();
    for (index, pack) in packs.iter().enumerate() {
        let info = &pack.manifest.pack;
        let id = info.id.as_str();
        if !valid_id(id) {
            errors.push(PackError::BadId { pack: id.to_owned(), id: id.to_owned() });
        }
        if first_by_id.insert(id, index).is_some() {
            errors.push(PackError::DuplicateId { id: id.to_owned() });
        }
        if Version::parse(&info.version).is_none() {
            errors.push(PackError::BadVersion { pack: id.to_owned(), text: info.version.clone() });
        }
        if u32::from_str_radix(&info.game, 16).ok() != Some(rom_crc32) {
            errors.push(PackError::GameMismatch {
                pack: id.to_owned(),
                game: info.game.clone(),
                rom: rom_crc32,
            });
        }
        for dependency in &pack.manifest.depends {
            if !valid_id(&dependency.id) {
                errors.push(PackError::BadId { pack: id.to_owned(), id: dependency.id.clone() });
            }
            if Version::parse(&dependency.version).is_none() {
                errors.push(PackError::BadVersion {
                    pack: id.to_owned(),
                    text: dependency.version.clone(),
                });
            }
        }
        // The slots of the pack: its data entries, then its scenes (the `script` family), each with its scope.
        let mut entries: Vec<(Family, u16, &str, &[String])> = Vec::new();
        for entry in &pack.manifest.data {
            match Family::from_name(&entry.family) {
                Some(family) if family.is_text() => errors.push(PackError::TextFamily {
                    pack: id.to_owned(),
                    family: entry.family.clone(),
                }),
                Some(family) => entries.push((family, entry.id, entry.file.as_str(), &[])),
                None => errors.push(PackError::UnknownFamily {
                    pack: id.to_owned(),
                    family: entry.family.clone(),
                }),
            }
        }
        for entry in &pack.manifest.scene {
            // The game keeps the scene id in one byte (`$01D8`): a larger id would load and never start.
            if entry.id > 0xFF {
                errors.push(PackError::Manifest {
                    path: format!("{id}: {}", entry.file),
                    message: format!(
                        "scene id {} is over 255, the largest scene id the game can start",
                        entry.id
                    ),
                });
                continue;
            }
            entries.push((Family::Script, entry.id, entry.file.as_str(), &entry.chapters));
        }
        // The maps: each `[[map]]` fills the map slot of its id (its four families, one slot) in the sessions of its scope.
        for entry in &pack.manifest.map {
            entries.push((
                Family::MapHeader,
                u16::from(entry.id),
                entry.file.as_str(),
                &entry.chapters,
            ));
        }
        let owner = (index, id);
        for (family, slot, file, scope) in entries {
            match pack.files.get(file) {
                None => errors
                    .push(PackError::MissingFile { pack: id.to_owned(), file: file.to_owned() }),
                Some(bytes)
                    if bytes.len()
                        > if family == Family::MapHeader {
                            MAX_MAP_FILE_LEN
                        } else {
                            MAX_FILE_LEN
                        } =>
                {
                    errors.push(PackError::FileTooLarge {
                        pack: id.to_owned(),
                        file: file.to_owned(),
                        len: bytes.len(),
                        limit: if family == Family::MapHeader {
                            MAX_MAP_FILE_LEN
                        } else {
                            MAX_FILE_LEN
                        },
                    });
                }
                Some(_) => {}
            }
            slots.fill((family, slot), owner, scope, &mut errors);
        }
        for entry in &pack.manifest.scene {
            if let Err(error) = pack.scene(entry) {
                errors.push(error);
            }
        }
        for entry in &pack.manifest.map {
            match pack.map(entry) {
                Ok(Some(map)) => {
                    zones.extend(map.zones.iter().enumerate().flat_map(|(index, zone)| {
                        // Each group of the zone once.
                        let mut groups = zone.groups.to_vec();
                        groups.sort_unstable();
                        groups.dedup();
                        groups.into_iter().map(move |group| (id, entry.file.as_str(), index, group))
                    }));
                }
                Ok(None) => {}
                Err(error) => errors.push(error),
            }
        }
        // The messages: each message fills its message slot, like a data entry (the strings are placed by the image).
        for entry in &pack.manifest.messages {
            match pack.messages(entry) {
                Ok(None) => errors
                    .push(PackError::MissingFile { pack: id.to_owned(), file: entry.file.clone() }),
                Ok(Some(messages)) => {
                    for message in messages {
                        let slot = (Family::Message, message.id);
                        slots.fill(slot, owner, &entry.chapters, &mut errors);
                    }
                }
                Err(error) => errors.push(error),
            }
        }
        // The triggers: each file is read and checked; the set's triggers are counted by the fit.
        for entry in &pack.manifest.triggers {
            match pack.triggers(entry) {
                Ok(None) => errors
                    .push(PackError::MissingFile { pack: id.to_owned(), file: entry.file.clone() }),
                Ok(Some(_)) => {}
                Err(error) => errors.push(error),
            }
            if let Err(error) = pack.doors(entry) {
                errors.push(error);
            }
            if let Err(error) = pack.shops(entry) {
                errors.push(error);
            }
            if let Err(error) = pack.capsule(entry) {
                errors.push(error);
            }
            if let Err(error) = pack.ladders(entry) {
                errors.push(error);
            }
        }
        // The tables: each file is compiled, and each slot it fills is counted like a data slot (a unit, a group, a level cap...).
        for entry in &pack.manifest.tables {
            match pack.tables(entry) {
                Ok(None) => errors
                    .push(PackError::MissingFile { pack: id.to_owned(), file: entry.file.clone() }),
                Ok(Some(items)) => {
                    for item in items {
                        let slot = (item.family, item.id);
                        slots.fill(slot, owner, &entry.chapters, &mut errors);
                    }
                }
                Err(error) => errors.push(error),
            }
        }
        // The features: each `[[feature]]` is a slot of the feature family, numbered by the feature; a name the game does not have,
        // or a parameter that is wrong, is refused. Two packs that enable one feature collide like two data entries.
        match pack.check_features() {
            Ok(()) => {
                for entry in &pack.manifest.feature {
                    for item in feature::compile(std::slice::from_ref(entry)).unwrap_or_default() {
                        slots.fill((item.family, item.id), owner, &entry.chapters, &mut errors);
                    }
                }
            }
            Err(error) => errors.push(error),
        }
        // The chapters: each file is read and checked; the set's chapters are checked together after the packs (an id given twice,
        // a map of the set).
        for entry in &pack.manifest.chapters {
            match pack.chapters(entry) {
                Ok(None) => errors
                    .push(PackError::MissingFile { pack: id.to_owned(), file: entry.file.clone() }),
                Ok(Some(chapters)) => {
                    all_chapters.extend(
                        chapters.into_iter().map(|one| (id.to_owned(), entry.file.clone(), one)),
                    );
                }
                Err(error) => errors.push(error),
            }
        }
        // The faces: each is a slot of the face family (like a data entry), and its picture must derive (the derivation
        // of the image names the picture and what is wrong with it).
        for entry in &pack.manifest.face {
            let slot = (Family::Face, u16::from(entry.id));
            slots.fill(slot, owner, &entry.chapters, &mut errors);
            if !pack.files.contains_key(&entry.hd) {
                errors.push(PackError::MissingFile { pack: id.to_owned(), file: entry.hd.clone() });
            }
        }
        if let Err(error) = image::faces(rom, std::slice::from_ref(pack), |_| true) {
            errors.push(error);
        }
        // The new objects: each must fit its model, and its picture must derive.
        if let Err(error) = image::object_art(rom, std::slice::from_ref(pack), |_| true) {
            errors.push(error);
        }
        // The HD tiles of the pack maps: the map must be the pack's, and each tile of it must be in the pack, a PNG or a
        // WebP of a tile's size (its header says).
        for entry in &pack.manifest.map_art {
            let refused = |detail: String| PackError::Art {
                pack: id.to_owned(),
                file: entry.tiles.clone(),
                detail,
            };
            if !(entry.tiles.contains("{x}") && entry.tiles.contains("{y}")) {
                errors.push(refused("the tiles' file name needs {x} and {y}".to_owned()));
                continue;
            }
            if !pack.manifest.map.iter().any(|map| map.id == entry.map) {
                errors
                    .push(refused(format!("map {} has no [[map]] entry in this pack", entry.map)));
                continue;
            }
            // (a map that does not read is refused by its own entry above)
            for name in pack.map_art_tiles(entry).unwrap_or_default() {
                match pack.picture_head(&name) {
                    None => errors.push(PackError::MissingFile { pack: id.to_owned(), file: name }),
                    Some(head) => match derive::picture_size(head) {
                        Ok((width, height)) if (width, height) == (MAP_ART_TILE, MAP_ART_TILE) => {}
                        Ok((width, height)) => errors.push(refused(format!(
                            "{name} is {width} x {height} pixels: a tile is {MAP_ART_TILE} x {MAP_ART_TILE}"
                        ))),
                        Err(error) => errors.push(refused(format!("{name}: {error}"))),
                    },
                }
            }
        }
        errors.extend(check_map_props(pack));
        // The pose variants: an object's variant for one condition is a slot, so two packs that give one collide like two data
        // entries (a pack's own variants are checked when it is read).
        for entry in &pack.manifest.pose_variant {
            let given = variants.entry((entry.art.as_str(), entry.when.as_str())).or_default();
            if let Some((first, _)) =
                given.iter().find(|(first, scope)| *first != id && overlaps(scope, &entry.chapters))
            {
                errors.push(PackError::Art {
                    pack: id.to_owned(),
                    file: entry.file.clone(),
                    detail: format!(
                        "the pack `{first}` gives the object `{}` a variant for `{}` already",
                        entry.art, entry.when
                    ),
                });
            }
            given.push((id, &entry.chapters));
        }
    }
    for (pack, file, index, group) in zones {
        if group >= map::GROUPS && !slots.0.contains_key(&(Family::Group, u16::from(group))) {
            errors.push(PackError::Map {
                pack: pack.to_owned(),
                file: file.to_owned(),
                error: MapError::ZoneGroupMissing { index, group },
            });
        }
    }
    scene_reference_errors(packs, &slots, &mut errors);
    shop_reference_errors(packs, &slots, options.chapter.as_deref(), &mut errors);
    errors.extend(session_map_errors(packs, options.chapter.as_deref()));
    errors.extend(ambiguous_map_errors(packs));
    drop_errors(packs, &mut errors);
    charge_message_errors(packs, &mut errors);
    errors.extend(crate::still::check(packs));
    errors.extend(crate::interlude::check(packs));
    errors.extend(crate::music::check(packs));
    errors.extend(crate::battle_art::check(packs));
    cast_errors(&all_chapters, &first_by_id, &mut slots, &mut errors);
    start_item_errors(&all_chapters, &slots, &mut errors);
    let maps: Vec<(u8, &[String])> = packs
        .iter()
        .flat_map(|pack| pack.manifest.map.iter().map(|map| (map.id, &map.chapters[..])))
        .collect();
    for (pack, file, error) in chapter::set_refusals(&all_chapters, &maps) {
        errors.push(PackError::Chapter { pack, file, error });
    }
    for pack in packs {
        for (entry, scope) in scoped_entries(&pack.manifest) {
            for id in scope.iter().filter(|&id| all_chapters.iter().all(|(_, _, c)| c.id != *id)) {
                errors.push(PackError::Scope {
                    pack: pack.manifest.pack.id.clone(),
                    entry: entry.clone(),
                    chapter: id.clone(),
                });
            }
        }
    }
    // The field sets: each set that a map of the session names is built, which refuses a set whose tiles, numbers or colours
    // do not fit.
    if rom.len() == ROM_LEN {
        for pack in packs {
            if let Err(error) = image::field_set_items(rom, pack, 1, options.chapter.as_deref()) {
                errors.push(error);
            }
        }
    }
    dependency_errors(packs, &first_by_id, &mut errors);
    cycle_errors(packs, &first_by_id, &mut errors);
    if !options.allow_rom_bytes && rom.len() == ROM_LEN {
        rom_byte_errors(rom, packs, &mut errors);
    }
    if let Err(error) = image::fits(rom, packs, options.chapter.as_deref()) {
        errors.push(error);
    }
    if errors.is_empty() { Ok(()) } else { Err(errors) }
}

/// The slots and the needs of the chapters' casts. A cast slot fills its character's level rows and cap in its chapter,
/// so a `[[character]]` of that chapter for the same id clashes with it. A cast unit or face past the original tables needs
/// its `[[unit]]` row or `[[face]]` in the chapter: without it the game would read past its table.
fn cast_errors<'a>(
    chapters: &'a [(String, String, chapter::Chapter)],
    packs: &BTreeMap<&str, usize>,
    slots: &mut Slots<'a>,
    errors: &mut Vec<PackError>,
) {
    for (pack, file, found) in chapters {
        let Some(&index) = packs.get(pack.as_str()) else { continue };
        for cast in &found.cast {
            for family in [Family::LevelRows, Family::LevelCap] {
                let scope = std::slice::from_ref(&found.id);
                slots.fill((family, u16::from(cast.slot)), (index, pack), scope, errors);
            }
            let needs = [
                (Family::Unit, cast.unit, "unit", "[[unit]]"),
                (Family::Face, cast.face, "face", "[[face]]"),
            ];
            for (family, id, what, table) in needs {
                // The face table has as many rows as the unit table.
                if i64::from(id) < tables::ORIGINAL_UNITS
                    || slots.filled_in((family, u16::from(id)), &found.id)
                {
                    continue;
                }
                let problem = format!(
                    "cast slot {}: {what} {id} is not an original one, so the chapter needs its {table} entry",
                    cast.slot
                );
                let error = chapter::ChapterError::Cast { id: found.id.clone(), problem };
                errors.push(PackError::Chapter { pack: pack.clone(), file: file.clone(), error });
            }
        }
    }
}

/// The attribute bytes the packs of the set give each of their objects (a chapter's tables may differ from another's).
fn object_attributes(packs: &[Pack]) -> BTreeMap<u8, Vec<u8>> {
    let mut found: BTreeMap<u8, Vec<u8>> = BTreeMap::new();
    for pack in packs {
        for entry in &pack.manifest.tables {
            let Ok(Some(items)) = pack.tables(entry) else { continue };
            for item in items.iter().filter(|item| item.family == Family::Object) {
                found.entry(item.id as u8).or_default().push(item.bytes[0]);
            }
        }
    }
    found
}

/// Whether `object` is in the loot pool, for every pack that gives it ([`crate::loot`]).
fn pooled(object: u8, attributes: &BTreeMap<u8, Vec<u8>>) -> bool {
    match attributes.get(&object) {
        Some(all) => all.iter().all(|&byte| loot::in_pool(object, Some(byte))),
        None => loot::in_pool(object, None),
    }
}

/// A charged move's message and a move's own announcement are messages of their pack.
fn charge_message_errors(packs: &[Pack], errors: &mut Vec<PackError>) {
    for pack in packs {
        for entry in &pack.manifest.tables {
            let Ok(Some(items)) = pack.tables(entry) else { continue };
            for item in items.iter().filter(|item| item.family == Family::AttackRules) {
                let flags = item.bytes[0];
                for (flag, at, key) in [
                    (tables::ATTACK_CHARGE, tables::ATTACK_MESSAGE_AT, "charge_message"),
                    (tables::ATTACK_ANNOUNCE, tables::ATTACK_ANNOUNCE_AT, "announce"),
                ] {
                    let at = at as usize;
                    let Some(&[low, high]) = item.bytes.get(at..at + 2) else { continue };
                    let message = u16::from_le_bytes([low, high]);
                    if flags & flag != 0 && !pack_has_message(pack, message) {
                        errors.push(PackError::Manifest {
                            path: format!("{}: {}", pack.manifest.pack.id, entry.file),
                            message: format!(
                                "attack {}: {key} {message} is not a message of this pack",
                                item.id
                            ),
                        });
                    }
                }
            }
        }
    }
}

/// A unit's drop is an object of the loot pool: never a story or a debug object. (An object that no pack gives is refused
/// elsewhere, or drops nothing the game knows.)
fn drop_errors(packs: &[Pack], errors: &mut Vec<PackError>) {
    let attributes = object_attributes(packs);
    for pack in packs {
        for entry in &pack.manifest.tables {
            let Ok(Some(items)) = pack.tables(entry) else { continue };
            for item in items.iter().filter(|item| item.family == Family::UnitRules) {
                let object = item.bytes[tables::UNIT_DROP_AT as usize];
                let given = object < GAME_OBJECTS || attributes.contains_key(&object);
                if object != tables::NO_DROP && given && !pooled(object, &attributes) {
                    errors.push(PackError::Manifest {
                        path: format!("{}: {}", pack.manifest.pack.id, entry.file),
                        message: format!(
                            "unit {} drops object {object}, a story or debug object: it is not in the loot pool",
                            item.id
                        ),
                    });
                }
            }
        }
    }
}

/// What is wrong with a shop's stock: it sells [`MIN_STOCK`] to [`MAX_STOCK`] objects, and every object it lists is one of the
/// loot pool, never a story or a debug one. (An object no pack gives is refused on its own.)
fn shop_stock_problems(shop: &Shop, attributes: &BTreeMap<u8, Vec<u8>>) -> Vec<String> {
    let mut problems = Vec::new();
    let count = shop.sells.len();
    if !(MIN_STOCK..=MAX_STOCK).contains(&count) {
        problems.push(format!("sells {count} objects: a shop sells {MIN_STOCK} to {MAX_STOCK}"));
    }
    for listed in shop.sells.iter().chain(&shop.buys) {
        let object = listed.object;
        let given = object < GAME_OBJECTS || attributes.contains_key(&object);
        if given && !pooled(object, attributes) {
            problems.push(format!(
                "object {object} is a story or debug object: it is not in the loot pool"
            ));
        }
    }
    problems
}

/// What is wrong with the face a shop's window shows: its own `portrait`, or the original's. A new unit fights with the
/// `[[face]]` of its own id, so that face must not be one a window shows; and a portrait past the original's faces needs
/// a `[[face]]`.
fn shop_portrait_problem(portrait: Option<u8>, slots: &Slots<'_>) -> Option<String> {
    let face = portrait.unwrap_or(ORIGINAL_SHOP_PORTRAIT);
    if i64::from(face) < tables::ORIGINAL_UNITS {
        return None;
    }
    let filled = |family| slots.0.get(&(family, u16::from(face)));
    let Some(faces) = filled(Family::Face) else {
        return portrait.map(|_| format!("portrait {face} has no [[face]]"));
    };
    let units = filled(Family::Unit)?;
    let shared = faces
        .iter()
        .any(|(_, _, face_scope)| units.iter().any(|(_, _, unit)| overlaps(face_scope, unit)));
    shared.then(|| {
        format!("the window shows face {face}, the [[face]] unit {face} fights with: give the shop its own `portrait`")
    })
}

/// A refusal for each object of a chapter's start items that neither the game nor a pack of the set gives the chapter:
/// its start could not be built.
fn start_item_errors(
    chapters: &[(String, String, chapter::Chapter)],
    slots: &Slots<'_>,
    errors: &mut Vec<PackError>,
) {
    for (pack, file, found) in chapters {
        for item in &found.items {
            if item.object < GAME_OBJECTS
                || slots.filled_in((Family::Object, u16::from(item.object)), &found.id)
            {
                continue;
            }
            let problem = format!(
                "its start items name object {}, which no pack of the set gives it",
                item.object
            );
            let error = chapter::ChapterError::Synthesis { id: found.id.clone(), problem };
            errors.push(PackError::Chapter { pack: pack.clone(), file: file.clone(), error });
        }
    }
}

/// Each dependency that is not in the set, or is in it below its minimum version. A dependency whose
/// own version text is not valid is refused where that pack is checked.
fn dependency_errors(
    packs: &[Pack],
    first_by_id: &BTreeMap<&str, usize>,
    errors: &mut Vec<PackError>,
) {
    for pack in packs {
        for dependency in &pack.manifest.depends {
            let Some(wanted) = Version::parse(&dependency.version) else { continue };
            let needed = first_by_id
                .get(dependency.id.as_str())
                .map(|&index| Version::parse(&packs[index].manifest.pack.version));
            let found = match needed {
                None => None,
                Some(None) => continue,
                Some(Some(found)) if found >= wanted => continue,
                Some(Some(found)) => Some(found),
            };
            errors.push(PackError::Dependency {
                pack: pack.manifest.pack.id.clone(),
                needs: dependency.id.clone(),
                wanted,
                found,
            });
        }
    }
}

/// Each dependency cycle among the packs of the set (a back edge of a depth-first walk).
fn cycle_errors(packs: &[Pack], first_by_id: &BTreeMap<&str, usize>, errors: &mut Vec<PackError>) {
    // 0: not visited, 1: on the walk's stack, 2: done.
    let mut state = vec![0_u8; packs.len()];
    let mut stack: Vec<usize> = Vec::new();
    for start in 0..packs.len() {
        visit(start, packs, first_by_id, &mut state, &mut stack, errors);
    }
}

fn visit(
    at: usize,
    packs: &[Pack],
    first_by_id: &BTreeMap<&str, usize>,
    state: &mut [u8],
    stack: &mut Vec<usize>,
    errors: &mut Vec<PackError>,
) {
    if state[at] != 0 {
        if state[at] == 1 {
            let from = stack.iter().position(|&pack| pack == at).unwrap_or(0);
            let cycle = stack[from..].iter().map(|&pack| packs[pack].manifest.pack.id.clone());
            errors.push(PackError::Cycle { packs: cycle.collect() });
        }
        return;
    }
    state[at] = 1;
    stack.push(at);
    for dependency in &packs[at].manifest.depends {
        if let Some(&next) = first_by_id.get(dependency.id.as_str()) {
            visit(next, packs, first_by_id, state, stack, errors);
        }
    }
    stack.pop();
    state[at] = 2;
}

/// The original's story fights that the engine scripts by the group's number.
const SCRIPTED_GROUPS: [u8; 7] = [0x38, 0x51, 0x54, 0x56, 0x57, 0x6E, 0x6F];

/// A refusal for each group a scene's `battle.with`, `battle.lose` or `battle.with.lose` names, and each object its
/// `item.give` names, that neither the game nor a pack of the set has, and for each scripted story fight one of those
/// battles names.
fn scene_reference_errors(packs: &[Pack], slots: &Slots<'_>, errors: &mut Vec<PackError>) {
    for pack in packs {
        for entry in &pack.manifest.scene {
            let Ok(Some(script)) = pack.scene(entry) else { continue };
            for (op, operands) in script.commands() {
                // The group of a battle the pack's command starts itself or restores the party after: the byte before
                // the labels, or the first operand of `battle.lose`.
                let fought = match (op.keyword, operands) {
                    ("battle.with", [.., group, _, _])
                    | ("battle.with.lose", [.., group, _, _, _, _])
                    | ("battle.lose", [group, ..]) => Some(*group),
                    _ => None,
                };
                let keyword = op.keyword;
                let refusal = match (op.keyword, operands) {
                    _ if fought.is_some_and(|group| SCRIPTED_GROUPS.contains(&group)) => {
                        fought.map(|group| {
                            format!(
                                "`{keyword}` names group {group}, a story fight that the game scripts"
                            )
                        })
                    }
                    _ if fought.is_some() => fought
                        .filter(|&group| {
                            group >= map::GROUPS
                                && !slots.0.contains_key(&(Family::Group, u16::from(group)))
                        })
                        .map(|group| {
                            format!("`{keyword}` names group {group}, which no pack of the set gives")
                        }),
                    ("item.give", [object]) => (*object >= GAME_OBJECTS
                        && !slots.0.contains_key(&(Family::Object, u16::from(*object))))
                    .then(|| {
                        format!("`item.give` names object {object}, which no pack of the set gives")
                    }),
                    ("item.take", [object]) => (*object >= GAME_OBJECTS
                        && !slots.0.contains_key(&(Family::Object, u16::from(*object))))
                    .then(|| {
                        format!("`item.take` names object {object}, which no pack of the set gives")
                    }),
                    _ => None,
                };
                if let Some(message) = refusal {
                    errors.push(PackError::Manifest {
                        path: format!("{}: {}", pack.manifest.pack.id, entry.file),
                        message,
                    });
                }
            }
        }
    }
}

/// What is wrong with a shop's own lines in the session of `chapter`: each names a dialogue message of the shop's pack that
/// fits its line. A message the pack limits to other chapters is not refused here: in this session the shop says the
/// original's line (as [`crate::image`] builds it); a message no session of the pack has is.
fn shop_line_problems(pack: &Pack, shop: &Shop, chapter: Option<&str>) -> Vec<String> {
    if shop.own.lines.is_empty() {
        return Vec::new();
    }
    let messages: Vec<_> = pack
        .manifest
        .messages
        .iter()
        .filter(|entry| applies(&entry.chapters, chapter))
        .filter_map(|entry| pack.messages(entry).ok().flatten())
        .flatten()
        .collect();
    let mut problems = Vec::new();
    for &(kind, id) in &shop.own.lines {
        let key = kind.key();
        let mut named = messages.iter().filter(|message| message.id == id).peekable();
        if named.peek().is_none() && !pack_has_message(pack, id) {
            problems.push(format!("`lines.{key}`: message {id} is not a message of this pack"));
        }
        for message in named {
            if message.window != crate::text::Window::Dialogue {
                problems.push(format!("`lines.{key}`: message {id} is not a dialogue message"));
            } else if let Err(problem) =
                crate::shop_lines::string(kind, &message.string, !shop.own.keeperless)
            {
                problems.push(format!("`lines.{key}`: message {id}: {problem}"));
            }
        }
    }
    problems
}

/// Whether a `[[messages]]` file of `pack`, in any session, gives the message `id`.
fn pack_has_message(pack: &Pack, id: u16) -> bool {
    pack.manifest
        .messages
        .iter()
        .filter_map(|entry| pack.messages(entry).ok().flatten())
        .any(|messages| messages.iter().any(|message| message.id == id))
}

/// The shops of the session of `chapter` (the shops of its triggers files): each on a pack map of the session, at an object
/// the map has, and selling or buying only objects that the game or a pack of the set gives.
fn shop_reference_errors(
    packs: &[Pack],
    slots: &Slots<'_>,
    chapter: Option<&str>,
    errors: &mut Vec<PackError>,
) {
    let mut objects: BTreeMap<u8, usize> = BTreeMap::new();
    for pack in packs {
        for entry in pack.manifest.map.iter().filter(|entry| applies(&entry.chapters, chapter)) {
            if let Ok(Some(read)) = pack.map(entry) {
                objects.insert(read.id, read.objects.len());
            }
        }
    }
    let attributes = object_attributes(packs);
    for pack in packs {
        for entry in pack.session_triggers(chapter) {
            let Ok(Some(shops)) = pack.shops(entry) else { continue };
            for (at, shop) in shops.iter().enumerate() {
                let mut problems = Vec::new();
                match objects.get(&shop.map) {
                    None => problems.push(match chapter {
                        None => format!("map {} is not a pack map of the set", shop.map),
                        Some(id) => format!(
                            "map {} is not a pack map of the session of chapter `{id}`",
                            shop.map
                        ),
                    }),
                    Some(&count) if usize::from(shop.object) >= count => problems.push(format!(
                        "map {} has {count} objects, so object {} is not on it",
                        shop.map, shop.object
                    )),
                    Some(_) => {}
                }
                for stocked in shop.sells.iter().chain(&shop.buys) {
                    if stocked.object >= GAME_OBJECTS
                        && !slots.0.contains_key(&(Family::Object, u16::from(stocked.object)))
                    {
                        problems.push(format!(
                            "object {} is not given by any pack of the set",
                            stocked.object
                        ));
                    }
                }
                problems.extend(shop_stock_problems(shop, &attributes));
                if !shop.own.keeperless {
                    problems.extend(shop_portrait_problem(shop.portrait, slots));
                }
                problems.extend(shop_line_problems(pack, shop, chapter));
                for message in problems {
                    errors.push(PackError::Manifest {
                        path: format!("{}: {}", pack.manifest.pack.id, entry.file),
                        message: format!("shop {}: {message}", at + 1),
                    });
                }
            }
        }
    }
}

/// The session of `chapter` as a refusal names it.
fn session_name(chapter: Option<&str>) -> String {
    chapter
        .map_or_else(|| "the main story".to_owned(), |id| format!("the session of chapter `{id}`"))
}

/// The pack maps of a triggers file that its session must have: each trigger's map, each door's map and the map it leads
/// to, each machine's map, each with what a refusal calls it (a shop is [`shop_reference_errors`]'s). A file that does not
/// read is refused by its own check.
fn triggers_file_maps(pack: &Pack, entry: &crate::TriggersEntry) -> Vec<(String, u8)> {
    let mut maps = Vec::new();
    if let Ok(Some(triggers)) = pack.triggers(entry) {
        maps.extend(
            triggers.iter().enumerate().map(|(k, t)| (format!("trigger {}", k + 1), t.map)),
        );
    }
    if let Ok(Some(doors)) = pack.doors(entry) {
        for (k, door) in doors.iter().enumerate() {
            maps.push((format!("door {}", k + 1), door.map));
            if let Some(dest) = &door.dest {
                maps.push((format!("door {} (`to`)", k + 1), dest.map));
            }
        }
    }
    if let Ok(Some(capsule)) = pack.capsule(entry) {
        let machines = capsule.machines.iter().enumerate();
        maps.extend(machines.map(|(k, machine)| (format!("machine {}", k + 1), machine.map)));
    }
    maps
}

/// The triggers, doors and machines of the session of `chapter` that are on, or lead to, a pack map the session does not
/// have: a pack map means the map of that id in the session.
fn session_map_errors(packs: &[Pack], chapter: Option<&str>) -> Vec<PackError> {
    let maps = image::session_map_ids(packs, chapter);
    let mut errors = Vec::new();
    for pack in packs {
        for entry in pack.session_triggers(chapter) {
            for (what, map) in triggers_file_maps(pack, entry) {
                if map >= map::FIRST_ID && !maps.contains(&map) {
                    errors.push(PackError::Manifest {
                        path: format!("{}: {}", pack.manifest.pack.id, entry.file),
                        message: format!(
                            "{what} names map {map}, which {} has no [[map]] of",
                            session_name(chapter)
                        ),
                    });
                }
            }
        }
    }
    errors
}

/// The entries that name a pack map by id where two `[[map]]` entries of the set give that id in sessions of the entry's
/// scope: the entry would mean two maps, so it must say which chapters. The art entries (`[[map_art]]`, `[[map_prop]]`,
/// `[[battle_background]]`) and the triggers files (their triggers, doors, shops and machines) are judged.
fn ambiguous_map_errors(packs: &[Pack]) -> Vec<PackError> {
    let all: Vec<&crate::MapEntry> = packs.iter().flat_map(|pack| &pack.manifest.map).collect();
    let twice = |map: u8, scope: &[String]| {
        all.iter().filter(|entry| entry.id == map && overlaps(&entry.chapters, scope)).count() > 1
    };
    let mut errors = Vec::new();
    for pack in packs {
        let id = pack.manifest.pack.id.as_str();
        let mut named: Vec<(&str, u8, &[String])> = Vec::new();
        named.extend(
            pack.manifest.map_art.iter().map(|e| (e.tiles.as_str(), e.map, &e.chapters[..])),
        );
        named.extend(
            pack.manifest.map_prop.iter().map(|e| (e.file.as_str(), e.map, &e.chapters[..])),
        );
        for entry in &pack.manifest.battle_background {
            let name = entry.file.as_deref().or(entry.replaces.as_deref()).unwrap_or("like");
            named.extend(entry.maps.iter().map(|&map| (name, map, &entry.chapters[..])));
        }
        let mut file_maps: Vec<(&str, u8, &[String])> = Vec::new();
        let mut owned: Vec<(String, Vec<u8>, &[String])> = Vec::new();
        for entry in &pack.manifest.triggers {
            let mut maps: Vec<u8> =
                triggers_file_maps(pack, entry).into_iter().map(|(_, map)| map).collect();
            if let Ok(Some(shops)) = pack.shops(entry) {
                maps.extend(shops.iter().map(|shop| shop.map));
            }
            maps.sort_unstable();
            maps.dedup();
            owned.push((entry.file.clone(), maps, &entry.chapters[..]));
        }
        for (file, maps, scope) in &owned {
            file_maps.extend(maps.iter().map(|&map| (file.as_str(), map, *scope)));
        }
        for (file, map, scope) in named.into_iter().chain(file_maps) {
            if map >= map::FIRST_ID && twice(map, scope) {
                errors.push(PackError::Manifest {
                    path: format!("{id}: {file}"),
                    message: format!(
                        "map {map} is given by two [[map]] entries in the sessions of this entry: its `chapters` must say which"
                    ),
                });
            }
        }
    }
    errors
}

/// A refusal for each picture left in the folder or zip of a pack (see [`crate::pack::LeftArt`]) that holds a run of
/// [`RUN_LEN`] bytes of the ROM. It reads every one of them, so it is the check of a pack's author (`xtask mod-check`
/// and `mod-build`), not of the game's start.
///
/// # Errors
///
/// [`PackError::Read`] for a picture that cannot be read.
pub fn art_rom_bytes(rom: &[u8], packs: &[Pack]) -> Result<Vec<PackError>, PackError> {
    let windows = rom_windows(rom);
    let mut errors = Vec::new();
    for pack in packs {
        pack.for_each_left_art(|file, bytes| {
            if let Some((file_offset, rom_offset)) = rom_run(rom, &windows, bytes) {
                errors.push(PackError::RomBytes {
                    pack: pack.manifest.pack.id.clone(),
                    file: file.to_owned(),
                    file_offset,
                    rom_offset,
                });
            }
        })?;
    }
    Ok(errors)
}

/// The windows of [`RUN_LEN`] bytes of the ROM that [`rom_run`] looks for.
fn rom_windows(rom: &[u8]) -> HashSet<[u8; RUN_LEN]> {
    // A window of one repeated byte (the ROM's fill of zeros or `$FF`) is not the game's data: a pack may hold it.
    rom.windows(RUN_LEN)
        .filter(|window| !is_fill(window))
        .map(|window| {
            let mut key = [0_u8; RUN_LEN];
            key.copy_from_slice(window);
            key
        })
        .collect()
}

/// A refusal for each file that holds a run of [`RUN_LEN`] bytes of the ROM.
fn rom_byte_errors(rom: &[u8], packs: &[Pack], errors: &mut Vec<PackError>) {
    let windows = rom_windows(rom);
    for pack in packs {
        for (file, bytes) in &pack.files {
            if let Some((file_offset, rom_offset)) = rom_run(rom, &windows, bytes) {
                errors.push(PackError::RomBytes {
                    pack: pack.manifest.pack.id.clone(),
                    file: file.clone(),
                    file_offset,
                    rom_offset,
                });
            }
        }
        // A scene's assembled script is scanned too: its text may write ROM bytes as numbers. Its offset is
        // the offset in the script.
        for entry in &pack.manifest.scene {
            if let Ok(Some(script)) = pack.scene(entry)
                && let Some((file_offset, rom_offset)) = rom_run(rom, &windows, &script.bytes)
            {
                errors.push(PackError::RomBytes {
                    pack: pack.manifest.pack.id.clone(),
                    file: entry.file.clone(),
                    file_offset,
                    rom_offset,
                });
            }
        }
    }
}

/// Whether `window` is fill: one byte repeated, but for at most two others (the ROM's runs of zeros or `$FF` with an
/// edge, which the headers of an Ogg file or a PNG also hold).
fn is_fill(window: &[u8]) -> bool {
    window.iter().any(|&fill| window.iter().filter(|&&byte| byte != fill).count() <= 2)
}

/// The first run of [`RUN_LEN`] bytes of `bytes` that is also in the ROM: its offset in `bytes` and
/// its offset in the ROM (the first one there). `windows` holds the ROM's windows (see
/// [`rom_byte_errors`]).
#[must_use]
pub(crate) fn rom_run(
    rom: &[u8],
    windows: &HashSet<[u8; RUN_LEN]>,
    bytes: &[u8],
) -> Option<(usize, usize)> {
    bytes.windows(RUN_LEN).enumerate().find_map(|(at, window)| {
        let mut key = [0_u8; RUN_LEN];
        key.copy_from_slice(window);
        if !windows.contains(&key) {
            return None;
        }
        let rom_at = rom.windows(RUN_LEN).position(|candidate| candidate == window)?;
        Some((at, rom_at))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{depending, messages_pack, pack, rom, scene_pack, triggers_pack};
    use crate::text::MessageError;

    fn refused(rom: &[u8], packs: &[Pack], options: CheckOptions) -> Vec<PackError> {
        check_set(rom, packs, options).expect_err("the set should be refused")
    }

    /// Bytes that are not in the counter ROM: a run of them is not a ROM run.
    const NOT_ROM: &[u8] = &[0xA5; 40];

    #[test]
    fn a_valid_set_passes() {
        let packs = [pack("example.room", "1.0.0", &[("script", 82, b"abc")])];
        assert_eq!(check_set(&rom(), &packs, CheckOptions::default()), Ok(()));
        assert_eq!(check_set(&rom(), &[], CheckOptions::default()), Ok(()), "the empty set");
    }

    #[test]
    fn a_bad_id_is_refused() {
        let packs = [pack("Bad Id", "1.0.0", &[])];
        let errors = refused(&rom(), &packs, CheckOptions::default());
        assert!(matches!(errors.as_slice(), [PackError::BadId { .. }]), "{errors:?}");
    }

    #[test]
    fn a_bad_version_is_refused() {
        let packs = [pack("example.room", "1.0", &[])];
        let errors = refused(&rom(), &packs, CheckOptions::default());
        assert!(matches!(errors.as_slice(), [PackError::BadVersion { .. }]), "{errors:?}");
    }

    #[test]
    fn a_game_that_is_not_the_rom_crc_is_refused() {
        let mut other = pack("example.room", "1.0.0", &[]);
        other.manifest.pack.game = "DEADBEEF".into();
        let errors = refused(&rom(), &[other], CheckOptions::default());
        assert!(matches!(errors.as_slice(), [PackError::GameMismatch { .. }]), "{errors:?}");
    }

    #[test]
    fn a_rom_that_is_not_one_mebibyte_is_refused() {
        let short = &rom()[..ROM_LEN - 1];
        let errors = refused(short, &[], CheckOptions::default());
        assert_eq!(errors, [PackError::RomSize { len: ROM_LEN - 1 }]);
    }

    #[test]
    fn a_missing_data_file_is_refused() {
        let mut packs = [pack("example.room", "1.0.0", &[("script", 82, b"abc")])];
        packs[0].files.clear();
        let errors = refused(&rom(), &packs, CheckOptions::default());
        assert!(
            matches!(errors.as_slice(), [PackError::MissingFile { file, .. }] if file == "data/script-82.bin"),
            "{errors:?}"
        );
    }

    #[test]
    fn a_file_over_32768_bytes_is_refused() {
        let big = vec![0x11_u8; MAX_FILE_LEN + 1];
        let packs = [pack("example.room", "1.0.0", &[("face", 1, &big)])];
        let errors = refused(&rom(), &packs, CheckOptions::default());
        assert!(
            matches!(errors.as_slice(), [PackError::FileTooLarge { len, .. }] if *len == MAX_FILE_LEN + 1),
            "{errors:?}"
        );
        let exactly = vec![0x11_u8; MAX_FILE_LEN];
        let packs = [pack("example.room", "1.0.0", &[("face", 1, &exactly)])];
        assert_eq!(check_set(&rom(), &packs, CheckOptions::default()), Ok(()), "the limit itself");
    }

    #[test]
    fn the_same_slot_twice_in_one_pack_is_refused() {
        let packs = [pack("example.room", "1.0.0", &[("script", 5, b"a"), ("script", 5, b"b")])];
        let errors = refused(&rom(), &packs, CheckOptions::default());
        assert!(
            matches!(errors.as_slice(), [PackError::DuplicateEntry { id: 5, .. }]),
            "{errors:?}"
        );
    }

    #[test]
    fn two_packs_that_give_one_object_a_variant_for_one_condition_collide() {
        let with_variant = |id: &str, when: &str| {
            let mut one = pack(id, "1.0.0", &[]);
            one.manifest.pose_variant.push(crate::PoseVariantEntry {
                art: "battle-goku-ssj-000".into(),
                when: when.into(),
                file: format!("art/hd/variants/{when}.png"),
                margin: 24,
                chapters: Vec::new(),
            });
            one
        };
        let packs = [with_variant("first.pack", "always"), with_variant("second.pack", "always")];
        let errors = refused(&rom(), &packs, CheckOptions::default());
        assert!(
            matches!(errors.as_slice(), [PackError::Art { pack, detail, .. }]
                if pack == "second.pack" && detail.contains("`first.pack`") && detail.contains("`always`")),
            "{errors:?}"
        );
        // One pack's `always` and another's `kaioken` are two slots: the Kaioken's is drawn while it holds
        let packs = [with_variant("first.pack", "always"), with_variant("second.pack", "kaioken")];
        assert_eq!(check_set(&rom(), &packs, CheckOptions::default()), Ok(()));
    }

    /// A tables file of one new unit, `id` (its stats are the ones of the tests of `crate::tables`).
    fn unit_tables(id: u16) -> Vec<u8> {
        format!(
            "[[unit]]
id = {id}
name = \"Guard\"
class = 1
level = 5
hp = 300
bp = 100
ki = 50
             defence = 30
tie = 7
exp = 0
sprite_like = 4
[[unit.command]]
id = 0
attr = 16
factor = 4
"
        )
        .into_bytes()
    }

    #[test]
    fn two_packs_that_give_one_unit_are_a_collision_and_a_tables_file_is_counted_as_its_slots() {
        let mut first = pack("first.pack", "1.0.0", &[]);
        first
            .manifest
            .tables
            .push(crate::TablesEntry { file: "tables.toml".into(), chapters: Vec::new() });
        first.files.insert("tables.toml".into(), unit_tables(105));
        let mut second = pack("second.pack", "1.0.0", &[]);
        second
            .manifest
            .tables
            .push(crate::TablesEntry { file: "tables.toml".into(), chapters: Vec::new() });
        second.files.insert("tables.toml".into(), unit_tables(105));
        let errors = refused(&rom(), &[first.clone(), second], CheckOptions::default());
        // The unit's row, its name and its command list: one collision for each family.
        assert_eq!(errors.len(), 3, "{errors:?}");
        assert!(errors.iter().any(|error| matches!(
            error,
            PackError::Collision { family: Family::Unit, id: 105, .. }
        )));
        // A pack alone with the same file is fine, and a file of one pack that gives a unit twice is refused.
        assert!(check_set(&rom(), &[first.clone()], CheckOptions::default()).is_ok());
        let mut twice = first;
        let both = format!(
            "{}{}",
            String::from_utf8(unit_tables(105)).unwrap(),
            String::from_utf8(unit_tables(105)).unwrap()
        );
        twice.files.insert("tables.toml".into(), both.into_bytes());
        let errors = refused(&rom(), &[twice], CheckOptions::default());
        assert!(errors.iter().any(|error| matches!(error, PackError::Tables { .. })), "{errors:?}");
    }

    #[test]
    fn the_same_slot_in_two_packs_is_a_collision() {
        let packs = [
            pack("first.pack", "1.0.0", &[("script", 82, b"a")]),
            pack("second.pack", "1.0.0", &[("script", 82, b"b")]),
        ];
        let errors = refused(&rom(), &packs, CheckOptions::default());
        match errors.as_slice() {
            [PackError::Collision { family: Family::Script, id: 82, first, second }] => {
                assert_eq!((first.as_str(), second.as_str()), ("first.pack", "second.pack"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_missing_dependency_and_one_below_its_version_are_refused() {
        let needs = depending(pack("needs.this", "1.0.0", &[]), "other.pack", "1.2.0");
        let missing = refused(&rom(), std::slice::from_ref(&needs), CheckOptions::default());
        assert!(
            matches!(missing.as_slice(), [PackError::Dependency { found: None, .. }]),
            "{missing:?}"
        );
        let low = [needs, pack("other.pack", "1.1.9", &[])];
        let below = refused(&rom(), &low, CheckOptions::default());
        assert!(
            matches!(below.as_slice(), [PackError::Dependency { found: Some(found), .. }] if found.minor == 1),
            "{below:?}"
        );
        let enough = [
            depending(pack("needs.this", "1.0.0", &[]), "other.pack", "1.2.0"),
            pack("other.pack", "1.2.0", &[]),
        ];
        assert_eq!(check_set(&rom(), &enough, CheckOptions::default()), Ok(()), "at the minimum");
    }

    #[test]
    fn a_dependency_cycle_is_refused() {
        let packs = [
            depending(pack("a.pack", "1.0.0", &[]), "b.pack", "1.0.0"),
            depending(pack("b.pack", "1.0.0", &[]), "a.pack", "1.0.0"),
        ];
        let errors = refused(&rom(), &packs, CheckOptions::default());
        assert!(
            errors.iter().any(|e| matches!(e, PackError::Cycle { packs } if packs.len() == 2)),
            "{errors:?}"
        );
    }

    #[test]
    fn two_packs_with_one_id_are_refused() {
        let packs = [pack("same.pack", "1.0.0", &[]), pack("same.pack", "2.0.0", &[])];
        let errors = refused(&rom(), &packs, CheckOptions::default());
        assert!(matches!(errors.as_slice(), [PackError::DuplicateId { .. }]), "{errors:?}");
    }

    #[test]
    fn data_that_does_not_fit_is_refused() {
        // 94 files of 32 KiB: the 4 MiB image has 93 banks that take one each (bank $20 keeps the directory).
        let big = vec![0x22_u8; MAX_FILE_LEN];
        let entries: Vec<(&str, u16, &[u8])> =
            (0..94).map(|slot| ("script", slot, big.as_slice())).collect();
        let errors =
            refused(&rom(), &[pack("big.pack", "1.0.0", &entries)], CheckOptions::default());
        assert!(matches!(errors.as_slice(), [PackError::DoesNotFit { .. }]), "{errors:?}");
        // The directory holds 4 093 entries of one family (8 + 8 + 6 * 4093 = 24574 bytes): 4 100 tiny slots do not fit.
        let tiny = [0x33_u8];
        let entries: Vec<(&str, u16, &[u8])> =
            (0..4100).map(|slot| ("script", slot, tiny.as_slice())).collect();
        let errors =
            refused(&rom(), &[pack("many.pack", "1.0.0", &entries)], CheckOptions::default());
        assert!(matches!(errors.as_slice(), [PackError::DoesNotFit { .. }]), "{errors:?}");
    }

    #[test]
    fn a_file_with_a_run_of_rom_bytes_is_refused_unless_allowed() {
        let rom = rom();
        let mut run = NOT_ROM[..8].to_vec();
        run.extend_from_slice(&rom[0x4321..0x4321 + 20]);
        let packs = [pack("example.room", "1.0.0", &[("face", 3, &run)])];
        let errors = refused(&rom, &packs, CheckOptions::default());
        match errors.as_slice() {
            [PackError::RomBytes { file_offset, rom_offset, .. }] => {
                assert_eq!((*file_offset, *rom_offset), (8, 0x4321));
            }
            other => panic!("{other:?}"),
        }
        let allowed = CheckOptions { allow_rom_bytes: true, chapter: None };
        assert_eq!(check_set(&rom, &packs, allowed), Ok(()), "a local build may hold them");
        let short = [pack("example.room", "1.0.0", &[("face", 3, &rom[0x4321..0x4321 + 15])])];
        assert_eq!(
            check_set(&rom, &short, CheckOptions::default()),
            Ok(()),
            "15 bytes are not a run"
        );
    }

    #[test]
    fn a_run_of_one_repeated_byte_is_not_rom_data() {
        let mut rom = vec![0_u8; 4096];
        rom[100..200].fill(0xFF);
        let windows: HashSet<[u8; RUN_LEN]> = rom
            .windows(RUN_LEN)
            .filter(|w| !is_fill(w))
            .map(|w| <[u8; RUN_LEN]>::try_from(w).unwrap())
            .collect();
        assert_eq!(rom_run(&rom, &windows, &[0; 64]), None);
        assert_eq!(rom_run(&rom, &windows, &[0xFF; 64]), None);
        rom[99] = 0x60;
        rom[300] = 0x3C;
        let windows: HashSet<[u8; RUN_LEN]> = rom
            .windows(RUN_LEN)
            .filter(|w| !is_fill(w))
            .map(|w| <[u8; RUN_LEN]>::try_from(w).unwrap())
            .collect();
        let mut ogg_like = [0xFF_u8; 32];
        ogg_like[4] = 0x60;
        assert_eq!(
            rom_run(&rom, &windows, &ogg_like),
            None,
            "a fill with one other byte is still fill"
        );
    }

    #[test]
    fn rom_run_reports_the_first_run_and_no_run_when_there_is_none() {
        let rom = rom();
        let windows: HashSet<[u8; RUN_LEN]> =
            rom.windows(RUN_LEN).map(|w| <[u8; RUN_LEN]>::try_from(w).unwrap()).collect();
        assert_eq!(rom_run(&rom, &windows, NOT_ROM), None);
        let mut bytes = NOT_ROM.to_vec();
        bytes.extend_from_slice(&rom[0x100..0x110]);
        assert_eq!(rom_run(&rom, &windows, &bytes), Some((40, 0x100)));
    }

    #[test]
    fn a_unit_may_not_drop_a_story_or_a_debug_object() {
        let unit = |drop: u8| {
            format!(
                "[[unit]]
id = 105
name = \"Robot\"
class = 1
level = 5
hp = 10
bp = 10
ki = 1
                 defence = 1
tie = 1
exp = 1
sprite_like = 4
drop = {drop}
                 [[unit.command]]
id = 0
attr = 16
factor = 4
"
            )
        };
        let rom = rom();
        let game = format!("{:08X}", ssd_rom::crc32(&rom));
        let with_tables = |text: String| {
            let mut pack = pack("example.drop", "1.0.0", &[]);
            pack.manifest.pack.game.clone_from(&game);
            pack.manifest
                .tables
                .push(crate::TablesEntry { file: "tables.toml".into(), chapters: Vec::new() });
            pack.files.insert("tables.toml".into(), text.into_bytes());
            [pack]
        };
        // A dragon ball (story) and an unused object (debug), of the game's own.
        for object in [33, 27] {
            let errors = refused(&rom, &with_tables(unit(object)), CheckOptions::default());
            let text = format!("{errors:?}");
            assert!(text.contains(&format!("unit 105 drops object {object}")), "{text}");
        }
        assert_eq!(check_set(&rom, &with_tables(unit(2)), CheckOptions::default()), Ok(()));
    }

    #[test]
    fn a_shop_that_is_refused_is_refused_with_its_number_and_one_that_names_nothing_real_too() {
        let bad = triggers_pack(
            "example.shop",
            "1.0.0",
            "[[shop]]
map = 64
object = 0
sells = [{ object = 1, price = 5 }]
[[shop]]
map = 64
object = 0
",
        );
        let errors = refused(&rom(), &[bad], CheckOptions::default());
        assert!(
            errors.iter().any(|e| matches!(
                e,
                PackError::Shop { error: crate::shop::ShopError::Shop { index: 2, .. }, .. }
            )),
            "{errors:?}"
        );
        // A well-formed shop on a map the set does not have, and an object that no pack gives.
        let loose = triggers_pack(
            "example.loose",
            "1.0.0",
            "[[shop]]
map = 64
object = 3
sells = [{ object = 90, price = 5 }]
",
        );
        let text = format!("{:?}", refused(&rom(), &[loose], CheckOptions::default()));
        assert!(text.contains("map 64 is not a pack map of the set"), "{text}");
        assert!(text.contains("object 90 is not given by any pack"), "{text}");
    }

    #[test]
    fn a_shop_sells_ten_to_twenty_objects_of_the_loot_pool() {
        let shop = |sells: &[u8], buys: &str| {
            let list: Vec<String> =
                sells.iter().map(|id| format!("{{ object = {id}, price = 5 }}")).collect();
            let text =
                format!("[[shop]]\nmap = 64\nobject = 0\nsells = [{}]\n{buys}", list.join(", "));
            format!(
                "{:?}",
                check_set(
                    &rom(),
                    &[triggers_pack("example.shop", "1.0.0", &text)],
                    CheckOptions::default()
                )
            )
        };
        let ten: Vec<u8> = (0..10).collect();
        let twenty: Vec<u8> = (0..=14).chain(16..=20).collect();
        for found in [shop(&ten, ""), shop(&twenty, "")] {
            assert!(!found.contains("a shop sells") && !found.contains("loot pool"), "{found}");
        }
        assert!(shop(&ten[..9], "").contains("sells 9 objects: a shop sells 10 to 20"));
        let more: Vec<u8> = twenty.iter().copied().chain([21]).collect();
        assert!(shop(&more, "").contains("sells 21 objects"));
        // A Dragon Ball for sale, and an unused object on the list the shop buys.
        let story: Vec<u8> = ten[..9].iter().copied().chain([33]).collect();
        assert!(shop(&story, "").contains("object 33 is a story or debug object"));
        let found = shop(&ten, "buys = [{ object = 27, price = 5 }]\n");
        assert!(found.contains("object 27 is a story or debug object"), "{found}");
    }

    #[test]
    fn a_shop_window_may_not_show_the_face_a_new_unit_fights_with() {
        let rom = crate::testing::rom_with_face_row();
        let game = format!("{:08X}", ssd_rom::crc32(&rom));
        let packs = |face: u8, shop: &str| {
            let mut shopkeeper = triggers_pack(
                "example.clerk",
                "1.0.0",
                &format!(
                    "[[shop]]
map = 64
object = 0
{shop}
sells = [{{ object = 1, price = 5 }}]
"
                ),
            );
            shopkeeper.manifest.pack.game.clone_from(&game);
            let hd = crate::testing::png(64, 64, &crate::testing::flat(64, 64, [9, 9, 9]));
            vec![
                shopkeeper,
                crate::testing::face_pack("example.face", "1.0.0", face, "art/a.png", hd),
            ]
        };
        let units = |mut set: Vec<Pack>, id: u16| {
            let mut tables = pack("example.units", "1.0.0", &[]);
            tables.manifest.pack.game.clone_from(&game);
            tables
                .manifest
                .tables
                .push(crate::TablesEntry { file: "tables.toml".into(), chapters: Vec::new() });
            tables.files.insert("tables.toml".into(), unit_tables(id));
            set.push(tables);
            set
        };
        let text = |set: Vec<Pack>| format!("{:?}", check_set(&rom, &set, CheckOptions::default()));
        // The window's own portrait is 116: a new unit 116 with a face of its own would be drawn there.
        let found = text(units(packs(116, ""), 116));
        assert!(found.contains("shows face 116, the [[face]] unit 116 fights with"), "{found}");
        let found = text(units(packs(175, "portrait = 175"), 175));
        assert!(found.contains("shows face 175"), "{found}");
        assert!(!text(units(packs(175, "portrait = 175"), 116)).contains("shows face"));
        let found = text(packs(175, "portrait = 176"));
        assert!(found.contains("portrait 176 has no [[face]]"), "{found}");
    }

    #[test]
    fn a_shops_own_line_names_a_dialogue_message_of_its_pack_that_fits() {
        let rom = crate::testing::rom();
        let game = format!("{:08X}", ssd_rom::crc32(&rom));
        let found = |line: &str, window: &str, pages: &str| {
            let text = format!(
                "[[shop]]\nmap = 64\nobject = 0\nkeeper = false\n\
                 sells = [{{ object = 1, price = 5 }}]\n[shop.lines]\n{line}\n"
            );
            let mut shop = triggers_pack("example.clerk", "1.0.0", &text);
            shop.manifest.pack.game.clone_from(&game);
            let entry = crate::MessagesEntry { file: "m.toml".into(), chapters: Vec::new() };
            shop.manifest.messages.push(entry);
            let message =
                format!("[[message]]\nid = 400\nwindow = \"{window}\"\npages = {pages}\n");
            shop.files.insert("m.toml".into(), message.into_bytes());
            format!("{:?}", check_set(&rom, &[shop], CheckOptions::default()))
        };
        let good = found("bye = 400", "dialogue", r#"[["Bye"]]"#);
        assert!(!good.contains("lines."), "{good}");
        assert!(!good.contains("shows face"), "no keeper, no face to clash: {good}");
        let missing = found("bye = 401", "dialogue", r#"[["Bye"]]"#);
        assert!(missing.contains("`lines.bye`: message 401 is not a message of this pack"));
        let narration = found("bye = 400", "narration", r#"[["Bye"]]"#);
        assert!(narration.contains("is not a dialogue message"), "{narration}");
        let long = found("greeting = 400", "dialogue", r#"[["a", "b", "c"]]"#);
        assert!(long.contains("at most 2 lines"), "{long}");
    }

    /// A line whose message the pack limits to chapters falls back to the original's line in the other sessions (as the
    /// image builds it): there it is not refused. A message that no session of the pack has still is.
    #[test]
    fn a_shops_line_limited_to_chapters_falls_back_in_the_other_sessions() {
        let rom = crate::testing::rom();
        let game = format!("{:08X}", ssd_rom::crc32(&rom));
        let found = |line: &str| {
            let text = format!(
                "[[shop]]
map = 64
object = 0
keeper = false
                 sells = [{{ object = 1, price = 5 }}]
[shop.lines]
{line}
"
            );
            let mut shop = triggers_pack("example.clerk", "1.0.0", &text);
            shop.manifest.pack.game.clone_from(&game);
            let entry = crate::MessagesEntry { file: "m.toml".into(), chapters: vec!["a".into()] };
            shop.manifest.messages.push(entry);
            let message = "[[message]]
id = 400
window = \"dialogue\"
pages = [[\"Bye\"]]
";
            shop.files.insert("m.toml".into(), message.as_bytes().to_vec());
            format!("{:?}", check_set(&rom, &[shop], CheckOptions::default()))
        };
        let other = found("bye = 400");
        assert!(!other.contains("lines.bye"), "the main story says the original's line: {other}");
        let missing = found("bye = 401");
        assert!(
            missing.contains("`lines.bye`: message 401 is not a message of this pack"),
            "{missing}"
        );
    }

    #[test]
    fn a_door_that_is_refused_is_refused_with_its_number() {
        let bad = triggers_pack(
            "example.room",
            "1.0.0",
            "[[door]]
map = 64
rect = [0, 0, 8, 8]
to = 65
x = 1
y = 1
[[door]]
map = 64
rect = [0, 0, 8, 8]
",
        );
        let errors = refused(&rom(), &[bad], CheckOptions::default());
        assert!(
            errors.iter().any(|e| matches!(
                e,
                PackError::Door { error: crate::door::DoorError::Door { index: 2, .. }, .. }
            )),
            "{errors:?}"
        );
    }

    #[test]
    fn a_triggers_file_that_is_missing_or_refused_is_refused_with_its_trigger() {
        let text = "[[trigger]]\nmap = 64\nrect = [0, 0, 8, 8]\nscene = 1\n";
        let mut missing = triggers_pack("example.room", "1.0.0", text);
        missing.files.clear();
        let errors = refused(&rom(), &[missing], CheckOptions::default());
        assert!(
            errors.iter().any(
                |e| matches!(e, PackError::MissingFile { file, .. } if file == "triggers.toml")
            ),
            "{errors:?}"
        );
        let bad = triggers_pack(
            "example.room",
            "1.0.0",
            &format!("{text}[[trigger]]\nmap = 64\nrect = [0, 0, 8, 8]\nscene = 300\n"),
        );
        let errors = refused(&rom(), &[bad], CheckOptions::default());
        assert!(
            errors.iter().any(|e| matches!(
                e,
                PackError::Trigger {
                    error: crate::trigger::TriggerError::Trigger { index: 2, .. },
                    ..
                }
            )),
            "{errors:?}"
        );
    }

    #[test]
    fn every_refusal_of_a_set_is_reported_at_once() {
        let mut bad = pack("Bad Id", "1.0", &[("script", 1, b"x")]);
        bad.manifest.pack.game = "00000000".into();
        bad.files.clear();
        let errors = refused(&rom(), &[bad], CheckOptions::default());
        let has = |want: fn(&PackError) -> bool| errors.iter().any(want);
        assert!(has(|e| matches!(e, PackError::BadId { .. })), "{errors:?}");
        assert!(has(|e| matches!(e, PackError::BadVersion { .. })), "{errors:?}");
        assert!(has(|e| matches!(e, PackError::GameMismatch { .. })), "{errors:?}");
        assert!(has(|e| matches!(e, PackError::MissingFile { .. })), "{errors:?}");
        assert!(errors.len() >= 4, "{errors:?}");
    }

    #[test]
    fn a_scene_takes_the_script_slot_of_its_id_and_is_checked_like_a_data_slot() {
        let clash = pack("example.room", "1.0.0", &[("script", 82, b"abc")]);
        let mut both = scene_pack("example.scene", "1.0.0", &[(82, "scene s:\n    end\n")]);
        both.manifest.data = clash.manifest.data.clone();
        both.files.extend(clash.files.clone());
        let errors = refused(&rom(), &[both], CheckOptions::default());
        assert!(
            matches!(
                errors.as_slice(),
                [PackError::DuplicateEntry { family: Family::Script, id: 82, .. }]
            ),
            "{errors:?}"
        );
        let mut missing = scene_pack("example.scene", "1.0.0", &[(7, "scene s:\n    end\n")]);
        missing.files.clear();
        let errors = refused(&rom(), &[missing], CheckOptions::default());
        assert!(
            matches!(errors.as_slice(), [PackError::MissingFile { file, .. }] if file == "scenes/7.scene"),
            "{errors:?}"
        );
        let first = scene_pack("first.scene", "1.0.0", &[(9, "scene s:\n    end\n")]);
        let second = scene_pack("second.scene", "1.0.0", &[(9, "scene t:\n    end\n")]);
        let errors = refused(&rom(), &[first, second], CheckOptions::default());
        assert!(matches!(errors.as_slice(), [PackError::Collision { id: 9, .. }]), "{errors:?}");
    }

    #[test]
    fn a_scene_id_over_255_is_refused() {
        let big = scene_pack(
            "example.scene",
            "1.0.0",
            &[(
                256,
                "scene s:
    end
",
            )],
        );
        let errors = check_set(&rom(), &[big], CheckOptions::default()).unwrap_err();
        assert!(errors.iter().any(|e| e.to_string().contains("over 255")), "{errors:?}");
    }

    #[test]
    fn a_scene_that_does_not_assemble_is_refused_with_its_line_by_the_set() {
        let bad = scene_pack("example.scene", "1.0.0", &[(5, "scene s:\n    wait 999\n")]);
        let errors = refused(&rom(), &[bad], CheckOptions::default());
        match errors.as_slice() {
            [PackError::Scene { file, error, .. }] => {
                assert_eq!(file, "scenes/5.scene");
                assert_eq!((error.line, error.column), (2, 10), "{error}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_scene_script_that_holds_a_run_of_rom_bytes_is_refused_unless_allowed() {
        // A ROM whose bytes at $4321 are eight `wait $05` commands: a script that writes them is a run of the ROM.
        let mut rom = rom();
        let window: Vec<u8> = (0..8).flat_map(|_| [0x10, 0x05]).collect();
        rom[0x4321..0x4321 + 16].copy_from_slice(&window);
        let text = format!("scene s:\n{}", "    wait $05\n".repeat(8));
        let mut copied = scene_pack("example.scene", "1.0.0", &[(3, &text)]);
        copied.manifest.pack.game = format!("{:08X}", ssd_rom::crc32(&rom));
        let errors = refused(&rom, std::slice::from_ref(&copied), CheckOptions::default());
        assert!(
            matches!(errors.as_slice(), [PackError::RomBytes { file, file_offset: 0, .. }] if file == "scenes/3.scene"),
            "{errors:?}"
        );
        let allowed = CheckOptions { allow_rom_bytes: true, chapter: None };
        assert_eq!(check_set(&rom, &[copied], allowed), Ok(()), "a local build may hold them");
    }

    /// A message in a messages file: one line, one page, `id` in `window`.
    fn message(id: u16, window: &str, line: &str) -> String {
        format!("[[message]]\nid = {id}\nwindow = \"{window}\"\npages = [[\"{line}\"]]\n")
    }

    #[test]
    fn a_face_picture_that_does_not_derive_is_refused_with_its_size() {
        let rom = crate::testing::rom_with_face_row();
        let hd = crate::testing::png(64, 64, &crate::testing::flat(64, 64, [0, 0, 0]));
        let packs = [crate::testing::face_pack("face.pack", "1.0.0", 0, "art/hd/faces/a.png", hd)];
        let errors = check_set(&rom, &packs, CheckOptions::default()).unwrap_err();
        assert!(
            matches!(errors.as_slice(), [PackError::Art { file, detail, .. }] if file == "art/hd/faces/a.png" && detail.contains("64 x 64")),
            "{errors:?}"
        );
        let good = crate::testing::png(128, 128, &crate::testing::flat(128, 128, [0, 0, 0]));
        let packs =
            [crate::testing::face_pack("face.pack", "1.0.0", 0, "art/hd/faces/a.png", good)];
        assert!(check_set(&rom, &packs, CheckOptions::default()).is_ok());
    }

    #[test]
    fn the_rom_bytes_of_a_picture_left_in_the_pack_are_the_authors_check_only() {
        let rom = rom();
        let dir = std::env::temp_dir().join(format!("ssd-mod-left-art-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut made = pack("example.room", "1.0.0", &[]);
        made.manifest.pose_variant.push(crate::PoseVariantEntry {
            art: "battle-goku-ssj-000".into(),
            when: "kaioken".into(),
            file: "pose.png".into(),
            margin: 0,
            chapters: Vec::new(),
        });
        let mut picture = NOT_ROM.to_vec();
        picture.extend_from_slice(&rom[0x1234..0x1234 + RUN_LEN]);
        made.files.insert("pose.png".into(), picture);
        let zip = dir.join("left.ssdpack");
        made.write_zip(&zip).unwrap();
        let packs = [Pack::open(&zip).unwrap()];
        assert_eq!(check_set(&rom, &packs, CheckOptions::default()), Ok(()), "the game's check");
        let found = art_rom_bytes(&rom, &packs).unwrap();
        assert!(
            matches!(found.as_slice(), [PackError::RomBytes { file, .. }] if file == "pose.png"),
            "{found:?}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn map_art_needs_its_map_and_a_tile_per_block_of_the_right_size() {
        let rom = crate::testing::rom();
        let tiny = r#"{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 1, "tilewidth": 256, "tileheight": 256,
          "properties": [ { "name": "music_like", "type": "int", "value": 34 }, { "name": "palette_like", "type": "int", "value": 34 } ],
          "tilesets": [ { "firstgid": 1, "name": "blocks", "tilecount": 120 } ],
          "layers": [ { "type": "tilelayer", "name": "blocks", "width": 2, "height": 1, "data": [1, 1] },
            { "type": "objectgroup", "name": "objects", "objects": [] },
            { "type": "objectgroup", "name": "zones", "objects": [] },
            { "type": "objectgroup", "name": "start", "objects": [ { "name": "start", "x": 256, "y": 128 } ] } ] }"#;
        let mut pack = crate::testing::map_pack("example.room", "1.0.0", 64, tiny);
        pack.manifest.map_art.push(crate::MapArtEntry {
            map: 64,
            tiles: "art/hd/maps/64/t{x}_{y}.png".into(),
            chapters: Vec::new(),
        });
        pack.manifest.map_art.push(crate::MapArtEntry {
            map: 65,
            tiles: "art/hd/maps/65/t{x}_{y}.png".into(),
            chapters: Vec::new(),
        });
        // The tile of column 0 is 16 x 16, which is not the size of a tile; the tile of column 1 is not in the pack
        pack.files.insert(
            "art/hd/maps/64/t0_0.png".into(),
            crate::testing::png(16, 16, &crate::testing::flat(16, 16, [9; 3])),
        );
        let errors =
            check_set(&rom, &[pack], CheckOptions { allow_rom_bytes: true, chapter: None })
                .unwrap_err();
        assert!(
            errors.iter().any(|e| matches!(e, PackError::Art { file, detail, .. }
                if file == "art/hd/maps/64/t{x}_{y}.png" && detail.contains("16 x 16"))),
            "{errors:?}"
        );
        assert!(
            errors.iter().any(|e| matches!(e, PackError::MissingFile { file, .. } if file == "art/hd/maps/64/t1_0.png")),
            "{errors:?}"
        );
        assert!(
            errors.iter().any(
                |e| matches!(e, PackError::Art { detail, .. } if detail.contains("no [[map]]"))
            ),
            "{errors:?}"
        );
    }

    #[test]
    fn a_map_prop_needs_a_map_with_art_a_picture_a_place_in_the_map_and_flag_conditions() {
        let rom = crate::testing::rom();
        let tiny = r#"{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 1, "tilewidth": 256, "tileheight": 256,
          "properties": [ { "name": "music_like", "type": "int", "value": 34 }, { "name": "palette_like", "type": "int", "value": 34 } ],
          "tilesets": [ { "firstgid": 1, "name": "blocks", "tilecount": 120 } ],
          "layers": [ { "type": "tilelayer", "name": "blocks", "width": 2, "height": 1, "data": [1, 1] },
            { "type": "objectgroup", "name": "objects", "objects": [] },
            { "type": "objectgroup", "name": "zones", "objects": [] },
            { "type": "objectgroup", "name": "start", "objects": [ { "name": "start", "x": 256, "y": 128 } ] } ] }"#;
        let prop = |at, file: &str, when: &[&str]| crate::MapPropEntry {
            map: 64,
            at,
            file: file.into(),
            when: when.iter().map(|text| (*text).to_owned()).collect(),
            chapters: Vec::new(),
        };
        let mut pack = crate::testing::map_pack("example.room", "1.0.0", 64, tiny);
        pack.manifest.map_art.push(crate::MapArtEntry {
            map: 64,
            tiles: "t{x}_{y}.png".into(),
            chapters: Vec::new(),
        });
        for (name, side) in [("good.png", 32), ("odd.png", 30)] {
            let picture =
                crate::testing::png(side, side, &crate::testing::flat(side, side, [9; 3]));
            pack.files.insert(name.into(), picture);
        }
        let problems = |pack: &Pack, entry: crate::MapPropEntry| {
            let mut made = pack.clone();
            made.manifest.map_prop = vec![entry];
            check_map_props(&made).iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
        };
        assert_eq!(problems(&pack, prop([512, 256], "good.png", &["flag 3", "not flagx 5"])), "");
        for (entry, text) in [
            (prop([513, 0], "good.png", &[]), "outside the map"),
            (prop([0, 257], "good.png", &[]), "outside the map"),
            (prop([0, 0], "odd.png", &[]), "30 x 30"),
            (prop([0, 0], "none.png", &[]), "none.png"),
            (prop([0, 0], "good.png", &["flying"]), "not a flag"),
            (prop([0, 0], "good.png", &["flagx 5000"]), "above 2047"),
            (crate::MapPropEntry { map: 65, ..prop([0, 0], "good.png", &[]) }, "no [[map]]"),
        ] {
            let found = problems(&pack, entry);
            assert!(found.contains(text), "{text}: {found}");
        }
        // The image lists the props of the session, with their conditions read.
        pack.manifest.map_prop = vec![crate::MapPropEntry {
            chapters: vec!["c1".into()],
            ..prop([9, 8], "good.png", &["not flagx 5"])
        }];
        let mut bare = pack.clone();
        let packs = [pack];
        assert_eq!(crate::build(&rom, &packs, None).unwrap().map_props, []);
        let listed = crate::build(&rom, &packs, Some("c1")).unwrap().map_props;
        assert_eq!((listed.len(), listed[0].at, listed[0].when.len()), (1, [9, 8], 1));
        assert!(listed[0].when[0].negated);
        bare.manifest.map_art.clear();
        let found = problems(&bare, prop([0, 0], "good.png", &[]));
        assert!(found.contains("no [[map_art]]"), "{found}");
    }

    /// A pack whose map 64 has one zone of `group`.
    fn zone_pack(group: u8) -> Pack {
        let map = format!(
            r#"{{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 1, "tilewidth": 256, "tileheight": 256,
          "properties": [ {{ "name": "music_like", "type": "int", "value": 34 }}, {{ "name": "palette_like", "type": "int", "value": 34 }} ],
          "tilesets": [ {{ "firstgid": 1, "name": "blocks", "tilecount": 120 }} ],
          "layers": [ {{ "type": "tilelayer", "name": "blocks", "width": 2, "height": 1, "data": [1, 1] }},
            {{ "type": "objectgroup", "name": "objects", "objects": [] }},
            {{ "type": "objectgroup", "name": "zones", "objects": [ {{ "x": 0, "y": 0, "width": 256, "height": 256,
              "properties": [ {{ "name": "level", "type": "int", "value": 7 }}, {{ "name": "group", "type": "int", "value": {group} }} ] }} ] }},
            {{ "type": "objectgroup", "name": "start", "objects": [ {{ "name": "start", "x": 256, "y": 128 }} ] }} ] }}"#
        );
        crate::testing::map_pack("example.room", "1.0.0", 64, &map)
    }

    #[test]
    fn a_zone_naming_a_missing_group_is_refused() {
        let options = CheckOptions { allow_rom_bytes: true, chapter: None };
        let errors = refused(&rom(), &[zone_pack(112)], options.clone());
        assert!(
            matches!(
                errors.as_slice(),
                [PackError::Map { pack, error: MapError::ZoneGroupMissing { index: 0, group: 112 }, .. }]
                    if pack == "example.room"
            ),
            "{errors:?}"
        );
        assert!(errors[0].to_string().contains("112"), "{}", errors[0]);
        assert_eq!(
            check_set(&rom(), &[zone_pack(111)], options.clone()),
            Ok(()),
            "an original group"
        );

        // The group may come from any pack of the set.
        let mut groups = pack("example.groups", "1.0.0", &[]);
        groups
            .manifest
            .tables
            .push(crate::TablesEntry { file: "tables.toml".into(), chapters: Vec::new() });
        groups.files.insert(
            "tables.toml".into(),
            b"[[group]]
id = 112
units = [1]
"
            .to_vec(),
        );
        assert_eq!(check_set(&rom(), &[zone_pack(112), groups], options), Ok(()));
    }

    #[test]
    fn a_scene_naming_a_missing_group_or_item_is_refused() {
        let text = "scene s:\n    battle.with 0, 112, done\n    item.give 40\ndone:\n    end\n";
        let scenes = || scene_pack("example.scene", "1.0.0", &[(82, text)]);
        let options = CheckOptions { allow_rom_bytes: true, chapter: None };
        let errors = refused(&rom(), &[scenes()], options.clone());
        let said: Vec<String> = errors.iter().map(ToString::to_string).collect();
        assert_eq!(errors.len(), 2, "{said:?}");
        assert!(said[0].contains("scenes/82.scene") && said[0].contains("group 112"), "{said:?}");
        assert!(said[1].contains("object 40"), "{said:?}");
        // The game's own groups and objects need no row.
        let original = "scene s:\n    battle.with 0, 109, done\n    item.give 39\ndone:\n    end\n";
        let packs = [scene_pack("example.scene", "1.0.0", &[(82, original)])];
        assert_eq!(check_set(&rom(), &packs, options), Ok(()));
    }

    #[test]
    fn a_scene_taking_a_missing_item_is_refused() {
        let options = CheckOptions { allow_rom_bytes: true, chapter: None };
        let text = "scene s:
    item.take 40
    end
";
        let errors =
            refused(&rom(), &[scene_pack("example.scene", "1.0.0", &[(82, text)])], options);
        let said: Vec<String> = errors.iter().map(ToString::to_string).collect();
        assert_eq!(errors.len(), 1, "{said:?}");
        assert!(said[0].contains("`item.take` names object 40"), "{said:?}");
    }

    #[test]
    fn a_scene_fighting_a_story_group_with_chosen_fighters_is_refused() {
        let options = CheckOptions { allow_rom_bytes: true, chapter: None };
        for group in [0x38_u8, 0x51, 0x54, 0x56, 0x57, 0x6E, 0x6F] {
            let text = format!("scene s:\n    battle.with 0, {group}, done\ndone:\n    end\n");
            let packs = [scene_pack("example.scene", "1.0.0", &[(82, text.as_str())])];
            let errors = refused(&rom(), &packs, options.clone());
            let said: Vec<String> = errors.iter().map(ToString::to_string).collect();
            assert_eq!(errors.len(), 1, "{said:?}");
            assert!(
                said[0].contains("scenes/82.scene") && said[0].contains(&format!("group {group}")),
                "{said:?}"
            );
        }
        // The groups beside them, and the original `battle` command with one of them, are taken.
        let text = "scene s:\n    battle.with 0, 55, done\n    battle.with 0, 112, done\n    \
                    battle $38, 4, done\ndone:\n    end\n";
        let mut groups = pack("example.groups", "1.0.0", &[]);
        groups
            .manifest
            .tables
            .push(crate::TablesEntry { file: "tables.toml".into(), chapters: Vec::new() });
        groups.files.insert("tables.toml".into(), b"[[group]]\nid = 112\nunits = [1]\n".to_vec());
        let packs = [scene_pack("example.scene", "1.0.0", &[(82, text)]), groups];
        assert_eq!(check_set(&rom(), &packs, options), Ok(()));
    }

    #[test]
    fn a_story_battle_takes_only_a_group_that_exists_and_that_the_game_does_not_script() {
        let options = CheckOptions { allow_rom_bytes: true, chapter: None };
        for command in ["battle.lose GROUP, 0", "battle.with.lose 0, GROUP"] {
            for (group, word) in [(0x51_u8, "scripts"), (112, "no pack of the set gives")] {
                let line = command.replace("GROUP", &group.to_string());
                let text = format!(
                    "scene s:
    {line}, done, done
done:
    end
"
                );
                let packs = [scene_pack("example.scene", "1.0.0", &[(82, text.as_str())])];
                let errors = refused(&rom(), &packs, options.clone());
                let said: Vec<String> = errors.iter().map(ToString::to_string).collect();
                assert_eq!(errors.len(), 1, "{line}: {said:?}");
                assert!(
                    said[0].contains(&format!("group {group}")) && said[0].contains(word),
                    "{line}: {said:?}"
                );
            }
            let line = command.replace("GROUP", "55");
            let text = format!(
                "scene s:
    {line}, done, done
done:
    end
"
            );
            let packs = [scene_pack("example.scene", "1.0.0", &[(82, text.as_str())])];
            assert_eq!(check_set(&rom(), &packs, options.clone()), Ok(()), "{line}");
        }
    }

    #[test]
    fn a_text_family_is_not_a_data_entry() {
        let packs = [pack("example.room", "1.0.0", &[("string2", 366, b"abc")])];
        let errors = refused(&rom(), &packs, CheckOptions::default());
        assert!(
            matches!(errors.as_slice(), [PackError::TextFamily { family, .. }] if family == "string2"),
            "{errors:?}"
        );
    }

    #[test]
    fn a_message_id_fills_a_slot_that_two_packs_cannot_share() {
        let packs = [
            messages_pack("first.pack", "1.0.0", &message(400, "dialogue", "ok.")),
            messages_pack("second.pack", "1.0.0", &message(400, "dialogue", "no.")),
        ];
        let errors = refused(&rom(), &packs, CheckOptions::default());
        assert!(
            matches!(
                errors.as_slice(),
                [PackError::Collision { family: Family::Message, id: 400, .. }]
            ),
            "{errors:?}"
        );
    }

    #[test]
    fn a_message_id_twice_in_one_pack_is_refused() {
        let twice =
            format!("{}{}", message(400, "dialogue", "ok."), message(400, "narration", "no."));
        let packs = [messages_pack("example.room", "1.0.0", &twice)];
        let errors = refused(&rom(), &packs, CheckOptions::default());
        assert!(
            matches!(
                errors.as_slice(),
                [PackError::DuplicateEntry { family: Family::Message, id: 400, .. }]
            ),
            "{errors:?}"
        );
    }

    #[test]
    fn a_messages_file_that_does_not_compile_is_refused_with_its_message_page_and_line() {
        let text =
            "[[message]]\nid = 5\nwindow = \"narration\"\npages = [[\"ok\"], [\"{name:9}\"]]\n";
        let packs = [messages_pack("example.room", "1.0.0", text)];
        let errors = refused(&rom(), &packs, CheckOptions::default());
        match errors.as_slice() {
            [
                PackError::Message {
                    file,
                    error: MessageError::Token { id: 5, page: 2, line: 1, .. },
                    ..
                },
            ] => {
                assert_eq!(file, "text/messages.toml");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn chapters_are_checked_as_a_set_a_map_must_be_in_it_and_an_id_is_unique() {
        let chapter = |id: &str, map: u8| {
            format!(
                "[[chapter]]\nid = \"{id}\"\nname = \"x\"\nmap = {map}\nleader = [1, 1]\nfollower = [1, 1]\nparty = [{{ character = 0, level = 1 }}]\n"
            )
        };
        let with_chapters = |name: &str, text: String| {
            let mut found = pack(name, "1.0.0", &[]);
            found
                .manifest
                .chapters
                .push(crate::manifest::ChaptersEntry { file: "chapters.toml".into() });
            found.files.insert("chapters.toml".into(), text.into_bytes());
            found
        };
        let a = with_chapters("a.pack", chapter("androids", 64));
        let b = with_chapters("b.pack", chapter("androids", 0));
        let errors = refused(&rom(), &[a, b], CheckOptions::default());
        assert!(
            errors.iter().any(|e| matches!(
                e,
                PackError::Chapter { pack, error: chapter::ChapterError::MissingMap { id, map: 64 }, .. }
                    if pack == "a.pack" && id == "androids"
            )),
            "{errors:?}"
        );
        assert!(
            errors.iter().any(|e| matches!(
                e,
                PackError::Chapter { pack, file, error: chapter::ChapterError::Duplicate { .. } }
                    if pack == "b.pack" && file == "chapters.toml"
            )),
            "{errors:?}"
        );
    }

    /// A pack that offers chapter `c1` with one cast slot (9, unit `unit`, face `face`) and chapter `c2` without one.
    fn cast_pack(unit: u8, face: u8) -> Pack {
        let chapter = |id: &str| {
            format!(
                "[[chapter]]\nid = \"{id}\"\nname = \"x\"\nmap = 0\nleader = [1, 1]\nfollower = [1, 1]\n\
                 party = [{{ character = 0, level = 1 }}]\n"
            )
        };
        let text = format!(
            "{}[[chapter.cast]]\nslot = 9\nname = \"Trunks\"\nface = {face}\nunit = {unit}\ncap = 60\n\
             [chapter.cast.curve]\nhp = {{ a = 80, b = 10, c = 1 }}\nki = {{ a = 4, b = 0, c = 1 }}\n\
             bp = {{ a = 0, b = 100, c = 1 }}\nexp = {{ a = -10, b = 10, c = 1 }}\n{}",
            chapter("c1"),
            chapter("c2")
        );
        let mut found = pack("cast.pack", "1.0.0", &[]);
        found.manifest.chapters.push(crate::ChaptersEntry { file: "chapters.toml".into() });
        found.files.insert("chapters.toml".into(), text.into_bytes());
        found
    }

    /// `found` with a tables file `text`, scoped to `chapters`.
    fn with_tables(mut found: Pack, text: &str, chapters: &[&str]) -> Pack {
        found.manifest.tables.push(crate::TablesEntry {
            file: "tables.toml".into(),
            chapters: chapters.iter().map(|&id| id.to_owned()).collect(),
        });
        found.files.insert("tables.toml".into(), text.as_bytes().to_vec());
        found
    }

    const LEVELS_9: &str = "[[character]]\nid = 9\ncap = 48\n[character.curve]\n\
        hp = { a = 80, b = 10, c = 1 }\nki = { a = 4, b = 0, c = 1 }\n\
        bp = { a = 0, b = 100, c = 1 }\nexp = { a = -10, b = 10, c = 1 }\n";

    const UNIT_107: &str = "[[unit]]\nid = 107\nname = \"Trunks\"\nclass = 2\nlevel = 5\nhp = 300\nbp = 1000\nki = 50\n\
        defence = 30\ntie = 7\nexp = 1\nsprite_like = 80\n[[unit.command]]\nid = 0\nattr = 16\nfactor = 4\n";

    fn local() -> CheckOptions {
        CheckOptions { allow_rom_bytes: true, chapter: Some("c1".into()) }
    }

    fn messages_of(packs: &[Pack]) -> String {
        match check_set(&rom(), packs, local()) {
            Ok(()) => String::new(),
            Err(errors) => errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n"),
        }
    }

    #[test]
    fn a_chapters_start_item_that_no_pack_gives_is_refused() {
        let object = "[[object]]\nid = 77\nname = \"A\"\nattributes = 0\nhelp = [\"a\"]\n\
                      portrait = \"a.png\"\neffect_like = 0\n";
        let with_item = |object: u8| {
            let mut found = cast_pack(35, 35);
            let text = String::from_utf8(found.files["chapters.toml"].clone()).unwrap();
            let items = format!("items = [{{ object = {object}, count = 1 }}]\nparty =");
            let text = text.replacen("party =", &items, 1);
            found.files.insert("chapters.toml".into(), text.into_bytes());
            found
        };
        assert_eq!(messages_of(&[with_item(39)]), "", "the game's own");
        let text = messages_of(&[with_item(77)]);
        assert!(text.contains("chapter `c1`") && text.contains("object 77"), "{text}");
        // A pack of the set gives it, but only to another chapter's session.
        let text = messages_of(&[with_tables(with_item(77), object, &["c2"])]);
        assert!(text.contains("object 77, which no pack of the set gives it"), "{text}");
        // (the made-up object has no picture, which is its own refusal)
        let text = messages_of(&[with_tables(with_item(77), object, &["c1"])]);
        assert!(!text.contains("which no pack of the set gives"), "{text}");
    }

    #[test]
    fn a_cast_on_original_ids_passes() {
        assert_eq!(messages_of(&[cast_pack(35, 35)]), "");
    }

    #[test]
    fn a_cast_slot_with_a_character_row_in_its_chapter_is_refused() {
        // Unscoped (in every chapter) and scoped to the cast's chapter: both clash. A row for another chapter does not.
        for scope in [&[][..], &["c1"][..]] {
            let text = messages_of(&[with_tables(cast_pack(35, 35), LEVELS_9, scope)]);
            assert!(text.contains("level_rows 9"), "{scope:?}: {text}");
        }
        assert_eq!(messages_of(&[with_tables(cast_pack(35, 35), LEVELS_9, &["c2"])]), "");
    }

    #[test]
    fn a_new_unit_or_face_of_a_cast_slot_must_be_in_its_chapter() {
        let text = messages_of(&[cast_pack(107, 35)]);
        assert!(text.contains("unit 107") && text.contains("[[unit]]"), "{text}");
        let text = messages_of(&[with_tables(cast_pack(107, 35), UNIT_107, &["c2"])]);
        assert!(text.contains("unit 107"), "a row for another chapter does not do: {text}");
        assert_eq!(messages_of(&[with_tables(cast_pack(107, 35), UNIT_107, &["c1"])]), "");
        assert_eq!(messages_of(&[with_tables(cast_pack(107, 35), UNIT_107, &[])]), "");
        let text = messages_of(&[cast_pack(35, 105)]);
        assert!(text.contains("face 105") && text.contains("[[face]]"), "{text}");
    }

    /// A plain Tiled map of two original blocks.
    const PLAIN_MAP: &str = r#"{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 1, "tilewidth": 256, "tileheight": 256,
      "properties": [ { "name": "music_like", "type": "int", "value": 34 }, { "name": "palette_like", "type": "int", "value": 34 } ],
      "tilesets": [ { "firstgid": 1, "name": "blocks", "tilecount": 120 } ],
      "layers": [ { "type": "tilelayer", "name": "blocks", "width": 2, "height": 1, "data": [1, 1] },
        { "type": "objectgroup", "name": "objects", "objects": [] },
        { "type": "objectgroup", "name": "zones", "objects": [] },
        { "type": "objectgroup", "name": "start", "objects": [ { "name": "start", "x": 256, "y": 128 } ] } ] }"#;

    fn scope(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|&id| id.to_owned()).collect()
    }

    /// A pack offering the chapters `c1` (its start on map `start`) and `c2` (on the original map 0), with a `[[map]]` 64 for
    /// each scope of `maps`.
    fn scoped_maps(start: u8, maps: &[&[&str]]) -> Pack {
        let mut found = pack("scoped.pack", "1.0.0", &[]);
        for (k, chapters) in maps.iter().enumerate() {
            let file = format!("maps/64-{k}.tmj");
            found.manifest.map.push(crate::MapEntry {
                id: 64,
                file: file.clone(),
                chapters: scope(chapters),
            });
            found.files.insert(file, PLAIN_MAP.as_bytes().to_vec());
        }
        let chapter = |id: &str, map: u8| {
            format!(
                "[[chapter]]\nid = \"{id}\"\nname = \"x\"\nmap = {map}\nleader = [1, 1]\nfollower = [1, 1]\nparty = [{{ character = 0, level = 1 }}]\n"
            )
        };
        found
            .manifest
            .chapters
            .push(crate::manifest::ChaptersEntry { file: "chapters.toml".into() });
        found.files.insert(
            "chapters.toml".into(),
            (chapter("c1", start) + &chapter("c2", 0)).into_bytes(),
        );
        found
    }

    /// Adds a triggers file holding `text`, limited to `chapters`.
    fn with_triggers(mut found: Pack, text: &str, chapters: &[&str]) -> Pack {
        let file = format!("triggers-{}.toml", found.manifest.triggers.len());
        found
            .manifest
            .triggers
            .push(crate::TriggersEntry { file: file.clone(), chapters: scope(chapters) });
        found.files.insert(file, text.as_bytes().to_vec());
        found
    }

    fn in_session(chapter: Option<&str>) -> CheckOptions {
        CheckOptions { allow_rom_bytes: true, chapter: chapter.map(str::to_owned) }
    }

    fn texts(errors: &[PackError]) -> String {
        errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")
    }

    #[test]
    fn a_trigger_naming_a_map_its_session_lacks_is_refused() {
        let rom = rom();
        // Map 64 is c1's; a c2 file on map 64 means a map that the session of c2 does not have.
        let trigger = "[[trigger]]\nmap = 64\nrect = [0, 0, 8, 8]\nscene = 1\n";
        let found = with_triggers(scoped_maps(0, &[&["c1"]]), trigger, &["c2"]);
        for session in [None, Some("c1")] {
            assert_eq!(
                check_set(&rom, std::slice::from_ref(&found), in_session(session)),
                Ok(()),
                "{session:?}"
            );
        }
        let errors = refused(&rom, std::slice::from_ref(&found), in_session(Some("c2")));
        let text = texts(&errors);
        assert!(
            text.contains("map 64") && text.contains("`c2`") && text.contains("triggers-0.toml"),
            "{text}"
        );
        // A door's map and its `to`, a shop's map and a capsule's machine: the same.
        let door_to = "[[door]]\nmap = 5\nrect = [0, 0, 8, 8]\nto = 64\nx = 1\ny = 1\n";
        let door_on = "[[door]]\nmap = 64\nrect = [0, 0, 8, 8]\nto = 5\nx = 1\ny = 1\n";
        let shop = "[[shop]]\nmap = 64\nobject = 0\nportrait = 116\nname = \"Clerk\"\n\
                    sells = [{ object = 1, price = 3 }]\n";
        for text in [door_to, door_on, shop] {
            let found = with_triggers(scoped_maps(0, &[&["c1"]]), text, &["c2"]);
            let errors = refused(&rom, &[found], in_session(Some("c2")));
            assert!(texts(&errors).contains("map 64"), "{text}: {}", texts(&errors));
        }
        // An original map is in every session.
        let original = "[[trigger]]\nmap = 5\nrect = [0, 0, 8, 8]\nscene = 1\n";
        let found = with_triggers(scoped_maps(0, &[&["c1"]]), original, &["c2"]);
        assert_eq!(check_set(&rom, &[found], in_session(Some("c2"))), Ok(()));
    }

    #[test]
    fn an_unscoped_map_art_of_an_id_given_twice_is_refused() {
        let rom = rom();
        let art = |chapters: &[&str]| crate::MapArtEntry {
            map: 64,
            tiles: "t{x}_{y}.png".into(),
            chapters: scope(chapters),
        };
        let side = MAP_ART_TILE as u32;
        let tiles = |found: &mut Pack| {
            for x in 0..2 {
                found.files.insert(
                    format!("t{x}_0.png"),
                    crate::testing::png(side, side, &crate::testing::flat(side, side, [9; 3])),
                );
            }
        };
        let mut found = scoped_maps(0, &[&["c1"], &["c2"]]);
        tiles(&mut found);
        found.manifest.map_art.push(art(&["c1"]));
        found.manifest.map_art.push(art(&["c2"]));
        for session in [None, Some("c1"), Some("c2")] {
            assert_eq!(
                check_set(&rom, std::slice::from_ref(&found), in_session(session)),
                Ok(()),
                "{session:?}"
            );
        }
        for wide in [&[][..], &["c1", "c2"][..]] {
            let mut twice = found.clone();
            twice.manifest.map_art[1] = art(wide);
            twice.manifest.map_art.remove(0);
            let text = texts(&refused(&rom, &[twice], in_session(None)));
            assert!(text.contains("map 64") && text.contains("two [[map]]"), "{wide:?}: {text}");
        }
        // A triggers file without a scope that names map 64 is refused the same way; with one, it is not.
        let trigger = "[[trigger]]\nmap = 64\nrect = [0, 0, 8, 8]\nscene = 1\n";
        let loose = with_triggers(scoped_maps(0, &[&["c1"], &["c2"]]), trigger, &[]);
        let text = texts(&refused(&rom, &[loose], in_session(None)));
        assert!(text.contains("map 64") && text.contains("two [[map]]"), "{text}");
        let scoped = with_triggers(scoped_maps(0, &[&["c1"], &["c2"]]), trigger, &["c1"]);
        assert_eq!(check_set(&rom, &[scoped], in_session(Some("c1"))), Ok(()));
    }

    #[test]
    fn a_chapters_start_map_is_looked_up_in_its_own_session() {
        let rom = rom();
        // c1 starts on map 64, which only c2 has.
        let errors = refused(&rom, &[scoped_maps(64, &[&["c2"]])], in_session(None));
        assert!(
            errors.iter().any(|e| matches!(
                e,
                PackError::Chapter { error: chapter::ChapterError::MissingMap { id, map: 64 }, .. }
                    if id == "c1"
            )),
            "{errors:?}"
        );
        for maps in
            [&[&["c1"][..]][..], &[&[][..]], &[&["c1", "c2"][..]], &[&["c2"][..], &["c1"][..]]]
        {
            assert_eq!(
                check_set(&rom, &[scoped_maps(64, maps)], in_session(None)),
                Ok(()),
                "{maps:?}"
            );
        }
    }
}
