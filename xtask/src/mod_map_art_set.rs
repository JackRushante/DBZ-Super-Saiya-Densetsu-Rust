//! `mod-map-art <pack> --composed --map <id> [--store <art store>]`: the HD art of a pack map that has a field set, made
//! of the HD pictures of the set's stamps (`docs/mods/art.md`, "A map's art from a field set").
//!
//! Each cell of 16 x 16 game pixels (64 x 64 at 4x) of the map takes its picture by its metatile number: a `stamp:cell`
//! metatile from the stamp's `hd` picture; an original metatile from the art store's pictures of the original maps, at
//! the first place where an original block holds that metatile, when a store is given and has it; else from the SNES
//! tiles drawn through the set's palette and scaled 4x, and the command lists those numbers (the picture is not HD).
//! The result is the tiles of the pack's `[[map_art]]` entry, one a block, written where git ignores them.

use crate::mod_map_art::{Tile, encode, read_tile, tracked_by_git};
use crate::mod_map_scope;
use crate::mod_tileset as tileset;
use anyhow::{Context, bail};
use serde::Deserialize;
use ssd_mod::{MapArtEntry, MapEntry};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// A cell at 4x, and a block at 4x, in pixels.
const CELL: usize = 64;
const BLOCK: usize = 1024;
/// The cells along a block's edge.
const CELLS: usize = 16;
/// The first metatile number of a set's stamps.
const FIRST_STAMP: u16 = ssd_mod::field_set::ORIGINAL_METATILES;

/// What the command was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Args {
    pub pack: PathBuf,
    pub map: u8,
    /// The art store whose pictures of the original maps give original metatiles their HD art.
    pub store: Option<PathBuf>,
    /// The WebP quality of the tiles (`--quality`, 1 to 100; 85 when not given).
    pub quality: Option<u8>,
    /// The chapter whose map and art entry are meant (`--chapter`); `None`: every `[[map_art]]` entry of the map.
    pub chapter: Option<String>,
}

/// The options of the composed form (`--composed` is the mark that selects it).
///
/// # Errors
///
/// An unknown or missing option, or a map number that is not one.
pub fn parse_args(args: &[&str]) -> Result<Args, String> {
    let (mut pack, mut map, mut store, mut quality) = (None, None, None, None);
    let mut chapter = None;
    let mut iter = args.iter();
    while let Some(&arg) = iter.next() {
        let mut value = || iter.next().copied().ok_or(format!("{arg}: a value is needed"));
        match arg {
            "--composed" => {}
            "--chapter" => chapter = Some(value()?.to_owned()),
            "--map" => {
                let text = value()?;
                map = Some(text.parse().map_err(|_| format!("{arg}: bad map {text}"))?);
            }
            "--store" => store = Some(PathBuf::from(value()?)),
            "--quality" => {
                let text = value()?;
                let q: u8 = text.parse().map_err(|_| format!("{arg}: bad quality {text}"))?;
                if !(1..=100).contains(&q) {
                    return Err(format!("{arg}: the quality is 1 to 100"));
                }
                quality = Some(q);
            }
            path if pack.is_none() && !path.starts_with("--") => pack = Some(PathBuf::from(path)),
            other => return Err(format!("unknown argument {other}")),
        }
    }
    Ok(Args {
        pack: pack.ok_or("the pack's folder is needed")?,
        map: map.ok_or("--map is needed")?,
        store,
        quality,
        chapter,
    })
}

/// What was written.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub tiles: usize,
    /// The bytes of the files written.
    pub bytes: u64,
    /// The distinct metatiles drawn from a stamp's HD picture, from the store, and from the SNES tiles scaled.
    pub from_stamps: BTreeSet<u16>,
    pub from_store: BTreeSet<u16>,
    pub scaled: BTreeSet<u16>,
}

/// The metatile number of a cell word (the game's table layout: row `n / 16`, column `n % 16`).
fn number_of(word: u16) -> u16 {
    let word = word & 0x3FDE;
    (word / 0x40) * 16 + (word % 0x40) / 2
}

