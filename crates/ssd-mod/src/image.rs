//! The image a set of packs runs on: the 1 MiB ROM, then the pack data in the `LoROM` banks
//! above the cartridge's own, and the directory that tells the game where each slot's data lies.
//!
//! The image is built in memory and never written to disk. A set without data is the ROM padded
//! with zeros to 2 MiB (the empty set), and it has no directory.

use crate::chapter::{CastSlot, Chapter};
use crate::check::MAX_FILE_LEN;
use crate::derive;
use crate::family::{DIRECTORY_MAGIC, DIRECTORY_VERSION};
use crate::manifest::Version;
use crate::scene::relocate;
use crate::tables::ObjectRow;
use crate::text::{self, Window};
use crate::trigger;
use crate::{Family, Pack, PackError, applies};
use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// The cartridge's ROM: 1 048 576 bytes.
pub const ROM_LEN: usize = 0x10_0000;
/// One `LoROM` bank's window of the image: `$8000-$FFFF`.
const BANK_LEN: usize = 0x8000;
/// The first bank of the extension (`$20`).
const FIRST_BANK: u8 = 0x20;
/// The last bank of a 2 MiB image (`$3F`) and of a 4 MiB one (`$7D`: `$7E` and `$7F` are work RAM).
const LAST_BANK_2_MIB: u8 = 0x3F;
const LAST_BANK_4_MIB: u8 = 0x7D;
/// The directory at `$20:8000`; the data starts after it. It takes 8 192 bytes (data from `$20:A000`) when the session's
/// entries fit them, else the next multiple of that up to [`DIRECTORY_MAX`] (about 4 000 entries): only the host reads it,
/// by its family descriptors, so the image of a set that fits the first step does not depend on the larger ones.
pub(crate) const DIRECTORY_BUS: u32 = 0x20_8000;
pub(crate) const DIRECTORY_STEP: usize = 0x2000;
pub(crate) const DIRECTORY_MAX: usize = 0x6000;
/// The directory's header (`SSDP`, the version, the family count, two zero bytes), a family's
/// descriptor, and an entry (`u16` id, `u24` address, a zero byte).
pub(crate) const HEADER_LEN: usize = 8;
pub(crate) const DESCRIPTOR_LEN: usize = 8;
pub(crate) const ENTRY_LEN: usize = 6;

/// A battle background of a pack (its `[[battle_background]]` entry, [`crate::BattleBackgroundEntry`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BattleArt {
    pub pack: String,
    /// The pack maps whose battles show it.
    pub maps: Vec<u8>,
    /// The id of the HD art's background layer it replaces.
    pub replaces: String,
    /// The picture, relative to the pack; `None`: the layer is not drawn (the entry's `hide`).
    pub file: Option<String>,
}

/// A scene still of a pack (its `[[still]]` entry, [`crate::StillEntry`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StillArt {
    /// The pack the still is in.
    pub pack: String,
    /// The number the scenes show it by.
    pub id: u8,
    /// The picture, relative to the pack.
    pub file: String,
}

/// An image built from a set of packs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    /// The ROM followed by the extension, padded with zeros; 2 MiB or 4 MiB, a power of two.
    pub bytes: Vec<u8>,
    /// CRC32 of the whole image.
    pub crc32: u32,
    /// The set's id: FNV-1a 64 of the packs' identities and data (see [`build`]).
    pub set_id: u64,
    /// Where each slot's data lies, sorted by family and id.
    pub placements: Vec<Placement>,
    /// The HD tiles of the pack maps (`[[map_art]]`), in the order of the packs; for the Enhanced picture only.
    pub map_art: Vec<MapArt>,
    /// The props of the pack maps (`[[map_prop]]`), in the order of the packs; for the Enhanced picture only.
    pub map_props: Vec<MapProp>,
    /// The faces of the packs (`[[face]]`), in the order of the packs: the SNES art the image holds for each.
    pub faces: Vec<FaceArt>,
    /// The scene stills of the packs (`[[still]]`), in the order of the packs; for the Enhanced picture only.
    pub stills: Vec<StillArt>,
    /// The battle backgrounds of the packs (`[[battle_background]]`), in the order of the packs; for the Enhanced
    /// picture only.
    pub battle_art: Vec<BattleArt>,
    /// The pose variants of the packs (`[[pose_variant]]`), in the order of the packs; for the Enhanced picture only.
    pub pose_variants: Vec<PoseArt>,
    /// The poses without art the packs draw as another pose (`[[pose_stand_in]]`); for the Enhanced picture only.
    pub pose_stand_ins: Vec<PoseStandIn>,
    /// The cast of the session's chapter, in the order its file gives it; empty without one.
    pub cast: Vec<ImageCast>,
    /// The pictures of the packs' new objects (`[[object]]`), in the order of the packs: the SNES art the image holds.
    pub objects: Vec<ObjectArt>,
}

/// The attacks and the command lists the packs give in an image, as the game reads them, each by its id: what the HD menus
/// need to list the techniques of a pack's units.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PackCommands {
    /// An attack's slot ([`Family::Attack`]): its KI cost, its animation, then its name.
    pub attacks: Vec<(u16, Vec<u8>)>,
    /// A unit's command list ([`Family::CommandList`]).
    pub lists: Vec<(u16, Vec<u8>)>,
    /// The shops' data item (`docs/mods/shops.md`), empty without a shop: the HD shop reads their prices from it.
    pub shops: Vec<u8>,
    /// The item of the shops' own lines ([`crate::shop_lines`]), empty without one.
    pub shop_lines: Vec<u8>,
    /// A unit's name ([`Family::UnitName`]): its length in tiles, then the tiles.
    pub units: Vec<(u16, Vec<u8>)>,
}

impl Image {
    /// The offsets (random battles, every other battle) of the image's `enemy_scaling` when its base is the party's weakest
    /// fighter (`base = "weakest"`): the player's Enemy levels row offers a number then.
    #[must_use]
    pub fn weakest_offsets(&self) -> Option<(i8, i8)> {
        let slot = self.placements.iter().find(|placement| {
            placement.family == Family::Feature && placement.id == crate::feature::ENEMY_SCALING
        })?;
        let at = file_offset(slot.address);
        crate::feature::weakest_offsets(self.bytes.get(at..at + slot.len as usize)?)
    }

    /// The attacks and command lists of the packs in this image.
    #[must_use]
    pub fn commands(&self) -> PackCommands {
        let slots = |family: Family| -> Vec<(u16, Vec<u8>)> {
            let given = self.placements.iter().filter(|placement| placement.family == family);
            given
                .map(|placement| {
                    let at = file_offset(placement.address);
                    (placement.id, self.bytes[at..at + placement.len as usize].to_vec())
                })
                .collect()
        };
        let shops = slots(Family::Triggers).into_iter().find(|(id, _)| *id == SHOPS_SLOT);
        let shop_lines =
            slots(Family::Triggers).into_iter().find(|(id, _)| *id == crate::shop_lines::SLOT);
        PackCommands {
            attacks: slots(Family::Attack),
            lists: slots(Family::CommandList),
            shops: shops.map_or_else(Vec::new, |(_, item)| item),
            shop_lines: shop_lines.map_or_else(Vec::new, |(_, item)| item),
            units: slots(Family::UnitName),
        }
    }

    /// The messages of the packs in this image's session, by id: each with the table and the index of its string, read
    /// from its list (see [`text::Compiled::list`]). What a translation keys a chapter's message by
    /// (`ssd_catalogue::translation`).
    #[must_use]
    pub fn message_strings(&self) -> Vec<(u16, u8, u16)> {
        let lists = self.placements.iter().filter(|placement| placement.family == Family::Message);
        lists
            .filter_map(|placement| {
                let at = file_offset(placement.address);
                match *self.bytes.get(at..at + placement.len as usize)? {
                    [table, 0xD0, low, high, 0xFF, 0xFF] => {
                        Some((placement.id, table, u16::from_le_bytes([low, high])))
                    }
                    _ => None,
                }
            })
            .collect()
    }
}

/// A slot of the cast of the session's chapter, as the application shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageCast {
    pub slot: CastSlot,
    /// The class of the slot's unit from the session's pack row of it; `None` for a unit the set gives no row.
    pub class: Option<u8>,
}

/// The picture of a new object (the `portrait` of its `[[object]]` row): the HD picture and the SNES art derived from it, as
/// a face's is, in a palette of its own colours.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObjectArt {
    /// The pack the object is in.
    pub pack: String,
    /// The object id.
    pub id: u16,
    /// The HD picture, relative to the pack.
    pub picture: String,
    /// The 32 tiles of the record in the SNES layout: the 16 tiles of the picture, in both pictures of the record.
    pub tiles: Vec<[u8; 32]>,
    /// The palette of the picture: the game gives each object its own.
    pub palette: [u16; 16],
    /// The record the image holds after the palette: the LZ stream the game's portrait routine decodes.
    pub record: Vec<u8>,
}

impl ObjectArt {
    /// The bytes of the object's [`Family::ObjectPortrait`] slot: the 16 words of the palette, then the record.
    fn data(&self) -> Vec<u8> {
        self.palette.iter().flat_map(|word| word.to_le_bytes()).chain(self.record.clone()).collect()
    }
}

/// A new object of a pack in a session: its row, and the bytes of its HD picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackObject {
    /// The pack the object is in.
    pub pack: String,
    pub row: ObjectRow,
    /// The PNG of the row's `portrait`.
    pub picture: Vec<u8>,
}

/// The new objects of `packs` in the session of `chapter` (`None`: the main story), in the order of the packs: what the HD
/// menus and a chapter's start need of them.
///
/// # Errors
///
/// [`PackError::MissingFile`] for a picture the pack does not hold.
pub fn pack_objects(packs: &[Pack], chapter: Option<&str>) -> Result<Vec<PackObject>, PackError> {
    objects_where(packs, |scope| applies(scope, chapter))
}

/// The objects of the tables files of `packs` whose scope `keep` takes. A tables file that is missing or does not compile
/// gives none: the checks refuse it by its own error, and so does the build.
fn objects_where(
    packs: &[Pack],
    keep: impl Fn(&[String]) -> bool,
) -> Result<Vec<PackObject>, PackError> {
    let mut objects = Vec::new();
    for pack in packs {
        for entry in pack.manifest.tables.iter().filter(|entry| keep(&entry.chapters)) {
            let rows = pack
                .files
                .get(&entry.file)
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
                .and_then(|text| crate::tables::objects(text).ok())
                .unwrap_or_default();
            for row in rows {
                let picture =
                    pack.files.get(&row.portrait).ok_or_else(|| PackError::MissingFile {
                        pack: pack.manifest.pack.id.clone(),
                        file: row.portrait.clone(),
                    })?;
                objects.push(PackObject {
                    pack: pack.manifest.pack.id.clone(),
                    picture: picture.clone(),
                    row,
                });
            }
        }
    }
    Ok(objects)
}

/// The attribute table of the objects (`item_attributes`, `01:C584`), as an offset in the ROM.
const ATTRIBUTES_AT: usize = 0x8000 + (0xC584 - 0x8000);
/// The attribute bits that say how a use asks for its target (1: everyone or the enemy; 3: a party member; 4: a card). The
/// effect of the model runs by them, so an object has its model's.
const TARGET_BITS: u8 = 0x1A;
/// The attribute bits that say where an object can be used (INT, a battle; EXT, the map).
const USE_BITS: u8 = 0xC0;

/// The art of the objects of `packs` whose scope `keep` takes, each checked against its model in `rom` and derived from its
/// picture.
pub(crate) fn object_art(
    rom: &[u8],
    packs: &[Pack],
    keep: impl Fn(&[String]) -> bool,
) -> Result<Vec<ObjectArt>, PackError> {
    objects_where(packs, keep)?
        .into_iter()
        .map(|object| {
            let row = &object.row;
            let refused = |detail: String| PackError::Art {
                pack: object.pack.clone(),
                file: row.portrait.clone(),
                detail: format!("object {}: {detail}", row.id),
            };
            let model = rom
                .get(ATTRIBUTES_AT + usize::from(row.effect_like))
                .copied()
                .ok_or_else(|| refused("the ROM has no attribute table".to_owned()))?;
            let extra_use = row.attributes & USE_BITS & !model;
            if row.attributes & TARGET_BITS != model & TARGET_BITS || extra_use != 0 {
                return Err(refused(format!(
                    "its attributes {:#04X} do not fit its effect_like {} ({model:#04X}): bits 1, 3 and 4 must be the \
                     model's, and bits 6 and 7 only where the model has them",
                    row.attributes, row.effect_like
                )));
            }
            let picture =
                derive::read_png(&object.picture).map_err(|error| refused(error.to_string()))?;
            let side = derive::FACE_SIDE * derive::SCALE;
            if (picture.width, picture.height) != (side, side) {
                return Err(refused(format!(
                    "the picture is {} x {} pixels: it is {side} x {side}",
                    picture.width, picture.height
                )));
            }
            let palette = derive::choose_palette(&derive::downsample(&picture));
            let face = derive::derive_face(&picture, palette)
                .map_err(|error| refused(error.to_string()))?;
            let record = derive::face_record(&face.tiles)
                .ok_or_else(|| refused("the picture's record is empty".to_owned()))?;
            Ok(ObjectArt {
                id: u16::from(row.id),
                picture: row.portrait.clone(),
                tiles: derive::record_tiles(&face.tiles),
                palette: face.palette,
                record,
                pack: object.pack,
            })
        })
        .collect()
}

/// A pose variant of a pack (its `[[pose_variant]]` entry): the picture the Enhanced picture draws in place of the art of the
/// object `art` while `when` holds (see [`crate::pose`]). Nothing of it is in the image: the picture is read from the pack's folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoseArt {
    /// The pack the variant is in.
    pub pack: String,
    /// The name of the object's art it replaces.
    pub art: String,
    /// The condition under which it is drawn.
    pub when: crate::pose::Condition,
    /// The margin, in art pixels on each side of the object's picture.
    pub margin: u32,
    /// The picture, relative to the pack.
    pub file: String,
}

/// A `[[pose_stand_in]]` entry of a pack, its keys read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoseStandIn {
    /// The pack the entry is in.
    pub pack: String,
    /// The key of the pose without art.
    pub key: u64,
    /// The key of the pose drawn in its place, and of that pose mirrored.
    pub draw: u64,
    pub as_mirrored: u64,
    /// The condition under which the entry holds; none: where the pose has no art.
    pub when: Option<crate::pose::Condition>,
}

/// The HD tiles of a pack map (its `[[map_art]]` entry), with the layout the image gives the map: its size in blocks and the
/// bus address of its grid. The Enhanced picture finds its art by that layout.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapArt {
    /// The pack the entry is in.
    pub pack: String,
    /// The pack map's id.
    pub map: u8,
    /// The size of the map in blocks of 256 x 256 pixels.
    pub blocks: (u8, u8),
    /// The bus address of the map's grid (`$BB:AAAA`).
    pub grid: u32,
    /// The tiles' file name, relative to the pack, with `{x}` and `{y}` (see [`crate::MapArtEntry::tile_file`]).
    pub tiles: String,
    /// The bus address of the map's metatile table (`$BB:AAAA`): the game's own (`$09:EFB0`), or the table of the map's
    /// field set in the image.
    pub metatiles: u32,
}

/// The bus address of the game's field metatile table (`09:EFB0`).
pub const GAME_METATILES: u32 = 0x09_EFB0;

/// A prop of a pack map (its `[[map_prop]]` entry, [`crate::MapPropEntry`]), with its conditions read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapProp {
    /// The pack the entry is in.
    pub pack: String,
    /// The pack map's id.
    pub map: u8,
    /// Where the middle of the picture's bottom edge stands, in map pixels.
    pub at: [u16; 2],
    /// The picture, relative to the pack.
    pub file: String,
    /// The conditions, all of which must hold: flags only.
    pub when: Vec<crate::trigger::Condition>,
}

/// A face of a pack (its `[[face]]` entry): the HD picture and the SNES art derived from it (see [`crate::derive`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FaceArt {
    /// The pack the face is in.
    pub pack: String,
    /// The face index.
    pub id: u16,
    /// The HD picture, relative to the pack.
    pub picture: String,
    /// The 32 tiles of the face's record in the SNES layout: the 16 tiles of the face, in both pictures of the record.
    pub tiles: Vec<[u8; 32]>,
    /// The palette row the face was derived in (the row the game draws it in).
    pub palette: [u16; 16],
    /// The record the image holds for the face: the LZ stream the game's portrait routine decodes.
    pub record: Vec<u8>,
}

/// Where one slot's data lies in the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    pub family: Family,
    pub id: u16,
    /// The 24-bit bus address of the first byte (`$BB:AAAA`, in banks `$20` and up).
    pub address: u32,
    /// The length of the data in bytes.
    pub len: u32,
}

/// One slot's data, as the layout sees it: the bytes, and for a scene script the offsets of its label
/// words, which [`build`] relocates to the address the script is placed at.
pub(crate) struct Item<'a> {
    family: Family,
    id: u16,
    data: Cow<'a, [u8]>,
    relocs: Vec<usize>,
    /// The alignment of the data in the bank: 1, or 256 where a block definition must start a multiple of 256 (the game reads its
    /// address as a bank and a middle byte).
    align: usize,
}

