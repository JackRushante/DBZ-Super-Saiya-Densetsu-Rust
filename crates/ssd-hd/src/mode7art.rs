//! HD Mode 7: the rotation and scaling plane (the world map the flights fly over) drawn again from
//! the approved art.
//!
//! The plane is 128 x 128 tiles, 1024 x 1024 game pixels, made of the tile map (the low bytes of
//! the first 16384 words of VRAM) and the 8-bit characters (their high bytes). The art is one
//! picture of the whole plane at [`SCALE`] art pixels to a game pixel, found by the content of that
//! VRAM ([`plane_key`]) and drawn through the same matrix the game gives each line (HDMA changes it
//! from line to line: the perspective of a flight), sampled bilinearly between the art's pixels. The
//! art is made in the colours of one palette (`palette`, 256 colours): a game colour that is not
//! the one the art was made for (a fade, a flash) changes the art as it changed the game's pixel
//! ([`crate::bgart::adapt`]).
//!
//! A plane that is far away on a line (the horizon of a flight) is sampled from a smaller copy of
//! the art, as a texture is: the copies are halved with a box filter and the two nearest are
//! blended, so the horizon does not shimmer. Everything is integer arithmetic: the picture does
//! not depend on the machine.

use std::path::Path;

/// The art's index in the pack: `<pack>/art/mode7/mode7.toml`.
pub const INDEX: &str = "art/mode7/mode7.toml";

/// Art pixels along a game pixel's edge in the art files.
pub const SCALE: usize = 4;

/// Game pixels along a tile of the art's edge.
pub const TILE: usize = 256;

/// The plane's size in game pixels.
pub const PLANE: usize = 1024;

/// The words of VRAM that make the plane: the tile map and the characters.
const PLANE_WORDS: usize = 0x4000;

/// Why the plane's art cannot be read.
#[derive(Debug, thiserror::Error)]
pub enum Mode7Error {
    #[error("mode 7: {0}")]
    Read(String),
}

/// `mode7.toml`: the planes with art.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Index {
    #[serde(default)]
    pub plane: Vec<Entry>,
}

/// The art of one plane.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Entry {
    /// The name of the art (its folder), for reports.
    pub id: String,
    /// [`plane_key`] of the plane's VRAM, 16 hexadecimal digits.
    pub key: String,
    /// The art tiles (RGBA, `TILE * SCALE` pixels square: a pixel with alpha 0 has no art), relative to the index's folder, with
    /// `{x}` and `{y}` the tile's column and row.
    pub tiles: String,
    /// The 256 colours of the palette the art was made in, `RRGGBB` each (index 0 included).
    pub palette: Vec<String>,
}

impl Entry {
    /// The key as a number.
    #[must_use]
    pub fn key_value(&self) -> u64 {
        u64::from_str_radix(&self.key, 16).unwrap_or(0)
    }

    /// The file of the tile in column `x` and row `y`, relative to the index's folder.
    #[must_use]
    pub fn tile_file(&self, x: usize, y: usize) -> String {
        self.tiles.replace("{x}", &x.to_string()).replace("{y}", &y.to_string())
    }

    /// The tiles along the plane's edge.
    #[must_use]
    pub const fn tiles_across() -> usize {
        PLANE / TILE
    }

    /// The palette as colours, `None` if it is not 256 entries of six hexadecimal digits.
    #[must_use]
    pub fn colours(&self) -> Option<[[u8; 3]; 256]> {
        if self.palette.len() != 256 {
            return None;
        }
        let mut out = [[0_u8; 3]; 256];
        for (colour, text) in out.iter_mut().zip(&self.palette) {
            let value = u32::from_str_radix(text, 16).ok().filter(|_| text.len() == 6)?;
            *colour = [(value >> 16) as u8, (value >> 8) as u8, value as u8];
        }
        Some(out)
    }
}

impl Index {
    /// The index of `<pack>/art/mode7/mode7.toml`; empty when the pack has none.
    ///
    /// # Errors
    ///
    /// The file is not a valid index.
    pub fn open(pack: &Path) -> Result<Self, Mode7Error> {
        let Ok(text) = std::fs::read_to_string(pack.join(INDEX)) else {
            return Ok(Self::default());
        };
        toml::from_str(&text).map_err(|e| Mode7Error::Read(e.to_string()))
    }