/// The 64 x 64 RGBA picture of cell `cell` of a stamp whose HD picture is `hd`.
fn stamp_cell(hd: &Tile, stamp_cols: usize, cell: usize) -> Vec<u8> {
    let (cx, cy) = (cell % stamp_cols, cell / stamp_cols);
    crop(&hd.rgba, hd.size, cx * CELL, cy * CELL)
}

/// A decoded picture: `width` x `height` RGBA.
struct Picture {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

fn crop(rgba: &[u8], width: usize, x: usize, y: usize) -> Vec<u8> {
    let mut cell = Vec::with_capacity(CELL * CELL * 4);
    for row in 0..CELL {
        let from = ((y + row) * width + x) * 4;
        cell.extend_from_slice(&rgba[from..from + CELL * 4]);
    }
    cell
}

/// The cell of `picture` at cell column `cx`, row `cy`.
fn picture_cell(picture: &Picture, cx: usize, cy: usize) -> anyhow::Result<Vec<u8>> {
    anyhow::ensure!(
        (cx + 1) * CELL <= picture.width && (cy + 1) * CELL <= picture.height,
        "the picture is too small for its cell ({cx}, {cy})"
    );
    Ok(crop(&picture.rgba, picture.width, cx * CELL, cy * CELL))
}

fn read_picture(file: &Path) -> anyhow::Result<Picture> {
    let bytes = std::fs::read(file).with_context(|| format!("cannot read {}", file.display()))?;
    let (width, height, rgba) =
        ssd_hd::png::read_rgba(&bytes).map_err(|e| anyhow::anyhow!("{}: {e}", file.display()))?;
    Ok(Picture { width: width as usize, height: height as usize, rgba })
}

/// One block of the art: the 256 cells' pictures put in their places.
fn paint_block(
    cells: &[u16],
    mut picture: impl FnMut(u16) -> anyhow::Result<std::rc::Rc<Vec<u8>>>,
) -> anyhow::Result<Vec<u8>> {
    let mut block = vec![0_u8; BLOCK * BLOCK * 4];
    for (at, &word) in cells.iter().enumerate() {
        let cell = picture(number_of(word))?;
        let (x, y) = ((at % CELLS) * CELL, (at / CELLS) * CELL);
        for row in 0..CELL {
            let to = ((y + row) * BLOCK + x) * 4;
            block[to..to + CELL * 4].copy_from_slice(&cell[row * CELL * 4..(row + 1) * CELL * 4]);
        }
    }
    Ok(block)
}

/// The part of the store's `maps/index.json` the command reads.
#[derive(Debug, Deserialize)]
struct Index {
    layers: Vec<Layer>,
}

#[derive(Debug, Deserialize)]
struct Layer {
    blocks: [usize; 2],
    grid: String,
    tiles: String,
}

/// Where the store shows an original metatile: the layer, the tile (column, row) and the cell in it.
#[derive(Debug, Clone, Copy)]
struct Place {
    layer: usize,
    tile: (usize, usize),
    cell: (usize, usize),
}

/// The words of an original block's 256 cells, from the ROM.
fn original_cells(rom: &[u8], block: u8) -> anyhow::Result<Vec<u16>> {
    let at = tileset::block_definition(rom, usize::from(block))?;
    (0..256).map(|cell| tileset::le_word(rom, at + 2 * cell)).collect()
}

/// For each original metatile the store shows, the first place (layers in order, blocks row by row, cells row by row).
fn store_places(
    rom: &[u8],
    layers: &[Layer],
    wanted: &BTreeSet<u16>,
) -> anyhow::Result<HashMap<u16, Place>> {
    let mut found = HashMap::new();
    let mut cells: HashMap<u8, Vec<u16>> = HashMap::new();
    for (index, layer) in layers.iter().enumerate() {
        let [width, height] = layer.blocks;
        let Some((bank, address)) =
            ssd_hd::mapart::parse_pointer(&layer.grid).filter(|&(_, address)| address >= 0x8000)
        else {
            continue;
        };
        let start = usize::from(bank) * 0x8000 + usize::from(address - 0x8000);
        let Some(grid) = rom.get(start..start + width * height) else { continue };
        for (k, &block) in grid.iter().enumerate() {
            if block >= ssd_mod::map::NEW_BLOCK_BASE {
                continue;
            }
            if let std::collections::hash_map::Entry::Vacant(slot) = cells.entry(block) {
                slot.insert(original_cells(rom, block)?);
            }
            for (at, &word) in cells[&block].iter().enumerate() {
                let number = number_of(word);
                if wanted.contains(&number) && !found.contains_key(&number) {
                    found.insert(
                        number,
                        Place {
                            layer: index,
                            tile: (k % width, k / width),
                            cell: (at % CELLS, at / CELLS),
                        },
                    );
                }
            }
        }
    }
    Ok(found)
}

/// The game's tiles and the colours an original metatile is drawn with when the store has no picture of it.
struct Snes<'a> {
    rom: &'a [u8],
    tiles: Vec<u8>,
    /// Rows 2 to 5, 16 colours each, BGR15.
    palette: Vec<u16>,
}