/// The image of `packs` on `rom` for the session of `chapter` (`None`: the main story): the entries a scope limits to other
/// sessions are left out ([`applies`]). The packs must have passed [`crate::check_set`].
///
/// The data is sorted by size, largest first (ties: family, then id), and placed by first fit into
/// the banks in order; a file never crosses a bank. A scene script is relocated to the low 16 bits of
/// its address. The image is 2 MiB when everything fits the banks `$20-$3F`, else 4 MiB (banks up to
/// `$7D`). A face's record is derived from its HD picture in the palette row of the ROM that the game
/// draws the faces in ([`derive::face_palette`]). The set id is the FNV-1a 64 of the text
/// `"{id}@{version}:{crc32 of the pack's data in [[data]], [[scene]], [[messages]], [[map]], [[triggers]], [[tables]],
/// [[face]], [[feature]] and `[[chapter.cast]]` order};"` for each pack, sorted by id.
///
/// # Errors
///
/// [`PackError::RomSize`] if `rom` is not 1 MiB, [`PackError::Scene`] if a scene does not assemble,
/// [`PackError::DoesNotFit`] if the data does not fit the banks or the directory, [`PackError::Art`] if a
/// face's picture does not derive.
pub fn build(rom: &[u8], packs: &[Pack], chapter: Option<&str>) -> Result<Image, PackError> {
    if rom.len() != ROM_LEN {
        return Err(PackError::RomSize { len: rom.len() });
    }
    let faces = faces(rom, packs, |scope| applies(scope, chapter))?;
    let cast = cast(packs, chapter)?;
    let objects = object_art(rom, packs, |scope| applies(scope, chapter))?;
    let items = items(rom, packs, &faces, &objects, chapter)?;
    let cast = cast
        .into_iter()
        .map(|slot| {
            let unit = items
                .iter()
                .find(|item| item.family == Family::Unit && item.id == u16::from(slot.unit));
            let class = unit.and_then(|item| item.data.first().copied());
            ImageCast { slot, class }
        })
        .collect();
    let (len, addresses) = layout(&items)?;
    let mut bytes = padded(rom, len);
    for (item, &address) in items.iter().zip(&addresses) {
        let at = file_offset(address);
        let end = at + item.data.len();
        bytes[at..end].copy_from_slice(&item.data);
        if !item.relocs.is_empty() {
            relocate(&mut bytes[at..end], &item.relocs, address as u16);
        }
    }
    if !items.is_empty() {
        write_directory(&mut bytes, &items, &addresses);
    }
    let mut placements: Vec<Placement> = items
        .iter()
        .zip(&addresses)
        .map(|(item, &address)| Placement {
            family: item.family,
            id: item.id,
            address,
            len: item.data.len() as u32,
        })
        .collect();
    placements.sort_by_key(|placement| (placement.family, placement.id));
    let map_art = map_arts(packs, chapter, &items, &addresses);
    drop(items);
    Ok(Image {
        crc32: ssd_rom::crc32(&bytes),
        bytes,
        // The id names the set of packs, not the session: every entry counts.
        set_id: set_id(packs),
        placements,
        map_art,
        map_props: map_props(packs, chapter),
        stills: stills(packs, chapter),
        battle_art: battle_art(packs, chapter),
        faces,
        pose_variants: pose_variants(packs, chapter),
        pose_stand_ins: pose_stand_ins(packs, chapter),
        cast,
        objects,
    })
}

/// The chapter `chapter` of `packs`: none for the main story (`None`) and for a name no pack has.
fn session_chapter(packs: &[Pack], chapter: Option<&str>) -> Result<Option<Chapter>, PackError> {
    let Some(session) = chapter else { return Ok(None) };
    for pack in packs {
        for entry in &pack.manifest.chapters {
            let chapters = pack.chapters(entry)?.unwrap_or_default();
            if let Some(found) = chapters.into_iter().find(|one| one.id == session) {
                return Ok(Some(found));
            }
        }
    }
    Ok(None)
}

/// The cast of the chapter `chapter` of `packs`: none for the main story (`None`) and for a chapter without a cast.
fn cast(packs: &[Pack], chapter: Option<&str>) -> Result<Vec<CastSlot>, PackError> {
    Ok(session_chapter(packs, chapter)?.map(|found| found.cast).unwrap_or_default())
}

/// The pose variants of `packs`, in the order of the packs: each `[[pose_variant]]` entry with its condition. An entry whose
/// condition is not known is left out (the pack is refused at load).
fn pose_variants(packs: &[Pack], chapter: Option<&str>) -> Vec<PoseArt> {
    packs
        .iter()
        .flat_map(|pack| {
            let entries = pack.manifest.pose_variant.iter();
            entries.filter(move |entry| applies(&entry.chapters, chapter)).filter_map(|entry| {
                Some(PoseArt {
                    pack: pack.manifest.pack.id.clone(),
                    art: entry.art.clone(),
                    when: crate::pose::Condition::from_name(&entry.when)?,
                    margin: entry.margin,
                    file: entry.file.clone(),
                })
            })
        })
        .collect()
}

/// The stand-ins of `packs`, in the order of the packs.
fn pose_stand_ins(packs: &[Pack], chapter: Option<&str>) -> Vec<PoseStandIn> {
    packs
        .iter()
        .flat_map(|pack| {
            let entries = pack.manifest.pose_stand_in.iter();
            entries.filter(move |entry| applies(&entry.chapters, chapter)).filter_map(|entry| {
                let [key, draw, as_mirrored] = crate::pose::stand_in_keys(entry)?;
                let when = match &entry.when {
                    Some(name) => Some(crate::pose::Condition::from_name(name)?),
                    None => None,
                };
                let pack = pack.manifest.pack.id.clone();
                Some(PoseStandIn { pack, key, draw, as_mirrored, when })
            })
        })
        .collect()
}

/// The faces of `packs` whose scope `keep` takes: each `[[face]]` picture read and derived in the palette row of `rom` that the game draws the faces
/// in, and its record made. A face whose file the pack does not hold is left out (the checks refuse it).
///
/// # Errors
///
/// [`PackError::Art`], naming the pack and the picture, if a picture is not a PNG or not 128 x 128 pixels.
pub(crate) fn faces(
    rom: &[u8],
    packs: &[Pack],
    keep: impl Fn(&[String]) -> bool,
) -> Result<Vec<FaceArt>, PackError> {
    let mut faces = Vec::new();
    for pack in packs {
        for entry in pack.manifest.face.iter().filter(|entry| keep(&entry.chapters)) {
            let Some(bytes) = pack.files.get(&entry.hd) else { continue };
            let pack_id = pack.manifest.pack.id.clone();
            let refused = |detail: String| PackError::Art {
                pack: pack_id.clone(),
                file: entry.hd.clone(),
                detail,
            };
            let row = derive::face_palette(rom)
                .ok_or_else(|| refused("the ROM has no palette row for the faces".to_owned()))?;
            let picture = derive::read_png(bytes).map_err(|e| refused(e.to_string()))?;
            let face = derive::derive_face(&picture, row).map_err(|e| refused(e.to_string()))?;
            let record = derive::face_record(&face.tiles)
                .ok_or_else(|| refused("the face's record is empty".to_owned()))?;
            faces.push(FaceArt {
                pack: pack_id.clone(),
                id: u16::from(entry.id),
                picture: entry.hd.clone(),
                tiles: derive::record_tiles(&face.tiles),
                palette: face.palette,
                record,
            });
        }
    }
    Ok(faces)
}

/// The HD tiles of the pack maps of `packs`: for each `[[map_art]]` entry, the size and the grid address of its map (the
/// header and grid slots of the image). An entry whose map has no slots is left out (the checks refuse it).
fn map_arts(
    packs: &[Pack],
    chapter: Option<&str>,
    items: &[Item<'_>],
    addresses: &[u32],
) -> Vec<MapArt> {
    let slot = |family: Family, id: u16| {
        items
            .iter()
            .zip(addresses)
            .find(|(item, _)| item.family == family && item.id == id)
            .map(|(item, &address)| (item, address))
    };
    let mut arts = Vec::new();
    for pack in packs {
        let entries = pack.manifest.map_art.iter();
        for entry in entries.filter(|entry| applies(&entry.chapters, chapter)) {
            let id = u16::from(entry.map);
            let header = slot(Family::MapHeader, id);
            let grid = slot(Family::MapBlocks, id);
            let (Some((header, _)), Some((_, grid))) = (header, grid) else { continue };
            let (Some(&width), Some(&height)) = (header.data.first(), header.data.get(1)) else {
                continue;
            };
            // A map with a field set has its own table; the set's number is the slot's byte.
            let metatiles = slot(Family::MapFieldSet, id)
                .and_then(|(set, _)| set.data.first().copied())
                .and_then(|number| slot(Family::FieldSetMetatiles, u16::from(number)))
                .map_or(GAME_METATILES, |(_, address)| address);
            arts.push(MapArt {
                pack: pack.manifest.pack.id.clone(),
                map: entry.map,
                blocks: (width, height),
                grid,
                tiles: entry.tiles.clone(),
                metatiles,
            });
        }
    }
    arts
}

/// The ids of the pack maps of `packs` in the session of `chapter`.
pub(crate) fn session_map_ids(
    packs: &[Pack],
    chapter: Option<&str>,
) -> std::collections::BTreeSet<u8> {
    let maps = packs.iter().flat_map(|pack| pack.manifest.map.iter());
    maps.filter(|entry| applies(&entry.chapters, chapter)).map(|entry| entry.id).collect()
}

/// The props of the pack maps of `packs` in the session of `chapter` (the checks refuse a condition that does not read). A
/// prop of a map the session does not have is left out.
fn map_props(packs: &[Pack], chapter: Option<&str>) -> Vec<MapProp> {
    let maps = session_map_ids(packs, chapter);
    let mut props = Vec::new();
    for pack in packs {
        let entries = pack.manifest.map_prop.iter();
        let here = |entry: &&crate::manifest::MapPropEntry| {
            applies(&entry.chapters, chapter) && maps.contains(&entry.map)
        };
        for entry in entries.filter(here) {
            let Ok(when) = crate::trigger::flag_conditions(&entry.when) else { continue };
            props.push(MapProp {
                pack: pack.manifest.pack.id.clone(),
                map: entry.map,
                at: entry.at,
                file: entry.file.clone(),
                when,
            });
        }
    }
    props
}

/// The battle backgrounds of `packs` in the session of `chapter`, each with the maps of it that the session has (an entry
/// none of whose maps it has is left out).
fn battle_art(packs: &[Pack], chapter: Option<&str>) -> Vec<BattleArt> {
    let session = session_map_ids(packs, chapter);
    packs
        .iter()
        .flat_map(|pack| {
            let entries = pack.manifest.battle_background.iter();
            let session = &session;
            // An entry with `like` names no layer: it is in the map's header ([`battle_like`]).
            entries.filter(move |entry| applies(&entry.chapters, chapter)).filter_map(
                move |entry| {
                    let maps: Vec<u8> =
                        entry.maps.iter().copied().filter(|map| session.contains(map)).collect();
                    if maps.is_empty() {
                        return None;
                    }
                    Some(BattleArt {
                        pack: pack.manifest.pack.id.clone(),
                        maps,
                        replaces: entry.replaces.clone()?,
                        file: entry.file.clone(),
                    })
                },
            )
        })
        .collect()
}

/// The original map whose battle background the pack map `map` of `pack` takes in the session of `chapter`: the `like` of
/// a `[[battle_background]]` of the map, else its `palette_like`. The last byte of the map's header.
fn battle_like(pack: &Pack, chapter: Option<&str>, map: &crate::map::PackMap) -> u8 {
    let entries = pack.manifest.battle_background.iter();
    entries
        .filter(|entry| entry.maps.contains(&map.id) && applies(&entry.chapters, chapter))
        .find_map(|entry| entry.like)
        .unwrap_or(map.palette_like)
}

/// The scene stills of `packs` in the session of `chapter`.
fn stills(packs: &[Pack], chapter: Option<&str>) -> Vec<StillArt> {
    packs
        .iter()
        .flat_map(|pack| {
            let entries = pack.manifest.still.iter();
            entries.filter(move |entry| applies(&entry.chapters, chapter)).map(|entry| StillArt {
                pack: pack.manifest.pack.id.clone(),
                id: entry.id,
                file: entry.file.clone(),
            })
        })
        .collect()
}

/// `rom` followed by zeros, `len` bytes in all.
#[must_use]
pub fn padded(rom: &[u8], len: usize) -> Vec<u8> {
    let mut bytes = rom.to_vec();
    bytes.resize(len, 0);
    bytes
}

/// Whether the data of `packs` in the session of `chapter` fits the banks and the directory (see [`build`]). A scene that does not
/// assemble, or a face that does not derive, is not counted here: [`crate::check_set`] refuses it, with its line.
pub(crate) fn fits(rom: &[u8], packs: &[Pack], chapter: Option<&str>) -> Result<(), PackError> {
    let Ok(faces) = faces(rom, packs, |scope| applies(scope, chapter)) else { return Ok(()) };
    let Ok(objects) = object_art(rom, packs, |scope| applies(scope, chapter)) else {
        return Ok(());
    };
    match items(rom, packs, &faces, &objects, chapter) {
        Ok(items) => layout(&items).map(|_| ()),
        Err(error @ (PackError::DoesNotFit { .. } | PackError::Form { .. })) => Err(error),
        Err(_) => Ok(()),
    }
}

/// The data of `packs` that the layout places: the slots whose files are in the packs and are not too
/// large (the other cases are refusals of [`crate::check_set`]), the scene scripts, assembled, the messages,
/// compiled, with their strings numbered (see [`text_items`]), the maps, the triggers, and the records of `faces`.
///
/// # Errors
///
/// [`PackError::Scene`] for a scene that does not assemble, [`PackError::Message`] for a message that does not
/// compile, [`PackError::DoesNotFit`] for a string index past [`text::MAX_INDEX`].
fn items<'a>(
    rom: &[u8],
    packs: &'a [Pack],
    faces: &'a [FaceArt],
    objects: &[ObjectArt],
    chapter: Option<&str>,
) -> Result<Vec<Item<'a>>, PackError> {
    let mut items: Vec<Item<'_>> = Vec::new();
    // The `[[form]]` rows of the session's tables: the session's table of forms is built from them below.
    let mut forms: Vec<crate::forms::Given> = Vec::new();
    // The field sets the session's maps name, numbered in the order of the packs.
    let mut set_number = 1_u16;
    for pack in packs {
        let (found, used) = field_set_items(rom, pack, set_number, chapter)?;
        items.extend(found);
        set_number += used;
    }
    // The features the session's own entries give: they replace another pack's global entry (the checks refuse any
    // other pair).
    let mut replaced = std::collections::BTreeSet::new();
    for pack in packs {
        let slots = pack.features_where(chapter, |_, entry| !entry.chapters.is_empty())?;
        replaced.extend(slots.iter().map(|slot| slot.id));
    }
    for pack in packs {
        for entry in &pack.manifest.data {
            let Some(family) = Family::from_name(&entry.family) else { continue };
            if family.is_text() {
                continue;
            }
            let Some(data) = pack.files.get(&entry.file) else { continue };
            if data.len() <= MAX_FILE_LEN {
                items.push(Item {
                    family,
                    id: entry.id,
                    data: Cow::Borrowed(data),
                    relocs: Vec::new(),
                    align: 1,
                });
            }
        }
        let scenes = pack.manifest.scene.iter();
        for entry in scenes.filter(|entry| applies(&entry.chapters, chapter)) {
            let Some(script) = pack.scene(entry)? else { continue };
            if script.bytes.len() <= MAX_FILE_LEN {
                items.push(Item {
                    family: Family::Script,
                    id: entry.id,
                    data: Cow::Owned(script.bytes),
                    relocs: script.relocs,
                    align: 1,
                });
            }
        }
        let tables = pack.manifest.tables.iter();
        for entry in tables.filter(|entry| applies(&entry.chapters, chapter)) {
            let Some(slots) = pack.tables(entry)? else { continue };
            for mut slot in slots {
                // The tables give the picture's path: the derived art takes its place below.
                if slot.family == Family::ObjectPortrait {
                    continue;
                }
                if slot.family == Family::Form {
                    forms.push(crate::forms::Given {
                        pack: pack.manifest.pack.id.clone(),
                        file: entry.file.clone(),
                        row: slot,
                    });
                    continue;
                }
                if slot.family == Family::CommandAppend {
                    let refused = || PackError::Manifest {
                        path: pack.manifest.pack.id.clone(),
                        message: format!(
                            "unit {}: its command list cannot be read, or the joined list is too long",
                            slot.id
                        ),
                    };
                    if i64::from(slot.id) >= crate::tables::ORIGINAL_UNITS {
                        // A unit of the pack: the slots go after the list an earlier file gave it.
                        let given = items
                            .iter_mut()
                            .find(|item| item.family == Family::CommandList && item.id == slot.id)
                            .ok_or_else(refused)?;
                        let list = crate::tables::command_list_commands(&given.data)
                            .and_then(|list| crate::tables::joined_command_list(list, &slot.bytes))
                            .ok_or_else(refused)?;
                        given.data = Cow::Owned(list);
                        continue;
                    }
                    slot.bytes = crate::tables::appended_command_list(rom, slot.id, &slot.bytes)
                        .ok_or_else(refused)?;
                    slot.family = Family::CommandList;
                }
                items.push(Item {
                    family: slot.family,
                    id: slot.id,
                    data: Cow::Owned(slot.bytes),
                    relocs: Vec::new(),
                    align: 1,
                });
            }
        }
        for slot in pack.features_where(chapter, |id, entry| {
            !entry.chapters.is_empty() || !replaced.contains(&id)
        })? {
            items.push(Item {
                family: slot.family,
                id: slot.id,
                data: Cow::Owned(slot.bytes),
                relocs: Vec::new(),
                align: 1,
            });
        }
        let maps = pack.manifest.map.iter();
        for entry in maps.filter(|entry| applies(&entry.chapters, chapter)) {
            let Some(map) = pack.map(entry)? else { continue };
            let refused = |error| PackError::Map {
                pack: pack.manifest.pack.id.clone(),
                file: entry.file.clone(),
                error,
            };
            let mut data = map.compile().map_err(refused)?;
            data.header.push(battle_like(pack, chapter, &map));
            if data.blocks.len() > MAX_FILE_LEN {
                return Err(PackError::DoesNotFit {
                    detail: format!(
                        "map {} needs {} bytes of grid and block definitions: a bank holds 32768",
                        map.id,
                        data.blocks.len()
                    ),
                });
            }
            let id = u16::from(map.id);
            for (index, chunk) in data.chunks.into_iter().enumerate() {
                items.push(Item {
                    family: Family::MapBlocksMore,
                    id: crate::map::chunk_slot(map.id, index as u8 + 1),
                    data: Cow::Owned(chunk),
                    relocs: Vec::new(),
                    align: 256,
                });
            }
            items.push(Item {
                family: Family::MapHeader,
                id,
                data: Cow::Owned(data.header),
                relocs: Vec::new(),
                align: 1,
            });
            items.push(Item {
                family: Family::MapBlocks,
                id,
                data: Cow::Owned(data.blocks),
                relocs: Vec::new(),
                align: 256,
            });
            items.push(Item {
                family: Family::MapObjects,
                id,
                data: Cow::Owned(data.objects),
                relocs: Vec::new(),
                align: 1,
            });
            items.push(Item {
                family: Family::MapZones,
                id,
                data: Cow::Owned(data.zones),
                relocs: Vec::new(),
                align: 1,
            });
        }
    }
    // A chapter's session says so, with the level its party starts at, then the rule of its `join`s: `join_below + 1`
    // (0 without one) and the level floor.
    if let Some(session) = session_chapter(packs, chapter)? {
        items.push(Item {
            family: Family::ChapterStart,
            id: 0,
            data: Cow::Owned(vec![
                crate::chapter::START_LEVEL as u8,
                session.join_below.map_or(0, |below| below + 1),
                session.level_floor as u8,
            ]),
            relocs: Vec::new(),
            align: 1,
        });
    }
    // The cast of the session's chapter. A name that does not encode was refused when its file was read.
    for slot in cast(packs, chapter)? {
        items.extend(slot.compiled().unwrap_or_default().into_iter().map(|item| Item {
            family: item.family,
            id: item.id,
            data: Cow::Owned(item.bytes),
            relocs: Vec::new(),
            align: 1,
        }));
    }
    items.extend(trigger_item(packs, chapter)?);
    items.extend(door_item(packs, chapter)?);
    items.extend(shop_item(packs, chapter)?);
    items.extend(shop_lines_item(packs, chapter)?);
    items.extend(gravity_item(packs, chapter)?);
    items.extend(ladder_items(packs, chapter)?);
    items.extend(cue_items(packs, chapter)?);
    items.extend(text_items(packs, chapter)?);
    let have = |family: Family, id: u16| {
        items
            .iter()
            .find(|item| item.family == family && item.id == id)
            .map(|item| item.data.to_vec())
    };
    let form_items = crate::forms::session(rom, have, forms)?;
    items.extend(form_items.into_iter().map(|item| Item {
        family: item.family,
        id: item.id,
        data: Cow::Owned(item.bytes),
        relocs: Vec::new(),
        align: 1,
    }));
    for face in faces {
        items.push(Item {
            family: Family::Face,
            id: face.id,
            data: Cow::Borrowed(&face.record),
            relocs: Vec::new(),
            align: 1,
        });
    }
    for object in objects {
        items.push(Item {
            family: Family::ObjectPortrait,
            id: object.id,
            data: Cow::Owned(object.data()),
            relocs: Vec::new(),
            align: 1,
        });
    }
    items.sort_by(|a, b| {
        b.data.len().cmp(&a.data.len()).then(a.family.cmp(&b.family)).then(a.id.cmp(&b.id))
    });
    Ok(items)
}