    /// The plane whose content is `key`, if the index has art for it.
    #[must_use]
    pub fn find(&self, key: u64) -> Option<usize> {
        self.plane.iter().position(|entry| entry.key_value() == key)
    }

    /// The plane that `vram` shows: by its [`plane_key`], else by what it draws ([`drawn_key`], for the
    /// planes of [`DRAWN`]).
    #[must_use]
    pub fn find_vram(&self, vram: &[u16]) -> Option<usize> {
        self.find_among(vram, &DRAWN)
    }

    /// [`Self::find_vram`] with the pairs (drawn key, plane key) given.
    fn find_among(&self, vram: &[u16], drawn: &[(u64, u64)]) -> Option<usize> {
        self.find(plane_key(vram)).or_else(|| {
            let seen = drawn_key(vram);
            drawn.iter().filter(|&&(d, _)| d == seen).find_map(|&(_, key)| self.find(key))
        })
    }
}

/// Planes known by what they draw, as (their [`drawn_key`], the [`plane_key`] their art is filed under),
/// as `hd-art m7scan` prints both. These are hashes, not data of the game.
const DRAWN: [(u64, u64); 7] = [
    (0x5703_66F2_172B_7548, 0x219A_647C_22AA_36ED),
    (0x69F4_CAE3_152E_8C23, 0x32BE_4FFE_E2C5_CB9E),
    (0xF4D2_A80E_7201_93D6, 0x5577_DB32_C09D_7744),
    (0x0D84_6FAD_FEDE_9A8E, 0x97E4_DF88_0007_0192),
    (0xE4BD_D7EA_1514_6679, 0xBEFD_F8BB_2B9E_0D7C),
    (0x0F34_D290_05B9_16E6, 0xDDF5_23C3_0FAE_B0EA),
    (0xDC4F_2C7C_3E69_F681, 0xE2DA_2F6F_37D0_2CB0),
];

/// The key of a plane: a hash (FNV-1a, 64 bits) of the words of VRAM the plane is made of.
#[must_use]
pub fn plane_key(vram: &[u16]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325_u64;
    for &word in &vram[..PLANE_WORDS.min(vram.len())] {
        for byte in word.to_le_bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3);
        }
    }
    hash
}

/// The key of what a plane draws: a hash (FNV-1a, 64 bits) of the tile map, then of the characters
/// the map uses, each preceded by its number. The characters no entry of the map names are whatever
/// the screen before left in VRAM, so one picture has several [`plane_key`]s and one drawn key.
#[must_use]
pub fn drawn_key(vram: &[u16]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325_u64;
    let mut feed = |byte: u8| hash = (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3);
    let words = &vram[..PLANE_WORDS.min(vram.len())];
    let mut used = [false; 256];
    for &word in words {
        let [tile, _] = word.to_le_bytes();
        used[usize::from(tile)] = true;
        feed(tile);
    }
    for tile in (0..=u8::MAX).filter(|&tile| used[usize::from(tile)]) {
        feed(tile);
        for word in words.iter().skip(usize::from(tile) * 64).take(64) {
            feed(word.to_le_bytes()[1]);
        }
    }
    hash
}

/// The art of a plane as a texture: RGBA (premultiplied inside), the art's size and each copy half
/// the one before.
#[derive(Debug)]
pub struct PlaneArt {
    /// The side of the full plane. The levels can omit its transparent right and bottom edges.
    side: usize,
    levels: Vec<Level>,
    /// The game pixels of the plane, row by row, that the art draws or that lie within [`REACH`] of one it draws;
    /// empty when the art has no pixel for each of them.
    drawn: Vec<bool>,
    /// Blocks where a sample can reach any nonzero alpha, including soft edges.
    coverage: [u64; BLOCKS],
    /// The colours the art was made in.
    pub palette: [[u8; 3]; 256],
}

/// How far (game pixels) the outline of a figure's art may lie inside the outline of the game's figure: the game's own
/// pixels are not shown this near the art.
const REACH: usize = 2;

const LEVELS: usize = 6;
/// One word per row of blocks, each block 64 art pixels across. Even the
/// coarsest level (32 art pixels per texel) only reaches neighbouring blocks.
const BLOCKS: usize = u64::BITS as usize;
const _: () = assert!(PLANE * SCALE / BLOCKS >= 1 << LEVELS);