impl Snes<'_> {
    /// The metatile `number` at 1x through the palette, scaled 4x (nearest), as a cell picture.
    fn scaled(&self, number: u16) -> anyhow::Result<Vec<u8>> {
        let table = tileset::offset(tileset::METATILES)?
            + usize::from(number / 16) * 0x80
            + usize::from(number % 16) * 4;
        let word = |at: usize| tileset::le_word(self.rom, at).map(u16::swap_bytes);
        let quarters = [word(table)?, word(table + 2)?, word(table + 0x40)?, word(table + 0x42)?];
        let count = self.tiles.len() / tileset::TILE_BYTES;
        let mut small = [[0_u8; 4]; 16 * 16];
        for (quarter, word) in quarters.into_iter().enumerate() {
            let (tile, row) = (usize::from(word & 0x3FF), usize::from((word >> 10) & 7));
            let (flip_x, flip_y) = (word & 0x4000 != 0, word & 0x8000 != 0);
            for py in 0..8 {
                for px in 0..8 {
                    let (sx, sy) =
                        (if flip_x { 7 - px } else { px }, if flip_y { 7 - py } else { py });
                    let index =
                        if tile < count { tileset::pixel(&self.tiles, tile, sx, sy) } else { 0 };
                    let colour = self.palette[(row.wrapping_sub(2) & 3) * 16 + usize::from(index)];
                    let (x, y) = ((quarter % 2) * 8 + px, (quarter / 2) * 8 + py);
                    small[y * 16 + x] = tileset::rgba(colour);
                }
            }
        }
        let mut cell = Vec::with_capacity(CELL * CELL * 4);
        for y in 0..CELL {
            for x in 0..CELL {
                cell.extend_from_slice(&small[(y / 4) * 16 + x / 4]);
            }
        }
        Ok(cell)
    }
}

/// The palette rows 2 to 5 of the map: the set's, or those of the map's `palette_like` in the ROM.
fn palette_of(
    rom: &[u8],
    set: &ssd_mod::field_set::FieldSet,
    like: u8,
) -> anyhow::Result<Vec<u16>> {
    if let Some(rows) = &set.palette {
        return Ok(rows.iter().flatten().copied().collect());
    }
    let pointer = tileset::offset(tileset::PALETTES)? + 3 * usize::from(like);
    let address = tileset::le_word(rom, pointer)?;
    let bank = rom.get(pointer + 2).copied().context("the palette pointer is past the ROM")?;
    let data = tileset::offset((bank, address))?;
    (0..64).map(|k| tileset::le_word(rom, data + 2 * k)).collect()
}

/// Writes the tiles of the pack's `[[map_art]]` entry of map `args.map`.
///
/// # Errors
///
/// A pack without that map or entry, a map without a field set, a stamp the map uses that has no `hd` picture
/// ([`ssd_mod::field_set::check_composed`]), a picture of the wrong size, a destination git does not ignore, or a file that
/// cannot be read or written.
pub fn run(rom: &[u8], args: &Args) -> anyhow::Result<Report> {
    let pack = ssd_mod::Pack::from_dir(&args.pack)?;
    let mut all = Report::default();
    for (entry, map) in mod_map_scope::targets(&pack, args.map, args.chapter.as_deref())? {
        let one = run_one(rom, args, &pack, entry, map)?;
        all.tiles += one.tiles;
        all.bytes += one.bytes;
        all.from_stamps.extend(one.from_stamps);
        all.from_store.extend(one.from_store);
        all.scaled.extend(one.scaled);
    }
    Ok(all)
}

