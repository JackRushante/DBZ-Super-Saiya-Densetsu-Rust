//! Field sets: the tiles, the colours and the collision a pack map draws its blocks with when the game's own field art is
//! not enough (`docs/mods/maps.md`, "Field sets"; the measured design is `docs/re/data/field-tiles.md`).
//!
//! A pack lists its sets as `[[field_set]]` (`id`, `file`). The set file is TOML: the `palette` file (rows 2 to 5), the
//! flag `keep_original_rows` and one `[[stamp]]` for each picture the author draws. A stamp is a rectangle of 16 x 16 pixel
//! cells with its colour row, its walk attributes and its ground; its cells are the new metatiles `stamp:cell`, numbered from
//! 336 in the order the stamps and their cells are written. A map names its set with the Tiled property `field_set`.
//!
//! This module reads the set ([`FieldSet::parse`]) and, for the image builder, builds the data a set's maps need
//! ([`build_set`]): the tile closure of the maps' metatiles, the equal and mirrored tiles stored once, at most 512 tiles,
//! the metatile table, the walk table and the ground table. Original tiles come from the player's ROM at build, in memory;
//! nothing of the game is in a pack.

use crate::derive::{self, Rgba};
use crate::map::PackMap;
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt;

/// The metatiles of the game's field table (`09:EFB0`, numbers 0 to 335): a set's new metatiles are numbered from here.
pub const ORIGINAL_METATILES: u16 = 336;
/// The most tiles a set holds: the VRAM from `$3000` to `$4FFF` words.
pub const MAX_TILES: usize = 512;
/// The most metatile numbers a map's cell can name (its masked word reaches `$3FDE`).
pub const MAX_NUMBERS: usize = 4096;
/// The side of a cell and of a quarter in pixels.
const CELL: usize = 16;
const QUARTER: usize = 8;
/// The palette rows a field set holds: 2 to 5.
const FIRST_ROW: u8 = 2;
const LAST_ROW: u8 = 5;

/// The walk attribute values a stamp may name: free, a wall, a wall in flight too, and the partial shapes (`maps.md`,
/// section 5). `exit` (`10`) and `40` to `7F` belong to places a pack map does not have.
pub const WALK_NAMES: [(&str, u8); 10] = [
    ("free", 0x00),
    ("wall", 0x01),
    ("high_wall", 0x02),
    ("counter", 0x44),
    ("shape0", 0x80),
    ("shape1", 0x81),
    ("shape2", 0x82),
    ("shape3", 0x83),
    ("shape4", 0x84),
    ("shape5", 0x85),
];
/// The ground values: shallow water or a step effect, a plain ground, a raised one.
pub const GROUND_NAMES: [(&str, u8); 3] = [("water", 1), ("plain", 2), ("raised", 3)];

/// A field set: one `[[field_set]]` of a pack, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldSet {
    pub id: String,
    /// The set's colours: palette rows 2 to 5 (BGR15). `None` with `keep_original_rows`, which takes the rows of the maps'
    /// `palette_like`.
    pub palette: Option<[[u16; 16]; 4]>,
    /// The rows come from the maps' `palette_like`, and original metatiles keep their colours.
    pub keep_original_rows: bool,
    pub stamps: Vec<Stamp>,
}

/// A stamp: a `cols` x `rows` rectangle of cells, each a new metatile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stamp {
    pub name: String,
    pub cols: usize,
    pub rows: usize,
    /// The metatile number of cell 0; cell `c` is `first + c`.
    pub first: u16,
    /// The colour of each pixel, BGR15, row by row (`16 * cols` x `16 * rows` pixels).
    pub colours: Vec<u16>,
    /// The palette row (2 to 5) of each quarter, row by row (`2 * cols` x `2 * rows`).
    pub quarter_rows: Vec<u8>,
    /// The walk attribute of each quarter, as `quarter_rows`.
    pub walk: Vec<u8>,
    /// The ground byte of each cell, row by row.
    pub ground: Vec<u8>,
    /// The HD picture, 64 pixels a cell, relative to the pack.
    pub hd: Option<String>,
}

impl Stamp {
    /// The number of cells.
    #[must_use]
    pub fn cells(&self) -> usize {
        self.cols * self.rows
    }
}

/// Why a field set is refused. Each names the set and the value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldSetError {
    /// The set file or a file it names does not read.
    File(String),
    /// A part of the set file is not valid (the message names it).
    Invalid(String),
    /// A picture is not a multiple of 16 pixels each way (or is empty).
    PictureSize { stamp: String, width: usize, height: usize },
    /// A pixel is transparent: BG2 is the bottom of the field, every pixel has a colour.
    Transparent { stamp: String, x: usize, y: usize },
    /// A pixel's colour is not one of the colours 1 to 15 of the palette row of its quarter.
    Colour { stamp: String, x: usize, y: usize, row: u8, colour: u16 },
    /// A walk value that a pack map may not use (`exit`, `40` to `7F`, or an unknown name).
    Walk { stamp: String, value: String },
    /// A metatile entry names a stamp the set does not have.
    UnknownStamp { set: String, stamp: String },
    /// A metatile entry names a cell the stamp does not have.
    UnknownCell { set: String, stamp: String, cell: u16, cells: usize },
    /// A map names a set the pack does not have.
    UnknownSet { map: u8, set: String },
    /// A metatile entry `stamp:cell` in a map without a field set.
    NoSet { map: u8 },
    /// The set's metatile numbers pass 4096.
    TooManyNumbers { set: String, count: usize },
    /// The set's tiles pass 512; `per_map` is each map's own count.
    TooManyTiles { set: String, count: usize, per_map: Vec<(u8, usize)> },
    /// The set's metatile table, walk table or tiles would not fit one bank.
    PastBank { set: String, what: &'static str, len: usize },
    /// Original metatiles of `maps` use colours the set's palette changes (`keep_original_rows` would keep them).
    OriginalRows { set: String, maps: Vec<(u8, usize)> },
    /// An original metatile draws with a palette row outside 2 to 5, which a set does not hold.
    OriginalRowOutside { set: String, map: u8, metatile: u16, row: u8 },
    /// The ROM does not hold the table the set is built from.
    Rom(String),
    /// The maps of a set with `keep_original_rows` have different `palette_like`.
    MixedPalettes { set: String, maps: Vec<(u8, u8)> },
    /// A stamp has no `hd` picture and a map of its set has composed art.
    NoHd { set: String, stamp: String, map: u8 },
}

impl fmt::Display for FieldSetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(message) | Self::Invalid(message) | Self::Rom(message) => {
                f.write_str(message)
            }
            Self::PictureSize { stamp, width, height } => write!(
                f,
                "stamp `{stamp}`: the picture is {width} x {height} pixels: a cell is {CELL} x {CELL}, so each side is a multiple of {CELL}"
            ),
            Self::Transparent { stamp, x, y } => write!(
                f,
                "stamp `{stamp}`: the pixel ({x}, {y}) is transparent: BG2 is the bottom of the field, every pixel has a colour"
            ),
            Self::Colour { stamp, x, y, row, colour } => write!(
                f,
                "stamp `{stamp}`: the colour {colour:#06X} of pixel ({x}, {y}) is not one of the colours 1 to 15 of palette row {row}, which its quarter uses"
            ),
            Self::Walk { stamp, value } => write!(
                f,
                "stamp `{stamp}`: the walk value `{value}` is not allowed (free, wall, high_wall, counter, shape0 to shape5; `exit` and the other values of `40` to `7F` belong to places a pack map does not have)"
            ),
            Self::UnknownStamp { set, stamp } => {
                write!(f, "the field set `{set}` has no stamp `{stamp}`")
            }
            Self::UnknownCell { set, stamp, cell, cells } => write!(
                f,
                "the stamp `{stamp}` of the field set `{set}` has {cells} cells: there is no cell {cell}"
            ),
            Self::UnknownSet { map, set } => {
                write!(f, "map {map} names the field set `{set}`, which the pack does not have")
            }
            Self::NoSet { map } => write!(
                f,
                "map {map} uses a stamp but has no `field_set` property: name the set in the map's properties"
            ),
            Self::TooManyNumbers { set, count } => write!(
                f,
                "the field set `{set}` has {count} metatile numbers (336 + its stamps' cells): a cell word names at most {MAX_NUMBERS}"
            ),
            Self::TooManyTiles { set, count, per_map } => {
                let maps: Vec<String> =
                    per_map.iter().map(|(map, tiles)| format!("map {map}: {tiles}")).collect();
                write!(
                    f,
                    "the field set `{set}` needs {count} tiles: at most {MAX_TILES} fit (each map alone: {})",
                    maps.join(", ")
                )
            }
            Self::PastBank { set, what, len } => write!(
                f,
                "the field set `{set}`: its {what} is {len} bytes, more than one 32768-byte bank holds"
            ),
            Self::OriginalRows { set, maps } => {
                let maps: Vec<String> = maps
                    .iter()
                    .map(|(map, metatiles)| format!("map {map}: {metatiles} metatiles"))
                    .collect();
                write!(
                    f,
                    "the field set `{set}` changes the colours that original metatiles use ({}): draw those maps with its own stamps, or set `keep_original_rows = true` to take the rows from `palette_like`",
                    maps.join(", ")
                )
            }
            Self::OriginalRowOutside { set, map, metatile, row } => write!(
                f,
                "the field set `{set}`: the original metatile {metatile} of map {map} draws with palette row {row}, and a set holds rows {FIRST_ROW} to {LAST_ROW}"
            ),
            Self::MixedPalettes { set, maps } => {
                let maps: Vec<String> =
                    maps.iter().map(|(map, like)| format!("map {map}: {like}")).collect();
                write!(
                    f,
                    "the field set `{set}` keeps the original rows, so its maps share one `palette_like` ({})",
                    maps.join(", ")
                )
            }
            Self::NoHd { set, stamp, map } => write!(
                f,
                "the stamp `{stamp}` of the field set `{set}` has no `hd` picture, and map {map} has composed art"
            ),
        }
    }
}