/// The outline mask and the blocks where the art can contribute to a sample.
fn masks(side: usize, stored: usize, rgba: &[u8]) -> (Vec<bool>, [u64; BLOCKS]) {
    if side != PLANE * SCALE {
        return (Vec::new(), [u64::MAX; BLOCKS]);
    }
    let mut coverage = [0_u64; BLOCKS];
    let mut cells = vec![false; PLANE * PLANE];
    for (at, pixel) in rgba.as_chunks::<4>().0.iter().enumerate() {
        if pixel[3] == 0 {
            continue;
        }
        let (x, y) = (at % stored / SCALE, at / stored / SCALE);
        let block = PLANE / BLOCKS;
        coverage[y / block] |= 1 << (x / block);
        if pixel[3] >= 128 {
            cells[y * PLANE + x] = true;
        }
    }
    // Grown along the rows, then down the columns; a plane drawn all over stays as it is
    for step in [1, PLANE] {
        let from = cells.clone();
        for at in (0..from.len()).filter(|&at| from[at]) {
            for reach in (1..=REACH).map(|pixels| pixels * step) {
                // (no figure is at the edge of the plane: the wrap of a row is of no account)
                if let Some(cell) = cells.get_mut(at + reach) {
                    *cell = true;
                }
                if let Some(before) = at.checked_sub(reach) {
                    cells[before] = true;
                }
            }
        }
    }
    // Include all eight neighbours, wrapping at both edges of the plane.
    let rows = coverage.map(|row| row | row.rotate_left(1) | row.rotate_right(1));
    for (i, row) in coverage.iter_mut().enumerate() {
        *row = rows[(i + BLOCKS - 1) % BLOCKS] | rows[i] | rows[(i + 1) % BLOCKS];
    }
    (cells, coverage)
}

/// A level of the texture: colours multiplied by their alpha (0 to 255 each), then the alpha, four
/// bytes a pixel.
#[derive(Debug)]
struct Level {
    side: usize,
    premultiplied: Vec<u8>,
}

impl PlaneArt {
    /// A texture of the `side` x `side` RGBA pixels `rgba` (a power of two), with its smaller copies.
    /// A pixel with alpha 0 is where the plane has no art (the game's own pixel shows).
    ///
    /// # Panics
    ///
    /// `side` is not a power of two, or `rgba` is not `side * side * 4` bytes.
    #[must_use]
    pub fn new(side: usize, rgba: &[u8], palette: [[u8; 3]; 256]) -> Self {
        Self::from_corner(side, side, rgba, &palette)
    }