/// The tiles of one `[[map_art]]` entry, composed from its map.
fn run_one(
    rom: &[u8],
    args: &Args,
    pack: &ssd_mod::Pack,
    entry: &MapArtEntry,
    map: &MapEntry,
) -> anyhow::Result<Report> {
    let map = pack.map(map)?.with_context(|| format!("the file of map {} is missing", args.map))?;
    let set_id = map.field_set.as_deref().with_context(|| {
        format!("map {} has no field set: use the other form of mod-map-art", args.map)
    })?;
    let set_entry = pack
        .manifest
        .field_set
        .iter()
        .find(|entry| entry.id == set_id)
        .with_context(|| format!("the pack has no field set `{set_id}`"))?;
    let set = pack.field_set(set_entry).map_err(|e| anyhow::anyhow!("{e}"))?;
    ssd_mod::field_set::check_composed(&set, map.id, &map).map_err(|e| anyhow::anyhow!("{e}"))?;

    let first = std::path::absolute(args.pack.join(entry.tile_file(0, 0)))?;
    if tracked_by_git(&first)? {
        bail!("{} is in a repository that does not ignore it", first.display());
    }

    // The words of every block the grid uses.
    let (width, height) = (usize::from(map.width), usize::from(map.height));
    let mut block_cells: BTreeMap<u8, Vec<u16>> = BTreeMap::new();
    for &block in &map.grid {
        if block_cells.contains_key(&block) {
            continue;
        }
        let cells = match block.checked_sub(ssd_mod::map::NEW_BLOCK_BASE) {
            Some(new) => map
                .blocks
                .get(usize::from(new))
                .with_context(|| format!("block ${block:02X} has no definition"))?
                .cells
                .clone(),
            None => original_cells(rom, block)?,
        };
        block_cells.insert(block, cells);
    }
    let used: BTreeSet<u16> = block_cells.values().flatten().map(|&word| number_of(word)).collect();

    // The pictures: the stamps' HD pictures, the store's places for the original metatiles, the SNES tiles for the rest.
    let mut stamp_pictures: HashMap<String, Tile> = HashMap::new();
    for number in used.iter().filter(|&&n| n >= FIRST_STAMP) {
        let (stamp, _) =
            set.stamp_of(*number).with_context(|| format!("metatile {number} is no stamp's"))?;
        let hd = stamp.hd.as_deref().context("a stamp without an hd picture")?;
        if stamp_pictures.contains_key(hd) {
            continue;
        }
        let picture = read_picture(&args.pack.join(hd))?;
        anyhow::ensure!(
            (picture.width, picture.height) == (stamp.cols * CELL, stamp.rows * CELL),
            "{hd}: {} x {} pixels, but the stamp `{}` of {} x {} cells needs {} x {}",
            picture.width,
            picture.height,
            stamp.name,
            stamp.cols,
            stamp.rows,
            stamp.cols * CELL,
            stamp.rows * CELL
        );
        stamp_pictures.insert(hd.to_owned(), Tile { size: picture.width, rgba: picture.rgba });
    }
    let originals: BTreeSet<u16> = used.iter().copied().filter(|&n| n < FIRST_STAMP).collect();
    let (layers, places) = match (&args.store, originals.is_empty()) {
        (Some(store), false) => {
            let path = store.join("maps").join("index.json");
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("cannot read {}", path.display()))?;
            let index: Index =
                serde_json::from_str(&text).with_context(|| path.display().to_string())?;
            let places = store_places(rom, &index.layers, &originals)?;
            (index.layers, places)
        }
        _ => (Vec::new(), HashMap::new()),
    };
    let snes = if originals.iter().any(|n| !places.contains_key(n)) {
        let mut tiles =
            ssd_catalogue::graphics::lz_decode(rom, tileset::offset(tileset::TILE_SET)?)
                .context("the field's tile set does not decode")?
                .data;
        ssd_catalogue::graphics::regroup(&mut tiles);
        Some(Snes { rom, tiles, palette: palette_of(rom, &set, map.palette_like)? })
    } else {
        None
    };

    let mut report = Report::default();
    let mut cache: HashMap<u16, std::rc::Rc<Vec<u8>>> = HashMap::new();
    let mut store_tiles: HashMap<(usize, usize, usize), Picture> = HashMap::new();
    for by in 0..height {
        for bx in 0..width {
            let cells = &block_cells[&map.grid[by * width + bx]];
            let block = paint_block(cells, |number| {
                if let Some(done) = cache.get(&number) {
                    return Ok(std::rc::Rc::clone(done));
                }
                let cell = if number >= FIRST_STAMP {
                    let (stamp, at) = set.stamp_of(number).context("a stamp's metatile")?;
                    let hd = &stamp_pictures[stamp.hd.as_deref().context("an hd picture")?];
                    report.from_stamps.insert(number);
                    stamp_cell(hd, stamp.cols, at)
                } else if let Some(place) = places.get(&number) {
                    let key = (place.layer, place.tile.0, place.tile.1);
                    if let std::collections::hash_map::Entry::Vacant(slot) = store_tiles.entry(key)
                    {
                        let name =
                            layers[place.layer].tiles.replace("{x}", &place.tile.0.to_string());
                        let file = args
                            .store
                            .as_ref()
                            .context("a store")?
                            .join("maps")
                            .join(name.replace("{y}", &place.tile.1.to_string()));
                        let tile = read_tile(&file)?;
                        anyhow::ensure!(
                            tile.size == BLOCK,
                            "{}: a store tile is {BLOCK} pixels",
                            file.display()
                        );
                        slot.insert(Picture {
                            width: tile.size,
                            height: tile.size,
                            rgba: tile.rgba,
                        });
                    }
                    report.from_store.insert(number);
                    picture_cell(&store_tiles[&key], place.cell.0, place.cell.1)?
                } else {
                    report.scaled.insert(number);
                    snes.as_ref().context("the SNES tiles")?.scaled(number)?
                };
                let cell = std::rc::Rc::new(cell);
                cache.insert(number, std::rc::Rc::clone(&cell));
                Ok(cell)
            })?;
            let to = args.pack.join(entry.tile_file(bx, by));
            if let Some(folder) = to.parent() {
                std::fs::create_dir_all(folder)
                    .with_context(|| format!("cannot create {}", folder.display()))?;
            }
            let bytes = encode(&Tile { size: BLOCK, rgba: block }, &to)?;
            report.bytes += bytes.len() as u64;
            std::fs::write(&to, bytes).with_context(|| format!("cannot write {}", to.display()))?;
            report.tiles += 1;
        }
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, rgba: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(rgba).unwrap();
        bytes
    }

    /// A pack folder with the set `city` (one stamp `road` of two cells, `hd` when asked) and map 64 of one block whose
    /// cells alternate `road:0` and `road:1`, with a `[[map_art]]` entry whose tiles go to `art/`.
    fn pack_dir(name: &str, with_hd: bool) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("xtask-{name}-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("maps")).unwrap();
        let hd = if with_hd { "hd = \"road@4x.png\"\n" } else { "" };
        std::fs::write(
            dir.join("pack.toml"),
            "[pack]\nid = \"example.city\"\nname = \"City\"\nversion = \"1.0.0\"\ngame = \"00000000\"\n\
             [[field_set]]\nid = \"city\"\nfile = \"city.toml\"\n\
             [[map]]\nid = 64\nfile = \"maps/64.tmj\"\n\
             [[map_art]]\nmap = 64\ntiles = \"art/t{x}_{y}.png\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("city.toml"),
            format!(
                "palette = \"city.pal.toml\"\n[[stamp]]\nname = \"road\"\npicture = \"road.png\"\n{hd}row = 2\n\
                 walk = [\"free free free free\", \"free free free free\"]\nground = \"plain\"\n"
            ),
        )
        .unwrap();
        let rows: Vec<String> = (0..4)
            .map(|_| {
                let colours: Vec<String> = (0..16)
                    .map(|i| if i == 0 { 0 } else { 0x0421 * i })
                    .map(|c| c.to_string())
                    .collect();
                format!("[{}]", colours.join(", "))
            })
            .collect();
        std::fs::write(dir.join("city.pal.toml"), format!("rows = [{}]", rows.join(", "))).unwrap();
        std::fs::write(dir.join("road.png"), png(32, 16, &[8, 8, 8, 255].repeat(32 * 16))).unwrap();
        // Cell 0 of the HD picture is red, cell 1 is blue.
        let hd_rgba: Vec<u8> = (0..64 * 128)
            .flat_map(|at| if at % 128 < 64 { [255, 0, 0, 255] } else { [0, 0, 255, 255] })
            .collect();
        std::fs::write(dir.join("road@4x.png"), png(128, 64, &hd_rgba)).unwrap();
        let all = vec!["road:0,road:1"; 128].join(",");
        std::fs::write(
            dir.join("maps/64.tmj"),
            format!(
                r#"{{ "type": "map", "orientation": "orthogonal", "width": 1, "height": 1, "tilewidth": 256, "tileheight": 256,
  "properties": [ {{ "name": "music_like", "type": "int", "value": 34 }}, {{ "name": "palette_like", "type": "int", "value": 34 }},
    {{ "name": "field_set", "type": "string", "value": "city" }} ],
  "tilesets": [ {{ "firstgid": 1, "name": "blocks", "tilecount": 120 }},
    {{ "firstgid": 121, "name": "new", "tilecount": 1, "tiles": [ {{ "id": 0, "properties": [ {{ "name": "metatiles", "type": "string", "value": "{all}" }} ] }} ] }} ],
  "layers": [ {{ "type": "tilelayer", "name": "blocks", "width": 1, "height": 1, "data": [121] }},
    {{ "type": "objectgroup", "name": "objects", "objects": [] }},
    {{ "type": "objectgroup", "name": "zones", "objects": [] }},
    {{ "type": "objectgroup", "name": "start", "objects": [ {{ "name": "start", "x": 128, "y": 128 }} ] }} ] }}"#
            ),
        )
        .unwrap();
        // The tiles are derived art: git must ignore them (the dir is outside a repository, so it does).
        dir
    }

    #[test]
    fn a_stamp_cell_is_cut_from_its_hd_picture_and_the_cells_of_a_block_go_where_the_map_puts_them()
    {
        let hd = Tile { size: 128, rgba: [1, 2, 3, 255].repeat(128 * 128) };
        assert_eq!(stamp_cell(&hd, 2, 3).len(), CELL * CELL * 4);
        let one = std::rc::Rc::new([9, 9, 9, 255].repeat(CELL * CELL));
        let two = std::rc::Rc::new([7, 7, 7, 255].repeat(CELL * CELL));
        // Cells alternate metatiles 336 and 337: words (336 / 16) * 0x40 and + 2.
        let words: Vec<u16> = (0..256).map(|at| 21 * 0x40 + 2 * (at % 2)).collect();
        let block = paint_block(&words, |n| {
            Ok(if n == 336 { std::rc::Rc::clone(&one) } else { std::rc::Rc::clone(&two) })
        })
        .unwrap();
        assert_eq!(&block[..4], [9, 9, 9, 255]);
        assert_eq!(&block[CELL * 4..CELL * 4 + 4], [7, 7, 7, 255]);
        assert_eq!(
            &block[(CELL * BLOCK) * 4..(CELL * BLOCK) * 4 + 4],
            [9, 9, 9, 255],
            "row 1, cell 0"
        );
    }

    #[test]
    fn a_map_of_stamps_with_hd_pictures_is_composed_into_the_tiles_its_entry_names() {
        let pack = pack_dir("composed-ok", true);
        let report = run(
            &[],
            &Args { pack: pack.clone(), map: 64, store: None, quality: None, chapter: None },
        )
        .unwrap();
        assert_eq!(report.tiles, 1);
        assert_eq!(report.from_stamps, BTreeSet::from([336, 337]));
        assert!(report.scaled.is_empty() && report.from_store.is_empty());
        let tile = read_tile(&pack.join("art/t0_0.png")).unwrap();
        assert_eq!(tile.size, BLOCK);
        assert_eq!(tile.pixel(0, 0), [255, 0, 0, 255], "cell 0 is the first cell of the stamp");
        assert_eq!(tile.pixel(CELL, 0), [0, 0, 255, 255], "cell 1 is the second");
        assert_eq!(report.bytes, std::fs::metadata(pack.join("art/t0_0.png")).unwrap().len());
        std::fs::remove_dir_all(&pack).unwrap();
    }

    /// Original blocks (and so original metatiles) with no store: the SNES tiles, scaled, and listed.
    #[test]
    #[ignore = "needs the ROM (SSD_ROM_PATH)"]
    fn an_original_block_without_a_store_is_drawn_from_the_snes_tiles_and_listed() {
        let rom = std::fs::read(std::env::var("SSD_ROM_PATH").unwrap()).unwrap();
        let pack = pack_dir("composed-rom", true);
        let map = std::fs::read_to_string(pack.join("maps/64.tmj")).unwrap();
        std::fs::write(pack.join("maps/64.tmj"), map.replace("[121]", "[1]")).unwrap();
        let report = run(
            &rom,
            &Args { pack: pack.clone(), map: 64, store: None, quality: None, chapter: None },
        )
        .unwrap();
        assert!(!report.scaled.is_empty() && report.from_store.is_empty());
        let tile = read_tile(&pack.join("art/t0_0.png")).unwrap();
        assert_eq!(tile.size, BLOCK);
        std::fs::remove_dir_all(&pack).unwrap();
    }

    #[test]
    fn a_stamp_without_an_hd_picture_is_refused_before_anything_is_written() {
        let pack = pack_dir("composed-nohd", false);
        let error = run(
            &[],
            &Args { pack: pack.clone(), map: 64, store: None, quality: None, chapter: None },
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("road") && error.contains("hd"), "{error}");
        assert!(!pack.join("art").exists());
        std::fs::remove_dir_all(&pack).unwrap();
    }

    /// Two chapters, each with its own map 64 and its own art of it: `--chapter` composes that session's alone, and a run
    /// without it composes both.
    #[test]
    fn a_chapter_composes_its_own_map_of_an_id_two_chapters_give() {
        let pack = pack_dir("composed-scope", true);
        let manifest = std::fs::read_to_string(pack.join("pack.toml")).unwrap();
        let (head, _) = manifest.split_once("[[map]]").unwrap();
        let of = |chapter: &str| {
            format!(
                "[[map]]\nid = 64\nfile = \"maps/64.tmj\"\nchapters = [\"{chapter}\"]\n\
                 [[map_art]]\nmap = 64\ntiles = \"art/{chapter}/t{{x}}_{{y}}.png\"\nchapters = [\"{chapter}\"]\n"
            )
        };
        std::fs::write(pack.join("pack.toml"), format!("{head}{}{}", of("a"), of("b"))).unwrap();
        let args = |chapter: Option<&str>| Args {
            pack: pack.clone(),
            map: 64,
            store: None,
            quality: None,
            chapter: chapter.map(str::to_owned),
        };
        assert_eq!(run(&[], &args(Some("b"))).unwrap().tiles, 1);
        assert!(pack.join("art/b/t0_0.png").is_file() && !pack.join("art/a").exists());
        assert_eq!(run(&[], &args(None)).unwrap().tiles, 2);
        assert!(pack.join("art/a/t0_0.png").is_file());
        assert!(run(&[], &args(Some("c"))).is_err(), "no map 64 there");
        let parsed = parse_args(&["pack", "--composed", "--map", "64", "--chapter", "b"]).unwrap();
        assert_eq!(parsed.chapter.as_deref(), Some("b"));
        std::fs::remove_dir_all(&pack).unwrap();
    }

    #[test]
    fn the_arguments_need_a_pack_and_a_map() {
        let args = parse_args(&["pack", "--composed", "--map", "70", "--store", "s"]).unwrap();
        assert_eq!(
            args,
            Args {
                pack: "pack".into(),
                map: 70,
                store: Some("s".into()),
                quality: None,
                chapter: None
            }
        );
        assert!(parse_args(&["--composed", "--map", "70"]).is_err());
        assert!(parse_args(&["pack", "--composed"]).is_err());
        let args = parse_args(&["pack", "--composed", "--map", "70", "--quality", "60"]).unwrap();
        assert_eq!(args.quality, Some(60));
        assert!(parse_args(&["pack", "--composed", "--map", "70", "--quality", "0"]).is_err());
    }
}