impl std::error::Error for FieldSetError {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetFile {
    #[serde(default)]
    palette: Option<String>,
    #[serde(default)]
    keep_original_rows: bool,
    #[serde(default)]
    stamp: Vec<StampFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct StampFile {
    name: String,
    picture: String,
    #[serde(default)]
    hd: Option<String>,
    row: RowSpec,
    walk: Vec<String>,
    ground: GroundSpec,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum RowSpec {
    One(u8),
    Each(Vec<u8>),
}

#[derive(Deserialize)]
#[serde(untagged)]
enum GroundSpec {
    One(String),
    Each(Vec<String>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PaletteFile {
    rows: Vec<Vec<u16>>,
}

/// The files a set file names, for the pack to read with it: the palette and the stamps' pictures (the `hd` pictures are
/// left where they are).
///
/// # Errors
///
/// [`FieldSetError::Invalid`] if the text is not a set file.
pub fn named_files(text: &str) -> Result<Vec<String>, FieldSetError> {
    let file: SetFile = toml::from_str(text).map_err(|e| FieldSetError::Invalid(e.to_string()))?;
    Ok(file.palette.into_iter().chain(file.stamp.into_iter().map(|stamp| stamp.picture)).collect())
}

/// The `hd` pictures a set file names.
#[must_use]
pub fn hd_files(text: &str) -> Vec<String> {
    toml::from_str::<SetFile>(text)
        .map(|file| file.stamp.into_iter().filter_map(|stamp| stamp.hd).collect())
        .unwrap_or_default()
}

impl FieldSet {
    /// The set `id` of the set file `text`. `read` gives the bytes of a file of the pack (`None`: it is not there).
    ///
    /// # Errors
    ///
    /// A [`FieldSetError`] naming the stamp and the value.
    pub fn parse(
        id: &str,
        text: &str,
        read: &dyn Fn(&str) -> Option<Vec<u8>>,
    ) -> Result<Self, FieldSetError> {
        let invalid =
            |message: String| FieldSetError::Invalid(format!("field set `{id}`: {message}"));
        let file: SetFile = toml::from_str(text).map_err(|e| invalid(e.to_string()))?;
        let palette = match (&file.palette, file.keep_original_rows) {
            (Some(_), true) => {
                return Err(invalid(
                    "`keep_original_rows` takes the rows from the maps' `palette_like`: leave `palette` out".into(),
                ));
            }
            (None, false) => {
                return Err(invalid(
                    "has no `palette` (the file of its rows 2 to 5), and no `keep_original_rows`"
                        .into(),
                ));
            }
            (None, true) => None,
            (Some(name), false) => {
                let bytes = read(name).ok_or_else(|| {
                    FieldSetError::File(format!(
                        "field set `{id}`: the palette file `{name}` is not in the pack"
                    ))
                })?;
                Some(parse_palette(id, name, &bytes)?)
            }
        };
        let mut stamps = Vec::new();
        let mut names = BTreeSet::new();
        let mut first = ORIGINAL_METATILES as usize;
        for stamp in file.stamp {
            if !names.insert(stamp.name.clone()) {
                return Err(invalid(format!("the stamp `{}` is given twice", stamp.name)));
            }
            let bytes = read(&stamp.picture).ok_or_else(|| {
                FieldSetError::File(format!(
                    "field set `{id}`: the picture `{}` of the stamp `{}` is not in the pack",
                    stamp.picture, stamp.name
                ))
            })?;
            let read_stamp = read_stamp(stamp, &bytes, first)?;
            first += read_stamp.cells();
            stamps.push(read_stamp);
        }
        if first > MAX_NUMBERS {
            return Err(FieldSetError::TooManyNumbers { set: id.to_owned(), count: first });
        }
        let set = Self {
            id: id.to_owned(),
            palette,
            keep_original_rows: file.keep_original_rows,
            stamps,
        };
        if let Some(palette) = &set.palette {
            for stamp in &set.stamps {
                stamp.indexes(palette)?;
            }
        }
        Ok(set)
    }

    /// The metatile number of cell `cell` of stamp `stamp`.
    ///
    /// # Errors
    ///
    /// [`FieldSetError::UnknownStamp`], [`FieldSetError::UnknownCell`].
    pub fn number(&self, stamp: &str, cell: u16) -> Result<u16, FieldSetError> {
        let found = self.stamps.iter().find(|s| s.name == stamp).ok_or_else(|| {
            FieldSetError::UnknownStamp { set: self.id.clone(), stamp: stamp.to_owned() }
        })?;
        if usize::from(cell) >= found.cells() {
            return Err(FieldSetError::UnknownCell {
                set: self.id.clone(),
                stamp: stamp.to_owned(),
                cell,
                cells: found.cells(),
            });
        }
        Ok(found.first + cell)
    }

    /// The stamp that holds the new metatile `number`, and its cell.
    #[must_use]
    pub fn stamp_of(&self, number: u16) -> Option<(&Stamp, usize)> {
        let stamp = self.stamps.iter().find(|stamp| {
            number >= stamp.first && usize::from(number - stamp.first) < stamp.cells()
        })?;
        Some((stamp, usize::from(number - stamp.first)))
    }
}

/// The palette file: four rows of 16 colours.
fn parse_palette(set: &str, name: &str, bytes: &[u8]) -> Result<[[u16; 16]; 4], FieldSetError> {
    let invalid = |message: String| {
        FieldSetError::Invalid(format!("field set `{set}`: the palette `{name}`: {message}"))
    };
    let text = std::str::from_utf8(bytes).map_err(|_| invalid("is not UTF-8 text".into()))?;
    let file: PaletteFile = toml::from_str(text).map_err(|e| invalid(e.to_string()))?;
    if file.rows.len() != 4 || file.rows.iter().any(|row| row.len() != 16) {
        return Err(invalid("`rows` holds 4 rows (palette rows 2 to 5) of 16 colours each".into()));
    }
    let mut rows = [[0_u16; 16]; 4];
    for (row, given) in rows.iter_mut().zip(&file.rows) {
        for (colour, &word) in row.iter_mut().zip(given) {
            if word > 0x7FFF {
                return Err(invalid(format!("{word:#06X} is not a BGR15 colour (at most 0x7FFF)")));
            }
            *colour = word;
        }
    }
    Ok(rows)
}

/// A stamp from its entry and its picture's bytes; its first metatile number is `first`.
fn read_stamp(entry: StampFile, bytes: &[u8], first: usize) -> Result<Stamp, FieldSetError> {
    let name = entry.name.clone();
    let picture = derive::read_png(bytes).map_err(|e| {
        FieldSetError::File(format!("stamp `{name}`: the picture `{}`: {e}", entry.picture))
    })?;
    let Rgba { width, height, rgba } = picture;
    if width == 0 || height == 0 || width % CELL != 0 || height % CELL != 0 {
        return Err(FieldSetError::PictureSize { stamp: name, width, height });
    }
    let (cols, rows) = (width / CELL, height / CELL);
    let invalid = |message: String| FieldSetError::Invalid(format!("stamp `{name}`: {message}"));
    let mut colours = Vec::with_capacity(width * height);
    for (at, pixel) in rgba.as_chunks::<4>().0.iter().enumerate() {
        if pixel[3] < 128 {
            return Err(FieldSetError::Transparent { stamp: name, x: at % width, y: at / width });
        }
        colours.push(derive::pack_colour([pixel[0] >> 3, pixel[1] >> 3, pixel[2] >> 3]));
    }
    let quarters = (2 * cols, 2 * rows);
    let quarter_rows = match entry.row {
        RowSpec::One(row) => vec![row; quarters.0 * quarters.1],
        RowSpec::Each(rows) => rows,
    };
    if quarter_rows.len() != quarters.0 * quarters.1 {
        return Err(invalid(format!(
            "`row` is one number or one for each of the {} x {} quarters of the picture (row by row), not {}",
            quarters.0,
            quarters.1,
            quarter_rows.len()
        )));
    }
    if let Some(&row) = quarter_rows.iter().find(|row| !(FIRST_ROW..=LAST_ROW).contains(row)) {
        return Err(invalid(format!("the palette row {row} is not {FIRST_ROW} to {LAST_ROW}")));
    }
    if entry.walk.len() != quarters.1 {
        return Err(invalid(format!(
            "`walk` has one string for each of the {} rows of quarters, not {}",
            quarters.1,
            entry.walk.len()
        )));
    }
    let mut walk = Vec::with_capacity(quarters.0 * quarters.1);
    for line in &entry.walk {
        let values: Vec<&str> = line.split_whitespace().collect();
        if values.len() != quarters.0 {
            return Err(invalid(format!(
                "the walk row `{line}` has {} values: the picture has {} quarters across",
                values.len(),
                quarters.0
            )));
        }
        for value in values {
            walk.push(walk_value(&name, value)?);
        }
    }
    let ground = match entry.ground {
        GroundSpec::One(value) => vec![ground_value(&name, &value)?; cols * rows],
        GroundSpec::Each(values) => {
            if values.len() != cols * rows {
                return Err(invalid(format!(
                    "`ground` is one value or one for each of the {} cells, not {}",
                    cols * rows,
                    values.len()
                )));
            }
            values.iter().map(|value| ground_value(&name, value)).collect::<Result<_, _>>()?
        }
    };
    Ok(Stamp {
        name: entry.name,
        cols,
        rows,
        first: first as u16,
        colours,
        quarter_rows,
        walk,
        ground,
        hd: entry.hd,
    })
}

fn walk_value(stamp: &str, value: &str) -> Result<u8, FieldSetError> {
    if let Some(&(_, byte)) = WALK_NAMES.iter().find(|(name, _)| *name == value) {
        return Ok(byte);
    }
    Err(FieldSetError::Walk { stamp: stamp.to_owned(), value: value.to_owned() })
}

fn ground_value(stamp: &str, value: &str) -> Result<u8, FieldSetError> {
    GROUND_NAMES.iter().find(|(name, _)| *name == value).map(|&(_, byte)| byte).ok_or_else(|| {
        FieldSetError::Invalid(format!(
            "stamp `{stamp}`: the ground `{value}` is not plain, raised or water"
        ))
    })
}

impl Stamp {
    /// The colour index (1 to 15) of each pixel in the palette `palette` (rows 2 to 5): the pixel's colour must be one of the
    /// colours 1 to 15 of its quarter's row.
    ///
    /// # Errors
    ///
    /// [`FieldSetError::Colour`].
    pub fn indexes(&self, palette: &[[u16; 16]; 4]) -> Result<Vec<u8>, FieldSetError> {
        let width = self.cols * CELL;
        let mut out = Vec::with_capacity(self.colours.len());
        for (at, &colour) in self.colours.iter().enumerate() {
            let (x, y) = (at % width, at / width);
            let row = self.quarter_rows[(y / QUARTER) * (2 * self.cols) + x / QUARTER];
            let colours = &palette[usize::from(row - FIRST_ROW)];
            let Some(index) = (1..16).find(|&index| colours[index] == colour) else {
                return Err(FieldSetError::Colour { stamp: self.name.clone(), x, y, row, colour });
            };
            out.push(index as u8);
        }
        Ok(out)
    }
}

// ---- The image builder -------------------------------------------------------------------------------------------------

/// The game's tables a set is built from, `bank:address` (`docs/re/data/field-tiles.md`).
const TILE_SET: (u8, u16) = (0x08, 0x8D4C);
const METATILE_TABLE: (u8, u16) = (0x09, 0xEFB0);
const BLOCK_TABLE: (u8, u16) = (0x06, 0xF1EE);
const WALK_TABLE: (u8, u16) = (0x06, 0xE035);
const GROUND_TABLE: (u8, u16) = (0x01, 0x86D8);
const PALETTE_POINTERS: (u8, u16) = (0x06, 0xF876);
/// The bytes of one bank's window.
const BANK_LEN: usize = 0x8000;
/// The original blocks (`$00` to `$77`).
const ORIGINAL_BLOCKS: u8 = crate::map::NEW_BLOCK_BASE;

/// What the image holds for a set: each is one file of its family (`FieldSetTiles` and the others).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Built {
    /// The tiles, 32 bytes each in the SNES layout, at most 512: the whole tile set, uploaded to VRAM `$3000`.
    pub tiles: Vec<u8>,
    /// The metatile table: the game's layout (number `n` at `(n / 16) * $80 + (n % 16) * 4`, the quarters' words high byte
    /// first, the lower two `$40` on), up to the highest number the set's maps use.
    pub metatiles: Vec<u8>,
    /// The walk table: the game's layout (`06:E035`): the left quarter of the upper half of number `n` at
    /// `(n / 16) * $40 + (n % 16) * 2`, the right quarter one on, the lower half `$20` on. The same rows as `metatiles`.
    pub walk: Vec<u8>,
    /// The ground table: one byte a number.
    pub ground: Vec<u8>,
    /// The 64 colours of the palette rows 2 to 5, BGR15 low byte first.
    pub palette: Vec<u8>,
}

impl Built {
    /// The number of tiles.
    #[must_use]
    pub fn tile_count(&self) -> usize {
        self.tiles.len() / 32
    }
}

/// One 8 x 8 quarter of a metatile: its pixels (colour indexes), its palette row and its priority bit.
#[derive(Clone)]
struct Quarter {
    pixels: [u8; 64],
    row: u8,
    priority: bool,
}

fn flipped(pixels: &[u8; 64], horizontal: bool, vertical: bool) -> [u8; 64] {
    std::array::from_fn(|at| {
        let (x, y) = (at % 8, at / 8);
        let x = if horizontal { 7 - x } else { x };
        let y = if vertical { 7 - y } else { y };
        pixels[y * 8 + x]
    })
}

/// The four flips of `pixels`, the unflipped first.
fn variants(pixels: &[u8; 64]) -> [([u8; 64], bool, bool); 4] {
    [
        (*pixels, false, false),
        (flipped(pixels, true, false), true, false),
        (flipped(pixels, false, true), false, true),
        (flipped(pixels, true, true), true, true),
    ]
}

/// A tile as a flip of itself that all its flips share: the least of them.
fn canonical(pixels: &[u8; 64]) -> [u8; 64] {
    variants(pixels).into_iter().map(|(v, _, _)| v).min().unwrap_or(*pixels)
}

/// The pixels of a tile of 32 bytes in the SNES layout.
fn decode_tile(bytes: &[u8; 32]) -> [u8; 64] {
    std::array::from_fn(|at| {
        let (x, y) = (at % 8, at / 8);
        let bit = |byte: usize| (bytes[byte] >> (7 - x)) & 1;
        bit(2 * y) | bit(2 * y + 1) << 1 | bit(16 + 2 * y) << 2 | bit(16 + 2 * y + 1) << 3
    })
}

/// The ROM tables a set needs, read when an original metatile is used.
struct Game<'a> {
    rom: &'a [u8],
}

impl Game<'_> {
    fn offset((bank, address): (u8, u16)) -> Result<usize, FieldSetError> {
        if address < 0x8000 {
            return Err(FieldSetError::Rom(format!(
                "{bank:02X}:{address:04X} is not a ROM address"
            )));
        }
        Ok(usize::from(bank) * BANK_LEN + usize::from(address - 0x8000))
    }

    fn byte(&self, at: usize) -> Result<u8, FieldSetError> {
        self.rom.get(at).copied().ok_or_else(|| {
            FieldSetError::Rom(format!("the ROM is shorter than the file offset {at:#X}"))
        })
    }

    fn word(&self, at: usize) -> Result<u16, FieldSetError> {
        Ok(u16::from(self.byte(at)?) | u16::from(self.byte(at + 1)?) << 8)
    }

    /// The original field tiles' pixels.
    fn tiles(&self) -> Result<Vec<[u8; 64]>, FieldSetError> {
        let stream = crate::lz::decode(self.rom, Self::offset(TILE_SET)?)
            .ok_or_else(|| FieldSetError::Rom("the field's tile set does not decode".into()))?;
        let mut tiles = stream;
        // The regroup of `00:C68C`: each 16-byte block holds plane 0 then plane 1; the SNES layout interleaves them.
        for block in tiles.as_chunks_mut::<16>().0 {
            let mut out = [0_u8; 16];
            for row in 0..8 {
                out[2 * row] = block[row];
                out[2 * row + 1] = block[8 + row];
            }
            *block = out;
        }
        Ok(tiles.as_chunks::<32>().0.iter().map(decode_tile).collect())
    }

    /// The metatile numbers of the cells of original block `block` (`06:F1EE`).
    fn block_numbers(&self, block: u8) -> Result<Vec<u16>, FieldSetError> {
        let word = self.word(Self::offset(BLOCK_TABLE)? + 2 * usize::from(block))?;
        let (bank, middle) = ((word >> 8) as u8, word & 0xFF);
        if middle < 0x80 {
            return Err(FieldSetError::Rom(format!(
                "block {block} is defined outside the ROM (middle byte {middle:02X})"
            )));
        }
        let at = Self::offset((bank, middle << 8))?;
        (0..256)
            .map(|cell| {
                let word = self.word(at + 2 * cell)? & crate::map::CELL_BITS;
                Ok((word / 0x40) * 16 + (word % 0x40) / 2)
            })
            .collect()
    }

    /// The four tilemap words of original metatile `number` (high byte first in the table), upper left to lower right.
    fn metatile(&self, number: u16) -> Result<[u16; 4], FieldSetError> {
        let table = Self::offset(METATILE_TABLE)?
            + usize::from(number / 16) * 0x80
            + usize::from(number % 16) * 4;
        let be = |at: usize| Ok::<u16, FieldSetError>(self.word(at)?.swap_bytes());
        Ok([be(table)?, be(table + 2)?, be(table + 0x40)?, be(table + 0x42)?])
    }

    /// The palette rows 2 to 5 of original map `like`.
    fn palette(&self, like: u8) -> Result<[[u16; 16]; 4], FieldSetError> {
        let pointer = Self::offset(PALETTE_POINTERS)? + 3 * usize::from(like);
        let (address, bank) = (self.word(pointer)?, self.byte(pointer + 2)?);
        let at = Self::offset((bank, address))?;
        let mut rows = [[0_u16; 16]; 4];
        for (k, colour) in rows.iter_mut().flatten().enumerate() {
            *colour = self.word(at + 2 * k)?;
        }
        Ok(rows)
    }
}

/// The metatile numbers a map's blocks use: the cells of its new blocks, and the cells of the original blocks its grid
/// places.
fn map_numbers(game: &Game<'_>, map: &PackMap) -> Result<BTreeSet<u16>, FieldSetError> {
    let mut numbers = BTreeSet::new();
    for block in &map.blocks {
        numbers.extend(block.cells.iter().map(|&word| (word / 0x40) * 16 + (word % 0x40) / 2));
    }
    let originals: BTreeSet<u8> =
        map.grid.iter().copied().filter(|&block| block < ORIGINAL_BLOCKS).collect();
    for block in originals {
        numbers.extend(game.block_numbers(block)?);
    }
    Ok(numbers)
}

/// Builds the data of `set` for the pack maps `maps` (each with its id) that name it, on the player's `rom`: the metatiles
/// the maps' blocks use, their tiles gathered (originals from the ROM, new ones cut from the stamps), equal and mirrored
/// tiles stored once and renumbered into at most 512, and the metatile, walk and ground tables with the set's palette.
///
/// # Errors
///
/// A [`FieldSetError`]: over 512 tiles (with each map's own count), a number that is neither original nor in the set,
/// original metatiles whose colours the set's palette changes (unless `keep_original_rows`), a palette row outside 2 to 5,
/// and a stamp colour the palette does not hold.
pub fn build_set(
    rom: &[u8],
    set: &FieldSet,
    maps: &[(u8, &PackMap)],
) -> Result<Built, FieldSetError> {
    let game = Game { rom };
    let numbers_of: Vec<(u8, BTreeSet<u16>)> = maps
        .iter()
        .map(|&(id, map)| Ok((id, map_numbers(&game, map)?)))
        .collect::<Result<_, FieldSetError>>()?;
    let stamp_end = set.stamps.last().map_or(ORIGINAL_METATILES, |s| s.first + s.cells() as u16);
    for (_, numbers) in &numbers_of {
        if let Some(&number) = numbers.iter().find(|&&n| n >= stamp_end) {
            return Err(FieldSetError::Invalid(format!(
                "field set `{}`: the metatile {number} is past the set's {} numbers (336 originals and its stamps' cells)",
                set.id, stamp_end
            )));
        }
    }
    // The palette: the set's own, or the maps' (all alike) with `keep_original_rows`.
    let palette = match (&set.palette, set.keep_original_rows) {
        (Some(palette), _) => *palette,
        (None, _) => {
            let likes: Vec<(u8, u8)> =
                maps.iter().map(|&(id, map)| (id, map.palette_like)).collect();
            if likes.windows(2).any(|pair| pair[0].1 != pair[1].1) {
                return Err(FieldSetError::MixedPalettes { set: set.id.clone(), maps: likes });
            }
            match likes.first() {
                Some(&(_, like)) => game.palette(like)?,
                None => [[0; 16]; 4],
            }
        }
    };
    // The colour indexes of the stamps the maps use (a stamp no map uses is not read against the maps' palette).
    let all: BTreeSet<u16> = numbers_of.iter().flat_map(|(_, n)| n.iter().copied()).collect();
    let mut indexes: BTreeMap<&str, Vec<u8>> = BTreeMap::new();
    for stamp in set
        .stamps
        .iter()
        .filter(|stamp| all.range(stamp.first..stamp.first + stamp.cells() as u16).next().is_some())
    {
        indexes.insert(stamp.name.as_str(), stamp.indexes(&palette)?);
    }
    // The quarters of each used metatile, in the order of the numbers.
    let originals =
        if all.iter().any(|&n| n < ORIGINAL_METATILES) { game.tiles()? } else { Vec::new() };
    let mut quarters: BTreeMap<u16, [Quarter; 4]> = BTreeMap::new();
    for &number in &all {
        let found = if number < ORIGINAL_METATILES {
            let words = game.metatile(number)?;
            let mut four = Vec::new();
            for word in words {
                let tile = originals.get(usize::from(word & 0x3FF)).copied().unwrap_or([0; 64]);
                four.push(Quarter {
                    pixels: flipped(&tile, word & 0x4000 != 0, word & 0x8000 != 0),
                    row: ((word >> 10) & 7) as u8,
                    priority: word & 0x2000 != 0,
                });
            }
            let four: [Quarter; 4] = four.try_into().unwrap_or_else(|_| unreachable!("four words"));
            four
        } else {
            let (stamp, cell) = set.stamp_of(number).ok_or_else(|| {
                FieldSetError::Invalid(format!(
                    "field set `{}`: the metatile {number} is in no stamp",
                    set.id
                ))
            })?;
            let indexes = &indexes[stamp.name.as_str()];
            let (cx, cy) = (cell % stamp.cols, cell / stamp.cols);
            let quarter = |a: usize, b: usize| {
                let (qx, qy) = (2 * cx + a, 2 * cy + b);
                Quarter {
                    pixels: std::array::from_fn(|at| {
                        let (x, y) = (qx * 8 + at % 8, qy * 8 + at / 8);
                        indexes[y * stamp.cols * CELL + x]
                    }),
                    row: stamp.quarter_rows[qy * 2 * stamp.cols + qx],
                    priority: false,
                }
            };
            [quarter(0, 0), quarter(1, 0), quarter(0, 1), quarter(1, 1)]
        };
        quarters.insert(number, found);
    }
    // Original metatiles keep the colours they use, or the set says it keeps the original rows.
    let mut outside = None;
    let mut changed: Vec<(u8, usize)> = Vec::new();
    for ((id, numbers), &(_, map)) in numbers_of.iter().zip(maps) {
        let mut original_numbers = numbers.iter().filter(|&&n| n < ORIGINAL_METATILES).peekable();
        let own = match original_numbers.peek() {
            Some(_) if !set.keep_original_rows => Some(game.palette(map.palette_like)?),
            _ => None,
        };
        let mut count = 0;
        for &number in original_numbers {
            let mut differs = false;
            for quarter in &quarters[&number] {
                if !(FIRST_ROW..=LAST_ROW).contains(&quarter.row) {
                    outside.get_or_insert((*id, number, quarter.row));
                    continue;
                }
                let Some(original) = &own else { continue };
                let row = usize::from(quarter.row - FIRST_ROW);
                let used: BTreeSet<u8> =
                    quarter.pixels.iter().copied().filter(|&i| i != 0).collect();
                differs |= used
                    .iter()
                    .any(|&i| original[row][usize::from(i)] != palette[row][usize::from(i)]);
            }
            count += usize::from(differs);
        }
        if count > 0 {
            changed.push((*id, count));
        }
    }
    if let Some((map, metatile, row)) = outside {
        return Err(FieldSetError::OriginalRowOutside { set: set.id.clone(), map, metatile, row });
    }
    if !changed.is_empty() {
        return Err(FieldSetError::OriginalRows { set: set.id.clone(), maps: changed });
    }
    // The tile closure: each distinct tile once, a mirror of a stored tile as its flips.
    let mut stored: Vec<[u8; 64]> = Vec::new();
    let mut lookup: HashMap<[u8; 64], (u16, bool, bool)> = HashMap::new();
    let mut words: BTreeMap<u16, [u16; 4]> = BTreeMap::new();
    for (&number, four) in &quarters {
        let mut out = [0_u16; 4];
        for (word, quarter) in out.iter_mut().zip(four) {
            let (tile, horizontal, vertical) = match lookup.get(&quarter.pixels) {
                Some(&found) => found,
                None => {
                    let tile = stored.len() as u16;
                    stored.push(quarter.pixels);
                    for (pixels, h, v) in variants(&quarter.pixels) {
                        lookup.entry(pixels).or_insert((tile, h, v));
                    }
                    (tile, false, false)
                }
            };
            *word = tile
                | u16::from(quarter.row) << 10
                | u16::from(quarter.priority) << 13
                | u16::from(horizontal) << 14
                | u16::from(vertical) << 15;
        }
        words.insert(number, out);
    }
    if stored.len() > MAX_TILES {
        let per_map = numbers_of
            .iter()
            .map(|(id, numbers)| {
                let tiles: BTreeSet<[u8; 64]> = numbers
                    .iter()
                    .flat_map(|number| quarters[number].iter().map(|q| canonical(&q.pixels)))
                    .collect();
                (*id, tiles.len())
            })
            .collect();
        return Err(FieldSetError::TooManyTiles {
            set: set.id.clone(),
            count: stored.len(),
            per_map,
        });
    }
    // The tables.
    let rows = all.last().map_or(1, |&highest| usize::from(highest) / 16 + 1);
    let mut metatiles = vec![0_u8; rows * 0x80];
    let mut walk = vec![0_u8; rows * 0x40];
    let mut ground = vec![0_u8; rows * 16];
    let walk_at = Game::offset(WALK_TABLE)?;
    let ground_at = Game::offset(GROUND_TABLE)?;
    for (&number, four) in &words {
        let n = usize::from(number);
        let table = (n / 16) * 0x80 + (n % 16) * 4;
        for (word, offset) in four.iter().zip([0, 2, 0x40, 0x42]) {
            metatiles[table + offset..table + offset + 2].copy_from_slice(&word.to_be_bytes());
        }
        let attribute = (n / 16) * 0x40 + (n % 16) * 2;
        let places = [attribute, attribute + 1, attribute + 0x20, attribute + 0x21];
        if number < ORIGINAL_METATILES {
            for place in places {
                walk[place] = game.byte(walk_at + place)?;
            }
            ground[n] = game.byte(ground_at + n)?;
        } else if let Some((stamp, cell)) = set.stamp_of(number) {
            let (cx, cy) = (cell % stamp.cols, cell / stamp.cols);
            for (place, (a, b)) in places.into_iter().zip([(0, 0), (1, 0), (0, 1), (1, 1)]) {
                walk[place] = stamp.walk[(2 * cy + b) * 2 * stamp.cols + 2 * cx + a];
            }
            ground[n] = stamp.ground[cell];
        }
    }
    for (what, len) in [("metatile table", metatiles.len()), ("walk table", walk.len())] {
        if len > BANK_LEN {
            return Err(FieldSetError::PastBank { set: set.id.clone(), what, len });
        }
    }
    let tiles = stored.iter().flat_map(derive::encode_tile).collect();
    let palette = palette.iter().flatten().flat_map(|colour| colour.to_le_bytes()).collect();
    Ok(Built { tiles, metatiles, walk, ground, palette })
}

/// Whether every stamp that `map` uses has an `hd` picture, for the tool that composes the map's HD art
/// (`xtask mod-map-art`).
///
/// # Errors
///
/// [`FieldSetError::NoHd`] naming the first stamp that has none.
pub fn check_composed(set: &FieldSet, id: u8, map: &PackMap) -> Result<(), FieldSetError> {
    let numbers = map
        .blocks
        .iter()
        .flat_map(|block| block.cells.iter().map(|&word| (word / 0x40) * 16 + (word % 0x40) / 2));
    for number in numbers {
        if let Some((stamp, _)) = set.stamp_of(number).filter(|(stamp, _)| stamp.hd.is_none()) {
            return Err(FieldSetError::NoHd {
                set: set.id.clone(),
                stamp: stamp.name.clone(),
                map: id,
            });
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testing::png;
    use std::fmt::Write as _;

    /// A palette file whose row `r` (2 to 5) has colour `i` equal to `r * 0x100 + i` (for `i` from 1).
    pub(crate) fn palette_text() -> String {
        let rows: Vec<String> = (2..6_u16)
            .map(|r| {
                let colours: Vec<String> = (0..16_u16)
                    .map(|i| if i == 0 { "0".into() } else { (r * 0x100 + i).to_string() })
                    .collect();
                format!("[{}]", colours.join(", "))
            })
            .collect();
        format!("rows = [{}]", rows.join(", "))
    }

    /// The RGBA of a BGR15 colour as an 8-bit picture would carry it (`>> 3` reads it back).
    pub(crate) fn rgba_of(colour: u16) -> [u8; 4] {
        let [r, g, b] = derive::unpack_colour(colour);
        [r << 3, g << 3, b << 3, 255]
    }

    /// A picture of `cols` x `rows` cells whose pixel `(x, y)` has the colour of row `row`, index `1 + (x / 2 + y / 2) % 15`
    /// (never a cycled colour of row 4 when `skip_cycled`).
    pub(crate) fn picture(cols: usize, rows: usize, row: u16) -> Vec<u8> {
        let (width, height) = (cols * 16, rows * 16);
        let mut rgba = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let index = 1 + ((x / 2 + y / 2) % 15) as u16;
                rgba.extend_from_slice(&rgba_of(row * 0x100 + index));
            }
        }
        png(width as u32, height as u32, &rgba)
    }

    pub(crate) fn files(entries: Vec<(&str, Vec<u8>)>) -> impl Fn(&str) -> Option<Vec<u8>> {
        let map: BTreeMap<String, Vec<u8>> =
            entries.into_iter().map(|(name, bytes)| (name.to_owned(), bytes)).collect();
        move |name| map.get(name).cloned()
    }

    const SET: &str = r#"
palette = "city.pal.toml"
[[stamp]]
name = "wall"
picture = "wall.png"
hd = "wall@4x.png"
row = 2
walk = ["wall wall", "free free"]
ground = "plain"
[[stamp]]
name = "street"
picture = "street.png"
row = 3
walk = ["free free free free", "free free free free"]
ground = ["raised", "water"]
"#;

    fn read() -> impl Fn(&str) -> Option<Vec<u8>> {
        files(vec![
            ("city.pal.toml", palette_text().into_bytes()),
            ("wall.png", picture(1, 1, 2)),
            ("street.png", picture(2, 1, 3)),
        ])
    }

    #[test]
    fn a_set_numbers_the_cells_of_its_stamps_from_336() {
        let set = FieldSet::parse("city", SET, &read()).unwrap();
        assert_eq!(set.stamps.len(), 2);
        assert_eq!(set.number("wall", 0), Ok(336));
        assert_eq!(set.number("street", 0), Ok(337));
        assert_eq!(set.number("street", 1), Ok(338));
        assert_eq!(
            set.number("street", 2),
            Err(FieldSetError::UnknownCell {
                set: "city".into(),
                stamp: "street".into(),
                cell: 2,
                cells: 2
            })
        );
        assert_eq!(
            set.number("roof", 0),
            Err(FieldSetError::UnknownStamp { set: "city".into(), stamp: "roof".into() })
        );
        let wall = &set.stamps[0];
        assert_eq!((wall.cols, wall.rows), (1, 1));
        assert_eq!(wall.walk, [1, 1, 0, 0]);
        assert_eq!(wall.ground, [2]);
        assert_eq!(wall.quarter_rows, [2; 4]);
        assert_eq!(set.stamps[1].ground, [3, 1], "raised, then water");
        assert_eq!(set.stamp_of(338).map(|(s, c)| (s.name.as_str(), c)), Some(("street", 1)));
        assert_eq!(set.stamp_of(335).map(|(s, _)| s.name.as_str()), None);
    }

    #[test]
    fn a_pictures_pixels_read_back_as_the_colour_indexes_of_their_rows() {
        let set = FieldSet::parse("city", SET, &read()).unwrap();
        let indexes = set.stamps[0].indexes(set.palette.as_ref().unwrap()).unwrap();
        assert_eq!(indexes.len(), 256);
        assert_eq!(indexes[0], 1);
        assert_eq!(indexes[2], 2, "two pixels a step");
        assert!(indexes.iter().all(|&i| (1..16).contains(&i)));
    }

    #[test]
    fn a_picture_that_is_not_a_multiple_of_16_is_refused() {
        let files = files(vec![
            ("city.pal.toml", palette_text().into_bytes()),
            ("wall.png", png(17, 16, &vec![255; 17 * 16 * 4])),
            ("street.png", picture(2, 1, 3)),
        ]);
        let error = FieldSet::parse("city", SET, &files).unwrap_err();
        assert_eq!(
            error,
            FieldSetError::PictureSize { stamp: "wall".into(), width: 17, height: 16 }
        );
        assert!(error.to_string().contains("multiple of 16"), "{error}");
    }

    #[test]
    fn a_transparent_pixel_is_refused() {
        let mut rgba = Vec::new();
        for at in 0..256_usize {
            rgba.extend_from_slice(&if at == 18 { [0, 0, 0, 0] } else { rgba_of(0x201) });
        }
        let files = files(vec![
            ("city.pal.toml", palette_text().into_bytes()),
            ("wall.png", png(16, 16, &rgba)),
            ("street.png", picture(2, 1, 3)),
        ]);
        let error = FieldSet::parse("city", SET, &files).unwrap_err();
        assert_eq!(error, FieldSetError::Transparent { stamp: "wall".into(), x: 2, y: 1 });
    }

    #[test]
    fn a_colour_outside_the_quarters_row_is_refused_with_its_place() {
        // The street is drawn with the colours of row 3, but a quarter of it names row 2.
        let text = SET.replace("row = 3", "row = [3, 3, 3, 3, 2, 3, 3, 3]");
        let error = FieldSet::parse("city", &text, &read()).unwrap_err();
        assert!(
            matches!(&error, FieldSetError::Colour { stamp, x: 0, y: 8, row: 2, .. } if stamp == "street"),
            "{error:?}"
        );
    }

    #[test]
    fn the_colours_the_game_cycles_on_its_own_maps_are_free_in_a_set() {
        // The game's row 4 animation is off for a map with a set, so colours 1, 11 and 12 of row 4 may be drawn with.
        for index in [1_u16, 11, 12] {
            let rgba: Vec<u8> = (0..256).flat_map(|_| rgba_of(0x400 + index)).collect();
            let files = files(vec![
                ("city.pal.toml", palette_text().into_bytes()),
                ("wall.png", png(16, 16, &rgba)),
                ("street.png", picture(2, 1, 3)),
            ]);
            let text = SET.replace("row = 2", "row = 4");
            let set = FieldSet::parse("city", &text, &files).unwrap();
            let indexes = set.stamps[0].indexes(set.palette.as_ref().unwrap()).unwrap();
            assert!(indexes.iter().all(|&i| u16::from(i) == index));
        }
    }

    #[test]
    fn the_walk_values_a_pack_map_may_not_have_are_refused() {
        for value in ["exit", "10", "40", "7F", "door"] {
            let text = SET.replace("\"wall wall\"", &format!("\"{value} wall\""));
            let error = FieldSet::parse("city", &text, &read()).unwrap_err();
            assert!(
                matches!(&error, FieldSetError::Walk { value: found, .. } if found == value),
                "{value}: {error:?}"
            );
        }
        let text =
            SET.replace("\"wall wall\", \"free free\"", "\"shape0 shape5\", \"high_wall free\"");
        let set = FieldSet::parse("city", &text, &read()).unwrap();
        assert_eq!(set.stamps[0].walk, [0x80, 0x85, 2, 0]);
        let text = SET.replace("\"wall wall\", \"free free\"", "\"counter wall\", \"free free\"");
        let set = FieldSet::parse("city", &text, &read()).unwrap();
        assert_eq!(set.stamps[0].walk, [0x44, 1, 0, 0], "a shop's counter");
    }

    #[test]
    fn the_sizes_of_the_walk_row_and_ground_entries_must_match_the_picture() {
        for (from, to) in [
            ("walk = [\"wall wall\", \"free free\"]", "walk = [\"wall wall\"]"),
            ("walk = [\"wall wall\", \"free free\"]", "walk = [\"wall\", \"free free\"]"),
            ("ground = [\"raised\", \"water\"]", "ground = [\"raised\"]"),
            ("row = 3", "row = [3, 3]"),
            ("row = 2", "row = 6"),
        ] {
            let text = SET.replace(from, to);
            assert!(FieldSet::parse("city", &text, &read()).is_err(), "{to}");
        }
    }

    #[test]
    fn a_set_has_a_palette_or_keeps_the_original_rows_and_never_both() {
        let none = SET.replace("palette = \"city.pal.toml\"", "");
        assert!(FieldSet::parse("city", &none, &read()).is_err());
        let both = SET.replace(
            "palette = \"city.pal.toml\"",
            "palette = \"city.pal.toml\"\nkeep_original_rows = true",
        );
        assert!(FieldSet::parse("city", &both, &read()).is_err());
        let kept = SET.replace("palette = \"city.pal.toml\"", "keep_original_rows = true");
        let set = FieldSet::parse("city", &kept, &read()).unwrap();
        assert!(set.keep_original_rows && set.palette.is_none());
    }

    #[test]
    fn a_set_file_with_an_unknown_key_or_missing_file_is_refused() {
        let text = SET.replace("ground = \"plain\"", "ground = \"plain\"\nbogus = 1");
        assert!(FieldSet::parse("city", &text, &read()).is_err());
        let files = files(vec![("city.pal.toml", palette_text().into_bytes())]);
        let error = FieldSet::parse("city", SET, &files).unwrap_err();
        assert!(error.to_string().contains("wall.png"), "{error}");
    }

    #[test]
    fn the_files_a_set_names_are_its_palette_and_pictures() {
        assert_eq!(
            named_files(SET).unwrap(),
            ["city.pal.toml", "wall.png", "street.png"].map(String::from)
        );
        assert_eq!(hd_files(SET), ["wall@4x.png".to_owned()]);
    }

    #[test]
    fn a_set_of_more_than_4096_numbers_is_refused() {
        // 336 + 3761 cells > 4096: a 3761 x 1 cell picture is too wide for the test, so use many stamps of 1 x 1.
        let mut text = String::from("palette = \"city.pal.toml\"\n");
        for k in 0..3761 {
            let _ = write!(
                text,
                "[[stamp]]\nname = \"s{k}\"\npicture = \"wall.png\"\nrow = 2\nwalk = [\"free free\", \"free free\"]\nground = \"plain\"\n"
            );
        }
        let error = FieldSet::parse("city", &text, &read()).unwrap_err();
        assert_eq!(error, FieldSetError::TooManyNumbers { set: "city".into(), count: 4097 });
    }

    /// A pack `example.city` with the set `city` of [`SET`] (files in memory) and, if given, a map 64 of 2 x 1 blocks whose
    /// new tileset holds one block of the entries `entries` (256, repeated) and whose properties are `properties`.
    pub(crate) fn city_pack(map: Option<(&str, &str)>) -> crate::Pack {
        let mut pack = crate::testing::pack("example.city", "1.0.0", &[]);
        pack.manifest
            .field_set
            .push(crate::FieldSetEntry { id: "city".into(), file: "city.toml".into() });
        for (name, bytes) in [
            ("city.toml", SET.as_bytes().to_vec()),
            ("city.pal.toml", palette_text().into_bytes()),
            ("wall.png", picture(1, 1, 2)),
            ("street.png", picture(2, 1, 3)),
        ] {
            pack.files.insert(name.into(), bytes);
        }
        if let Some((properties, entries)) = map {
            pack.manifest.map.push(crate::MapEntry {
                id: 64,
                file: "maps/64.tmj".into(),
                chapters: Vec::new(),
            });
            pack.files.insert("maps/64.tmj".into(), tiled_map(properties, entries).into_bytes());
        }
        pack
    }

    /// A 2 x 1 Tiled map, original block 0 and the new block, whose 256 metatiles are `entries` repeated.
    pub(crate) fn tiled_map(properties: &str, entries: &str) -> String {
        let all = vec![entries; 256 / entries.split(',').count()].join(",");
        format!(
            r#"{{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 1, "tilewidth": 256, "tileheight": 256,
  "properties": [ {{ "name": "music_like", "type": "int", "value": 34 }}, {{ "name": "palette_like", "type": "int", "value": 34 }}{properties} ],
  "tilesets": [ {{ "firstgid": 1, "name": "blocks", "tilecount": 120 }},
    {{ "firstgid": 121, "name": "new", "tilecount": 1, "tiles": [ {{ "id": 0, "properties": [ {{ "name": "metatiles", "type": "string", "value": "{all}" }} ] }} ] }} ],
  "layers": [ {{ "type": "tilelayer", "name": "blocks", "width": 2, "height": 1, "data": [1, 121] }},
    {{ "type": "objectgroup", "name": "objects", "objects": [] }},
    {{ "type": "objectgroup", "name": "zones", "objects": [] }},
    {{ "type": "objectgroup", "name": "start", "objects": [ {{ "name": "start", "x": 256, "y": 128 }} ] }} ] }}"#
        )
    }