/// The item of the triggers of `packs` in the session of `chapter`: the triggers of every pack, in the order of the packs' ids (so the numbers of a set do
/// not depend on the order it is loaded in), compiled by [`trigger::encode`] (sorted by map id). It is slot 0 of
/// `Family::Triggers`; a set without triggers has no item.
///
/// # Errors
///
/// [`PackError::DoesNotFit`] for more triggers than a set holds, or an item larger than a bank.
fn trigger_item(packs: &[Pack], chapter: Option<&str>) -> Result<Option<Item<'static>>, PackError> {
    let mut by_id: Vec<&Pack> = packs.iter().collect();
    by_id.sort_by(|a, b| a.manifest.pack.id.cmp(&b.manifest.pack.id));
    let mut triggers = Vec::new();
    for pack in by_id {
        triggers.extend(pack.compiled_triggers(chapter)?);
    }
    if triggers.is_empty() {
        return Ok(None);
    }
    let data = trigger::encode(&triggers)
        .map_err(|error| PackError::DoesNotFit { detail: error.to_string() })?;
    if data.len() > MAX_FILE_LEN {
        return Err(PackError::DoesNotFit {
            detail: format!("the triggers need {} bytes: a bank holds 32768", data.len()),
        });
    }
    Ok(Some(Item {
        family: Family::Triggers,
        id: 0,
        data: Cow::Owned(data),
        relocs: Vec::new(),
        align: 1,
    }))
}

/// The item of the doors of `packs` in the session of `chapter`, slot 1 of `Family::Triggers`: the doors of every pack in the order of the packs' ids,
/// compiled by [`crate::door::encode`] (sorted by map id). A set without doors has no item.
///
/// # Errors
///
/// [`PackError::DoesNotFit`] for more doors than a set holds, or an item larger than a bank.
fn door_item(packs: &[Pack], chapter: Option<&str>) -> Result<Option<Item<'static>>, PackError> {
    let mut by_id: Vec<&Pack> = packs.iter().collect();
    by_id.sort_by(|a, b| a.manifest.pack.id.cmp(&b.manifest.pack.id));
    let mut doors = Vec::new();
    for pack in by_id {
        doors.extend(pack.compiled_doors(chapter)?);
    }
    if doors.is_empty() {
        return Ok(None);
    }
    let data = crate::door::encode(&doors)
        .map_err(|error| PackError::DoesNotFit { detail: error.to_string() })?;
    if data.len() > MAX_FILE_LEN {
        return Err(PackError::DoesNotFit {
            detail: format!("the doors need {} bytes: a bank holds 32768", data.len()),
        });
    }
    Ok(Some(Item {
        family: Family::Triggers,
        id: 1,
        data: Cow::Owned(data),
        relocs: Vec::new(),
        align: 1,
    }))
}

/// The slot of the shops' item in `Family::Triggers`.
const SHOPS_SLOT: u16 = 2;

/// The item of the shops of `packs` in the session of `chapter`, slot 2 of `Family::Triggers`: the shops of every pack in the order of the packs' ids,
/// compiled by [`crate::shop::encode`] (sorted by map id). A set without shops has no item.
///
/// # Errors
///
/// [`PackError::DoesNotFit`] for more shops than a set holds.
fn shop_item(packs: &[Pack], chapter: Option<&str>) -> Result<Option<Item<'static>>, PackError> {
    let mut by_id: Vec<&Pack> = packs.iter().collect();
    by_id.sort_by(|a, b| a.manifest.pack.id.cmp(&b.manifest.pack.id));
    let mut shops = Vec::new();
    for pack in by_id {
        shops.extend(pack.compiled_shops(chapter)?);
    }
    if shops.is_empty() {
        return Ok(None);
    }
    let data = crate::shop::encode(&shops)
        .map_err(|error| PackError::DoesNotFit { detail: error.to_string() })?;
    Ok(Some(Item {
        family: Family::Triggers,
        id: SHOPS_SLOT,
        data: Cow::Owned(data),
        relocs: Vec::new(),
        align: 1,
    }))
}

/// The item of the own lines and the keeperless shops of the session of `chapter` (see [`crate::shop_lines`]), made only
/// when a shop of the session has either. A line whose message the session does not have is left to the original.
///
/// # Errors
///
/// As [`items`]; [`PackError::DoesNotFit`] for a message that does not fit its line.
fn shop_lines_item(
    packs: &[Pack],
    chapter: Option<&str>,
) -> Result<Option<Item<'static>>, PackError> {
    let mut by_id: Vec<&Pack> = packs.iter().collect();
    by_id.sort_by(|a, b| a.manifest.pack.id.cmp(&b.manifest.pack.id));
    let mut built = Vec::new();
    for pack in by_id {
        let shops = pack.compiled_shops(chapter)?;
        if shops.iter().all(|shop| shop.own == crate::shop::Own::default()) {
            continue;
        }
        let messages = pack.compiled_messages(chapter)?;
        for shop in shops.iter().filter(|shop| shop.own != crate::shop::Own::default()) {
            let mut lines = Vec::new();
            for &(kind, id) in &shop.own.lines {
                let Some(message) = messages.iter().find(|message| message.id == id) else {
                    continue;
                };
                let string = crate::shop_lines::string(kind, &message.string, !shop.own.keeperless)
                    .map_err(|detail| PackError::DoesNotFit { detail })?;
                lines.push((kind, string));
            }
            built.push(crate::shop_lines::Built {
                map: shop.map,
                object: shop.object,
                keeperless: shop.own.keeperless,
                lines,
            });
        }
    }
    Ok((!built.is_empty()).then(|| Item {
        family: Family::Triggers,
        id: crate::shop_lines::SLOT,
        data: Cow::Owned(crate::shop_lines::encode(&built)),
        relocs: Vec::new(),
        align: 1,
    }))
}

/// The item of the gravity capsule of `packs` in the session of `chapter`, slot 4 of `Family::Triggers`: the machines and gravities of every pack in the
/// order of the packs' ids, compiled by [`crate::gravity::encode`]. A set without either has no item.
///
/// # Errors
///
/// [`PackError::DoesNotFit`] for more machines or gravities than a set holds, or two gravities with one label.
fn gravity_item(packs: &[Pack], chapter: Option<&str>) -> Result<Option<Item<'static>>, PackError> {
    let mut by_id: Vec<&Pack> = packs.iter().collect();
    by_id.sort_by(|a, b| a.manifest.pack.id.cmp(&b.manifest.pack.id));
    let mut all = crate::gravity::Capsule::default();
    for pack in by_id {
        let capsule = pack.compiled_capsule(chapter)?;
        all.machines.extend(capsule.machines);
        all.gravities.extend(capsule.gravities);
    }
    if all.machines.is_empty() && all.gravities.is_empty() {
        return Ok(None);
    }
    let data = crate::gravity::encode(&all)
        .map_err(|error| PackError::DoesNotFit { detail: error.to_string() })?;
    Ok(Some(Item {
        family: Family::Triggers,
        id: crate::gravity::SLOT,
        data: Cow::Owned(data),
        relocs: Vec::new(),
        align: 1,
    }))
}

/// The items of the ladders of `packs` in the session of `chapter` ([`crate::ladder`]): one slot of `Family::Ladder` a
/// ladder, by its number. A set without ladders has none.
///
/// # Errors
///
/// [`PackError::Ladder`] for a refused ladder, or a number that two ladders of the session have.
fn ladder_items(packs: &[Pack], chapter: Option<&str>) -> Result<Vec<Item<'static>>, PackError> {
    let mut by_id: Vec<&Pack> = packs.iter().collect();
    by_id.sort_by(|a, b| a.manifest.pack.id.cmp(&b.manifest.pack.id));
    let mut all = Vec::new();
    let mut items = Vec::new();
    for pack in by_id {
        for (file, ladder) in pack.compiled_ladders(chapter)? {
            all.push(ladder.clone());
            crate::ladder::distinct(&all).map_err(|error| PackError::Ladder {
                pack: pack.manifest.pack.id.clone(),
                file,
                error,
            })?;
            items.push(Item {
                family: Family::Ladder,
                id: u16::from(ladder.id),
                data: Cow::Owned(crate::ladder::encode(&ladder)),
                relocs: Vec::new(),
                align: 1,
            });
        }
    }
    Ok(items)
}

/// The items of the music cues of `packs` in the session of `chapter` ([`crate::music`]), slots [`crate::music::SLOT`] and, for fallbacks of the
/// later themes, [`crate::music::MORE_SLOT`] of `Family::Triggers`. A set without cues has none. The tracks of a music pack are not here: the host plays them.
///
/// # Errors
///
/// [`PackError::DoesNotFit`] for cues two packs give differently, or more than the item holds.
fn cue_items(packs: &[Pack], chapter: Option<&str>) -> Result<Vec<Item<'static>>, PackError> {
    let mut by_id: Vec<&Pack> = packs.iter().collect();
    by_id.sort_by(|a, b| a.manifest.pack.id.cmp(&b.manifest.pack.id));
    let mut all = crate::music::Cues::default();
    for pack in by_id {
        let cues = pack.compiled_cues(chapter)?;
        all.merge(&cues).map_err(|detail| PackError::DoesNotFit {
            detail: format!("pack `{}`: {detail}", pack.manifest.pack.id),
        })?;
    }
    all.stand_ins().map_err(|detail| PackError::DoesNotFit { detail })?;
    if all.is_empty() {
        return Ok(Vec::new());
    }
    let data = all.encode().map_err(|detail| PackError::DoesNotFit { detail })?;
    let item = |id, data| Item {
        family: Family::Triggers,
        id,
        data: Cow::Owned(data),
        relocs: Vec::new(),
        align: 1,
    };
    let more = all.encode_more().map(|data| item(crate::music::MORE_SLOT, data));
    Ok(std::iter::once(item(crate::music::SLOT, data)).chain(more).collect())
}

/// The items of the messages of `packs`: each message's list (family `message`, its id) and its string (the
/// family of its table, the index). The packs are taken in the order of their ids, so the indices of a set do
/// not depend on the order it is loaded in; within a pack, the messages take the indices in the order the file
/// gives them, and each table's first index is the original's count (see [`text::FIRST_DIALOGUE`]).
///
/// # Errors
///
/// As [`items`]: the messages that do not compile, and [`PackError::DoesNotFit`] for an index past the table's
/// reach ([`text::MAX_INDEX`]).
fn text_items(packs: &[Pack], chapter: Option<&str>) -> Result<Vec<Item<'static>>, PackError> {
    let mut by_id: Vec<&Pack> = packs.iter().collect();
    by_id.sort_by(|a, b| a.manifest.pack.id.cmp(&b.manifest.pack.id));
    let mut next = [Window::Dialogue.first_index(), Window::Narration.first_index()];
    let mut items = Vec::new();
    for pack in by_id {
        for message in pack.compiled_messages(chapter)? {
            let slot = match message.window {
                Window::Dialogue => 0,
                Window::Narration => 1,
            };
            let index = next[slot];
            if index > text::MAX_INDEX {
                return Err(PackError::DoesNotFit {
                    detail: format!(
                        "the strings of table {} run past index ${:04X}",
                        message.window.table(),
                        text::MAX_INDEX
                    ),
                });
            }
            next[slot] += 1;
            let family =
                if message.window == Window::Dialogue { Family::String2 } else { Family::String3 };
            items.push(Item {
                family: Family::Message,
                id: message.id,
                data: Cow::Owned(message.list(index).to_vec()),
                relocs: Vec::new(),
                align: 1,
            });
            items.push(Item {
                family,
                id: index,
                data: Cow::Owned(message.string),
                relocs: Vec::new(),
                align: 1,
            });
        }
    }
    Ok(items)
}