    /// The top left `stored` square of a plane of side `side`. The rest has zero
    /// alpha, hence zero premultiplied colour at every level. Keep the cropped
    /// edges aligned with the box filters at every level.
    pub(crate) fn from_corner(
        side: usize,
        stored: usize,
        rgba: &[u8],
        palette: &[[u8; 3]; 256],
    ) -> Self {
        assert!(side.is_power_of_two() && stored.is_power_of_two() && stored <= side);
        assert_eq!(rgba.len(), stored * stored * 4);
        // A figure can reach just a few pixels into the next tile. Keep
        // only whole blocks of the coarsest level, including soft edges.
        let stride = stored * 4;
        let extent = rgba
            .chunks_exact(stride)
            .enumerate()
            .filter_map(|(y, row)| {
                let x = row.as_chunks::<4>().0.iter().rposition(|p| p[3] != 0)?;
                Some(1 + x.max(y))
            })
            .max()
            .unwrap_or(1);
        let stored = extent.next_multiple_of(1 << (LEVELS - 1)).min(stored);
        let mut base = vec![0_u8; stored * stored * 4];
        for (target, source) in base.chunks_exact_mut(stored * 4).zip(rgba.chunks_exact(stride)) {
            for (to, from) in
                target.as_chunks_mut::<4>().0.iter_mut().zip(source.as_chunks::<4>().0)
            {
                let alpha = u32::from(from[3]);
                for c in 0..3 {
                    to[c] = ((u32::from(from[c]) * alpha + 127) / 255) as u8;
                }
                to[3] = from[3];
            }
        }
        let (drawn, coverage) = masks(side, stored, &base);
        let mut levels = vec![Level { side: stored, premultiplied: base }];
        while levels.last().is_some_and(|last| last.side > 1) && levels.len() < LEVELS {
            let last = levels.last().expect("a level");
            let half = last.side / 2;
            let mut next = vec![0_u8; half * half * 4];
            for y in 0..half {
                for x in 0..half {
                    for c in 0..4 {
                        let at = |dx: usize, dy: usize| {
                            u32::from(
                                last.premultiplied[((2 * y + dy) * last.side + 2 * x + dx) * 4 + c],
                            )
                        };
                        next[(y * half + x) * 4 + c] =
                            ((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8;
                    }
                }
            }
            levels.push(Level { side: half, premultiplied: next });
        }
        Self { side, levels, drawn, coverage, palette: *palette }
    }

    /// Whether the art draws the plane's game pixel `(x, y)` (wrapped round the plane), or one beside it: the game's own
    /// figure is not to be seen there, where its outline and the art's differ.
    #[must_use]
    pub fn replaces(&self, x: i64, y: i64) -> bool {
        let wrapped = |v: i64| v.rem_euclid(PLANE as i64) as usize;
        self.drawn.get(wrapped(y) * PLANE + wrapped(x)).is_some_and(|&drawn| drawn)
    }

    /// The number of levels (1 is the art alone).
    #[must_use]
    pub fn levels(&self) -> usize {
        self.levels.len()
    }

    /// The colour and alpha at the plane position `(x, y)` in 1/256 of a game pixel, wrapped around
    /// the plane, for a footprint of `step` art pixels per picture pixel in 1/256 (256 is one: the
    /// art's own size; 512 two, and so on). Bilinear in the level the footprint says, blended with
    /// the next smaller one; the colour is not mixed with the colour of a transparent texel.
    #[must_use]
    #[inline]
    pub fn sample(&self, x: i64, y: i64, step: i64) -> [u8; 4] {
        let block = |v: i64| v.div_euclid(256 * (PLANE / BLOCKS) as i64) as usize % BLOCKS;
        if self.coverage[block(y)] & (1 << block(x)) == 0 {
            return [0; 4];
        }
        // The level (in 1/256) the footprint is at: log2 of the step, in steps of 1/256
        let step = step.max(256);
        let whole = (63 - i64::from((step as u64).leading_zeros())) - 8;
        let level = (whole.max(0) as usize).min(self.levels.len() - 1);
        let base = 256_i64 << level.min(40);
        // The fraction between this level and the next, by the step's place between the two powers
        let fraction = if level + 1 >= self.levels.len() {
            0
        } else {
            (((step - base) * 256) / base).clamp(0, 255)
        };
        let mut sum = self.bilinear(level, x, y);
        if fraction != 0 {
            let far = self.bilinear(level + 1, x, y);
            for c in 0..4 {
                sum[c] = (sum[c] * (256 - fraction) + far[c] * fraction + 128) >> 8;
            }
        }
        let alpha = sum[3];
        if alpha == 0 {
            return [0; 4];
        }
        let un = |v: i64| ((v * 255 + alpha / 2) / alpha).clamp(0, 255) as u8;
        [un(sum[0]), un(sum[1]), un(sum[2]), alpha.clamp(0, 255) as u8]
    }

    /// Bilinear sample of the premultiplied level `level` at the plane position `(x, y)` (1/256
    /// game pixel): the four channels, 0 to 255 each.
    #[inline]
    fn bilinear(&self, level: usize, px: i64, py: i64) -> [i64; 4] {
        let lv = &self.levels[level];
        let side = (self.side >> level) as i64;
        // Texel centres lie half a texel in; the level has `side` texels across the plane, so a
        // position in 1/256 game pixel is `px * side / PLANE` in 1/256 texel
        let tu = (px * side).div_euclid(PLANE as i64) - 128;
        let tv = (py * side).div_euclid(PLANE as i64) - 128;
        let (u0, v0) = (tu.div_euclid(256), tv.div_euclid(256));
        let (fu, fv) = (tu.rem_euclid(256), tv.rem_euclid(256));
        let at = |tx: i64, ty: i64| {
            // Wrap on the full power-of-two plane, including the omitted pixels.
            let (tx, ty) = ((tx & (side - 1)) as usize, (ty & (side - 1)) as usize);
            if tx >= lv.side || ty >= lv.side {
                return [0; 4];
            }
            let o = (ty * lv.side + tx) * 4;
            [
                i64::from(lv.premultiplied[o]),
                i64::from(lv.premultiplied[o + 1]),
                i64::from(lv.premultiplied[o + 2]),
                i64::from(lv.premultiplied[o + 3]),
            ]
        };
        let (p00, p10, p01, p11) = (at(u0, v0), at(u0 + 1, v0), at(u0, v0 + 1), at(u0 + 1, v0 + 1));
        let mut out = [0_i64; 4];
        for ch in 0..4 {
            let top = p00[ch] * (256 - fu) + p10[ch] * fu;
            let bottom = p01[ch] * (256 - fu) + p11[ch] * fu;
            out[ch] = (top * (256 - fv) + bottom * fv + 32768) >> 16;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flat(side: usize, colour: [u8; 3]) -> PlaneArt {
        let rgba: Vec<u8> = [colour[0], colour[1], colour[2], 255]
            .iter()
            .copied()
            .cycle()
            .take(side * side * 4)
            .collect();
        PlaneArt::new(side, &rgba, [[0; 3]; 256])
    }

    #[test]
    fn a_flat_texture_samples_flat_at_any_place_and_footprint() {
        let art = flat(64, [10, 200, 30]);
        for (x, y, step) in [(0, 0, 256), (12345, 999, 256), (-5000, 70000, 700), (3, 3, 5000)] {
            assert_eq!(art.sample(x, y, step), [10, 200, 30, 255]);
        }
    }

    #[test]
    fn the_texture_wraps_around_the_plane() {
        let side = 8;
        let mut rgba = vec![255_u8; side * side * 4];
        for (n, v) in rgba.iter_mut().enumerate().filter(|(n, _)| n % 4 != 3) {
            *v = (n % 251) as u8;
        }
        let art = PlaneArt::new(side, &rgba, [[0; 3]; 256]);
        let at = |x: i64, y: i64| art.sample(x, y, 256);
        let plane = (PLANE as i64) * 256;
        assert_eq!(at(1000, 2000), at(1000 + plane, 2000 - plane));
    }

    #[test]
    fn a_texel_centre_gives_the_texel_and_halfway_the_mean() {
        // 2 x 2 texels over the plane: centres at a quarter and three quarters
        let rgba = vec![0, 0, 0, 255, 200, 0, 0, 255, 0, 100, 0, 255, 0, 0, 40, 255];
        let art = PlaneArt::new(2, &rgba, [[0; 3]; 256]);
        let quarter = (PLANE as i64) * 256 / 4;
        assert_eq!(art.sample(quarter, quarter, 256), [0, 0, 0, 255]);
        assert_eq!(art.sample(3 * quarter, quarter, 256), [200, 0, 0, 255]);
        assert_eq!(art.sample(2 * quarter, quarter, 256), [100, 0, 0, 255]);
        assert_eq!(art.levels(), 2);
    }

    #[test]
    fn a_far_plane_is_read_from_a_smaller_copy() {
        // a one-pixel checkerboard: at a footprint of two texels or more it is the mean grey
        let side = 16;
        let mut rgba = vec![255_u8; side * side * 4];
        for y in 0..side {
            for x in 0..side {
                let v = if (x + y) % 2 == 0 { 255 } else { 0 };
                rgba[(y * side + x) * 4..][..3].fill(v);
            }
        }
        let art = PlaneArt::new(side, &rgba, [[0; 3]; 256]);
        let c = art.sample(40_000, 52_000, 512);
        assert!((120..=136).contains(&c[0]), "{c:?}");
    }

    #[test]
    fn a_plane_is_found_again_when_only_unused_characters_differ() {
        let mut vram = vec![0_u16; PLANE_WORDS];
        vram[0] = 0x0001; // the map names character 1 (and 0 everywhere else)
        vram[64] |= 0x2200;
        let (key, drawn) = (plane_key(&vram), drawn_key(&vram));
        let index = Index {
            plane: vec![Entry {
                id: "p".to_owned(),
                key: format!("{key:016x}"),
                tiles: String::new(),
                palette: Vec::new(),
            }],
        };
        let known = [(drawn, key)];
        // character 7 holds what the screen before left
        vram[7 * 64] |= 0x3300;
        assert_ne!(plane_key(&vram), key);
        assert_eq!(drawn_key(&vram), drawn);
        assert_eq!(index.find_among(&vram, &known), Some(0));
        // a character the map uses makes another picture
        vram[64] ^= 0x0100;
        assert_ne!(drawn_key(&vram), drawn);
        assert_eq!(index.find_among(&vram, &known), None);
    }

    #[test]
    fn a_transparent_texel_neither_tints_nor_hides_the_art_beside_it() {
        // 2 x 2 texels: the left column has no art (its colour is junk), the right is solid
        let rgba = vec![250, 0, 250, 0, 0, 90, 0, 255, 250, 0, 250, 0, 0, 90, 0, 255];
        let art = PlaneArt::new(2, &rgba, [[0; 3]; 256]);
        let quarter = (PLANE as i64) * 256 / 4;
        assert_eq!(art.sample(quarter, quarter, 256), [0, 0, 0, 0]);
        assert_eq!(art.sample(3 * quarter, quarter, 256), [0, 90, 0, 255]);
        // halfway between them: half the alpha, the colour of the art alone
        assert_eq!(art.sample(2 * quarter, quarter, 256), [0, 90, 0, 128]);
    }

    #[test]
    fn the_block_mask_keeps_soft_edges_across_the_wrap_at_every_level() {
        // A faint corner is below the outline threshold but still contributes
        // to the colour, even across both edges of the plane.
        let mut pixels = vec![0; 128 * 128 * 4];
        for row in &mut pixels.as_chunks_mut::<{ 128 * 4 }>().0[..65] {
            row[..65 * 4].fill(64);
        }
        let art = PlaneArt::from_corner(PLANE * SCALE, 128, &pixels, &[[0; 3]; 256]);
        assert_eq!(art.levels[0].side, 96, "three blocks of the coarsest level");
        let last = 64 * 64 + 32; // Centre of the last faint texel in 1/256 game pixels.
        assert_eq!(art.sample(last, last, 256)[3], 64);
        assert!(!art.replaces(0, 0));
        assert_eq!(art.coverage[BLOCKS / 2], 0);
        for level in 0..LEVELS {
            let step = 256 << level;
            assert_eq!(art.sample(0, 0, step)[3], 16);
            assert!(art.sample(-1, -1, step)[3] > 0);
        }
    }

    #[test]
    fn the_key_follows_the_plane_words_only() {
        let mut vram = vec![0_u16; 0x8000];
        let key = plane_key(&vram);
        vram[0x4000] = 7;
        assert_eq!(plane_key(&vram), key);
        vram[0x3FFF] = 1;
        assert_ne!(plane_key(&vram), key);
    }

    #[test]
    fn a_palette_is_256_six_digit_colours() {
        let mut entry = Entry {
            id: "p".to_owned(),
            key: "00000000000000ff".to_owned(),
            tiles: "p/t{x}_{y}.png".to_owned(),
            palette: vec!["102030".to_owned(); 256],
        };
        assert_eq!(entry.key_value(), 255);
        assert_eq!(entry.colours().unwrap()[5], [0x10, 0x20, 0x30]);
        assert_eq!(entry.tile_file(3, 2), "p/t3_2.png");
        entry.palette[9] = "12".to_owned();
        assert!(entry.colours().is_none());
        entry.palette.pop();
        assert!(entry.colours().is_none());
    }

    #[test]
    fn the_index_round_trips_and_a_missing_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Index::open(dir.path()).unwrap(), Index::default());
        let index = Index {
            plane: vec![Entry {
                id: "plane".to_owned(),
                key: "00000000000000ab".to_owned(),
                tiles: "plane/t{x}_{y}.png".to_owned(),
                palette: vec!["000000".to_owned(); 256],
            }],
        };
        std::fs::create_dir_all(dir.path().join("art/mode7")).unwrap();
        std::fs::write(dir.path().join(INDEX), toml::to_string(&index).unwrap()).unwrap();
        assert_eq!(Index::open(dir.path()).unwrap(), index);
        assert_eq!(index.find(0xAB), Some(0));
        assert_eq!(index.find(1), None);
    }
}