    const WITH_SET: &str = r#", { "name": "field_set", "type": "string", "value": "city" }"#;

    #[test]
    fn a_map_names_its_set_and_its_metatile_entries_may_be_stamp_cells() {
        let pack = city_pack(Some((WITH_SET, "wall:0")));
        let map = pack.map(&pack.manifest.map[0]).unwrap().unwrap();
        assert_eq!(map.field_set.as_deref(), Some("city"));
        // wall:0 is metatile 336: row 21, column 0 of the table.
        assert_eq!(map.blocks[0].cells[0], 21 * 0x40);
        let mixed = city_pack(Some((WITH_SET, "5")));
        let map = mixed.map(&mixed.manifest.map[0]).unwrap().unwrap();
        assert_eq!(map.blocks[0].cells[0], 10, "an original number stays a number");
        let street = city_pack(Some((WITH_SET, "street:1")));
        let map = street.map(&street.manifest.map[0]).unwrap().unwrap();
        assert_eq!(map.blocks[0].cells[0], 21 * 0x40 + 2 * 2, "street:1 is metatile 338");
    }

    #[test]
    fn a_stamp_or_cell_the_set_does_not_have_is_refused_naming_it() {
        for (entries, wanted) in
            [("roof:0", "no stamp `roof`"), ("street:2", "no cell 2"), ("street:x", "cell number")]
        {
            let pack = city_pack(Some((WITH_SET, entries)));
            let error = pack.map(&pack.manifest.map[0]).unwrap_err().to_string();
            assert!(error.contains(wanted), "{entries}: {error}");
        }
        let none = city_pack(Some(("", "wall:0")));
        let error = none.map(&none.manifest.map[0]).unwrap_err().to_string();
        assert!(error.contains("no `field_set` property"), "{error}");
        let other = city_pack(Some((&WITH_SET.replace("city", "town"), "wall:0")));
        let error = other.map(&other.manifest.map[0]).unwrap_err().to_string();
        assert!(error.contains("`town`"), "{error}");
    }