/// The items of the field sets of `pack` that its maps in the session of `chapter` name (see [`crate::field_set`]): for
/// each such set, numbered from `first`, its tiles, metatile table, walk table, ground table and palette; for each map that
/// names one, the set's number. Also the number of sets built. A set no map of the session names is read (it must be
/// valid) and not built.
///
/// # Errors
///
/// [`PackError::FieldSet`] for a set that is refused or a map that names a set the pack does not have.
pub(crate) fn field_set_items(
    rom: &[u8],
    pack: &Pack,
    first: u16,
    chapter: Option<&str>,
) -> Result<(Vec<Item<'static>>, u16), PackError> {
    let id = pack.manifest.pack.id.clone();
    let sets = pack.field_sets()?;
    let mut maps = Vec::new();
    let in_session = pack.manifest.map.iter().filter(|entry| applies(&entry.chapters, chapter));
    for entry in in_session {
        if let Some(map) = pack.map(entry)? {
            maps.push((entry.id, map));
        }
    }
    for (map_id, map) in &maps {
        let named = map.field_set.as_deref();
        if let Some(name) = named.filter(|name| !sets.iter().any(|set| set.id == *name)) {
            let file =
                pack.session_map(*map_id, chapter).map_or_else(String::new, |e| e.file.clone());
            return Err(PackError::FieldSet {
                pack: id,
                file,
                error: crate::field_set::FieldSetError::UnknownSet {
                    map: *map_id,
                    set: name.to_owned(),
                },
            });
        }
    }
    let mut items = Vec::new();
    let mut number = first;
    for set in &sets {
        let users: Vec<(u8, &crate::map::PackMap)> = maps
            .iter()
            .filter(|(_, map)| map.field_set.as_deref() == Some(set.id.as_str()))
            .map(|(map_id, map)| (*map_id, map))
            .collect();
        if users.is_empty() {
            continue;
        }
        let file = pack
            .manifest
            .field_set
            .iter()
            .find(|entry| entry.id == set.id)
            .map_or_else(String::new, |entry| entry.file.clone());
        let built = crate::field_set::build_set(rom, set, &users)
            .map_err(|error| PackError::FieldSet { pack: id.clone(), file, error })?;
        let item = |family: Family, id: u16, data: Vec<u8>| Item {
            family,
            id,
            data: Cow::Owned(data),
            relocs: Vec::new(),
            align: 1,
        };
        // The item is the number of tiles (16 bits, low byte first) and then the tiles: the directory holds no lengths, and the
        // game uploads exactly the set's tiles.
        let mut tiles = (built.tile_count() as u16).to_le_bytes().to_vec();
        tiles.extend_from_slice(&built.tiles);
        items.push(item(Family::FieldSetTiles, number, tiles));
        items.push(item(Family::FieldSetMetatiles, number, built.metatiles));
        items.push(item(Family::FieldSetWalk, number, built.walk));
        items.push(item(Family::FieldSetGround, number, built.ground));
        items.push(item(Family::FieldSetPalette, number, built.palette));
        for (map_id, _) in &users {
            items.push(item(Family::MapFieldSet, u16::from(*map_id), vec![number as u8]));
        }
        number += 1;
    }
    Ok((items, number - first))
}

/// The walk table of each map of `pack` that names a field set, by map id, as the image holds it
/// ([`crate::field_set::Built::walk`]): what the game reads for the map's collision. Every `[[map]]` entry counts, whatever
/// its scope: for a pack whose chapters give one map id twice, [`session_field_set_walks`] gives a session's.
///
/// # Errors
///
/// [`PackError::FieldSet`] for a set that is refused.
pub fn field_set_walks(
    rom: &[u8],
    pack: &Pack,
) -> Result<std::collections::BTreeMap<u8, Vec<u8>>, PackError> {
    walks_where(rom, pack, |_| true)
}

/// The walk table of each map of `pack` in the session of `chapter` (see [`crate::applies`]) that names a field set, by map
/// id, as that session's image holds it: what the game reads for the map's collision. Used to judge a chapter's save
/// against a map ([`crate::home::bring_home`]).
///
/// # Errors
///
/// [`PackError::FieldSet`] for a set that is refused.
pub fn session_field_set_walks(
    rom: &[u8],
    pack: &Pack,
    chapter: Option<&str>,
) -> Result<std::collections::BTreeMap<u8, Vec<u8>>, PackError> {
    walks_where(rom, pack, |scope| applies(scope, chapter))
}

/// The walk tables of the maps of `pack` whose scope `keep` takes, by map id.
fn walks_where(
    rom: &[u8],
    pack: &Pack,
    keep: impl Fn(&[String]) -> bool,
) -> Result<std::collections::BTreeMap<u8, Vec<u8>>, PackError> {
    let id = pack.manifest.pack.id.clone();
    let sets = pack.field_sets()?;
    let mut maps = Vec::new();
    for entry in pack.manifest.map.iter().filter(|entry| keep(&entry.chapters)) {
        if let Some(map) = pack.map(entry)? {
            maps.push((entry.id, map));
        }
    }
    let mut walks = std::collections::BTreeMap::new();
    for set in &sets {
        let users: Vec<(u8, &crate::map::PackMap)> = maps
            .iter()
            .filter(|(_, map)| map.field_set.as_deref() == Some(set.id.as_str()))
            .map(|(map_id, map)| (*map_id, map))
            .collect();
        if users.is_empty() {
            continue;
        }
        let built = crate::field_set::build_set(rom, set, &users).map_err(|error| {
            let file = pack
                .manifest
                .field_set
                .iter()
                .find(|entry| entry.id == set.id)
                .map_or_else(String::new, |entry| entry.file.clone());
            PackError::FieldSet { pack: id.clone(), file, error }
        })?;
        for (map_id, _) in &users {
            walks.insert(*map_id, built.walk.clone());
        }
    }
    Ok(walks)
}