    #[test]
    fn a_pack_reads_its_sets_with_the_files_they_name_and_refuses_a_bad_one_at_load() {
        let dir = std::env::temp_dir().join(format!("ssd-mod-field-set-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let pack = city_pack(Some((WITH_SET, "wall:0")));
        let zip = dir.join("city.ssdpack");
        pack.write_zip(&zip).unwrap();
        let read = crate::Pack::open(&zip).unwrap();
        assert_eq!(read.field_sets().unwrap().len(), 1);
        assert_eq!(read.files.get("street.png"), pack.files.get("street.png"));
        let mut bad = pack.clone();
        bad.files
            .insert("city.toml".into(), SET.replace("\"wall wall\"", "\"exit wall\"").into_bytes());
        bad.write_zip(&zip).unwrap();
        let error = crate::Pack::open(&zip).unwrap_err().to_string();
        assert!(error.contains("city.toml") && error.contains("exit"), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // ---- The builder ----

    use crate::map::{BlockDef, PackMap};

    fn plant(rom: &mut [u8], (bank, address): (u8, u16), bytes: &[u8]) {
        let at = usize::from(bank) * BANK_LEN + usize::from(address - 0x8000);
        rom[at..at + bytes.len()].copy_from_slice(bytes);
    }

    /// The pixels of the synthetic original tiles: 0 is all colour 1, 1 has colour `x % 8`, 2 is tile 1 upside down.
    fn original_tiles() -> [[u8; 64]; 3] {
        let t1: [u8; 64] = std::array::from_fn(|at| (at % 8) as u8);
        [[1; 64], t1, flipped(&t1, false, true)]
    }

    /// A ROM with a field tile set of three tiles, original block 0 (all metatile 1), metatile 1, its walk and ground bytes,
    /// and the palette of map 34, whose row `r` has colour `i` equal to `r * 0x100 + i`.
    fn game_rom() -> Vec<u8> {
        let mut rom = crate::testing::rom();
        let tiles: Vec<[u8; 32]> = original_tiles().iter().map(derive::encode_tile).collect();
        let stream = crate::lz::encode(&derive::stream_of(&tiles)).unwrap();
        plant(&mut rom, TILE_SET, &stream);
        // Block 0 is defined at 02:8000 (the table word names the bank and the middle byte): 256 cells of metatile 1.
        plant(&mut rom, BLOCK_TABLE, &0x0280_u16.to_le_bytes());
        plant(&mut rom, (2, 0x8000), &[2, 0].repeat(256));
        // Metatile 1: tile 1 row 2, tile 1 flipped across row 2, tile 0 row 3, tile 2 flipped down row 2.
        let words: [u16; 4] = [1 | 2 << 10, 1 | 2 << 10 | 0x4000, 3 << 10, 2 | 2 << 10 | 0x8000];
        for (word, offset) in words.iter().zip([4, 6, 0x44, 0x46]) {
            plant(&mut rom, (METATILE_TABLE.0, METATILE_TABLE.1 + offset), &word.to_be_bytes());
        }
        plant(&mut rom, (WALK_TABLE.0, WALK_TABLE.1 + 2), &[1, 0]);
        plant(&mut rom, (WALK_TABLE.0, WALK_TABLE.1 + 0x22), &[2, 0]);
        plant(&mut rom, (GROUND_TABLE.0, GROUND_TABLE.1 + 1), &[3]);
        plant(&mut rom, (PALETTE_POINTERS.0, PALETTE_POINTERS.1 + 3 * 34), &[0x00, 0x80, 0x0A]);
        let colours: Vec<u8> = (2..6_u16)
            .flat_map(|r| (0..16_u16).map(move |i| if i == 0 { 0 } else { r * 0x100 + i }))
            .flat_map(u16::to_le_bytes)
            .collect();
        plant(&mut rom, (0x0A, 0x8000), &colours);
        rom
    }

    fn set() -> FieldSet {
        FieldSet::parse("city", SET, &read()).unwrap()
    }

    /// Map `id` of 2 x 1 blocks: original block 0 and, if `numbers` is given, one new block whose cells cycle through them.
    fn map(numbers: &[u16]) -> PackMap {
        let cells: Vec<u16> = (0..256).map(|k| numbers[k % numbers.len()]).collect();
        PackMap {
            id: 64,
            width: 2,
            height: 1,
            grid: vec![0, 0x78],
            blocks: vec![BlockDef::from_metatiles(&cells).unwrap()],
            music_like: 34,
            palette_like: 34,
            sprites_like: 34,
            start: (0, 0),
            objects: Vec::new(),
            zones: Vec::new(),
            field_set: Some("city".into()),
        }
    }

    fn word(table: &[u8], at: usize) -> u16 {
        u16::from_be_bytes([table[at], table[at + 1]])
    }

    #[test]
    fn the_tables_keep_the_originals_numbers_and_add_the_stamps_from_336() {
        let built = build_set(&game_rom(), &set(), &[(64, &map(&[336, 337, 1]))]).unwrap();
        // Rows of 16 numbers up to 337: 22 rows.
        assert_eq!(built.metatiles.len(), 22 * 0x80);
        assert_eq!(built.walk.len(), 22 * 0x40);
        assert_eq!(built.ground.len(), 22 * 16);
        // The original metatile 1 keeps its place, with the tile numbers of the new set; the flips and rows are kept.
        let one = |quarter: usize| word(&built.metatiles, 4 + [0, 2, 0x40, 0x42][quarter]);
        assert_eq!(one(0) & 0x3FF, one(1) & 0x3FF, "a mirrored tile is stored once");
        assert_eq!(one(0) >> 10, 2, "row 2, no flips");
        assert_eq!(one(1) >> 10, 2 | 0x10, "the same tile flipped across");
        assert_eq!(
            one(3) & 0x3FF,
            one(0) & 0x3FF,
            "tile 2 upside down is tile 1: the same stored tile"
        );
        assert_eq!(one(3) >> 10, 2, "...with no flip");
        assert_ne!(one(2) & 0x3FF, one(0) & 0x3FF);
        assert_eq!(one(2) >> 10, 3, "row 3");
        // The original's walk and ground bytes are copied: the upper pair of number 1 and its lower pair.
        assert_eq!(built.walk[2..4], [1, 0]);
        assert_eq!(built.walk[0x22..0x24], [2, 0]);
        assert_eq!(built.ground[1], 3);
        // 336 is row 21, column 0: the wall's walk [wall wall / free free] and its plain ground.
        let at = 21 * 0x40;
        assert_eq!(built.walk[at..at + 2], [1, 1]);
        assert_eq!(built.walk[at + 0x20..at + 0x22], [0, 0]);
        assert_eq!(built.ground[21 * 16], 2);
        assert_eq!(built.ground[21 * 16 + 1], 3, "337, the street's first cell: raised");
        assert_eq!(built.palette.len(), 128);
        assert_eq!(u16::from_le_bytes([built.palette[2], built.palette[3]]), 0x201);
        assert_eq!(built.tiles.len() % 32, 0);
        assert_eq!(
            build_set(&game_rom(), &set(), &[(64, &map(&[336, 337, 1]))]).unwrap(),
            built,
            "the build is deterministic"
        );
    }

    /// A one-cell picture of the palette row `row` whose pixel `(x, y)` has the colour index `f(x, y)` (1 to 15).
    fn picture_of(row: u16, f: impl Fn(usize, usize) -> u16) -> Vec<u8> {
        let rgba: Vec<u8> =
            (0..16 * 16).flat_map(|at| rgba_of(row * 0x100 + f(at % 16, at / 16))).collect();
        png(16, 16, &rgba)
    }

    fn set_with(wall: Vec<u8>) -> FieldSet {
        let files = files(vec![
            ("city.pal.toml", palette_text().into_bytes()),
            ("wall.png", wall),
            ("street.png", picture(2, 1, 3)),
        ]);
        FieldSet::parse("city", SET, &files).unwrap()
    }

    #[test]
    fn equal_and_mirrored_quarters_are_one_tile() {
        // The upper left quarter is a pattern, the upper right is its mirror, the lower ones repeat them.
        let wall = picture_of(2, |x, y| {
            let across = if x < 8 { x } else { 15 - x };
            1 + ((across + 3 * (y % 8)) % 15) as u16
        });
        let built = build_set(&game_rom(), &set_with(wall), &[(64, &map_new(&[336]))]).unwrap();
        assert_eq!(built.tile_count(), 1);
        let at = 21 * 0x80;
        let quarter = |at: usize| word(&built.metatiles, at);
        assert_eq!(quarter(at), 2 << 10);
        assert_eq!(quarter(at + 2), 2 << 10 | 0x4000, "the right quarter is the tile mirrored");
        assert_eq!(quarter(at + 0x40), 2 << 10, "the lower left equals the upper left");
        assert_eq!(quarter(at + 0x42), 2 << 10 | 0x4000);
    }

    /// A map of one new block only (so that no original metatile is read).
    fn map_new(numbers: &[u16]) -> PackMap {
        PackMap { grid: vec![0x78, 0x78], ..map(numbers) }
    }

    #[test]
    fn a_uniform_picture_is_one_tile_in_all_four_quarters() {
        let built = build_set(&game_rom(), &set(), &[(64, &map_new(&[336]))]).unwrap();
        assert_eq!(
            built.tile_count(),
            3,
            "the wall's diagonal pattern: the lower left and the upper right are alike"
        );
        let wall = picture_of(2, |_, _| 5);
        let built = build_set(&game_rom(), &set_with(wall), &[(64, &map_new(&[336]))]).unwrap();
        assert_eq!(built.tile_count(), 1);
        assert_eq!(
            built.tiles[0..2],
            [0xFF, 0x00],
            "colour 5: planes 0 and 2 set (the first row's bytes)"
        );
    }

    /// A set with one stamp of `cols` x `rows` cells of noise (never two alike), for the limits.
    fn noisy_set(cols: usize, rows: usize) -> FieldSet {
        let mut state = 0x2545_F491_u32;
        let mut next = || {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state
        };
        let (width, height) = (cols * 16, rows * 16);
        let rgba: Vec<u8> = (0..width * height)
            .flat_map(|_| rgba_of(2 * 0x100 + 1 + (next() >> 8) as u16 % 15))
            .collect();
        let text = format!(
            "palette = \"city.pal.toml\"\n[[stamp]]\nname = \"noise\"\npicture = \"noise.png\"\nrow = 2\nwalk = [{}]\nground = \"plain\"\n",
            vec![format!("\"{}\"", "free ".repeat(2 * cols).trim_end()); 2 * rows].join(", ")
        );
        let files = files(vec![
            ("city.pal.toml", palette_text().into_bytes()),
            ("noise.png", png(width as u32, height as u32, &rgba)),
        ]);
        FieldSet::parse("city", &text, &files).unwrap()
    }

    #[test]
    fn more_than_512_tiles_are_refused_with_the_count_and_the_maps() {
        let set = noisy_set(12, 12);
        let numbers: Vec<u16> = (336..336 + 144).collect();
        let error = build_set(&game_rom(), &set, &[(64, &map_new(&numbers))]).unwrap_err();
        let FieldSetError::TooManyTiles { count, per_map, .. } = &error else {
            panic!("{error:?}")
        };
        assert!(*count > 512, "{count}");
        assert_eq!(per_map, &[(64, 576)]);
        let text = error.to_string();
        assert!(text.contains("map 64: 576") && text.contains("at most 512"), "{text}");
        // 128 cells are 512 quarters: it fits.
        let numbers: Vec<u16> = (336..336 + 128).collect();
        let built = build_set(&game_rom(), &set, &[(64, &map_new(&numbers))]).unwrap();
        assert_eq!(built.tile_count(), 512);
        assert_eq!(built.tiles.len(), 16384);
    }

    #[test]
    fn a_number_past_the_sets_stamps_is_refused() {
        let error = build_set(&game_rom(), &set(), &[(64, &map_new(&[339]))]).unwrap_err();
        assert!(error.to_string().contains("339"), "{error}");
    }

    #[test]
    fn original_metatiles_need_the_colours_they_use_unless_the_rows_are_kept() {
        // The set's row 2 colour 3 is not the map's: metatile 1 uses colour 3 of row 2 (tile 1, x = 3).
        let plain = || set_with(picture_of(2, |_, _| 5));
        let mut changed = plain();
        changed.palette.as_mut().unwrap()[0][3] = 0x7FFF;
        let error = build_set(&game_rom(), &changed, &[(64, &map(&[337, 1]))]).unwrap_err();
        assert_eq!(error, FieldSetError::OriginalRows { set: "city".into(), maps: vec![(64, 1)] });
        assert!(error.to_string().contains("keep_original_rows"), "{error}");
        // A colour the original metatiles never use may change: row 5 (the map's block 0 uses rows 2 and 3 only).
        let mut other = plain();
        other.palette.as_mut().unwrap()[3][3] = 0x7FFF;
        build_set(&game_rom(), &other, &[(64, &map(&[337, 1]))]).unwrap();
        // With the rows kept, the palette is the map's and the stamps draw with it: the test set's colours are the map's.
        let mut kept = plain();
        kept.palette = None;
        kept.keep_original_rows = true;
        let built = build_set(&game_rom(), &kept, &[(64, &map(&[337, 1]))]).unwrap();
        assert_eq!(u16::from_le_bytes([built.palette[6], built.palette[7]]), 0x203);
        // Two maps with other palette_like cannot share kept rows.
        let other_like = PackMap { palette_like: 35, ..map(&[337]) };
        let error =
            build_set(&game_rom(), &kept, &[(64, &map(&[337])), (65, &other_like)]).unwrap_err();
        assert!(matches!(error, FieldSetError::MixedPalettes { .. }), "{error:?}");
    }

    #[test]
    fn an_original_metatile_of_a_row_outside_2_to_5_is_refused() {
        let mut rom = game_rom();
        plant(&mut rom, (METATILE_TABLE.0, METATILE_TABLE.1 + 4), &(1_u16 | 6 << 10).to_be_bytes());
        let error = build_set(&rom, &set(), &[(64, &map(&[336]))]).unwrap_err();
        assert_eq!(
            error,
            FieldSetError::OriginalRowOutside { set: "city".into(), map: 64, metatile: 1, row: 6 }
        );
    }

    #[test]
    fn a_map_with_stamps_only_reads_nothing_of_the_rom() {
        let blank = vec![0; crate::ROM_LEN];
        build_set(&blank, &set(), &[(64, &map_new(&[336, 337]))]).unwrap();
    }

    #[test]
    fn a_stamp_without_hd_is_refused_where_art_is_composed() {
        let one = map_new(&[336, 337]);
        // `wall` has an hd picture, `street` has none.
        let error = check_composed(&set(), 64, &one).unwrap_err();
        assert_eq!(
            error,
            FieldSetError::NoHd { set: "city".into(), stamp: "street".into(), map: 64 }
        );
        assert_eq!(check_composed(&set(), 64, &map_new(&[336, 5])), Ok(()));
    }

    /// The real ROM: the tables the builder reads are where it looks. Every original block of one map, with the rows kept,
    /// builds a set that fits 512 tiles; the tile count is less than the 404 the 120 blocks name (mirrors are stored once).
    /// Needs `SSD_ROM_PATH` (canonical ROM); run with `cargo test -p ssd-mod -- --ignored`.
    #[test]
    #[ignore = "needs SSD_ROM_PATH"]
    fn the_real_roms_original_blocks_build_with_their_own_rows() {
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap();
        let mut kept = set();
        kept.palette = None;
        kept.keep_original_rows = true;
        // A map of the 120 original blocks, 12 x 10.
        let grid: Vec<u8> = (0..120).collect();
        let map = PackMap { width: 12, height: 10, grid, blocks: Vec::new(), ..map(&[1]) };
        let built = build_set(&rom, &kept, &[(64, &map)]).unwrap();
        assert!(built.tile_count() <= 404, "{}", built.tile_count());
        assert!(built.tile_count() > 100, "{}", built.tile_count());
        // The blocks name numbers up to 324: 21 rows.
        assert_eq!(built.metatiles.len(), 21 * 0x80);
        assert_eq!(built.palette.len(), 128);
        // Every metatile the blocks use has four tile words that name a stored tile.
        let count = built.tile_count();
        assert!(
            built
                .metatiles
                .chunks(2)
                .all(|w| usize::from(u16::from_be_bytes([w[0], w[1]]) & 0x3FF) < count)
        );
    }
}