/// The families `items` have.
fn family_count(items: &[Item<'_>]) -> usize {
    items.iter().map(|item| item.family).collect::<std::collections::BTreeSet<_>>().len()
}

/// The bytes the directory of `items` needs.
fn directory_needs(items: &[Item<'_>]) -> usize {
    HEADER_LEN + DESCRIPTOR_LEN * family_count(items) + ENTRY_LEN * items.len()
}

/// The bytes the image keeps for the directory of `items`.
fn directory_len(items: &[Item<'_>]) -> usize {
    directory_needs(items).next_multiple_of(DIRECTORY_STEP)
}

/// What a session uses of what an image holds (see [`stats`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stats {
    /// The directory's entries, and the most it holds with the session's families.
    pub entries: usize,
    pub entries_max: usize,
    /// The strings the packs add to table 2 (dialogue) and table 3 (narration).
    pub dialogue: usize,
    pub narration: usize,
    pub triggers: usize,
    pub doors: usize,
    pub shops: usize,
    pub scenes: usize,
    pub maps: usize,
    /// The image's length in bytes.
    pub image_len: usize,
}

/// What the data of `packs` uses in the session of `chapter` (`None`: the main story).
///
/// # Errors
///
/// As [`build`].
pub fn stats(rom: &[u8], packs: &[Pack], chapter: Option<&str>) -> Result<Stats, PackError> {
    let faces = faces(rom, packs, |scope| applies(scope, chapter))?;
    let objects = object_art(rom, packs, |scope| applies(scope, chapter))?;
    let items = items(rom, packs, &faces, &objects, chapter)?;
    let (image_len, _) = layout(&items)?;
    let count = |family: Family| items.iter().filter(|item| item.family == family).count();
    // The triggers, the doors and the shops are one item each, whose first byte is their number.
    let listed = |slot: u16| {
        let item = items.iter().find(|item| item.family == Family::Triggers && item.id == slot);
        item.and_then(|item| item.data.first()).map_or(0, |&number| usize::from(number))
    };
    Ok(Stats {
        entries: items.len(),
        entries_max: (DIRECTORY_MAX - HEADER_LEN - DESCRIPTOR_LEN * family_count(&items))
            / ENTRY_LEN,
        dialogue: count(Family::String2),
        narration: count(Family::String3),
        triggers: listed(0),
        doors: listed(1),
        shops: listed(SHOPS_SLOT),
        scenes: count(Family::Script),
        maps: count(Family::MapHeader),
        image_len,
    })
}

/// The image length and the address of each item (in `items` order).
fn layout(items: &[Item<'_>]) -> Result<(usize, Vec<u32>), PackError> {
    if items.is_empty() {
        return Ok((0x20_0000, Vec::new()));
    }
    let directory = directory_needs(items);
    if directory > DIRECTORY_MAX {
        return Err(PackError::DoesNotFit {
            detail: format!(
                "the directory of {} entries needs {directory} bytes, the directory holds \
                 {DIRECTORY_MAX}",
                items.len()
            ),
        });
    }
    if let Some(addresses) = place(items, LAST_BANK_2_MIB) {
        return Ok((0x20_0000, addresses));
    }
    if let Some(addresses) = place(items, LAST_BANK_4_MIB) {
        return Ok((0x40_0000, addresses));
    }
    Err(PackError::DoesNotFit {
        detail: format!(
            "the data needs more than the banks ${FIRST_BANK:02X}-${LAST_BANK_4_MIB:02X} of a 4 MiB \
             image hold"
        ),
    })
}

/// First fit of `items` (sorted, largest first) into the banks `$20` to `last`, each bank's window
/// `$8000-$FFFF`, bank `$20` after the directory. `None` when one does not fit.
fn place(items: &[Item<'_>], last: u8) -> Option<Vec<u32>> {
    let banks = usize::from(last - FIRST_BANK) + 1;
    let mut used = vec![0_usize; banks];
    used[0] = directory_len(items);
    let mut addresses = Vec::with_capacity(items.len());
    for item in items {
        let len = item.data.len();
        let aligned = |used: usize| used.div_ceil(item.align) * item.align;
        let bank = (0..banks).find(|&bank| aligned(used[bank]) + len <= BANK_LEN)?;
        let start = aligned(used[bank]);
        let bus = (u32::from(FIRST_BANK) + bank as u32) << 16 | (0x8000 + start) as u32;
        addresses.push(bus);
        used[bank] = start + len;
    }
    Some(addresses)
}

/// The directory (see [`crate::family`]): the header, one descriptor per family present, then one
/// entry array per family, sorted by id.
fn write_directory(bytes: &mut [u8], items: &[Item<'_>], addresses: &[u32]) {
    let mut families: BTreeMap<Family, Vec<(u16, u32)>> = BTreeMap::new();
    for (item, &address) in items.iter().zip(addresses) {
        families.entry(item.family).or_default().push((item.id, address));
    }
    let base = file_offset(DIRECTORY_BUS);
    bytes[base..base + directory_len(items)].fill(0);
    bytes[base..base + 4].copy_from_slice(DIRECTORY_MAGIC);
    bytes[base + 4] = DIRECTORY_VERSION;
    bytes[base + 5] = families.len() as u8;
    let mut array = DIRECTORY_BUS + (HEADER_LEN + DESCRIPTOR_LEN * families.len()) as u32;
    for (index, (family, mut entries)) in families.into_iter().enumerate() {
        entries.sort_by_key(|&(id, _)| id);
        let at = base + HEADER_LEN + DESCRIPTOR_LEN * index;
        bytes[at] = family as u8;
        bytes[at + 2..at + 4].copy_from_slice(&(entries.len() as u16).to_le_bytes());
        bytes[at + 4..at + 8].copy_from_slice(&array.to_le_bytes());
        for (k, &(id, address)) in entries.iter().enumerate() {
            let entry = file_offset(array) + k * ENTRY_LEN;
            bytes[entry..entry + 2].copy_from_slice(&id.to_le_bytes());
            bytes[entry + 2..entry + 5].copy_from_slice(&address.to_le_bytes()[..3]);
            bytes[entry + 5] = 0;
        }
        array += (entries.len() * ENTRY_LEN) as u32;
    }
}

/// The offset in the image of a `LoROM` bus address (`$BB:8000-$FFFF`).
pub(crate) fn file_offset(bus: u32) -> usize {
    (bus >> 16) as usize * BANK_LEN + ((bus & 0xFFFF) as usize - 0x8000)
}

/// The set id (see [`build`]).
fn set_id(packs: &[Pack]) -> u64 {
    // A pack of tracks alone is host data (`crate::music`): it does not count, so that saves, states and replays of a
    // set are the same with it on or off.
    let mut sorted: Vec<&Pack> =
        packs.iter().filter(|pack| !crate::music::only_tracks(&pack.manifest)).collect();
    sorted.sort_by(|a, b| a.manifest.pack.id.cmp(&b.manifest.pack.id));
    let mut text = String::new();
    for pack in sorted {
        let mut data = Vec::new();
        // A field set's file and the palette and pictures it names are data of the set.
        let set_files: Vec<String> = pack
            .manifest
            .field_set
            .iter()
            .flat_map(|entry| {
                let named = pack
                    .files
                    .get(&entry.file)
                    .and_then(|bytes| std::str::from_utf8(bytes).ok())
                    .and_then(|text| crate::field_set::named_files(text).ok())
                    .unwrap_or_default();
                std::iter::once(entry.file.clone()).chain(named)
            })
            .collect();
        let files = pack
            .manifest
            .data
            .iter()
            .map(|entry| &entry.file)
            .chain(pack.manifest.scene.iter().map(|entry| &entry.file))
            .chain(pack.manifest.messages.iter().map(|entry| &entry.file))
            .chain(pack.manifest.map.iter().map(|entry| &entry.file))
            .chain(set_files.iter())
            .chain(pack.manifest.triggers.iter().map(|entry| &entry.file))
            .chain(pack.manifest.tables.iter().map(|entry| &entry.file))
            .chain(pack.manifest.face.iter().map(|entry| &entry.hd))
            .chain(pack.manifest.themes.iter().map(|entry| &entry.file));
        for file in files {
            if let Some(bytes) = pack.files.get(file) {
                data.extend_from_slice(bytes);
            }
        }
        // The pictures of the objects, which the tables files name.
        for object in objects_where(std::slice::from_ref(pack), |_| true).unwrap_or_default() {
            data.extend_from_slice(&object.picture);
        }
        // A feature is no file: its name and parameters are the pack's data too (another parameter is another image).
        for entry in &pack.manifest.feature {
            data.extend_from_slice(format!("{}{:?};", entry.name, entry.params).as_bytes());
        }
        // A chapter's cast is in the image of its sessions: its slots are data of the pack too.
        for entry in &pack.manifest.chapters {
            for chapter in pack.chapters(entry).ok().flatten().unwrap_or_default() {
                for slot in chapter.cast.iter().flat_map(|slot| slot.compiled().unwrap_or_default())
                {
                    data.extend_from_slice(format!("{}:{};", chapter.id, slot.id).as_bytes());
                    data.extend_from_slice(&slot.bytes);
                }
            }
        }
        let version = Version::parse(&pack.manifest.pack.version)
            .map_or_else(|| pack.manifest.pack.version.clone(), |version| version.to_string());
        let _ = write!(text, "{}@{version}:{:08X};", pack.manifest.pack.id, ssd_rom::crc32(&data));
    }
    text.bytes().fold(0xCBF2_9CE4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{
        face_pack, flat, map_pack, messages_pack, pack, png, rom, rom_with_face_row, triggers_pack,
        with_chapters,
    };

    /// The bytes at a bus address of the image (`$BB:AAAA`, `AAAA` at least `$8000`).
    fn at(bytes: &[u8], bus: u32, len: usize) -> &[u8] {
        let start = file_offset(bus);
        &bytes[start..start + len]
    }

    fn sample_packs() -> Vec<Pack> {
        vec![
            pack("alpha.pack", "1.0.0", &[("script", 1, &[1; 5000]), ("face", 9, &[2; 300])]),
            pack("beta.pack", "2.1.0", &[("script", 7, &[3; 20_000]), ("script", 8, &[4; 9000])]),
        ]
    }

    #[test]
    fn placement_never_crosses_a_bank_and_is_deterministic() {
        let rom = rom();
        let first = build(&rom, &sample_packs(), None).unwrap();
        let second = build(&rom, &sample_packs(), None).unwrap();
        assert_eq!(first, second, "the same packs give the same image");
        assert_eq!(first.placements.len(), 4);
        for placement in &first.placements {
            let bank = placement.address >> 16;
            let start = placement.address & 0xFFFF;
            assert!((u32::from(FIRST_BANK)..=0x7D).contains(&bank), "bank {bank:02X}");
            assert!(start >= 0x8000, "data is in the bank's LoROM window");
            assert!(start + placement.len <= 0x1_0000, "{placement:?} crosses its bank");
        }
        let script7 = first.placements.iter().find(|p| p.id == 7).unwrap();
        assert_eq!(at(&first.bytes, script7.address, 20_000), vec![3_u8; 20_000].as_slice());
        let face9 = first.placements.iter().find(|p| p.id == 9).unwrap();
        assert_eq!(at(&first.bytes, face9.address, 300), vec![2_u8; 300].as_slice());
    }

    #[test]
    fn the_image_is_the_rom_then_the_directory_and_the_data() {
        let rom = rom();
        let image = build(&rom, &sample_packs(), None).unwrap();
        assert_eq!(&image.bytes[..ROM_LEN], &rom[..], "the ROM first");
        assert_eq!(at(&image.bytes, DIRECTORY_BUS, 4), b"SSDP", "the directory at $20:8000");
        assert_eq!(image.crc32, ssd_rom::crc32(&image.bytes));
        assert_eq!(image.bytes.len(), 0x20_0000);
    }

    #[test]
    fn two_mebibytes_when_the_data_fits_banks_20_to_3f_and_four_when_it_needs_more() {
        let rom = rom();
        // Bank $20 keeps the directory (0x1000 bytes), so 31 files of 32 KiB fit banks $20 to $3F
        // only in $21-$3F (31 banks); a 32nd does not, and goes to bank $40.
        let fits: Vec<Pack> = vec![pack(
            "two.mib",
            "1.0.0",
            &(0..31).map(|s| ("script", s as u16, &[9_u8; 0x8000][..])).collect::<Vec<_>>(),
        )];
        let image = build(&rom, &fits, None).unwrap();
        assert_eq!(image.bytes.len(), 0x20_0000, "two MiB");
        assert!(image.placements.iter().all(|p| (p.address >> 16) <= 0x3F));
        let more: Vec<Pack> = vec![pack(
            "four.mib",
            "1.0.0",
            &(0..32).map(|s| ("script", s as u16, &[9_u8; 0x8000][..])).collect::<Vec<_>>(),
        )];
        let image = build(&rom, &more, None).unwrap();
        assert_eq!(image.bytes.len(), 0x40_0000, "four MiB");
        assert!(image.placements.iter().any(|p| (p.address >> 16) >= 0x40));
    }

    #[test]
    fn the_empty_set_is_the_rom_padded_to_two_mebibytes_without_a_directory() {
        let rom = rom();
        let image = build(&rom, &[], None).unwrap();
        assert_eq!(image.bytes, padded(&rom, 0x20_0000));
        assert_eq!(image.placements, []);
        assert_eq!(
            image.set_id, 0xCBF2_9CE4_8422_2325,
            "FNV-1a of the empty text is its offset basis"
        );
        assert_eq!(&at(&image.bytes, DIRECTORY_BUS, 4), &[0_u8; 4], "no directory");
    }

    #[test]
    fn the_set_id_changes_with_a_version_and_with_a_data_byte() {
        let rom = rom();
        let base = build(&rom, &sample_packs(), None).unwrap().set_id;
        assert_eq!(build(&rom, &sample_packs(), None).unwrap().set_id, base, "stable");
        let mut bumped = sample_packs();
        bumped[1].manifest.pack.version = "2.1.1".into();
        assert_ne!(build(&rom, &bumped, None).unwrap().set_id, base, "a version");
        let mut changed = sample_packs();
        changed[0].files.get_mut("data/face-9.bin").unwrap()[17] ^= 1;
        assert_ne!(build(&rom, &changed, None).unwrap().set_id, base, "one data byte");
    }

    #[test]
    fn a_scene_whose_jump_lands_on_its_own_label_holds_the_relocated_address() {
        let rom = rom();
        let text = "scene loop_once:\ntop:\n    wait $02\n    jump top\n";
        let packs = vec![crate::testing::scene_pack("scene.pack", "1.0.0", &[(82, text)])];
        let image = build(&rom, &packs, None).unwrap();
        let placement = image
            .placements
            .iter()
            .find(|p| p.family == Family::Script && p.id == 82)
            .expect("the scene is placed");
        assert!(placement.address >> 16 >= 0x20, "a pack bank");
        let script = at(&image.bytes, placement.address, placement.len as usize);
        let low = (placement.address & 0xFFFF) as u16;
        assert_eq!(
            &script[..5],
            &[0x10, 0x02, 0x12, low as u8, (low >> 8) as u8],
            "the jump holds the script's own address"
        );
        let broken =
            crate::testing::scene_pack("scene.pack", "1.0.0", &[(82, "scene s:\n    jmp 1\n")]);
        assert!(matches!(build(&rom, &[broken], None), Err(PackError::Scene { .. })));
    }

    #[test]
    fn a_feature_is_its_parameters_in_the_image_and_its_parameters_change_the_set_id() {
        use crate::feature::SSJ_KAIOKEN;
        let rom = rom();
        let text = "[[feature]]\nname = \"ssj_kaioken\"\nmax_factor = 10\nhp_cost_percent = 10\n";
        let pack_with = |text: &str| {
            let mut features = pack("kaioken.pack", "1.0.0", &[]);
            features.manifest = toml::from_str(&format!(
                "[pack]\nid = \"kaioken.pack\"\nname = \"K\"\nversion = \"1.0.0\"\ngame = \"{}\"\n{text}",
                crate::testing::game()
            ))
            .unwrap();
            features
        };
        let image = build(&rom, &[pack_with(text)], None).unwrap();
        let slot = image
            .placements
            .iter()
            .find(|placement| placement.family == Family::Feature && placement.id == SSJ_KAIOKEN)
            .expect("the feature's slot is placed");
        assert_eq!(slot.len, 2, "two bytes: max_factor and hp_cost_percent");
        assert_eq!(at(&image.bytes, slot.address, 2), [10, 10], "the parameters, one byte each");
        let other =
            build(&rom, &[pack_with(&text.replace("max_factor = 10", "max_factor = 9"))], None)
                .unwrap();
        assert_ne!(image.set_id, other.set_id, "another parameter is another set");
        let plain = build(&rom, &[pack("plain.pack", "1.0.0", &[])], None).unwrap();
        assert!(
            plain.placements.iter().all(|placement| placement.family != Family::Feature),
            "a pack without features places none"
        );
    }

    #[test]
    fn a_rom_that_is_not_one_mebibyte_is_refused_by_build() {
        let short = &rom()[..ROM_LEN - 2];
        assert_eq!(build(short, &[], None).unwrap_err(), PackError::RomSize { len: ROM_LEN - 2 });
    }

    /// A messages file of one message in `window`, one line `line`, one page.
    #[test]
    fn a_tables_file_places_its_unit_row_name_and_command_list_at_their_addresses() {
        let rom = rom();
        let text = "[[unit]]
id = 105
name = \"Guard\"
class = 1
level = 5
hp = 300
bp = 100000
ki = 50
                    defence = 30
tie = 7
exp = 1234
sprite_like = 4
[[unit.command]]
id = 0
attr = 16
factor = 4
";
        let mut tables = pack("tables.pack", "1.0.0", &[]);
        tables
            .manifest
            .tables
            .push(crate::TablesEntry { file: "tables.toml".into(), chapters: Vec::new() });
        tables.files.insert("tables.toml".into(), text.as_bytes().to_vec());
        let image = build(&rom, &[tables], None).unwrap();
        let place = |family: Family| {
            image.placements.iter().find(|p| p.family == family && p.id == 105).unwrap()
        };
        let row = place(Family::Unit);
        assert_eq!(row.len, 15, "the 14 bytes of the row and the sprite");
        assert_eq!(
            at(&image.bytes, row.address, 15),
            [1, 5, 0x2C, 0x01, 0xA0, 0x86, 0x01, 0x32, 0x00, 30, 7, 0xD2, 0x04, 0x00, 4]
        );
        let commands = place(Family::CommandList);
        assert_eq!(at(&image.bytes, commands.address, 5), [1, 0, 16, 4, 0], "one slot");
        let name = place(Family::UnitName);
        assert_eq!(at(&image.bytes, name.address, 6)[0], 5, "a length of five tiles");
        let given = image.commands();
        assert_eq!(given.lists, [(105, vec![1, 0, 16, 4, 0])], "the unit's command list");
        assert!(given.attacks.is_empty(), "the file gives no attack");
        assert_eq!(build(&rom, &[], None).unwrap().commands(), PackCommands::default());
    }

    #[test]
    fn commands_append_joins_the_list_a_unit_of_the_pack_was_given_by_an_earlier_file() {
        let rom = rom();
        let row = "[[unit]]
id = 121
name = \"Guard\"
class = 1
level = 5
hp = 300
bp = 100
ki = 50
                   defence = 30
tie = 7
exp = 1
sprite_like = 4
[[unit.command]]
id = 0
attr = 16
factor = 4
";
        let more = "[[unit]]
id = 121
commands_append = true
[[unit.command]]
id = 9
attr = 14
factor = 40
";
        let with = |files: &[&str]| {
            let mut tables = pack("tables.pack", "1.0.0", &[]);
            for (n, text) in files.iter().enumerate() {
                let file = format!("t{n}.toml");
                tables.files.insert(file.clone(), text.as_bytes().to_vec());
                tables.manifest.tables.push(crate::TablesEntry { file, chapters: Vec::new() });
            }
            tables
        };
        let image = build(&rom, &[with(&[row, more])], None).unwrap();
        assert_eq!(image.commands().lists, [(121, vec![2, 0, 9, 16, 14, 4, 0, 40, 0])]);
        assert!(build(&rom, &[with(&[more])], None).is_err(), "no list to add to");
    }

    #[test]
    fn the_form_rows_of_a_session_are_its_table_and_the_lists_of_their_cards() {
        let rom = rom();
        let with = |text: &str| {
            let mut tables = pack("forms.pack", "1.0.0", &[]);
            tables
                .manifest
                .tables
                .push(crate::TablesEntry { file: "t.toml".into(), chapters: Vec::new() });
            tables.files.insert("t.toml".into(), text.as_bytes().to_vec());
            tables
        };
        let row = "[[unit]]
id = 80
commands_only = true
[[unit.command]]
id = 0
attr = 16
factor = 4
[[form]]
id = 4
fighter = \"vegeta\"
attack = 30
unit = 59
bp_percent = 250
ki_cost = 20
open = 220
";
        let image = build(&rom, &[with(row)], None).unwrap();
        let place = |family: Family, id: u16| {
            image.placements.iter().find(|p| p.family == family && p.id == id)
        };
        let table = place(Family::Form, 0).expect("the session's table");
        assert_eq!(table.len, 1 + crate::forms::ROW_LEN as u32, "a count and one row");
        assert_eq!(at(&image.bytes, table.address, 4), [1, 7, 30, 59]);
        assert!(place(Family::Form, 4).is_none(), "the file's slot is not placed");
        let card = place(Family::FormList, crate::forms::list_slot(1, 80))
            .expect("Vegeta's list with the card");
        assert_eq!(
            at(&image.bytes, card.address, 9),
            [2, 0, 30, 16, 16, 4, 0, 14, 0],
            "the card at its end"
        );
        let elsewhere = row.replace("\"vegeta\"", "9");
        assert!(matches!(build(&rom, &[with(&elsewhere)], None), Err(PackError::Form { .. })));
        assert!(
            matches!(fits(&rom, &[with(&elsewhere)], None), Err(PackError::Form { .. })),
            "the checks say it"
        );
    }

    fn message(id: u16, window: &str, line: &str) -> String {
        format!("[[message]]\nid = {id}\nwindow = \"{window}\"\npages = [[\"{line}\"]]\n")
    }

    /// `count` dialogue messages of one short line, from id 400 on.
    fn many_messages(count: u16) -> String {
        (0..count).map(|k| message(400 + k, "dialogue", "ok.")).collect()
    }

    #[test]
    fn a_chapter_of_nine_hundred_messages_fits() {
        let rom = rom();
        let mut pack = messages_pack("long.pack", "1.0.0", &many_messages(900));
        pack.manifest.messages[0].chapters = vec!["cell".to_owned()];
        let packs = [pack];
        let image = build(&rom, &packs, Some("cell")).unwrap();
        // The game's own reader finds the first and the last message and the last string.
        let read = |bus: u32| image.bytes[file_offset(bus)];
        for id in [400, 1299] {
            let list = crate::find(read, Family::Message, id).expect("the message is found");
            assert_eq!(at(&image.bytes, list, 2), [0x02, 0xD0], "message {id}");
        }
        assert!(crate::find(read, Family::String2, 366 + 899).is_some());
        // No data lies in the directory, which is larger than the usual one.
        assert!(image.placements.iter().all(|p| p.address >= 0x20_C000), "after the directory");
    }

    #[test]
    fn a_directory_that_fits_8192_bytes_keeps_that_size() {
        let image = build(&rom(), &sample_packs(), None).unwrap();
        assert_eq!(image.placements.iter().map(|p| p.address).min(), Some(0x20_A000));
    }

    #[test]
    fn a_directory_past_its_largest_size_says_the_size() {
        // 2 100 messages are 4 200 entries: 8 + 2 * 8 + 6 * 4200 = 25224 bytes.
        let packs = [messages_pack("huge.pack", "1.0.0", &many_messages(2100))];
        let error = build(&rom(), &packs, None).unwrap_err().to_string();
        assert!(
            error.contains(
                "the directory of 4200 entries needs 25224 bytes, the directory holds 24576"
            ),
            "{error}"
        );
    }

    #[test]
    fn the_stats_count_what_a_session_uses() {
        let rom = rom();
        let narration = message(500, "narration", "ok.");
        let pack =
            messages_pack("stats.pack", "1.0.0", &format!("{}{narration}", many_messages(3)));
        let triggers = triggers_pack(
            "other.pack",
            "1.0.0",
            "[[trigger]]
map = 1
rect = [0, 0, 16, 16]
scene = 1
",
        );
        let found = stats(&rom, &[pack, triggers], None).unwrap();
        assert_eq!(
            found,
            Stats {
                entries: 9,
                entries_max: (DIRECTORY_MAX - HEADER_LEN - 4 * DESCRIPTOR_LEN) / ENTRY_LEN,
                dialogue: 3,
                narration: 1,
                triggers: 1,
                doors: 0,
                shops: 0,
                scenes: 0,
                maps: 0,
                image_len: 0x20_0000,
            }
        );
    }

    #[test]
    fn a_message_takes_its_list_and_its_string_at_the_index_the_set_gives() {
        let rom = rom();
        // The packs are numbered in the order of their ids: alpha's dialogue (402) comes first in table 2.
        let packs = vec![
            messages_pack(
                "beta.pack",
                "1.0.0",
                &format!("{}{}", message(400, "dialogue", "ok."), message(401, "narration", "ok.")),
            ),
            messages_pack("alpha.pack", "1.0.0", &message(402, "dialogue", "ok.")),
        ];
        let image = build(&rom, &packs, None).unwrap();
        let place = |family: Family, id: u16| {
            *image
                .placements
                .iter()
                .find(|p| p.family == family && p.id == id)
                .unwrap_or_else(|| panic!("{family:?} {id} is placed"))
        };
        // `ok.` is `o`, `k`, `.` and the two FF of the string's end.
        let string = [0x1B, 0x17, 0x7C, 0xFF, 0xFF];
        assert_eq!(
            at(&image.bytes, place(Family::Message, 402).address, 6).to_vec(),
            [0x02, 0xD0, 0x6E, 0x01, 0xFF, 0xFF]
        );
        assert_eq!(at(&image.bytes, place(Family::String2, 366).address, 5).to_vec(), string);
        assert_eq!(
            at(&image.bytes, place(Family::Message, 400).address, 6).to_vec(),
            [0x02, 0xD0, 0x6F, 0x01, 0xFF, 0xFF]
        );
        assert_eq!(at(&image.bytes, place(Family::String2, 367).address, 5).to_vec(), string);
        assert_eq!(
            at(&image.bytes, place(Family::Message, 401).address, 6).to_vec(),
            [0x03, 0xD0, 0xA7, 0x00, 0xFF, 0xFF]
        );
        assert_eq!(at(&image.bytes, place(Family::String3, 167).address, 5).to_vec(), string);
        assert_eq!(
            image.message_strings(),
            [(400, 2, 0x16F), (401, 3, 0xA7), (402, 2, 0x16E)],
            "each message with the table and the index of its string, by id"
        );
    }

    #[test]
    fn each_chapter_gives_its_messages_strings_from_the_same_first_index() {
        let rom = rom();
        let shared = message(401, "dialogue", "ok.");
        let mut pack = messages_pack("story.pack", "1.0.0", &shared);
        for (chapter, id) in [("c1", 1200), ("c2", 460)] {
            let file = format!("text/{chapter}.toml");
            pack.files.insert(file.clone(), message(id, "narration", "ok.").into_bytes());
            pack.manifest
                .messages
                .push(crate::MessagesEntry { file, chapters: vec![chapter.into()] });
        }
        let packs = [with_chapters(pack, &["c1", "c2"])];
        let strings = |chapter| build(&rom, &packs, chapter).unwrap().message_strings();
        assert_eq!(strings(None), [(401, 2, 366)]);
        assert_eq!(strings(Some("c1")), [(401, 2, 366), (1200, 3, 167)]);
        assert_eq!(
            strings(Some("c2")),
            [(401, 2, 366), (460, 3, 167)],
            "the same string as c1's 1200"
        );
    }

    #[test]
    fn the_set_id_changes_with_the_text_of_a_message() {
        let rom = rom();
        let base = build(
            &rom,
            &[messages_pack("example.room", "1.0.0", &message(400, "dialogue", "ok."))],
            None,
        )
        .unwrap()
        .set_id;
        let changed = build(
            &rom,
            &[messages_pack("example.room", "1.0.0", &message(400, "dialogue", "no."))],
            None,
        )
        .unwrap()
        .set_id;
        assert_ne!(base, changed, "a messages file is data of the set");
    }

    #[test]
    fn a_message_that_does_not_compile_stops_the_build_with_its_message() {
        let rom = rom();
        let bad = messages_pack("example.room", "1.0.0", &message(400, "dialogue", "a;b"));
        assert!(matches!(
            build(&rom, &[bad], None),
            Err(PackError::Message {
                error: crate::text::MessageError::Character { id: 400, .. },
                ..
            })
        ));
    }

    /// A Tiled map of two cells: the original block 1, then the new block (`$78`) of metatile 1 everywhere.
    fn tiny_map() -> String {
        let ones = vec!["1"; 256].join(",");
        r#"{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 1, "tilewidth": 256, "tileheight": 256,
  "properties": [ { "name": "music_like", "type": "int", "value": 34 }, { "name": "palette_like", "type": "int", "value": 34 } ],
  "tilesets": [ { "firstgid": 1, "name": "blocks", "tilecount": 120 },
    { "firstgid": 121, "name": "new", "tilecount": 1, "tiles": [ { "id": 0, "properties": [ { "name": "metatiles", "type": "string", "value": "ONES" } ] } ] } ],
  "layers": [ { "type": "tilelayer", "name": "blocks", "width": 2, "height": 1, "data": [1, 121] },
    { "type": "objectgroup", "name": "objects", "objects": [] },
    { "type": "objectgroup", "name": "zones", "objects": [] },
    { "type": "objectgroup", "name": "start", "objects": [ { "name": "start", "x": 256, "y": 128 } ] } ] }"#
            .replace("ONES", &ones)
    }

    #[test]
    fn a_pack_map_is_four_families_and_its_block_definitions_are_aligned() {
        let rom = rom();
        let image =
            build(&rom, &[map_pack("example.room", "1.0.0", 64, &tiny_map())], None).unwrap();
        let place = |family: Family| {
            *image
                .placements
                .iter()
                .find(|p| p.family == family && p.id == 64)
                .unwrap_or_else(|| panic!("{family:?} 64 is placed"))
        };
        let header = place(Family::MapHeader);
        assert_eq!(at(&image.bytes, header.address, 10), [2, 1, 34, 34, 0, 1, 128, 0, 34, 34]);
        let blocks = place(Family::MapBlocks);
        assert_eq!(blocks.address & 0xFF, 0, "the block definitions start a multiple of 256");
        assert_eq!(blocks.len, 256 + 512, "the grid padded to 256, one definition");
        assert_eq!(
            at(&image.bytes, blocks.address, 2),
            [0, 0x78],
            "the grid: block 0, then the new block"
        );
        assert_eq!(at(&image.bytes, blocks.address + 256, 2), [0x02, 0x00], "metatile 1 is word 2");
        assert_eq!(place(Family::MapObjects).len, 1, "a count of zero objects");
        assert_eq!(place(Family::MapZones).len, 1, "a count of zero zones");
    }

    /// A 2 x 1 map of `count` new blocks, block `k` made of the metatile `k` everywhere (the grid holds blocks `$78` and the last).
    fn many_blocks_map(count: usize) -> String {
        let tiles: Vec<String> = (0..count)
            .map(|k| {
                let ones = vec![k.to_string(); 256].join(",");
                format!(
                    r#"{{ "id": {k}, "properties": [ {{ "name": "metatiles", "type": "string", "value": "{ones}" }} ] }}"#
                )
            })
            .collect();
        format!(
            r#"{{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 1, "tilewidth": 256, "tileheight": 256,
  "properties": [ {{ "name": "music_like", "type": "int", "value": 34 }}, {{ "name": "palette_like", "type": "int", "value": 34 }} ],
  "tilesets": [ {{ "firstgid": 1, "name": "blocks", "tilecount": 120 }},
    {{ "firstgid": 121, "name": "new", "tilecount": {count}, "tiles": [ {} ] }} ],
  "layers": [ {{ "type": "tilelayer", "name": "blocks", "width": 2, "height": 1, "data": [121, {}] }},
    {{ "type": "objectgroup", "name": "objects", "objects": [] }},
    {{ "type": "objectgroup", "name": "zones", "objects": [] }},
    {{ "type": "objectgroup", "name": "start", "objects": [ {{ "name": "start", "x": 256, "y": 128 }} ] }} ] }}"#,
            tiles.join(","),
            120 + count
        )
    }

    #[test]
    fn a_map_of_a_hundred_new_blocks_has_a_chunk_and_the_block_word_finds_it() {
        let rom = rom();
        let pack = map_pack("example.room", "1.0.0", 64, &many_blocks_map(100));
        let image = build(&rom, &[pack], None).unwrap();
        let place = |family: Family, id: u16| {
            *image
                .placements
                .iter()
                .find(|p| p.family == family && p.id == id)
                .unwrap_or_else(|| panic!("{family:?} {id} is placed"))
        };
        let blocks = place(Family::MapBlocks, 64);
        assert_eq!(blocks.len, 256 + 63 * 512);
        let chunk = place(Family::MapBlocksMore, crate::map::chunk_slot(64, 1));
        assert_eq!(chunk.len, 37 * 512);
        assert_eq!(chunk.address & 0xFF, 0, "a chunk starts a multiple of 256");
        assert_eq!(
            at(&image.bytes, chunk.address, 2),
            (3_u16 * 0x40 + 15 * 2).to_le_bytes(),
            "metatile 63, cell 0"
        );
        // The block word of block 100 ($78 + 99) is read from the chunk, through the directory.
        let read = |bus: u32| {
            let offset = ((bus & 0x7F_0000) >> 1) | (bus & 0x7FFF);
            image.bytes[offset as usize]
        };
        let found = |c: u8| crate::find(read, Family::MapBlocksMore, crate::map::chunk_slot(64, c));
        assert_eq!(found(1), Some(chunk.address));
        assert_eq!(found(2), None);
        let word = crate::map::block_definition_word(blocks.address, 2, 0x78 + 99, found).unwrap();
        let address = u32::from(word >> 8) << 16 | u32::from(word & 0xFF) << 8;
        assert_eq!(address, chunk.address + 36 * 512);
        // The first cell of block 99 is metatile 99: row 6, column 3 of the table, cell word 6 * $40 + 3 * 2.
        assert_eq!(u16::from(read(address)) | u16::from(read(address + 1)) << 8, 6 * 0x40 + 3 * 2);
    }

    /// The pack of the field-set tests with its map's grid made of its one new block only (no original block is read).
    fn field_set_pack(entries: &str) -> Pack {
        let mut pack = crate::field_set::tests::city_pack(Some((
            r#", { "name": "field_set", "type": "string", "value": "city" }"#,
            entries,
        )));
        let text = String::from_utf8(pack.files["maps/64.tmj"].clone()).unwrap();
        pack.files
            .insert("maps/64.tmj".into(), text.replace("[1, 121]", "[121, 121]").into_bytes());
        pack
    }

    #[test]
    fn a_map_art_of_a_map_with_a_field_set_carries_the_sets_table() {
        let rom = rom();
        let mut pack = field_set_pack("wall:0,street:1");
        pack.manifest.map_art.push(crate::MapArtEntry {
            map: 64,
            tiles: "t{x}_{y}.png".into(),
            chapters: Vec::new(),
        });
        let image = build(&rom, &[pack], None).unwrap();
        let table = image
            .placements
            .iter()
            .find(|p| p.family == Family::FieldSetMetatiles && p.id == 1)
            .unwrap()
            .address;
        assert_eq!(image.map_art.len(), 1);
        assert_eq!(image.map_art[0].metatiles, table);
        assert_ne!(table, GAME_METATILES);
    }

    #[test]
    fn a_field_set_that_a_map_names_is_placed_with_its_tables_and_the_maps_slot() {
        let rom = rom();
        let image = build(&rom, &[field_set_pack("wall:0,street:1")], None).unwrap();
        let place = |family: Family, id: u16| {
            *image
                .placements
                .iter()
                .find(|p| p.family == family && p.id == id)
                .unwrap_or_else(|| panic!("{family:?} {id} is placed"))
        };
        // Set 1: numbers 336 and 338, so 22 rows of 16 numbers.
        assert_eq!(place(Family::FieldSetMetatiles, 1).len, 22 * 0x80);
        assert_eq!(place(Family::FieldSetWalk, 1).len, 22 * 0x40);
        assert_eq!(place(Family::FieldSetGround, 1).len, 22 * 16);
        assert_eq!(place(Family::FieldSetPalette, 1).len, 128);
        let tiles = place(Family::FieldSetTiles, 1);
        assert_eq!((tiles.len - 2) % 32, 0, "a 16-bit count, then the tiles");
        assert!((tiles.len - 2) / 32 <= 512);
        let count = at(&image.bytes, tiles.address, 2);
        assert_eq!(
            usize::from(count[0]) | usize::from(count[1]) << 8,
            (tiles.len as usize - 2) / 32
        );
        let slot = place(Family::MapFieldSet, 64);
        assert_eq!(at(&image.bytes, slot.address, 1), [1]);
        // The ground byte of 336 (the wall: plain, 2) is in the ground table of the image.
        let ground = place(Family::FieldSetGround, 1);
        assert_eq!(at(&image.bytes, ground.address + 336 - 16 * 21 + 16 * 21, 1), [2]);
        // The set's data is in the set id.
        let base = image.set_id;
        let mut other = field_set_pack("wall:0,street:1");
        other.files.insert(
            "city.pal.toml".into(),
            crate::field_set::tests::palette_text().replace("1295", "1294").into_bytes(),
        );
        assert_ne!(build(&rom, &[other], None).unwrap().set_id, base);
    }

    #[test]
    fn a_map_without_a_set_has_no_set_data_and_a_set_no_map_names_is_not_built() {
        let rom = rom();
        let image =
            build(&rom, &[map_pack("example.room", "1.0.0", 64, &tiny_map())], None).unwrap();
        assert!(!image.placements.iter().any(|p| p.family == Family::MapFieldSet));
        let mut unused = field_set_pack("wall:0");
        unused.manifest.map.clear();
        unused.files.remove("maps/64.tmj");
        let image = build(&rom, &[unused], None).unwrap();
        assert!(!image.placements.iter().any(|p| p.family == Family::FieldSetTiles));
    }

    #[test]
    fn a_set_that_does_not_fit_is_refused_by_the_checks_with_the_map() {
        let rom = rom();
        // A stamp the set has no cell for.
        let pack = field_set_pack("wall:0");
        assert!(crate::check_set(&rom, std::slice::from_ref(&pack), local()).is_ok());
        // Names a set the pack does not have.
        let mut missing = field_set_pack("wall:0");
        missing.manifest.field_set.clear();
        let errors = crate::check_set(&rom, &[missing], local()).unwrap_err();
        assert!(errors.iter().any(|e| e.to_string().contains("`city`")), "{errors:?}");
    }

    #[test]
    fn the_set_id_changes_with_a_map_file() {
        let rom = rom();
        let base = build(&rom, &[map_pack("example.room", "1.0.0", 64, &tiny_map())], None)
            .unwrap()
            .set_id;
        let changed = tiny_map().replace("\"x\": 256", "\"x\": 257");
        let other =
            build(&rom, &[map_pack("example.room", "1.0.0", 64, &changed)], None).unwrap().set_id;
        assert_ne!(base, other, "a map file is data of the set");
    }

    #[test]
    fn the_triggers_of_a_set_are_one_item_in_slot_0_sorted_by_map_and_the_set_id_follows_them() {
        let rom = rom();
        let one = triggers_pack(
            "a.room",
            "1.0.0",
            "[[trigger]]\nmap = 70\nrect = [0, 0, 8, 8]\nscene = 3\n",
        );
        let two = triggers_pack(
            "b.room",
            "1.0.0",
            "[[trigger]]\nmap = 64\nrect = [8, 8, 16, 16]\nwhen = [\"flag 3\"]\nscene = 82\n\
             [[trigger]]\nmap = 70\nrect = [1, 1, 1, 1]\nscene = 4\n",
        );
        let image = build(&rom, &[two.clone(), one], None).unwrap();
        let placed: Vec<&Placement> =
            image.placements.iter().filter(|p| p.family == Family::Triggers).collect();
        assert_eq!(placed.len(), 1, "one item for the set");
        assert_eq!(placed[0].id, 0);
        let bytes = at(&image.bytes, placed[0].address, placed[0].len as usize);
        let triggers = crate::trigger::decode(bytes).expect("a whole item");
        let order: Vec<(u8, u8)> = triggers.iter().map(|t| (t.map, t.scene)).collect();
        assert_eq!(order, [(64, 82), (70, 3), (70, 4)], "sorted by map; packs by id");
        let other = triggers_pack(
            "a.room",
            "1.0.0",
            "[[trigger]]\nmap = 70\nrect = [0, 0, 8, 8]\nscene = 5\n",
        );
        let changed = build(&rom, &[two, other], None).unwrap();
        assert_ne!(image.set_id, changed.set_id, "the set id follows a triggers file");
        let none = build(&rom, &[pack("c.room", "1.0.0", &[])], None).unwrap();
        assert!(
            none.placements.iter().all(|p| p.family != Family::Triggers),
            "no triggers, no item"
        );
    }

    #[test]
    fn the_capsule_of_a_set_is_one_item_in_slot_4_and_a_repeated_label_is_refused() {
        let rom = crate::testing::rom();
        let one = triggers_pack(
            "a.room",
            "1.0.0",
            "[[machine]]
map = 66
object = 1
scene = 90
             [[gravity]]
label = 100
group = 9
level = 5
hp = 400
exp = 800
",
        );
        let two = triggers_pack(
            "b.room",
            "1.0.0",
            "[[gravity]]
label = 10
group = 8
level = 0
hp = 100
exp = 100
",
        );
        let image = build(&rom, &[two.clone(), one.clone()], None).unwrap();
        let placed: Vec<&Placement> = image
            .placements
            .iter()
            .filter(|p| p.family == Family::Triggers && p.id == crate::gravity::SLOT)
            .collect();
        assert_eq!(placed.len(), 1, "one item for the set");
        let bytes = at(&image.bytes, placed[0].address, placed[0].len as usize);
        let capsule = crate::gravity::decode(bytes).expect("a whole item");
        assert_eq!(capsule.machines.len(), 1);
        let labels: Vec<u16> = capsule.gravities.iter().map(|g| g.label).collect();
        assert_eq!(labels, [10, 100], "sorted by label");
        assert!(
            image.placements.iter().all(|p| p.family != Family::Triggers || p.id == 4),
            "a file of a capsule alone has no triggers item"
        );
        let same = triggers_pack(
            "c.room",
            "1.0.0",
            "[[gravity]]
label = 10
group = 1
level = 0
hp = 100
exp = 100
",
        );
        assert!(build(&rom, &[two, same], None).is_err(), "two gravities with one label");
    }

    #[test]
    fn each_ladder_of_a_set_is_an_item_of_its_number_and_a_number_is_had_once() {
        let rom = crate::testing::rom();
        let ladder = |pack: &str, id: u8| {
            triggers_pack(
                pack,
                "1.0.0",
                &format!(
                    "[[ladder]]\nid = {id}\n[[ladder.trial]]\ngroup = 8\nlevel = 0\nhp = 100\nexp = 100\nlevels = 1\n"
                ),
            )
        };
        let image = build(&rom, &[ladder("a.room", 3), ladder("b.room", 1)], None).unwrap();
        let ids: Vec<u16> =
            image.placements.iter().filter(|p| p.family == Family::Ladder).map(|p| p.id).collect();
        assert_eq!(ids.len(), 2);
        assert!(ids.contains(&1) && ids.contains(&3));
        assert!(
            image.placements.iter().all(|p| p.family != Family::Triggers),
            "a file of a ladder alone has no triggers item"
        );
        assert!(build(&rom, &[ladder("a.room", 1), ladder("b.room", 1)], None).is_err());
    }

    #[test]
    fn the_doors_of_a_set_are_one_item_in_slot_1_and_a_file_of_doors_alone_has_no_triggers_item() {
        let rom = crate::testing::rom();
        let one = triggers_pack(
            "a.room",
            "1.0.0",
            "[[door]]
map = 70
rect = [0, 0, 8, 8]
back = true
",
        );
        let two = triggers_pack(
            "b.room",
            "1.0.0",
            "[[door]]
map = 64
rect = [8, 8, 16, 16]
to = 70
x = 40
y = 50
facing = \"up\"
",
        );
        let image = build(&rom, &[two.clone(), one], None).unwrap();
        let placed: Vec<&Placement> =
            image.placements.iter().filter(|p| p.family == Family::Triggers).collect();
        assert_eq!(placed.len(), 1, "doors only: one item, none for triggers");
        assert_eq!(placed[0].id, 1);
        let bytes = at(&image.bytes, placed[0].address, placed[0].len as usize);
        let doors = crate::door::decode(bytes).expect("a whole item");
        let order: Vec<(u8, bool)> = doors.iter().map(|d| (d.map, d.back)).collect();
        assert_eq!(order, [(64, false), (70, true)], "sorted by map");
        let changed = build(&rom, &[two], None).unwrap();
        assert_ne!(image.set_id, changed.set_id, "the set id follows the doors");
    }

    #[test]
    fn the_shops_of_a_set_are_one_item_in_slot_2_beside_the_doors() {
        let rom = crate::testing::rom();
        let both = triggers_pack(
            "a.shop",
            "1.0.0",
            "[[door]]
map = 70
rect = [0, 0, 8, 8]
back = true
[[shop]]
map = 66
object = 1
sells = [{ object = 1, price = 7 }]
buys = [{ object = 40, price = 3 }]
",
        );
        let image = build(&rom, &[both], None).unwrap();
        let mut placed: Vec<&Placement> =
            image.placements.iter().filter(|p| p.family == Family::Triggers).collect();
        placed.sort_by_key(|p| p.id);
        assert_eq!(placed.iter().map(|p| p.id).collect::<Vec<_>>(), [1, 2]);
        let bytes = at(&image.bytes, placed[1].address, placed[1].len as usize);
        let shops = crate::shop::decode(bytes).expect("a whole item");
        assert_eq!((shops[0].map, shops[0].object), (66, 1));
        assert_eq!(shops[0].buys[0].price, 3);
        let none = triggers_pack(
            "b.none",
            "1.0.0",
            "[[door]]
map = 70
rect = [0, 0, 8, 8]
back = true
",
        );
        let image = build(&rom, &[none], None).unwrap();
        assert!(image.placements.iter().all(|p| !(p.family == Family::Triggers && p.id == 2)));
    }

    #[test]
    fn the_own_lines_of_a_shop_are_an_item_of_their_own() {
        let rom = crate::testing::rom();
        let shop = "[[shop]]\nmap = 66\nobject = 1\nsells = [{ object = 1, price = 7 }]\n";
        let own = format!("{shop}keeper = false\n[shop.lines]\nbye = 400\n");
        let pack = |triggers: &str| {
            let mut pack = triggers_pack("a.shop", "1.0.0", triggers);
            let entry = crate::MessagesEntry { file: "m.toml".into(), chapters: Vec::new() };
            pack.manifest.messages.push(entry);
            let text = "[[message]]\nid = 400\nwindow = \"dialogue\"\npages = [[\"Bye\"]]\n";
            pack.files.insert("m.toml".into(), text.into());
            pack
        };
        let item = |image: &Image, slot: u16| {
            let found =
                image.placements.iter().find(|p| p.family == Family::Triggers && p.id == slot);
            found.map(|p| at(&image.bytes, p.address, p.len as usize).to_vec())
        };
        let plain = build(&rom, &[pack(shop)], None).unwrap();
        assert_eq!(item(&plain, crate::shop_lines::SLOT), None, "no item without lines");
        let image = build(&rom, &[pack(&own)], None).unwrap();
        assert_eq!(item(&image, 2), item(&plain, 2), "the shops' item is the same");
        let lines = item(&image, crate::shop_lines::SLOT).expect("the lines' item");
        assert_eq!(image.commands().shop_lines, lines);
        let records =
            crate::shop_lines::records(|a| lines.get(a as usize).copied().unwrap_or(0), 0);
        assert_eq!((records[0].map, records[0].object, records[0].keeperless), (66, 1, true));
        let [(kind, start, len)] = records[0].lines[..] else { panic!("one line") };
        assert_eq!(kind, crate::shop_lines::LineKind::Bye);
        assert_eq!(start as usize + usize::from(len), lines.len());
        assert_eq!(lines[lines.len() - 2..], [0xFF, 0xFF]);
    }

    #[test]
    fn a_face_is_derived_at_the_row_of_the_rom_and_its_record_is_placed() {
        let rom = crate::testing::rom_with_face_row();
        let hd = crate::testing::png(128, 128, &crate::testing::flat(128, 128, [200, 30, 30]));
        let packs = [crate::testing::face_pack("face.pack", "1.0.0", 3, "art/hd/faces/a.png", hd)];
        let image = build(&rom, &packs, None).unwrap();
        assert_eq!(image.faces.len(), 1);
        let face = &image.faces[0];
        assert_eq!(
            (face.pack.as_str(), face.id, face.picture.as_str()),
            ("face.pack", 3, "art/hd/faces/a.png")
        );
        assert_eq!(face.palette[1], 0x1234, "the row of the ROM the game draws the faces in");
        assert_eq!(face.tiles.len(), 32, "the 16 tiles in both pictures of the record");
        let placed =
            image.placements.iter().find(|p| p.family == Family::Face && p.id == 3).unwrap();
        assert_eq!(at(&image.bytes, placed.address, placed.len as usize), face.record.as_slice());
        assert_eq!(&face.record[..2], &[0, 4], "the record decodes to 1024 bytes, 32 tiles");
    }

    #[test]
    fn a_map_art_entry_is_listed_with_the_size_and_the_grid_of_its_map() {
        let rom = rom();
        let mut pack = map_pack("example.room", "1.0.0", 64, &tiny_map());
        pack.manifest.map_art.push(crate::MapArtEntry {
            map: 64,
            tiles: "art/hd/maps/64/t{x}_{y}.png".into(),
            chapters: Vec::new(),
        });
        let image = build(&rom, &[pack], None).unwrap();
        let grid = image
            .placements
            .iter()
            .find(|p| p.family == Family::MapBlocks && p.id == 64)
            .unwrap()
            .address;
        assert_eq!(
            image.map_art,
            [MapArt {
                pack: "example.room".into(),
                map: 64,
                blocks: (2, 1),
                grid,
                tiles: "art/hd/maps/64/t{x}_{y}.png".into(),
                metatiles: GAME_METATILES,
            }]
        );
    }

    #[test]
    fn a_pose_variant_is_listed_with_its_condition_and_its_picture_is_not_needed_by_the_build() {
        let rom = rom();
        let mut pack = pack("example.room", "1.0.0", &[]);
        pack.manifest.pose_variant.push(crate::PoseVariantEntry {
            art: "battle-goku-ssj-000".into(),
            when: "kaioken".into(),
            file: "art/hd/variants/battle-goku-ssj-000.png".into(),
            margin: 24,
            chapters: Vec::new(),
        });
        let packs = [pack];
        let options = crate::CheckOptions { allow_rom_bytes: true, chapter: None };
        assert!(crate::check_set(&rom, &packs, options).is_ok(), "a variant whose file is missing");
        let image = build(&rom, &packs, None).unwrap();
        assert_eq!(
            image.pose_variants,
            [PoseArt {
                pack: "example.room".into(),
                art: "battle-goku-ssj-000".into(),
                when: crate::pose::Condition::Kaioken,
                margin: 24,
                file: "art/hd/variants/battle-goku-ssj-000.png".into(),
            }]
        );
    }

    #[test]
    fn an_always_variant_is_listed_beside_the_kaioken_one_of_its_object() {
        let rom = rom();
        let mut pack = pack("example.room", "1.0.0", &[]);
        for when in ["always", "kaioken"] {
            pack.manifest.pose_variant.push(crate::PoseVariantEntry {
                art: "battle-goku-ssj-000".into(),
                when: when.into(),
                file: format!("art/hd/variants/{when}.png"),
                margin: 8,
                chapters: Vec::new(),
            });
        }
        let packs = [pack];
        let options = crate::CheckOptions { allow_rom_bytes: true, chapter: None };
        assert!(crate::check_set(&rom, &packs, options).is_ok());
        let image = build(&rom, &packs, None).unwrap();
        let conditions: Vec<_> = image.pose_variants.iter().map(|variant| variant.when).collect();
        assert_eq!(conditions, [crate::pose::Condition::Always, crate::pose::Condition::Kaioken]);
    }

    #[test]
    fn a_map_that_is_not_valid_stops_the_build_with_its_part() {
        let rom = rom();
        let refused = build(&rom, &[map_pack("example.room", "1.0.0", 63, &tiny_map())], None);
        assert!(matches!(
            refused,
            Err(PackError::Map { error: crate::map::MapError::Id { id: 63 }, .. })
        ));
    }

    /// `chapters = [..]` of a manifest entry.
    fn scope(ids: &[&str]) -> Vec<String> {
        ids.iter().map(|&id| id.to_owned()).collect()
    }

    /// A pack with face 9, scoped to `chapters`, that offers the chapters `c1` and `c2`.
    fn scoped_face(chapters: &[&str]) -> Pack {
        let picture = png(128, 128, &flat(128, 128, [255, 0, 0]));
        let mut pack = face_pack("face.pack", "1.0.0", 9, "face.png", picture);
        pack.manifest.face[0].chapters = scope(chapters);
        with_chapters(pack, &["c1", "c2"])
    }

    fn face_ids(image: &Image) -> Vec<u16> {
        let slots = image.placements.iter().filter(|p| p.family == Family::Face);
        slots.map(|p| p.id).collect()
    }

    /// The options of the scope tests (their synthetic ROMs are no source of ROM bytes).
    fn local() -> crate::CheckOptions {
        crate::CheckOptions { allow_rom_bytes: true, chapter: None }
    }

    /// A ROM whose attribute table (`01:C584`) gives object 0 the healing object's byte.
    fn rom_with_object_attributes() -> Vec<u8> {
        let mut rom = rom();
        rom[0x8000 + 0x4584] = 0xC8;
        rom
    }

    /// A pack with object 40, modelled on object 0, in a tables entry limited to `chapters`; its picture is flat red.
    fn object_pack(attributes: u8, chapters: &[&str]) -> Pack {
        let mut pack = pack("things.pack", "1.0.0", &[]);
        pack.manifest.pack.game = format!("{:08X}", ssd_rom::crc32(&rom_with_object_attributes()));
        pack.manifest
            .tables
            .push(crate::TablesEntry { file: "tables.toml".into(), chapters: scope(chapters) });
        let text = format!(
            "[[object]]\nid = 40\nname = \"Senzu\"\nattributes = {attributes}\nprice = 5\n\
             help = [\"Heals\"]\nportrait = \"senzu.png\"\neffect_like = 0\n"
        );
        pack.files.insert("tables.toml".into(), text.into_bytes());
        pack.files.insert("senzu.png".into(), png(128, 128, &flat(128, 128, [255, 0, 0])));
        pack
    }

    #[test]
    fn a_pack_object_is_placed_with_its_row_help_and_derived_picture() {
        let rom = rom_with_object_attributes();
        let image = build(&rom, &[object_pack(0xC8, &[])], None).unwrap();
        let read = |family| {
            let placement = image.placements.iter().find(|p| p.family == family && p.id == 40);
            let placement = placement.unwrap_or_else(|| panic!("no {family:?}"));
            at(&image.bytes, placement.address, placement.len as usize).to_vec()
        };
        assert_eq!(read(Family::Object)[..3], [0xC8, 5, 0]);
        assert_eq!(read(Family::ObjectHelp).last(), Some(&0xFF));
        let art = &image.objects[0];
        assert_eq!((art.id, art.picture.as_str()), (40, "senzu.png"));
        let mut expected: Vec<u8> =
            art.palette.iter().flat_map(|word| word.to_le_bytes()).collect();
        expected.extend(&art.record);
        assert_eq!(read(Family::ObjectPortrait), expected, "the palette, then the record");
        assert_eq!(art.palette[1], 0x001F, "the picture's own colour, red");
        assert_eq!(art.tiles.len(), derive::RECORD_TILES);
        let described = crate::pack_objects(&[object_pack(0xC8, &[])], None).unwrap();
        assert_eq!((described[0].row.id, described[0].row.name.as_str()), (40, "Senzu"));
        assert_eq!(derive::png_size(&described[0].picture), Ok((128, 128)));
    }

    #[test]
    fn an_object_in_a_scoped_tables_file_is_only_in_its_chapter() {
        let rom = rom_with_object_attributes();
        let packs = [object_pack(0xC8, &["c1"])];
        for (session, there) in [(None, false), (Some("c1"), true), (Some("c2"), false)] {
            let image = build(&rom, &packs, session).unwrap();
            assert_eq!(image.objects.len(), usize::from(there), "{session:?}");
            assert_eq!(image.placements.iter().any(|p| p.id == 40), there, "{session:?}");
            assert_eq!(crate::pack_objects(&packs, session).unwrap().len(), usize::from(there));
        }
    }

    #[test]
    fn an_object_whose_attributes_do_not_fit_its_model_or_whose_picture_is_bad_is_refused() {
        let rom = rom_with_object_attributes();
        let check = |pack: Pack| crate::check_set(&rom, &[pack], crate::CheckOptions::default());
        let options =
            || crate::CheckOptions { allow_rom_bytes: true, ..crate::CheckOptions::default() };
        let accepted = crate::check_set(&rom, &[object_pack(0xC8, &[])], options());
        assert_eq!(accepted, Ok(()));
        // The model needs a party member (bit 3): without it the effect would act on whatever record was chosen last.
        for attributes in [0xC0, 0xD8] {
            let errors = check(object_pack(attributes, &[])).unwrap_err();
            assert!(errors.iter().any(|e| e.to_string().contains("effect_like")), "{errors:?}");
        }
        let mut small = object_pack(0xC8, &[]);
        small.files.insert("senzu.png".into(), png(64, 64, &flat(64, 64, [1, 2, 3])));
        let errors = check(small).unwrap_err();
        assert!(errors.iter().any(|e| e.to_string().contains("128 x 128")), "{errors:?}");
        let mut missing = object_pack(0xC8, &[]);
        missing.files.remove("senzu.png");
        let errors = check(missing).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|e| matches!(e, PackError::MissingFile { file, .. } if file == "senzu.png")),
            "{errors:?}"
        );
    }

    #[test]
    fn a_chapter_scoped_face_is_only_in_its_chapter() {
        let rom = rom_with_face_row();
        let packs = [scoped_face(&["c1"])];
        for (session, there) in [(None, false), (Some("c1"), true), (Some("c2"), false)] {
            let image = build(&rom, &packs, session).unwrap();
            assert_eq!(face_ids(&image) == [9], there, "{session:?}");
            assert_eq!(image.faces.len(), usize::from(there), "{session:?}");
        }
    }

    #[test]
    fn an_unscoped_entry_is_in_every_session() {
        let rom = rom_with_face_row();
        let packs = [scoped_face(&[])];
        for session in [None, Some("c1"), Some("c2")] {
            assert_eq!(face_ids(&build(&rom, &packs, session).unwrap()), [9], "{session:?}");
        }
    }

    #[test]
    fn every_scoped_kind_of_entry_is_left_out_outside_its_chapter() {
        let rom = rom();
        let mut pack = messages_pack("scoped.pack", "1.0.0", &message(368, "dialogue", "ok."));
        pack.manifest.messages[0].chapters = scope(&["c1"]);
        pack.manifest
            .tables
            .push(crate::TablesEntry { file: "tables.toml".into(), chapters: scope(&["c1"]) });
        pack.files.insert("tables.toml".into(), b"[[group]]\nid = 112\nunits = [1]\n".to_vec());
        let mut feature = crate::FeatureEntry {
            name: "ssj_kaioken".into(),
            params: [("max_factor", 10), ("hp_cost_percent", 10)]
                .map(|(name, value)| (name.to_owned(), crate::ParamValue::from(value)))
                .into(),
            chapters: scope(&["c1"]),
        };
        pack.manifest.feature.push(feature.clone());
        pack.manifest.pose_variant.push(crate::PoseVariantEntry {
            art: "battle-goku-ssj-000".into(),
            when: "always".into(),
            file: "variant.png".into(),
            margin: 0,
            chapters: scope(&["c1"]),
        });
        let packs = [with_chapters(pack, &["c1", "c2"])];
        let outside = build(&rom, &packs, None).unwrap();
        assert!(outside.placements.is_empty(), "{:?}", outside.placements);
        assert_eq!(outside.pose_variants, []);
        let inside = build(&rom, &packs, Some("c1")).unwrap();
        let families: std::collections::BTreeSet<Family> =
            inside.placements.iter().map(|p| p.family).collect();
        for family in [Family::Message, Family::String2, Family::Group, Family::Feature] {
            assert!(families.contains(&family), "{family:?} in {families:?}");
        }
        assert_eq!(inside.pose_variants.len(), 1);
        assert_eq!(inside.set_id, outside.set_id, "the id names the set, not the session");
        // One feature may have other parameters in another chapter, never two values in one session.
        feature.chapters = scope(&["c2"]);
        let mut both = packs[0].clone();
        both.manifest.feature.push(feature);
        assert_eq!(crate::check_set(&rom, std::slice::from_ref(&both), local()), Ok(()));
        both.manifest.feature[1].chapters.clear();
        assert!(crate::check_set(&rom, &[both], local()).is_err());
    }

    #[test]
    fn a_chapters_feature_replaces_another_packs_global_one_in_its_chapter() {
        use crate::feature::ENEMY_SCALING;
        let rom = rom();
        let scaling = |id: &str, difficulty: &str, chapters: &[&str]| {
            let mut found = pack(id, "1.0.0", &[]);
            found.manifest.feature.push(crate::FeatureEntry {
                name: "enemy_scaling".into(),
                params: [("difficulty".to_owned(), crate::ParamValue::from(difficulty))].into(),
                chapters: scope(chapters),
            });
            found
        };
        let global = scaling("global.pack", "easy", &[]);
        let chapter = with_chapters(scaling("story.pack", "hard", &["c1"]), &["c1", "c2"]);
        for packs in [[global.clone(), chapter.clone()], [chapter, global]] {
            assert_eq!(crate::check_set(&rom, &packs, local()), Ok(()));
            for (session, byte) in [(None, 0_u8), (Some("c1"), 2), (Some("c2"), 0)] {
                let image = build(&rom, &packs, session).unwrap();
                let slots: Vec<_> = image
                    .placements
                    .iter()
                    .filter(|p| p.family == Family::Feature && p.id == ENEMY_SCALING)
                    .collect();
                let [one] = slots.as_slice() else { panic!("{session:?}: one slot, {slots:?}") };
                assert_eq!(at(&image.bytes, one.address, 1), [byte], "{session:?}");
            }
        }
    }

    #[test]
    fn a_scoped_map_art_is_only_in_its_chapter() {
        let rom = rom();
        let mut pack = map_pack("example.room", "1.0.0", 64, &tiny_map());
        pack.manifest.map_art.push(crate::MapArtEntry {
            map: 64,
            tiles: "t{x}_{y}.png".into(),
            chapters: scope(&["c1"]),
        });
        let packs = [with_chapters(pack, &["c1"])];
        assert_eq!(build(&rom, &packs, None).unwrap().map_art, []);
        assert_eq!(build(&rom, &packs, Some("c1")).unwrap().map_art.len(), 1);
    }

    #[test]
    fn two_chapters_may_fill_one_slot_but_overlapping_scopes_collide() {
        let rom = rom_with_face_row();
        let mut pack = scoped_face(&["c1"]);
        let mut second = pack.manifest.face[0].clone();
        second.chapters = scope(&["c2"]);
        pack.manifest.face.push(second);
        assert_eq!(crate::check_set(&rom, std::slice::from_ref(&pack), local()), Ok(()));
        for session in ["c1", "c2"] {
            let image = build(&rom, std::slice::from_ref(&pack), Some(session)).unwrap();
            assert_eq!(face_ids(&image), [9]);
        }
        for overlapping in [Vec::new(), scope(&["c1", "c2"])] {
            pack.manifest.face[1].chapters = overlapping;
            let errors = crate::check_set(&rom, std::slice::from_ref(&pack), local()).unwrap_err();
            assert!(
                errors.iter().any(|e| matches!(e, PackError::DuplicateEntry { .. })),
                "{errors:?}"
            );
        }
        // Two packs: the same rule.
        let first = scoped_face(&["c1"]);
        let mut other = scoped_face(&["c2"]);
        other.manifest.pack.id = "other.pack".into();
        other.manifest.chapters.clear();
        assert_eq!(crate::check_set(&rom, &[first.clone(), other.clone()], local()), Ok(()));
        other.manifest.face[0].chapters = scope(&["c1"]);
        let errors = crate::check_set(&rom, &[first, other], local()).unwrap_err();
        assert!(errors.iter().any(|e| matches!(e, PackError::Collision { .. })), "{errors:?}");
    }

    #[test]
    fn a_scope_naming_no_chapter_is_refused() {
        let rom = rom_with_face_row();
        let errors = crate::check_set(&rom, &[scoped_face(&["c9"])], local()).unwrap_err();
        assert_eq!(errors.len(), 1, "{errors:?}");
        let text = errors[0].to_string();
        assert!(text.contains("c9") && text.contains("[[face]]"), "{text}");
        assert!(text.contains("face.png"), "{text}");
    }

    #[test]
    fn the_set_id_follows_the_cast_and_a_chapter_without_one_does_not_count() {
        let rom = rom_with_face_row();
        let plain = with_chapters(crate::testing::pack("cast.pack", "1.0.0", &[]), &["c1"]);
        let id = |pack: &Pack| build(&rom, std::slice::from_ref(pack), None).unwrap().set_id;
        let bare = id(&crate::testing::pack("cast.pack", "1.0.0", &[]));
        assert_eq!(id(&plain), bare, "a chapters file without a cast is not data of the set");
        let cast = |name: &str| {
            let mut found = plain.clone();
            let text = String::from_utf8(found.files["chapters.toml"].clone()).unwrap();
            let text = format!(
                "{text}[[chapter.cast]]
slot = 9
name = \"{name}\"
face = 1
unit = 35
cap = 2
                 [chapter.cast.curve]
hp = {{ a = 1, b = 0, c = 1 }}
ki = {{ a = 1, b = 0, c = 1 }}
                 bp = {{ a = 1, b = 0, c = 1 }}
exp = {{ a = -1, b = 1, c = 1 }}
"
            );
            found.files.insert("chapters.toml".into(), text.into_bytes());
            found
        };
        assert_ne!(id(&cast("Trunks")), bare);
        assert_ne!(id(&cast("Trunks")), id(&cast("Goten")));
    }

    #[test]
    fn a_cast_is_only_in_the_session_of_its_chapter() {
        let rom = rom_with_face_row();
        let text = "[[chapter]]\nid = \"c1\"\nname = \"x\"\nmap = 0\nleader = [1, 1]\nfollower = [1, 1]\n\
            party = [{ character = 0, level = 1 }]\n[[chapter.cast]]\nslot = 9\nname = \"Trunks\"\nface = 80\n\
            unit = 35\ncap = 60\n[chapter.cast.curve]\nhp = { a = 80, b = 10, c = 1 }\n\
            ki = { a = 4, b = 0, c = 1 }\nbp = { a = 0, b = 100, c = 1 }\nexp = { a = -10, b = 10, c = 1 }\n";
        let mut found = crate::testing::pack("cast.pack", "1.0.0", &[]);
        found.manifest.chapters.push(crate::ChaptersEntry { file: "chapters.toml".into() });
        found.files.insert("chapters.toml".into(), text.as_bytes().to_vec());
        let packs = [found];
        let families = [Family::LevelRows, Family::LevelCap, Family::Cast, Family::CastFace];
        for session in [None, Some("c2")] {
            let image = build(&rom, &packs, session).unwrap();
            assert!(image.cast.is_empty(), "{session:?}");
            assert!(image.placements.iter().all(|p| !families.contains(&p.family)), "{session:?}");
        }
        let image = build(&rom, &packs, Some("c1")).unwrap();
        for (session, expected) in [(None, 0), (Some("c2"), 0), (Some("c1"), 1)] {
            let marked = build(&rom, &packs, session).unwrap();
            let starts = marked.placements.iter().filter(|p| p.family == Family::ChapterStart);
            assert_eq!(starts.count(), expected, "{session:?}");
        }
        let read = |family: Family, id: u16| {
            let slot = image.placements.iter().find(|p| p.family == family && p.id == id)?;
            let offset = file_offset(slot.address);
            Some(image.bytes[offset..offset + slot.len as usize].to_vec())
        };
        // The cast item: the unit id, then the name as the game reads one (a length byte and its tiles).
        let cast = read(Family::Cast, 9).unwrap();
        assert_eq!((cast[0], cast[1], cast.len()), (35, 6, 2 + 6));
        assert_eq!(read(Family::CastFace, 35), Some(vec![80]), "the unit's portrait is face 80");
        assert_eq!(read(Family::LevelCap, 9), Some(vec![60]));
        assert_eq!(read(Family::LevelRows, 9).map(|rows| rows.len()), Some(100 * 11));
        let [one] = image.cast.as_slice() else { panic!("one cast slot in the image") };
        assert_eq!((one.slot.slot, one.slot.face, one.class), (9, 80, None));
    }

    /// A pack that offers the chapters `c1` and `c2` and has no entry yet.
    fn chapters_pack() -> Pack {
        with_chapters(pack("scoped.pack", "1.0.0", &[]), &["c1", "c2"])
    }

    /// Adds a `[[scene]]` of `id` holding `text`, limited to `chapters`.
    fn add_scene(pack: &mut Pack, id: u16, text: &str, chapters: &[&str]) {
        let file = format!("scenes/{id}-{}.scene", pack.manifest.scene.len());
        pack.manifest.scene.push(crate::SceneEntry {
            id,
            file: file.clone(),
            chapters: scope(chapters),
        });
        pack.files.insert(file, text.as_bytes().to_vec());
    }

    /// Adds a `[[map]]` of `id` holding `text`, limited to `chapters`.
    fn add_map(pack: &mut Pack, id: u8, text: &str, chapters: &[&str]) {
        let file = format!("maps/{id}-{}.tmj", pack.manifest.map.len());
        pack.manifest.map.push(crate::MapEntry {
            id,
            file: file.clone(),
            chapters: scope(chapters),
        });
        pack.files.insert(file, text.as_bytes().to_vec());
    }

    /// Adds a `[[triggers]]` file holding `text`, limited to `chapters`.
    fn add_triggers(pack: &mut Pack, text: &str, chapters: &[&str]) {
        let file = format!("triggers-{}.toml", pack.manifest.triggers.len());
        pack.manifest
            .triggers
            .push(crate::TriggersEntry { file: file.clone(), chapters: scope(chapters) });
        pack.files.insert(file, text.as_bytes().to_vec());
    }

    /// [`tiny_map`] one block wide: the new block alone.
    fn narrow_map() -> String {
        tiny_map()
            .replace(
                r#""width": 2, "height": 1, "tilewidth""#,
                r#""width": 1, "height": 1, "tilewidth""#,
            )
            .replace(
                r#""width": 2, "height": 1, "data": [1, 121]"#,
                r#""width": 1, "height": 1, "data": [121]"#,
            )
            .replace(r#""x": 256, "y": 128"#, r#""x": 128, "y": 128"#)
    }

    /// The bytes of the slot of `family` and `id` in `image`, if it is placed.
    fn slot_bytes(image: &Image, family: Family, id: u16) -> Option<Vec<u8>> {
        let slot = image.placements.iter().find(|p| p.family == family && p.id == id)?;
        let offset = file_offset(slot.address);
        Some(image.bytes[offset..offset + slot.len as usize].to_vec())
    }

    /// A trigger on map `map` that starts scene `scene`, and a door of that map to the original map 5.
    fn trigger_and_door(map: u8, scene: u8) -> String {
        format!(
            "[[trigger]]\nmap = {map}\nrect = [0, 0, 8, 8]\nscene = {scene}\n\
             [[door]]\nmap = {map}\nrect = [16, 0, 8, 8]\nto = 5\nx = 1\ny = 1\n"
        )
    }

    #[test]
    fn a_scoped_scene_map_and_trigger_file_are_only_in_their_chapter() {
        let rom = rom();
        let mut found = chapters_pack();
        add_scene(&mut found, 83, "scene s:\n    end\n", &["c1"]);
        add_map(&mut found, 64, &tiny_map(), &["c1"]);
        add_triggers(&mut found, &trigger_and_door(64, 83), &["c1"]);
        let packs = [found];
        assert_eq!(crate::check_set(&rom, &packs, local()), Ok(()));
        let families = |session: Option<&str>| {
            let image = build(&rom, &packs, session).unwrap();
            image.placements.iter().map(|p| (p.family, p.id)).collect::<Vec<_>>()
        };
        for session in [None, Some("c2")] {
            let placed = families(session);
            for family in [Family::Script, Family::MapHeader, Family::MapBlocks, Family::Triggers] {
                assert!(placed.iter().all(|(f, _)| *f != family), "{session:?}: {placed:?}");
            }
        }
        let placed = families(Some("c1"));
        for slot in [
            (Family::Script, 83),
            (Family::MapHeader, 64),
            (Family::MapBlocks, 64),
            (Family::MapObjects, 64),
            (Family::MapZones, 64),
            (Family::Triggers, 0),
            (Family::Triggers, 1),
        ] {
            assert!(placed.contains(&slot), "{slot:?} in {placed:?}");
        }
        // An unscoped entry is in every session, as before.
        let mut plain = chapters_pack();
        add_scene(&mut plain, 83, "scene s:\n    end\n", &[]);
        add_map(&mut plain, 64, &tiny_map(), &[]);
        add_triggers(&mut plain, &trigger_and_door(64, 83), &[]);
        for session in [None, Some("c1"), Some("c2")] {
            let image = build(&rom, std::slice::from_ref(&plain), session).unwrap();
            for slot in [(Family::Script, 83), (Family::MapHeader, 64), (Family::Triggers, 1)] {
                assert!(slot_bytes(&image, slot.0, slot.1).is_some(), "{session:?} {slot:?}");
            }
        }
    }

    #[test]
    fn two_chapters_may_give_the_same_scene_id_and_the_same_map_id() {
        let rom = rom();
        let mut found = chapters_pack();
        add_scene(&mut found, 83, "scene s:\n    end\n", &["c1"]);
        add_scene(&mut found, 83, "scene s:\n    end\n    end\n", &["c2"]);
        add_map(&mut found, 64, &tiny_map(), &["c1"]);
        add_map(&mut found, 64, &narrow_map(), &["c2"]);
        assert_eq!(crate::check_set(&rom, std::slice::from_ref(&found), local()), Ok(()));
        let scripts: Vec<Vec<u8>> = found
            .manifest
            .scene
            .iter()
            .map(|entry| found.scene(entry).unwrap().unwrap().bytes)
            .collect();
        assert_ne!(scripts[0], scripts[1]);
        let packs = [found];
        for (session, k, width) in [("c1", 0, 2), ("c2", 1, 1)] {
            let image = build(&rom, &packs, Some(session)).unwrap();
            assert_eq!(
                slot_bytes(&image, Family::Script, 83),
                Some(scripts[k].clone()),
                "{session}"
            );
            let header = slot_bytes(&image, Family::MapHeader, 64).unwrap();
            assert_eq!(header[0], width, "{session}: the map of the session");
            let headers = image.placements.iter().filter(|p| p.family == Family::MapHeader);
            assert_eq!(headers.count(), 1, "{session}: one map 64");
        }
        let main = build(&rom, &packs, None).unwrap();
        assert_eq!(slot_bytes(&main, Family::Script, 83), None);
        assert_eq!(slot_bytes(&main, Family::MapHeader, 64), None);
    }

    #[test]
    fn overlapping_scopes_of_one_scene_id_collide() {
        let rom = rom();
        let cases: [(&[&str], &[&str]); 3] =
            [(&[], &["c1"]), (&["c1", "c2"], &["c2"]), (&["c1"], &["c1"])];
        for (first, second) in cases {
            let mut scenes = chapters_pack();
            add_scene(&mut scenes, 83, "scene s:\n    end\n", first);
            add_scene(&mut scenes, 83, "scene t:\n    end\n", second);
            let errors = crate::check_set(&rom, &[scenes], local()).unwrap_err();
            assert!(
                errors.iter().any(|e| matches!(
                    e,
                    PackError::DuplicateEntry { family: Family::Script, id: 83, .. }
                )),
                "{first:?} {second:?}: {errors:?}"
            );
            let mut maps = chapters_pack();
            add_map(&mut maps, 64, &tiny_map(), first);
            add_map(&mut maps, 64, &narrow_map(), second);
            let errors = crate::check_set(&rom, &[maps], local()).unwrap_err();
            assert!(
                errors.iter().any(|e| matches!(
                    e,
                    PackError::DuplicateEntry { family: Family::MapHeader, id: 64, .. }
                )),
                "{first:?} {second:?}: {errors:?}"
            );
        }
        // Two packs: a collision.
        let mut first = chapters_pack();
        add_scene(&mut first, 83, "scene s:\n    end\n", &["c1"]);
        let mut second = pack("other.pack", "1.0.0", &[]);
        add_scene(&mut second, 83, "scene s:\n    end\n", &["c2"]);
        assert_eq!(crate::check_set(&rom, &[first.clone(), second.clone()], local()), Ok(()));
        second.manifest.scene[0].chapters = scope(&["c1"]);
        let errors = crate::check_set(&rom, &[first, second], local()).unwrap_err();
        assert!(
            errors.iter().any(|e| matches!(e, PackError::Collision { id: 83, .. })),
            "{errors:?}"
        );
    }

    #[test]
    fn a_map_art_follows_the_map_of_its_session() {
        let rom = rom();
        let mut found = chapters_pack();
        add_map(&mut found, 64, &tiny_map(), &["c1"]);
        add_map(&mut found, 64, &narrow_map(), &["c2"]);
        for (tiles, chapters) in [("c1/t{x}_{y}.png", ["c1"]), ("c2/t{x}_{y}.png", ["c2"])] {
            found.manifest.map_art.push(crate::MapArtEntry {
                map: 64,
                tiles: tiles.into(),
                chapters: scope(&chapters),
            });
        }
        assert_eq!(found.map_art_tiles(&found.manifest.map_art[0]).map(|t| t.len()), Some(2));
        assert_eq!(found.map_art_tiles(&found.manifest.map_art[1]).map(|t| t.len()), Some(1));
        let packs = [found];
        for (session, tiles, blocks) in
            [("c1", "c1/t{x}_{y}.png", (2, 1)), ("c2", "c2/t{x}_{y}.png", (1, 1))]
        {
            let image = build(&rom, &packs, Some(session)).unwrap();
            let grid = image
                .placements
                .iter()
                .find(|p| p.family == Family::MapBlocks && p.id == 64)
                .unwrap()
                .address;
            let [art] = image.map_art.as_slice() else { panic!("{session}: {:?}", image.map_art) };
            assert_eq!(
                (art.tiles.as_str(), art.blocks, art.grid),
                (tiles, blocks, grid),
                "{session}"
            );
        }
        assert_eq!(build(&rom, &packs, None).unwrap().map_art, [], "no map 64 in the main story");
    }

    #[test]
    fn the_trigger_limit_counts_one_session() {
        let rom = rom();
        let many = |count: usize| {
            let one = "[[trigger]]\nmap = 5\nrect = [0, 0, 8, 8]\nscene = 1\n";
            one.repeat(count)
        };
        let mut found = chapters_pack();
        add_triggers(&mut found, &many(200), &["c1"]);
        add_triggers(&mut found, &many(200), &["c2"]);
        let packs = [found];
        for session in [None, Some("c1"), Some("c2")] {
            assert!(build(&rom, &packs, session).is_ok(), "{session:?}");
            let options = crate::CheckOptions { chapter: session.map(str::to_owned), ..local() };
            assert_eq!(crate::check_set(&rom, &packs, options), Ok(()), "{session:?}");
        }
        let mut crowded = packs[0].clone();
        add_triggers(&mut crowded, &many(100), &[]);
        assert!(build(&rom, std::slice::from_ref(&crowded), None).is_ok(), "100 in the main story");
        let refused = build(&rom, std::slice::from_ref(&crowded), Some("c1"));
        assert!(matches!(refused, Err(PackError::DoesNotFit { .. })), "{refused:?}");
        let options = crate::CheckOptions { chapter: Some("c1".into()), ..local() };
        let errors = crate::check_set(&rom, &[crowded], options).unwrap_err();
        assert!(errors.iter().any(|e| matches!(e, PackError::DoesNotFit { .. })), "{errors:?}");
    }
}
