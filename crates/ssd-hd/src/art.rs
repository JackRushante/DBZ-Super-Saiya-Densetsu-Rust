//! The approved art in the Enhanced picture: portraits and faces found through the pack's
//! tile binding, and battle poses and effects found by the key of their pixels (the pack's
//! `art.bin` is [`crate::art_index`]).
//!
//! While the renderer draws the 1x frame it records, for every pixel, what the art passes need
//! ([`ArtPixel`]): the picture and cell a bound character belongs to, the OAM entry an object
//! pixel comes from, and the colour math of the pixel. The pictures are drawn over the picture
//! the look made; a pose replaces the sprites it was made from: the frame is drawn a second time
//! with those sprites left out (the picture under them), and the pose's art is drawn over that,
//! where the sprites were visible in the first one. Nothing here reads anything but the render log
//! and the pack, so the picture is a function of the frame and the pack.
//!
//! The game draws colour variants of an enemy, and the same face in several palette rows, from the
//! same tiles. Art is made for one palette: where an entry matches by its tiles or shape but not
//! by its palette, the art is drawn recoloured to the palette the game uses ([`recolour`]); an
//! entry made for the exact palette is always preferred.

mod bgshadow;
mod draw;
mod field;
mod partial;
mod portrait_check;
pub(crate) mod poses;
mod props;
mod recolour;
mod resample;
pub mod resolve;
#[cfg(test)]
mod tests;

pub use portrait_check::PortraitUse;
pub use tally::{Fate, FrameTally, ItemKey, TallyCount, TallyItem, TallyLayer};
mod tally;

pub use resample::Image;

/// The Mode 7 planes kept, including any plane being read ahead.
const PLANES_KEPT: usize = 2;

type PlaneImage = Arc<OnceLock<Option<Arc<crate::mode7art::PlaneArt>>>>;

/// Drops the oldest of `kept` until one more fits `room`.
fn make_room<T>(kept: &mut Vec<T>, room: usize) {
    let over = (kept.len() + 1).saturating_sub(room);
    kept.drain(..over);
}

/// `image`, made for the palette `source`, in the colours of `row` (see [`recolour::recolour`]).
pub(crate) fn recolour_to(
    image: &Image,
    source: &crate::art_index::Palette,
    row: &[[u8; 3]; 16],
) -> Image {
    recolour::recolour(image, source, row)
}

use crate::art_index::Palette;
use crate::bgart::{self, BgArt, BgImage, Probe, Slot};
use crate::binding::Binder;
use crate::pack::{Pack, PoseVariant};
use crate::screen::{Layer, Plan};
use crate::transfer::{Colouring, Colours, Transfer};
use poses::{Pose, ROW_OF_CAPTURE};
use rayon::prelude::*;
use rustc_hash::FxHashMap;
use ssd_oracle::{FrameLog, LineRegs};
use std::collections::VecDeque;
use std::sync::{Arc, OnceLock};

/// `ArtPixel::picture` of a pixel with no picture art.
pub(crate) const NO_PICTURE: u32 = u32::MAX;

/// `ArtPixel::asset` of a pixel whose character is bound to no asset of the pack.
pub(crate) const NO_ASSET: u32 = u32::MAX;

/// What layer a recorded pixel comes from (the tally of a tour, see [`FrameTally`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shown {
    /// Nothing is drawn there (or the tally is off).
    Nothing,
    Bg,
    Obj,
    /// A Mode 7 plane pixel.
    Plane,
}

/// The art index of a pose that has no art: a ground shadow, drawn from the frame's own pixels.
pub(crate) const SHADOW: u32 = u32::MAX;

/// The bit of an object index (in the poses found) that says the art is drawn mirrored left to
/// right: the pose is the art's pose facing the other way.
pub(crate) const MIRROR: u32 = 1 << 30;

/// Set in the index of an object drawn in place of a pose that has no art (`[[pose_stand_in]]`): its picture is
/// drawn whole, past the pixels of the original sprite.
pub(crate) const STAND_IN: u32 = 1 << 29;

/// Set in the index of an object drawn upside down: for a pose the game shows flipped top to bottom.
pub(crate) const FLIP: u32 = 1 << 28;

/// Set in the index of a pose of the field drawn by a variant that names its pixels' key: the rest is the variant's
/// index among the data packs' (see [`keyed_name`]).
pub(crate) const KEYED: u32 = 1 << 27;

/// The art a variant names to draw a figure of the field the HD art has no picture for, by the key of its pixels (the
/// walking figures' take-offs and flights).
fn keyed_name(key: u64) -> String {
    format!("field-key-{key:016x}")
}

/// The index of the object `at` names, without the mirror, flip and stand-in bits (never [`SHADOW`]).
pub(crate) fn real(at: u32) -> usize {
    (at & !(MIRROR | STAND_IN | FLIP)) as usize
}

/// The start of the ids of the field's pictures of two characters standing together.
const TOGETHER: &str = "field-party-groups-";

/// The start of the ids of the field's pictures made apart, each for one pose the figures' sets lack.
const APART: &str = "field-fg-";

/// Where the art of a pose came from.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ArtSource {
    /// The index has no art for it (or it is a ground shadow, drawn from the frame's pixels).
    #[default]
    None,
    /// The art made for the pose's own pixels.
    Exact,
    /// The art made for the pose facing the other way, drawn mirrored.
    Mirror,
    /// The art of a pose of the same shape in other colours (a palette variant).
    Shaped,
    /// A piece of the art of a bigger pose of the index (a fade-in's stripes, a cut sprite).
    Held,
}

/// The share (per mille) of a pose's opaque pixels with no neighbour left or right from which a pose
/// is a stripy fade-in, which the capture left out and may be part of a pose of the index.
const STRIPY_PARTIAL: u32 = 200;
const FULL_PERMILLE: u32 = 1000;

/// The least share (per cent) of the opaque pixels of the pose of the index that a sprite cut by the
/// screen's edge shows, for it to be taken for a piece of that pose.
const CUT_MIN_SHARE: u32 = 30;

/// How much bigger (pixels, besides a quarter of the stripes' box) than a fade's stripes the pose that holds them may be,
/// for a fighter whose unit has art of its own ([`ArtState::holding`]).
const FADE_SLACK: usize = 8;

/// The same for a fighter whose unit has art of its own ([`ArtState::own_pose_at_the_edge`]): only that unit's poses are
/// looked among, so a sliver of a few columns is never drawn as anyone else.
const OWN_CUT_MIN_SHARE: u32 = 10;

/// The tallest sprite: the pieces of a figure that start above the picture are not read, so a
/// figure that starts within this many lines of the top may lack all that is above it.
const TALLEST_SPRITE: i32 = 32;

/// Whether column `x`, row `y` of the box of the field figure `pose` is a place where the figure
/// cannot show: past a side of `view`, or above or below the picture when the figure reaches that
/// far.
fn past_the_edge(pose: &Pose, view: &poses::View, x: i32, y: i32) -> bool {
    let (column, top) = (pose.org.0 + x, pose.org.1 + poses::ROW_OF_CAPTURE);
    let above = y < 0 && top < TALLEST_SPRITE;
    let below = top + y >= poses::KEPT_LINES;
    column < view.left || column >= view.right || above || below
}

/// Where a battle cuts a fighter thrown up or falling: a fighter's part that starts within a sprite's height of the top of
/// the picture, or that reaches this line (the menus are below), may lack all that is above or below it.
const BATTLE_TOP_CUT: i32 = 16;
const BATTLE_BOTTOM_CUT: i32 = 167;

/// The least share (per cent) of a fade's stripes the closest drawing of the unit must hold ([`closest_stripes`]).
const CLOSEST_MIN_SHARE: u32 = 80;

/// A cut fighter looked for among its unit's poses: its key, the unit and its place.
type OwnCut = (u64, ssd_mod::pose::Condition, (i32, i32));

/// A field figure and a fighter can have the same striped pixels. Keep their answers apart.
type PartialKey = (u64, bool, Option<u8>);

/// Partial poses whose holding pose is remembered by their key.
const PARTIAL_CACHE: usize = 16384;

/// What a recoloured art is kept by: a picture or an object, its index, the key of the pose it was
/// read for (0 when its own palette says what it was made for), and the colours it was drawn in.
type VariantKey = (bool, u32, u64, [[u8; 3]; 16]);

/// The bytes of recoloured art kept (a palette fade makes a new variant every frame).
const VARIANT_BYTES: usize = 96 << 20;

/// Objects whose art is kept decoded (the least recently used one goes first).
const OBJECT_CACHE: usize = 256;

/// Pictures of a layer's art whose colours are numbered and kept (see [`ArtState::numbered_colours`]).
const NUMBERED_PICTURES: usize = 16;

/// `image` flipped left to right: the art of a pose facing the other way, every row read right to left.
fn mirror(image: &Image) -> Image {
    let mut rgba = Vec::with_capacity(image.rgba.len());
    for row in image.rgba.chunks(image.width * 4) {
        for pixel in row.chunks(4).rev() {
            rgba.extend_from_slice(pixel);
        }
    }
    let mut mirrored = Image::new(image.width, image.height, rgba);
    mirrored.luma_ref = image.luma_ref;
    mirrored
}

/// `image` upside down.
fn upside_down(image: &Image) -> Image {
    let rgba = image.rgba.chunks(image.width * 4).rev().flatten().copied().collect();
    let mut flipped = Image::new(image.width, image.height, rgba);
    flipped.luma_ref = image.luma_ref;
    flipped
}

/// `image` turned as the bits of `at` say.
fn turned(image: Image, at: u32) -> Image {
    let image = if at & MIRROR == 0 { image } else { mirror(&image) };
    if at & FLIP == 0 { image } else { upside_down(&image) }
}

/// What a four-bit character shows of the pictures.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Choice {
    /// No picture covers it.
    None,
    /// A character of a portrait asset that has no picture: counted, nothing drawn.
    Portrait,
    /// Cell `1` of picture `0`.
    Picture(u32, u8),
}

/// What the art passes need of one pixel of the 1x frame.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ArtPixel {
    /// The picture of the art index the pixel's character is part of, or [`NO_PICTURE`].
    pub picture: u32,
    /// The character's cell in the 4 x 4 picture, and the pixel's place in the character
    /// ([`crate::pos`]).
    pub cell: u8,
    pub pos: u8,
    /// The OAM entry of an object pixel ([`crate::NO_OBJECT`]).
    pub oam: u8,
    /// The CGRAM row (16 colours each, the objects' from 8) of a pixel with a picture.
    pub row: u8,
    /// The priority number the pixel won with (lower is in front), and whether it is in mode 0 or 1
    /// (which says how an object's priority bits rank).
    pub prio: u8,
    pub mode_01: bool,
    pub plan: Plan,
    pub brightness: u8,
    /// What the pixel shows, filled only while the tally is on ([`ArtState::set_tally`]): its
    /// layer, the bit depth and VRAM word address of its character, and the pack tile the
    /// character is bound to ([`NO_ASSET`] when none).
    pub shown: Shown,
    pub bpp: u8,
    pub char: u16,
    pub asset: u32,
    pub tile: u32,
    /// What the art of the backgrounds needs of the pixel (see [`bgart`]).
    pub bg: bgart::BgRecord,
    /// For a pixel of a four-bit BG character: the character's VRAM word address, the pixel's
    /// place in it ([`crate::pos`]) and the palette number the BG gives it (a fighter drawn as BG
    /// tiles is read from these); `bg4` says they are set.
    pub bg4: bool,
    pub bg_char: u16,
    pub bg_pos: u8,
    pub bg_palette: u8,
}

impl ArtPixel {
    /// Whether an object with OAM priority bits `bits` would be in front of this pixel.
    pub(crate) fn beaten_by(&self, bits: u8) -> bool {
        object_priority(self.mode_01, bits) <= self.prio
    }

    pub(crate) const NONE: Self = Self {
        picture: NO_PICTURE,
        cell: 0,
        pos: 0,
        oam: crate::NO_OBJECT,
        row: 0,
        prio: u8::MAX,
        mode_01: true,
        plan: Plan { force_black: false, math: None },
        brightness: 15,
        shown: Shown::Nothing,
        bpp: 0,
        char: 0,
        asset: NO_ASSET,
        tile: 0,
        bg: bgart::BgRecord::NONE,
        bg4: false,
        bg_char: 0,
        bg_pos: 0,
        bg_palette: 0,
    };
}

/// What one pose of a frame came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoseStat {
    /// A fighter (palette 1 or 2) or an effect.
    pub fighter: bool,
    /// A sprite group of the field (neither a fighter nor an effect).
    pub field: bool,
    /// A ground shadow (one dark flat ellipse), which the renderer draws from the game's own shape.
    pub shadow: bool,
    /// The OAM entries the pose draws or hides (bit n: entry n), the ones another pose took not counted.
    pub sprites: u128,
    /// The OAM entries the pose had but another pose took (the ones `sprites` leaves out).
    pub excluded: u128,
    /// The pose's sprites mostly show a picture's pixels (a portrait drawn as sprites): it is that
    /// picture, not a pose of its own (see `is_picture`).
    pub picture: bool,
    /// The art index has art for the pose, and it was drawn.
    pub matched: bool,
    /// The art was made for another palette than the pose's, and was drawn recoloured.
    pub recoloured: bool,
    /// Pixels of the frame the pose's sprites show.
    pub visible: u32,
    /// Opaque pixels of the pose, and the share of them with no opaque neighbour left or right
    /// (per mille): the capture left poses of fewer than 40 pixels or 200 per mille out.
    pub opaque: u32,
    pub stripy: u32,
    pub key: u64,
    /// The OAM palette of the pose's first sprite.
    pub palette: u8,
    /// Where the pose's art came from, and which object of the index it is (when it has art).
    pub source: ArtSource,
    pub art: Option<u32>,
    /// Where the pose's array sits (x of the screen, row of the capture) and its size.
    pub org: (i32, i32),
    pub size: (usize, usize),
    /// What the original shows inside the pose's box, as a digest that does not depend on how the
    /// sprites are ordered or grouped (see [`poses::region_digest`]); filled while the art measures.
    pub look: u64,
    /// The file of the pose variant that draws the pose instead of its art, while the conditions of the frame hold.
    pub variant: Option<String>,
}

/// A pose of a frame that has no art (a missing or a partial one) with its pixels, for the tour to
/// write out: what art is made from. Kept only while the tally is on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoseShape {
    pub key: u64,
    pub fighter: bool,
    /// A sprite group of the field (neither a fighter nor an effect).
    pub field: bool,
    /// A ground shadow (one dark flat ellipse), which the renderer draws from the game's own shape.
    pub shadow: bool,
    /// What became of the pose (never [`Fate::Art`]).
    pub fate: Fate,
    pub w: usize,
    pub h: usize,
    /// The trimmed palette-index array, row by row (0 transparent).
    pub arr: Vec<u8>,
    /// An effect's trimmed colours (RGBA, row by row); empty for a fighter.
    pub rgba: Vec<u8>,
    /// Where the array's top-left pixel is on the screen (x, and the capture's row).
    pub org: (i32, i32),
    /// The OAM palette of the pose's first sprite and the colours of that palette's row.
    pub palette: u8,
    pub row: [[u8; 3]; 16],
}

/// The kinds of pose the pixels of the sprites are counted by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Fighter = 0,
    Effect = 1,
    Field = 2,
}

impl Kind {
    fn of(pose: &Pose) -> Self {
        if pose.field {
            Self::Field
        } else if pose.fighter {
            Self::Fighter
        } else {
            Self::Effect
        }
    }
}

/// What a pose drawn from art drew in a frame: the colours it drew against those of the original.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrawnPose {
    pub key: u64,
    pub fighter: bool,
    /// A sprite group of the field.
    pub field: bool,
    /// The art is a luma shape.
    pub luma: bool,
    pub drawn: Drawn,
}

/// Pixels of the frame that the sprites of fighters (or of effects) show, by what became of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct KindPixels {
    /// All of them.
    pub total: u64,
    /// Of a pose whose art was drawn.
    pub art: u64,
    /// Of those, the pixels of poses whose art was made for another palette (drawn recoloured).
    pub recoloured: u64,
    /// Of a pose the capture would have kept (40 pixels, not stripy) with no art in the index.
    pub missing: u64,
    /// Of a pose the capture left out (fewer than 40 pixels, or stripy: a fade-in, a cut sprite).
    pub partial: u64,
}

/// What the art did in the last frame rendered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtStats {
    pub fighters: KindPixels,
    pub effects: KindPixels,
    /// The sprites of the field's groups (see [`poses::field_groups`]); with the fighters and the
    /// effects it counts the same sprite again where it is in both kinds of group.
    pub field: KindPixels,
    /// Every pixel the object layer shows, inside the original window and in the margins of the
    /// wide view (where the field's objects the original drops are drawn), by what became of the
    /// sprite that shows it: the art covers the margins as it covers the window, so the two
    /// shares of `art` match.
    pub sprites_window: KindPixels,
    pub sprites_margin: KindPixels,
    /// Pixels of the groups that the edge of the view cuts (or that run into the top or the bottom
    /// of the picture, where the capture's sprites end) that no art holds, and of the sprites that
    /// make no group (fewer than 40 pixels): the pieces that remain are too few to find their
    /// object by, in the window as in the margins, and are left out of the two above.
    pub sprites_cut: u64,
    pub poses: Vec<PoseStat>,
    /// What each pose drawn from art drew, with its colours, when the state measures them.
    pub drawn: Vec<DrawnPose>,
    /// Pixels drawn from a picture (portraits and faces), and pixels of characters of the pack's
    /// portrait assets that had no picture.
    pub picture_pixels: u64,
    /// Of those, the pixels drawn in the palette row the game uses where the picture was made for
    /// another palette (recoloured).
    pub picture_recoloured: u64,
    pub portrait_pixels_without_art: u64,
    /// Pixels of battle backgrounds (the layers of [`bgart::BATTLE_LAYERS`] and their backdrop,
    /// where nothing is in front), and the ones drawn from the art of a layer.
    pub bg_pixels: u64,
    pub bg_art: u64,
    /// The map art of the field frame: the layer of the maps' index its map data names
    /// (`available`, for a frame whose BG2 shows the field's map in whatever main loop state) and
    /// whether the frame draws it (`bound`: the frame is classed as the field and its layer slot was
    /// bound to that art).
    pub field_map: FieldMapArt,
    /// The entries of the backgrounds' index whose content the frame shows and that it does not draw
    /// (the layer's slot was lost: VRAM loaded while it is displayed, or the field's map took its
    /// place).
    pub bg_unbound: Vec<u32>,
}

/// See [`ArtStats::field_map`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FieldMapArt {
    pub available: Option<u32>,
    pub bound: Option<u32>,
    /// The tiles of the art the frame read as it was drawn: no read ahead had brought them.
    pub read: u32,
    /// The tiles of the art the reading thread brought since the frame before (read ahead).
    pub read_ahead: u32,
}

/// The Mode 7 plane a frame shows: the matrix of each line (by scanline; `None` for a line that
/// does not show the plane) and the words of VRAM the plane is made of.
pub(crate) struct PlaneFrame {
    lines: Vec<Option<crate::mode7::Plane>>,
    vram: Vec<u16>,
}

/// The work RAM bytes the conditions of a pack's pose variants are read from (`docs/re/data/kaioken-bp.md`, section 4).
const KAIOKEN_STATE: usize = 0x0C36;
/// The story flags, the extended flags of the packs and the four bytes that mark them valid.
const STORY_FLAGS: usize = 0x0170;
const MAP_ID: usize = 0x01A0;
const EXTENDED_FLAGS: usize = 0x1_FD00;
const EXTENDED_MARKER: usize = 0x1_FCFC;
/// The party records: nine of them from `$0B00`, `$20` bytes each, the unit in the second byte.
const PARTY_RECORDS: usize = 0x0B00;
const RECORD_STRIDE: usize = 0x20;
/// A record's flags (the first byte: `$C0` and up is in use) and its character.
const RECORD_IN_USE: u8 = 0xC0;
const RECORD_CHARACTER: usize = 0x1C;
const PARTY_SLOTS: usize = 9;
/// The unit of Super Saiyan Goku.
const SUPER_SAIYAN_GOKU: u8 = 0x3B;
/// What names the fighter an OBJ palette shows (`docs/re/data/battle.md`, "Which fighter a palette shows"): the main loop's
/// state (bit 7 is the fade's), the enemy slots (flags, then the unit; bit 6 of the flags: in the battle), the units of the
/// two side records, and the byte whose one value marks the frames of a party side that no record names.
const MAIN_LOOP_STATE: usize = 0x0024;
const FORMATION_VIEW: u8 = 2;
/// The mode a battle that was fled is left in: the formation stays on screen while it fades out.
const LEAVING_VIEW: u8 = 0;
/// The mode of a window over the battle's formation, once its menu has been opened.
const MENU_VIEW: u8 = 3;
/// `$7E:0061`: 1 while the game is in a battle.
const GAME_MODE: usize = 0x0061;
const IN_A_BATTLE: u8 = 1;

/// The battle's animation (`$B7`) and the one Goku's Kamehameha plays.
const BATTLE_ANIMATION: usize = 0x00B7;
const KAMEHAMEHA: u8 = 0x24;
const ACTION_VIEW: u8 = 4;
/// The state of a special attack's close-up (the Mode 7 flight at the other side).
const CLOSE_UP_VIEW: u8 = 0x0C;
/// `$14C2`: bit 0 says that the enemy side attacks.
const ACTIVE_SIDE: usize = 0x14C2;
/// The `art` of a pose variant that is its unit's own close-up: drawn in place of the figure of the Mode 7 plane a
/// battle shows while that unit attacks (`docs/mods/art.md`, "Close-ups").
pub const CLOSE_UP: &str = "closeup";
/// Marks the entry of a plane slot that is a close-up: the rest is the index of the pack's variant.
const CLOSE_UP_ENTRY: u32 = 1 << 31;
const ENEMY_SLOTS: usize = 0x0E00;
const IN_BATTLE: u8 = 0x40;
/// The enemy slots the formation view draws as sprites, with the OBJ palettes 1 to 3.
const SPRITE_ENEMIES: usize = 3;
const PARTY_SIDE_UNIT: usize = 0x1401;
const ENEMY_SIDE_UNIT: usize = 0x1441;
/// The refusal scene's two bytes: the animation playing (`$1421`, its bit 7 set on the first frame) and its mark. The mark
/// alone is not enough: other animations (an Exploding Wave) put the same value there.
const REFUSAL_ANIMATION: usize = 0x1421;
const REFUSAL: u8 = 0x24;
const REFUSAL_SCENE: usize = 0x1422;
const REFUSING: u8 = 0x42;
/// The conditions a pack's pose variants name (`[[pose_variant]]`, `ssd_mod::pose::Condition`), as the game's work RAM of a
/// frame shows them. The Enhanced picture draws a variant only while its condition holds. `super_saiyan_goku` is the party
/// record of Super Saiyan Goku (see [`ArtState::unit_for`]), `units` the unit of the fighter each OBJ palette shows, where
/// the work RAM names one.
///
/// A picture goes with the work RAM from **before** its frame ran (the end of the frame before): at a change of turn the
/// RAM at the end of the frame already names the next fighter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Conditions {
    /// The story flags (`$0170`, 128) and the extended flags of the packs (`$7F:FD00`, 2048), bit by bit: the props of
    /// a pack's maps are shown by them.
    story: [u8; 16],
    extended: [u64; 32],
    kaioken: bool,
    super_saiyan_goku: bool,
    /// The character of the party's first fighter, when the first record is in use.
    leader: Option<u8>,
    /// A battle's Kamehameha is playing.
    kamehameha: bool,
    units: [Option<u8>; 8],
    /// The units of the enemies drawn as BG tiles at the two ends of the formation, left and right.
    ends: [Option<u8>; 2],
    /// The forms the enemies have just left ([`ssd_mod::pose::LEFT_FORMS`]): the unit now and the unit before.
    left: [Option<(u8, u8)>; 5],
    closeup: Option<u8>,
    /// A battle in a mode of the field's: being left, or under its menu (see [`formation_on_screen`]).
    off_view: bool,
    /// The game is in a battle (`$0061`).
    battle: bool,
    /// The scene still on screen ([`ssd_mod::still`]).
    still: Option<ssd_mod::still::State>,
    /// The map the party is on (`$01A0`): the battle backgrounds of a data pack's maps are drawn by it.
    map: u8,
}

impl Conditions {
    /// The conditions of the work RAM `wram` (the 128 KiB of `$7E` and `$7F`): the Kaioken is on (`$0C36` bit 7) and a party
    /// record has Super Saiyan Goku's unit (`$3B`); and the units the palettes show ([`palette_units`]). A `wram` too short
    /// to hold the bytes says no.
    #[must_use]
    pub fn of_work_ram(wram: &[u8]) -> Self {
        let on = wram.get(KAIOKEN_STATE).is_some_and(|byte| byte & 0x80 != 0);
        let goku = (0..PARTY_SLOTS).any(|slot| {
            wram.get(PARTY_RECORDS + RECORD_STRIDE * slot + 1) == Some(&SUPER_SAIYAN_GOKU)
        });
        let mut story = [0; 16];
        if let Some(bytes) = wram.get(STORY_FLAGS..STORY_FLAGS + story.len()) {
            story.copy_from_slice(bytes);
        }
        // The extended flags are valid under their marker only (`ssd_game::mods::scene_ext`).
        let marked = wram.get(EXTENDED_MARKER..EXTENDED_MARKER + 4) == Some(b"SSDf");
        let extended = std::array::from_fn(|word| {
            let at = EXTENDED_FLAGS + 8 * word;
            match wram.get(at..at + 8) {
                Some(bytes) if marked => {
                    u64::from_le_bytes(std::array::from_fn(|byte| bytes[byte]))
                }
                _ => 0,
            }
        });
        Self {
            map: wram.get(MAP_ID).copied().unwrap_or(0),
            story,
            extended,
            kaioken: on && goku,
            super_saiyan_goku: goku,
            leader: wram
                .get(PARTY_RECORDS)
                .filter(|&&flags| flags >= RECORD_IN_USE)
                .and_then(|_| wram.get(PARTY_RECORDS + RECORD_CHARACTER))
                .copied(),
            kamehameha: attacking_unit(wram).is_some()
                && wram.get(BATTLE_ANIMATION) == Some(&KAMEHAMEHA),
            units: palette_units(wram),
            ends: end_units(wram),
            left: {
                let at = (ssd_mod::pose::LEFT_FORMS - 0x7E_0000) as usize;
                let notes = wram.get(at..at + ssd_mod::pose::LEFT_LEN);
                notes.map_or([None; 5], ssd_mod::pose::left_forms)
            },
            closeup: attacking_unit(wram),
            off_view: leaving_battle(wram) || in_battle_menu(wram),
            battle: wram.get(GAME_MODE) == Some(&IN_A_BATTLE),
            still: {
                let at = (ssd_mod::still::STATE - 0x7E_0000) as usize;
                wram.get(at..at + ssd_mod::still::STATE_LEN)
                    .and_then(ssd_mod::still::State::from_bytes)
            },
        }
    }

    /// The conditions with each unit that has just changed form taken for the form it left; `None` when no unit on the
    /// screen has. A pose the new form has no variant for is the left form's, still on screen.
    fn before_the_change(self) -> Option<Self> {
        let before = |unit: Option<u8>| {
            let unit = unit?;
            self.left.iter().flatten().find(|(now, _)| *now == unit).map(|&(_, before)| before)
        };
        let units = self.units.map(before);
        let ends = self.ends.map(before);
        let any = units.iter().chain(&ends).any(Option::is_some);
        any.then_some(Self { units, ends, ..self })
    }

    /// Whether the frame, in the main loop state `state` (`$0024`), is one of the field's. A battle being left or under
    /// its menu is in a field's state but still shows its fighters.
    pub(crate) fn field_state(&self, state: u8) -> bool {
        !self.off_view && matches!(state & 0x7F, 0x00 | 0x01 | 0x03 | 0x05 | 0x06)
    }

    /// The scene still on screen, if one is.
    #[must_use]
    pub fn still(&self) -> Option<ssd_mod::still::State> {
        self.still
    }

    /// The unit whose figure a battle's Mode 7 close-up shows: the attacking side's, in the states of an action.
    #[must_use]
    pub fn closeup(&self) -> Option<u8> {
        self.closeup
    }

    /// Whether every one of `conditions`, which test flags, holds (a condition on anything else does not).
    fn flags_hold(&self, conditions: &[ssd_mod::trigger::Condition]) -> bool {
        use ssd_mod::trigger::Test;
        conditions.iter().all(|condition| {
            let set = match condition.test {
                Test::Flag(flag) => {
                    self.story.get(usize::from(flag / 8)).is_some_and(|b| b >> (flag % 8) & 1 != 0)
                }
                Test::FlagX(flag) => self
                    .extended
                    .get(usize::from(flag / 64))
                    .is_some_and(|word| word >> (flag % 64) & 1 != 0),
                Test::Member(_) | Test::Flying => return false,
            };
            set != condition.negated
        })
    }

    /// Whether `condition` holds for the pose `pose` of a frame whose middle column is `middle`. A unit's condition holds
    /// for a fighter drawn as sprites with a palette that shows that unit (effects use the same palettes), and for a
    /// fighter drawn as BG tiles at the end of the formation that shows it: left or right of `middle`.
    fn holds(self, condition: ssd_mod::pose::Condition, pose: &Pose, middle: i32) -> bool {
        match condition {
            ssd_mod::pose::Condition::Kaioken => self.kaioken,
            ssd_mod::pose::Condition::Always => true,
            ssd_mod::pose::Condition::Leader(character) => self.leader == Some(character),
            ssd_mod::pose::Condition::Unit(unit) => {
                let named = if pose.bg {
                    Some(&self.ends[usize::from(pose.org.0 + pose.w as i32 / 2 >= middle)])
                } else {
                    self.units.get(usize::from(pose.palette))
                };
                pose.fighter && named == Some(&Some(unit))
            }
        }
    }
}

/// The box of what the Mode 7 plane of `vram` shows: `[left, top, past the right, past the bottom]` in the plane's
/// pixels, of every pixel that is not colour 0; `None` for an empty plane.
fn figure_box(vram: &[u16]) -> Option<[usize; 4]> {
    let mut found: Option<[usize; 4]> = None;
    for (at, word) in vram.iter().take(128 * 128).enumerate() {
        let tile = usize::from(word & 0xFF);
        for pixel in 0..64 {
            if vram.get(tile * 64 + pixel).is_none_or(|word| word >> 8 == 0) {
                continue;
            }
            let (x, y) = ((at % 128) * 8 + pixel % 8, (at / 128) * 8 + pixel / 8);
            let [left, top, right, bottom] = found.unwrap_or([x, y, x + 1, y + 1]);
            found = Some([left.min(x), top.min(y), right.max(x + 1), bottom.max(y + 1)]);
        }
    }
    found
}

/// The unit of the side that attacks (`$14C2` bit 0), in the states of a battle's action and of its close-up.
fn attacking_unit(wram: &[u8]) -> Option<u8> {
    let state = wram.get(MAIN_LOOP_STATE)? & 0x7F;
    if state != ACTION_VIEW && state != CLOSE_UP_VIEW {
        return None;
    }
    let enemy = wram.get(ACTIVE_SIDE)? & 1 != 0;
    wram.get(if enemy { ENEMY_SIDE_UNIT } else { PARTY_SIDE_UNIT }).copied()
}

/// Whether a battle is being left: mode 0 of the main loop with the game still in a battle (`$0061`), as after a flee,
/// while the formation fades out.
fn leaving_battle(wram: &[u8]) -> bool {
    wram.get(MAIN_LOOP_STATE).is_some_and(|state| state & 0x7F == LEAVING_VIEW)
        && wram.get(GAME_MODE) == Some(&IN_A_BATTLE)
}

/// Whether the battle's menu has been opened: its windows, and the command screen after them, are in mode 3 of the main
/// loop, with the game still in a battle.
fn in_battle_menu(wram: &[u8]) -> bool {
    wram.get(MAIN_LOOP_STATE).is_some_and(|state| state & 0x7F == MENU_VIEW)
        && wram.get(GAME_MODE) == Some(&IN_A_BATTLE)
}

/// Whether the screen shows the enemies as the formation view does: that view, a battle being left, or a battle whose
/// menu has been opened.
fn formation_on_screen(wram: &[u8]) -> bool {
    wram.get(MAIN_LOOP_STATE).is_some_and(|state| state & 0x7F == FORMATION_VIEW)
        || leaving_battle(wram)
        || in_battle_menu(wram)
}

/// The units of the enemies of the slots 3 and 4, which the formation view draws as BG tiles at the left and the right
/// end of the row (`docs/re/data/battle.md`, "Which fighter a palette shows"): those that are in the battle.
fn end_units(wram: &[u8]) -> [Option<u8>; 2] {
    if !formation_on_screen(wram) {
        return [None; 2];
    }
    std::array::from_fn(|end| {
        let record = ENEMY_SLOTS + RECORD_STRIDE * (SPRITE_ENEMIES + end);
        let flags = *wram.get(record)?;
        (flags & IN_BATTLE != 0).then(|| wram.get(record + 1).copied())?
    })
}

/// The unit of the fighter each OBJ palette shows, by the main loop's state (`docs/re/data/battle.md`, "Which fighter a
/// palette shows"). In the formation view the palettes 1 to 3 are the enemies of the first three slots that are in the
/// battle. In an action palette 1 is the party side (nobody during the refusal scene) and palette 2 the enemy
/// side. A battle being left (mode 0, the game still in a battle) shows the formation as it fades out, and one whose menu
/// has been opened (mode 3) shows it under and after the menu's windows. No other state and no other palette names a
/// fighter.
fn palette_units(wram: &[u8]) -> [Option<u8>; 8] {
    let byte = |at: usize| wram.get(at).copied();
    let mut units = [None; 8];
    match byte(MAIN_LOOP_STATE).map(|state| state & 0x7F) {
        _ if formation_on_screen(wram) => {
            for slot in 0..SPRITE_ENEMIES {
                let record = ENEMY_SLOTS + RECORD_STRIDE * slot;
                if byte(record).is_some_and(|flags| flags & IN_BATTLE != 0) {
                    units[slot + 1] = byte(record + 1);
                }
            }
        }
        Some(ACTION_VIEW) => {
            let refusal = byte(REFUSAL_ANIMATION).is_some_and(|id| id & 0x7F == REFUSAL)
                && byte(REFUSAL_SCENE) == Some(REFUSING);
            if !refusal {
                units[1] = byte(PARTY_SIDE_UNIT);
            }
            units[2] = byte(ENEMY_SIDE_UNIT);
        }
        _ => {}
    }
    units
}

/// A part of a pose of a frame: its key and its place.
type PartPlace = (u64, (i32, i32));

/// A close-up's texture: the variant and the plane it was made for, and the texture (`None` when it cannot be made).
type CloseUp = ((usize, u64), Option<Arc<crate::mode7art::PlaneArt>>);

/// A layer of the pack or the replacement for it on the current map. Large tiles
/// double the dimensions. A change of picture scale drops the whole cache.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Background {
    entry: u32,
    replacement: Option<usize>,
    large: bool,
}

type BackgroundImage = Arc<OnceLock<Option<Arc<BgImage>>>>;
const BACKGROUNDS_KEPT: usize = 4;

/// The art of a pack, loaded as the frames need it, at the scale of the picture.
pub(crate) struct ArtState {
    pack: Arc<Pack>,
    /// What the capture of a frame's pixels reads of the pack (shared by the threads).
    lookup: Lookup,
    scale: usize,
    pictures: FxHashMap<u32, Option<Arc<Image>>>,
    objects: FxHashMap<u32, Option<Arc<Image>>>,
    recent: VecDeque<u32>,
    /// Art drawn in the colours of a palette other than the one it was made for, by what it is
    /// (a picture or an object), its index and the colours, and the bytes they take.
    variants: FxHashMap<VariantKey, Arc<Image>>,
    variant_bytes: usize,
    /// The pictures of the pack's pose variants at the scale, by the index of the variant and whether it is mirrored (see
    /// [`ArtState::pose_variant`]); `None` for a picture that cannot be read.
    pose_images: FxHashMap<(usize, u32), Option<Arc<Image>>>,
    /// The conditions the pose variants are drawn under: those of the frame (see [`Conditions::of_work_ram`]).
    pub(crate) conditions: Conditions,
    /// The last four background layers, including any being read ahead.
    bg_images: VecDeque<(Background, BackgroundImage)>,
    /// The field maps' art: the source of the layer shown, and the tiles of art read at the
    /// picture's scale, by layer and tile.
    field_sources: FxHashMap<u32, Option<Arc<Image>>>,
    field_tiles: field::FieldTiles,
    /// The map of the field frame whose layer is bound, and the pictures of the pack's props.
    field_map_id: u8,
    props: props::Props,
    /// The last [`PLANES_KEPT`] Mode 7 planes read or shown, by entry, latest last.
    /// A plane with art in every tile takes about 90 MB of pixels.
    plane_arts: Vec<(u32, PlaneImage)>,
    /// The texture of the last close-up made (see [`ArtState::close_up_art`]).
    close_up: Option<CloseUp>,
    /// The plane the frame shows (see [`ArtState::begin_bg`]): the matrix of each line, by
    /// scanline, and the VRAM words the plane is made of.
    plane: Option<PlaneFrame>,
    /// The CGRAM at the start of the frame, the colours the pictures are drawn in.
    cgram: Vec<u16>,
    /// For the keys of partial poses seen: the object that holds it and where (see [`partial`]).
    partials: FxHashMap<PartialKey, Option<(u32, i32, i32)>>,
    /// The answers of [`ArtState::own_pose_at_the_edge`].
    own_cuts: FxHashMap<OwnCut, Option<(u32, i32, i32)>>,
    /// The answers of [`ArtState::cut_figure`], by the pose's key and place.
    cut_figures: FxHashMap<PartPlace, Option<(u32, i32, i32)>>,
    /// For the parts of BG fighters seen, by key and place: the pose of the index behind what covers them.
    behinds: FxHashMap<PartPlace, (u32, i32, i32)>,
    /// The number of poses of each unit of the index (see [`ArtState::unit_for`]).
    unit_sizes: std::sync::OnceLock<FxHashMap<String, u32>>,
    /// For the keys of poses seen that the index has no key for: the object of their shape.
    shapes: FxHashMap<u64, Option<u32>>,
    /// The two searches depend on different matches in this pack's fixed art index.
    no_pair: poses::Unsplit,
    no_subset: poses::Unsplit,
    pub(crate) binder: Option<Binder<'static>>,
    /// Whether [`ArtStats::drawn`] is filled.
    pub(crate) measure: bool,
    /// The layers' art numbered by its colours, kept for the last pictures drawn (see [`ArtState::colourings`]), and
    /// whether the table transfers are made that way (`transfer_cache`).
    numbered: Vec<(Arc<BgImage>, Option<Arc<Colours>>)>,
    pub(crate) transfer_cache: bool,
    /// Draw the backgrounds' art alone (no poses, portraits or shadows): what an audit compares the
    /// layers' colours with the original's by.
    pub(crate) backgrounds_only: bool,
    /// The last answer of [`Lookup::choose`] and what it was asked.
    memo: Memo,
    /// The record of each pixel of the frame being drawn.
    pub(crate) pixels: Vec<ArtPixel>,
    /// The sprites (a bit for each OAM entry) of each pose of the last frame, as `stats.poses`.
    pose_sprites: Vec<u128>,
    /// The poses of the last frame that have no art, with the index of their entry in
    /// `stats.poses` (filled while the tally is on).
    dumps: Vec<(usize, PoseShape)>,
    /// Whether the frames are tallied instead of drawn (see [`ArtState::set_tally`]) and the last
    /// frame's tally.
    tally_on: bool,
    pub(crate) tally: FrameTally,
    pub(crate) width: usize,
    pub(crate) height: usize,
    /// Whether the renderer records the pixels of the lines it draws.
    pub(crate) active: bool,
    /// The main loop is known to be in a field state (the map, a menu or a scene over it, a town),
    /// never a battle: a pose that has art made for a fighter is then still a figure of the field
    /// (see [`ArtState::find_poses_in`]). `None` when the caller does not know.
    pub(crate) field_frame: Option<bool>,
    pub(crate) stats: ArtStats,
}

impl ArtState {
    pub(crate) fn new(pack: Arc<Pack>) -> Self {
        let mut asset_pictures = vec![Vec::new(); pack.index.assets().len()];
        let by_id: FxHashMap<&str, usize> =
            pack.index.assets().iter().enumerate().map(|(at, a)| (a.id.as_str(), at)).collect();
        for (at, picture) in pack.art.pictures().iter().enumerate() {
            if let Some(&asset) = by_id.get(picture.asset.as_str()) {
                asset_pictures[asset].push(at as u32);
            }
        }
        let portrait_asset =
            pack.index.assets().iter().map(|a| a.id.starts_with("portrait/")).collect();
        Self {
            binder: Some(Binder::of_pack(Arc::clone(&pack))),
            lookup: Lookup {
                pack: Arc::clone(&pack),
                track: false,
                asset_pictures,
                portrait_asset,
                bg_classes: bgart::Classes::new(&pack.bg),
                bg_slots: Vec::new(),
            },
            pack,
            scale: 0,
            pictures: FxHashMap::default(),
            objects: FxHashMap::default(),
            recent: VecDeque::new(),
            variants: FxHashMap::default(),
            variant_bytes: 0,
            pose_images: FxHashMap::default(),
            conditions: Conditions::default(),
            bg_images: VecDeque::new(),
            field_sources: FxHashMap::default(),
            field_tiles: field::FieldTiles::default(),
            field_map_id: 0,
            props: props::Props::default(),
            plane_arts: Vec::new(),
            close_up: None,
            plane: None,
            cgram: Vec::new(),
            partials: FxHashMap::default(),
            own_cuts: FxHashMap::default(),
            cut_figures: FxHashMap::default(),
            behinds: FxHashMap::default(),
            unit_sizes: std::sync::OnceLock::new(),
            shapes: FxHashMap::default(),
            no_pair: poses::Unsplit::default(),
            no_subset: poses::Unsplit::default(),
            measure: false,
            numbered: Vec::new(),
            transfer_cache: true,
            backgrounds_only: false,
            memo: None,
            pixels: Vec::new(),
            pose_sprites: Vec::new(),
            tally_on: false,
            dumps: Vec::new(),
            tally: FrameTally::default(),
            width: 0,
            height: 0,
            active: false,
            field_frame: None,
            stats: ArtStats::default(),
        }
    }

    /// Turns the tally on: the pixels record what they show, [`ArtState::tally_frame`] counts
    /// them, and the pictures do not draw the art (only what would be drawn is counted, so a
    /// tour does not decode thousands of art files).
    pub(crate) fn set_tally(&mut self, on: bool) {
        self.tally_on = on;
        self.lookup.track = on;
    }

    pub(crate) fn tallying(&self) -> bool {
        self.tally_on
    }

    /// Whether the pack holds any art to draw.
    pub(crate) fn has_art(&self) -> bool {
        !self.pack.art.pictures().is_empty()
            || !self.pack.art.objects().is_empty()
            || !self.pack.bg.layer.is_empty()
            || !self.pack.maps.layer.is_empty()
            || !self.pack.mode7.plane.is_empty()
            || self.pack.variants.iter().any(|variant| variant.art == CLOSE_UP)
    }

    /// Starts a frame of `width` x `height` pixels drawn at `scale`.
    /// Forgets the pictures read so far: each is read again when a frame shows it. For another scale, and when the
    /// system is low on memory.
    pub(crate) fn drop_pictures(&mut self) {
        self.numbered.clear();
        self.pictures.clear();
        self.objects.clear();
        self.recent.clear();
        self.variants.clear();
        self.variant_bytes = 0;
        self.pose_images.clear();
        self.no_pair = poses::Unsplit::default();
        self.no_subset = poses::Unsplit::default();
        self.bg_images.clear();
        self.field_sources.clear();
        self.field_tiles.clear();
        self.props.clear();
        self.plane_arts.clear();
        self.close_up = None;
    }

    pub(crate) fn begin(&mut self, width: usize, height: usize, scale: usize) {
        self.begin_redrawing(width, height, scale, 0..0);
    }

    /// The first pass writes every pixel in `redrawn` on every row. Only the
    /// columns beside it can carry a record over from the previous picture.
    pub(crate) fn begin_redrawing(
        &mut self,
        width: usize,
        height: usize,
        scale: usize,
        redrawn: std::ops::Range<usize>,
    ) {
        if scale != self.scale {
            self.scale = scale;
            self.drop_pictures();
        }
        self.field_frame = None;
        // A frame of records is several megabytes. Share the clearing between the workers.
        if self.pixels.len() != width * height {
            self.pixels.clear();
            self.pixels.resize(width * height, ArtPixel::NONE);
        } else if redrawn != (0..width) {
            self.pixels.par_chunks_mut(width).with_min_len(crate::pool::band(height)).for_each(
                |row| {
                    row[..redrawn.start].fill(ArtPixel::NONE);
                    row[redrawn.end..].fill(ArtPixel::NONE);
                },
            );
        }
        self.width = width;
        self.height = height;
        self.stats = ArtStats::default();
        self.pose_sprites.clear();
        self.dumps.clear();
        self.tally = FrameTally::default();
    }

    /// The background layers of the frame being drawn.
    pub(crate) fn bg_slots(&self) -> &[Slot] {
        &self.lookup.bg_slots
    }

    /// Finds the background layers of the pack that the frame `log` shows (by the content of
    /// their tiles), before its pixels are captured.
    pub(crate) fn begin_bg(&mut self, log: &FrameLog) {
        let mut slots = if self.lookup.bg_classes.is_empty() {
            Vec::new()
        } else {
            self.lookup.bg_classes.find(&self.pack.bg, log)
        };
        if !self.lookup.bg_classes.is_empty() {
            self.stats.bg_unbound = self.lookup.bg_classes.unbound(&self.pack.bg, log, &slots);
        }
        // The game can prepare a layer while another remains visible. Changes
        // during vertical blank leave no writes in the log of the visible lines.
        if slots.is_empty() && !self.tally_on {
            for slot in self.lookup.bg_classes.prepared(&self.pack.bg, log) {
                self.read_ahead(&slot);
            }
        }
        self.plane = None;
        if let Some((at, plane)) = self.find_plane(log) {
            slots.insert(0, Slot::plane(at));
            self.plane = Some(plane);
        }
        self.lookup.bg_slots = slots;
    }

    /// Whether the frame's battle plays the Kamehameha (see [`crate::kamehameha`]).
    pub(crate) fn kamehameha_playing(&self) -> bool {
        self.conditions.kamehameha
    }

    /// The pose variant that is the close-up of the unit that attacks, if the packs give one.
    fn close_up_variant(&self) -> Option<usize> {
        let unit = self.conditions.closeup?;
        self.pack.variants.iter().position(|variant| {
            variant.art == CLOSE_UP && variant.when == ssd_mod::pose::Condition::Unit(unit)
        })
    }

    /// Attacks can finish loading the plane in forced blanking, before the
    /// switch to Mode 7. Only the reader can use the state after these writes.
    fn prepared_plane(&self, log: &FrameLog) -> Option<usize> {
        let regs = &log.entries.first()?.regs;
        if regs.direct_color {
            return None;
        }
        let hidden = regs.bg_mode == 7 && (regs.forced_blanking || !regs.main_bg[0]);
        if !(hidden && log.vram_writes.is_empty()
            || log.entries.iter().all(|entry| entry.regs.forced_blanking))
        {
            return None;
        }
        if log.vram_writes.is_empty() {
            return self.pack.mode7.find_vram(&log.vram);
        }
        let mut vram = log.vram.clone();
        for write in &log.vram_writes {
            *vram.get_mut(usize::from(write.address))? = write.value;
        }
        self.pack.mode7.find_vram(&vram)
    }

    /// The Mode 7 plane of the pack that the frame shows, if any: the close-up of the attacking unit, or the plane
    /// found by the content of VRAM; with the matrix of each of its lines. A frame that loads VRAM while it is
    /// displayed is not one plane.
    fn find_plane(&mut self, log: &FrameLog) -> Option<(u32, PlaneFrame)> {
        let close_up = self.close_up_variant();
        if close_up.is_none() && self.pack.mode7.plane.is_empty() {
            return None;
        }
        let shows = |regs: &LineRegs| {
            !regs.forced_blanking && regs.bg_mode == 7 && regs.main_bg[0] && !regs.direct_color
        };
        if !log.vram_writes.is_empty() || !log.entries.iter().any(|entry| shows(&entry.regs)) {
            if close_up.is_none()
                && !self.tally_on
                && let Some(at) = self.prepared_plane(log)
            {
                self.prepare_plane(at as u32);
            }
            return None;
        }
        let at = match close_up {
            Some(index) => CLOSE_UP_ENTRY | index as u32,
            None => self.pack.mode7.find_vram(&log.vram)? as u32,
        };
        let mut lines = vec![None; usize::from(log.height) + 2];
        for entry in &log.entries {
            if shows(&entry.regs)
                && entry.from_pixel == 0
                && let Some(line) = lines.get_mut(usize::from(entry.scanline))
            {
                *line = Some(crate::mode7::Plane::of(&entry.regs));
            }
        }
        let words = log.vram.len().min(0x4000);
        Some((at, PlaneFrame { lines, vram: log.vram[..words].to_vec() }))
    }

    /// One read at a time, within the same two-plane budget as visible art.
    fn prepare_plane(&mut self, at: u32) {
        if self.plane_arts.iter().any(|(entry, art)| *entry == at || art.get().is_none()) {
            return;
        }
        let pack = Arc::clone(&self.pack);
        let image = PlaneImage::default();
        let reading = Arc::clone(&image);
        make_room(&mut self.plane_arts, PLANES_KEPT);
        if std::thread::Builder::new()
            .name("hd-plane".into())
            .spawn(move || {
                reading.get_or_init(|| Self::load_plane_art(&pack, at, false));
            })
            .is_ok()
        {
            self.plane_arts.push((at, image));
        }
    }

    /// The art of the plane of entry `at`, read whole (the art's own size) and kept.
    fn plane_art(&mut self, at: u32) -> Option<Arc<crate::mode7art::PlaneArt>> {
        let image = if let Some(found) = self.plane_arts.iter().position(|(entry, _)| *entry == at)
        {
            self.plane_arts.remove(found).1
        } else {
            // Room first: the plane read is never held beside all the others.
            make_room(&mut self.plane_arts, PLANES_KEPT);
            PlaneImage::default()
        };
        let loaded = image.get_or_init(|| Self::load_plane_art(&self.pack, at, true)).clone();
        self.plane_arts.push((at, image));
        loaded
    }

    /// The texture of the close-up of variant `index` for the plane `vram`: the variant's picture, as large as it fits
    /// the box of the plane's own figure and centred on it. The last one made is kept.
    fn close_up_art(
        &mut self,
        index: usize,
        vram: &[u16],
    ) -> Option<Arc<crate::mode7art::PlaneArt>> {
        let key = (index, crate::mode7art::plane_key(vram));
        if let Some((made, art)) = &self.close_up
            && *made == key
        {
            return art.clone();
        }
        let art = self.load_close_up(index, vram);
        self.close_up = Some((key, art.clone()));
        art
    }

    fn load_close_up(&self, index: usize, vram: &[u16]) -> Option<Arc<crate::mode7art::PlaneArt>> {
        use crate::mode7art::{PLANE, PlaneArt, SCALE};
        let variant = &self.pack.variants[index];
        let picture = std::fs::read(self.pack.dir.join(&variant.file))
            .map_err(|error| error.to_string())
            .and_then(|bytes| crate::png::read_rgba(&bytes));
        let (w, h, rgba) = match picture {
            Ok(picture) => picture,
            Err(reason) => {
                log::warn!("the close-up {} is not drawn: {reason}", variant.file);
                return None;
            }
        };
        let [left, top, right, bottom] = figure_box(vram)?;
        let (box_w, box_h) = ((right - left) * SCALE, (bottom - top) * SCALE);
        let (w, h) = (w as usize, h as usize);
        // The larger of the two ways of fitting would pass the box: take the smaller
        let (to_w, to_h) = if box_w * h <= box_h * w {
            (box_w, (h * box_w / w).max(1))
        } else {
            ((w * box_h / h).max(1), box_h)
        };
        let scaled = resample::resize(&Image::new(w, h, rgba), to_w, to_h);
        let side = PLANE * SCALE;
        let (x0, y0) = (left * SCALE + (box_w - to_w) / 2, top * SCALE + (box_h - to_h) / 2);
        let stored =
            (x0 + to_w).max(y0 + to_h).next_power_of_two().max(crate::mode7art::TILE * SCALE);
        let mut texture = vec![0_u8; stored * stored * 4];
        for (row, line) in scaled.rgba.chunks_exact(to_w * 4).enumerate() {
            let at = ((y0 + row) * stored + x0) * 4;
            texture[at..at + to_w * 4].copy_from_slice(line);
        }
        Some(Arc::new(PlaneArt::from_corner(side, stored, &texture, &[[0; 3]; 256])))
    }

    fn load_plane_art(
        pack: &Pack,
        at: u32,
        parallel: bool,
    ) -> Option<Arc<crate::mode7art::PlaneArt>> {
        use crate::mode7art::{Entry, PLANE, PlaneArt, SCALE, TILE};
        let entry = &pack.mode7.plane[at as usize];
        let palette = entry.colours()?;
        let (side, across) = (PLANE * SCALE, Entry::tiles_across());
        let tile_side = TILE * SCALE;
        // A figure can use one tile and the same transparent file for all
        // fifteen others. Decode identical files just once.
        let mut files = FxHashMap::<_, Vec<_>>::default();
        for y in 0..across {
            for x in 0..across {
                let file = pack.dir.join("art/mode7").join(entry.tile_file(x, y));
                files.entry(std::fs::read(file).ok()?).or_default().push((x, y));
            }
        }
        let decode = |(bytes, positions): (Vec<u8>, Vec<_>)| {
            let (w, h, rgba) = crate::png::read_rgba(&bytes).ok()?;
            (w as usize == tile_side && h as usize == tile_side).then_some((positions, rgba))
        };
        // A background read must not depend on the Rayon pool that might be
        // waiting for this plane. Keep the parallel decode on a cold miss.
        let mut tiles = if parallel {
            files.into_par_iter().map(decode).collect::<Option<Vec<_>>>()?
        } else {
            files.into_iter().map(decode).collect::<Option<Vec<_>>>()?
        };
        // Keep the smallest power-of-two square that holds every nonzero alpha.
        tiles.retain(|(_, image)| image.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0));
        let extent = tiles
            .iter()
            .flat_map(|(positions, _)| positions)
            .map(|&(x, y)| 1 + x.max(y))
            .max()
            .unwrap_or(1)
            .next_power_of_two();
        let stored = extent * tile_side;
        let mut rgba = vec![0_u8; stored * stored * 4];
        for (positions, tile) in tiles {
            for (x, y) in positions {
                for (line, row) in tile.chunks_exact(tile_side * 4).enumerate() {
                    let to = ((y * tile_side + line) * stored + x * tile_side) * 4;
                    rgba[to..to + row.len()].copy_from_slice(row);
                }
            }
        }
        Some(Arc::new(PlaneArt::from_corner(side, stored, &rgba, &palette)))
    }

    fn background(&self, slot: &Slot) -> Background {
        let id = &self.pack.bg.layer[slot.entry as usize].id;
        let replacement = self
            .pack
            .battle
            .iter()
            .position(|art| &art.replaces == id && art.maps.contains(&self.conditions.map));
        Background { entry: slot.entry, replacement, large: slot.large }
    }

    /// Keep the same four-layer budget. Evict one old picture rather than all of
    /// them: loading the near layer must not evict the far layer being read.
    fn keep_background(&mut self, key: Background, image: BackgroundImage) {
        if self.bg_images.len() == BACKGROUNDS_KEPT {
            let oldest =
                self.bg_images.iter().position(|(_, image)| image.get().is_some()).unwrap_or(0);
            self.bg_images.remove(oldest);
        }
        self.bg_images.push_back((key, image));
    }

    fn take_background(&mut self, key: Background) -> Option<BackgroundImage> {
        let at = self.bg_images.iter().position(|(held, _)| *held == key)?;
        self.bg_images.remove(at).map(|(_, image)| image)
    }

    fn read_ahead(&mut self, slot: &Slot) {
        let key = self.background(slot);
        // A layer we already have is about to be drawn again. Keep it ahead of
        // older pictures when making room for the other layer of the same view.
        if let Some(image) = self.take_background(key) {
            self.keep_background(key, image);
            return;
        }
        if self.bg_images.iter().filter(|(_, image)| image.get().is_none()).count()
            >= bgart::MAX_SLOTS
        {
            return;
        }
        let image = BackgroundImage::default();
        let reading = Arc::clone(&image);
        let pack = Arc::clone(&self.pack);
        let scale = self.scale;
        if std::thread::Builder::new()
            .name("hd-bg".into())
            .spawn(move || {
                reading.get_or_init(|| Self::load_background(&pack, key, scale));
            })
            .is_ok()
        {
            self.keep_background(key, image);
        }
    }

    fn bg_image(&mut self, slot: &Slot) -> Option<Arc<BgImage>> {
        let key = self.background(slot);
        let image = self.take_background(key).unwrap_or_default();
        let loaded =
            image.get_or_init(|| Self::load_background(&self.pack, key, self.scale)).clone();
        self.keep_background(key, image);
        loaded
    }

    fn load_background(pack: &Pack, key: Background, scale: usize) -> Option<Arc<BgImage>> {
        let entry = &pack.bg.layer[key.entry as usize];
        let (width, height) = entry.art_size(key.large);
        let load = |own| Self::load_bg(pack, entry, width, height, scale, own);
        match key.replacement.map(|own| pack.battle[own].file.as_deref()) {
            Some(None) => Some(Self::empty_bg(width * scale, height * scale)),
            Some(Some(file)) => load(Some(file)).or_else(|| load(None)),
            None => load(None),
        }
    }

    /// A hidden layer has a transparent picture so the layer under it shows.
    fn empty_bg(width: usize, height: usize) -> Arc<BgImage> {
        let art = Image::new(width, height, vec![0; width * height * 4]);
        Arc::new(BgImage { art: BgArt::Whole(art), base: None, source: None })
    }

    /// Reads the art of the entry, or in its place the picture `own` of a data pack (same size; the source and the
    /// palette stay the entry's, so a fade of the game's colours dims it alike).
    fn load_bg(
        pack: &Pack,
        entry: &bgart::Entry,
        width: usize,
        height: usize,
        scale: usize,
        own: Option<&str>,
    ) -> Option<Arc<BgImage>> {
        let read = |relative: &str| -> Option<(usize, usize, Vec<u8>)> {
            let bytes = std::fs::read(pack.dir.join(relative)).ok()?;
            let (w, h, rgba) = crate::png::read_rgba(&bytes).ok()?;
            Some((w as usize, h as usize, rgba))
        };
        let (aw, ah, art) = read(own.unwrap_or(&entry.art))?;
        // The files are what the index says: the layer's rows at the art's scale, and at 1x
        if (aw, ah) != (width * bgart::SCALE, height * bgart::SCALE) {
            if let Some(file) = own {
                log::warn!("the battle background {file} is {aw} x {ah}: not the layer's size");
            }
            return None;
        }
        let source = if entry.source.is_empty() {
            None
        } else {
            let (sw, sh, source) = read(&entry.source)?;
            if (sw, sh) != (width, height) {
                return None;
            }
            Some(Arc::new(Image::new(sw, sh, source)))
        };
        let art = resample::resize(&Image::new(aw, ah, art), width * scale, height * scale);
        let base = bgart::parse_palette(&entry.palette).map(Arc::new);
        Some(Arc::new(BgImage { art: BgArt::Whole(art), base, source }))
    }

    fn load(&self, relative: &str, width: usize, height: usize) -> Option<Arc<Image>> {
        let bytes = std::fs::read(self.pack.dir.join(relative)).ok()?;
        let (w, h, rgba) = crate::png::read_rgba(&bytes).ok()?;
        let image = Image::new(w as usize, h as usize, rgba);
        if image.width == 0 || image.height == 0 {
            return None;
        }
        Some(Arc::new(resample::resize(&image, width, height)))
    }

    /// The art of picture `at` of the index: 32 art pixels to a character, at the picture's scale.
    pub(crate) fn picture(&mut self, at: u32) -> Option<Arc<Image>> {
        if let Some(loaded) = self.pictures.get(&at) {
            return loaded.clone();
        }
        let image = self.load_picture(at);
        self.pictures.insert(at, image.clone());
        image
    }

    /// The art of object `at` of the index at the picture's scale.
    pub(crate) fn object(&mut self, at: u32) -> Option<Arc<Image>> {
        if let Some(loaded) = self.objects.get(&at) {
            let loaded = loaded.clone();
            if let Some(place) = self.recent.iter().position(|&n| n == at) {
                self.recent.remove(place);
            }
            self.recent.push_back(at);
            return loaded;
        }
        let image = self.load_object(at);
        self.remember_object(at, image.clone());
        image
    }

    /// Records what the art passes need of the pixels `from..` of line `line` (1-based) that the
    /// renderer `r` has just resolved, in the row `x0 + x` of the record.
    pub(crate) fn capture_line(
        &mut self,
        r: &crate::Renderer,
        regs: &LineRegs,
        binder: &Binder<'_>,
        line: usize,
        from: usize,
    ) {
        for x in from..crate::WIDTH {
            let plan_as = |layer, palette| r.plan_as(regs, x, layer, palette);
            let layer_colour = |bg| r.bg_colour(regs, bg, x);
            let layer_index = |bg| r.bg_index(regs, bg, x);
            let behind = || r.bg_behind(regs, x);
            let probe = Probe {
                behind: &behind,
                rendered: &r.main.rendered[x],
                plan_as: &plan_as,
                layer_colour: &layer_colour,
                layer_index: &layer_index,
                backdrop: r.cgram[0],
                window_x: r.origin + x as i32,
                line,
                world: None,
            };
            let pixel = self.pixel(&probe, regs, &r.cgram, binder);
            self.pixels[(line - 1) * self.width + x] = pixel;
        }
    }

    /// What the art passes need of one resolved pixel.
    pub(crate) fn pixel(
        &mut self,
        probe: &Probe<'_>,
        regs: &LineRegs,
        cgram: &[u16; 256],
        binder: &Binder<'_>,
    ) -> ArtPixel {
        self.lookup.pixel(
            probe,
            regs,
            cgram,
            binder,
            &mut self.memo,
            &mut self.stats.portrait_pixels_without_art,
        )
    }

    /// The part of the state that captures the pixels of rows in parallel: the lookup, and the
    /// record of the frame to split by rows.
    pub(crate) fn capture_parts(&mut self) -> (&Lookup, &mut [ArtPixel]) {
        (&self.lookup, &mut self.pixels)
    }

    /// The background slots of the last picture, one row per slot: the index entry, its BG, the
    /// registers its layer was shown with (mode, map base, char base, size) and whether it is a
    /// field map's layer.
    pub(crate) fn bg_slot_report(&self) -> Vec<(u32, u8, u8, u16, u16, u8, bool)> {
        self.lookup
            .bg_slots
            .iter()
            .map(|s| (s.entry, s.bg, s.mode, s.map_base, s.char_base, s.size, s.field))
            .collect()
    }

    /// The box `w` x `h` at `(x, y)` of the last picture, one row per pixel: the layer on top (an
    /// object `O`, a BG's `U`nder/`L`ayer/`H`idden, or `B`), the picture it is part of (`None` when
    /// it is no picture's) and its CGRAM row. It says which part of a portrait is drawn from a
    /// picture and which is left as the game's own pixels.
    pub(crate) fn picture_map(
        &self,
        x: i32,
        y: i32,
        w: usize,
        h: usize,
    ) -> Vec<(u8, Option<u32>, u8)> {
        let width = self.width;
        let mut out = Vec::with_capacity(w * h);
        for j in 0..h {
            for i in 0..w {
                let (x, y) = (x + i as i32, y + j as i32);
                let Some(pixel) = (x >= 0 && y >= 0)
                    .then(|| (y as usize) * width + (x as usize))
                    .and_then(|at| self.pixels.get(at))
                else {
                    out.push((b'?', None, 0));
                    continue;
                };
                let kind = if pixel.oam != crate::NO_OBJECT {
                    b'O'
                } else {
                    match pixel.bg.kind {
                        bgart::Kind::Under => b'U',
                        bgart::Kind::Layer => b'L',
                        bgart::Kind::Hidden => b'H',
                        bgart::Kind::Object => b'B',
                        bgart::Kind::Covered => b'C',
                    }
                };
                let picture = if pixel.picture == NO_PICTURE { None } else { Some(pixel.picture) };
                out.push((kind, picture, pixel.row));
            }
        }
        out
    }

    /// The poses of the frame `log` whose art the index holds, with the art's object index.
    pub(crate) fn find_poses(&mut self, log: &FrameLog) -> Vec<(Pose, u32)> {
        self.find_poses_in(log, &poses::View::window())
    }

    /// [`ArtState::find_poses`] for the sprites of `view`: the window alone, or a wide view of the
    /// field with its margins and the objects the original drops.
    pub(crate) fn find_poses_in(&mut self, log: &FrameLog, view: &poses::View) -> Vec<(Pose, u32)> {
        self.cgram.clear();
        self.cgram.extend_from_slice(&log.cgram_start);
        if self.pack.art.objects().is_empty() || self.backgrounds_only {
            return Vec::new();
        }
        let sprites = poses::sprites_in(log, view);
        let overscan = poses::overscan_sprites_in(log, view);
        if sprites.is_empty() && overscan.is_empty() {
            return Vec::new();
        }
        let mut found = poses::poses_in(log, &sprites, view);
        // The fighters the game draws with the other palettes (an enemy of a formation), when the
        // index has art for them, before the effects the same sprites make
        // (only in a frame of fighters: a field group of such a palette is the field's)
        let field = self.field_frame == Some(true);
        let battle = !field
            && found.iter().any(|pose| {
                pose.fighter
                    && (!self.candidates(pose).is_empty() || self.stand_in(pose, false).is_some())
            });
        // Outside a battle, a field group with no art is read again (see `poses::refine_field`)
        if !battle {
            let mut no_pair = std::mem::take(&mut self.no_pair);
            found = poses::split_figures(found, &sprites, log, view, &mut no_pair, &mut |pose| {
                let candidates = self.candidates(pose);
                let together = |&(at, _): &(u32, bool)| {
                    self.pack.art.objects()[at as usize].id.starts_with(TOGETHER)
                };
                if candidates.is_empty() {
                    poses::Drawn::No
                } else if candidates.iter().all(together) {
                    poses::Drawn::Together
                } else {
                    poses::Drawn::One
                }
            });
            self.no_pair = no_pair;
            let mut no_subset = std::mem::take(&mut self.no_subset);
            found = poses::refine_field(found, &sprites, log, view, &mut no_subset, &mut |pose| {
                !self.candidates(pose).is_empty() || self.shaped(pose).is_some()
            });
            self.no_subset = no_subset;
            found = poses::join_band(found, &sprites, &overscan, log, view, &mut |pose| {
                !self.candidates(pose).is_empty() || self.shaped(pose).is_some()
            });
        }
        let extra: Vec<Pose> = if battle {
            poses::fighter_candidates(&sprites)
                .into_iter()
                .filter(|pose| {
                    !self.candidates(pose).is_empty() || self.stand_in(pose, false).is_some()
                })
                .collect()
        } else {
            Vec::new()
        };
        if !extra.is_empty() {
            let at = found.iter().position(|pose| !pose.fighter).unwrap_or(found.len());
            found.splice(at..at, extra);
        }
        if !battle && !overscan.is_empty() {
            // (the pieces a figure of the field took with it are drawn by its art)
            let mut joined =
                found.iter().filter(|pose| pose.field).fold(0_u128, |all, pose| all | pose.sprites);
            // When the last piece above line 224 scrolls out, join_band has no group to
            // attach the rest to. Keep the field art if the pieces below still match it.
            if field {
                for pose in poses::field_poses(log, &overscan, view) {
                    if pose.sprites & joined == 0 && !self.candidates(&pose).is_empty() {
                        joined |= pose.sprites;
                        found.push(pose);
                    }
                }
            }
            // The speed lines of a cutscene that reach under line 224 (a frame of 239 lines shows
            // them): the pieces under it are poses of their own, found only by the exact pixels the
            // index has art for (or all of them, when the tour looks for what has no art).
            for mut pose in poses::overscan_effects(log, &overscan) {
                if pose.sprites & !joined == 0 {
                    continue;
                }
                // (a cluster that also holds pieces a figure took in the band is placed on the
                // others: the figure's art draws those, the effect's the rest)
                pose.excluded = pose.sprites & joined;
                if self.tally_on || !self.candidates(&pose).is_empty() {
                    found.push(pose);
                }
            }
        }
        // The fighters drawn as BG tiles (the end slots of a formation of five), when the index has
        // art for their pixels
        let bg_fighters = self.bg_fighters(log);
        if !bg_fighters.is_empty() {
            found.extend(bg_fighters);
        }
        // The visible pixels of each sprite, and those of them that belong to a picture (a portrait
        // drawn as sprites); every worker counts a stretch of the frame's records
        let stretch = self.pixels.len().div_ceil(rayon::current_num_threads().max(1)).max(8192);
        let (shown, pictured) = self
            .pixels
            .par_chunks(stretch)
            .fold(
                || ([0_u32; 128], [0_u32; 128]),
                |(mut shown, mut pictured), pixels| {
                    for pixel in pixels.iter().filter(|p| p.oam != crate::NO_OBJECT) {
                        let at = usize::from(pixel.oam) & 127;
                        shown[at] += 1;
                        pictured[at] += u32::from(pixel.picture != NO_PICTURE);
                    }
                    (shown, pictured)
                },
            )
            .reduce(
                || ([0_u32; 128], [0_u32; 128]),
                |mut a, b| {
                    for (x, y) in a.0.iter_mut().zip(b.0) {
                        *x += y;
                    }
                    for (x, y) in a.1.iter_mut().zip(b.1) {
                        *x += y;
                    }
                    a
                },
            );
        let sum_of = |counts: &[u32; 128], pose: &Pose| {
            (0..128).filter(|&at| pose.sprites >> at & 1 != 0).map(|at| counts[at]).sum::<u32>()
        };
        let seen = |pose: &Pose| sum_of(&shown, pose);
        // Sprites that show a picture are that picture's, whatever fighter's or effect's silhouette
        // they share: a pose is never made of them but by the exact pixels it has art for
        let is_picture = |pose: &Pose| {
            let (all, own) = (sum_of(&shown, pose), sum_of(&pictured, pose));
            own > 0 && own * 2 >= all
        };
        let mut taken = 0_u128;
        let mut stats = Vec::new();
        let mut all_masks: Vec<(u128, Kind)> = Vec::new();
        for pose in &found {
            all_masks.push((pose.sprites, Kind::of(pose)));
            stats.push(PoseStat {
                fighter: pose.fighter,
                field: pose.field,
                shadow: pose.shadow,
                sprites: pose.sprites & !pose.excluded,
                excluded: pose.excluded,
                picture: is_picture(pose),
                matched: false,
                recoloured: false,
                visible: seen(pose),
                opaque: pose.arr.iter().filter(|&&c| c != 0).count() as u32,
                stripy: stripy_permille(pose),
                key: pose.key,
                palette: pose.palette,
                source: ArtSource::None,
                art: None,
                variant: None,
                org: pose.org,
                size: (pose.w, pose.h),
                look: if self.measure {
                    poses::region_digest(&sprites, pose.org, pose.w, pose.h)
                } else {
                    0
                },
            });
        }
        let rows: Vec<[[u8; 3]; 16]> = found
            .iter()
            .map(|pose| {
                if pose.bg {
                    Self::bg_palette_row(log, pose.palette)
                } else {
                    Self::object_palette_row(log, pose.palette)
                }
            })
            .collect();
        let free = |pose: &Pose, taken: u128| (pose.sprites & !pose.excluded) & taken == 0;
        let mut placed: Vec<Option<(Pose, u32)>> = vec![None; found.len()];
        let mut sources: Vec<ArtSource> = vec![ArtSource::None; found.len()];
        // A figure of the field with no art drawn by the variant that names it, and the walking figure the packs redraw
        // as the one who leads: first, before another reading of the same sprites (as an effect's, which can be the
        // figure with its shadow) takes them for another's picture
        if !self.conditions.battle {
            for (n, pose) in found.iter().enumerate() {
                if placed[n].is_some() || !pose.field || pose.shadow || !free(pose, taken) {
                    continue;
                }
                if let Some(index) = self.keyed_variant(pose) {
                    taken |= pose.sprites;
                    placed[n] = Some((pose.clone(), KEYED | index));
                    sources[n] = ArtSource::Exact;
                } else if let Some((at, mirrored)) = self.leaders_figure(pose, &rows[n]) {
                    taken |= pose.sprites;
                    let placed_at = if mirrored { at | MIRROR } else { at };
                    placed[n] = Some((self.placed(pose, at, &rows[n], false), placed_at));
                    sources[n] = if mirrored { ArtSource::Mirror } else { ArtSource::Exact };
                }
            }
        }
        // First the poses whose pixels the index has a key for (the art made for the exact pose),
        // in the order of the frame; then the ground shadows; then the poses found by their shape
        // or as part of another pose (a fade-in, a cut by the screen's edge)
        // Outside a battle the poses with the most pixels come first (a field group before an
        // effect's cluster of as many): the whole figure takes its sprites before a piece of it
        // does (a cloud's 42 x 13 corner that an effect's art fits must not take them from the
        // group, nor the pieces a group is cut in from the whole figure that art was made for), so
        // a figure is drawn from the same art in every frame whatever way its sprites are grouped
        let mut order: Vec<usize> = (0..found.len()).collect();
        if !battle {
            let opaque = |n: usize| found[n].arr.iter().filter(|&&c| c != 0).count();
            order.sort_by_key(|&n| (std::cmp::Reverse(opaque(n)), !found[n].field));
        }
        for n in order {
            let pose = &found[n];
            if pose.shadow || !free(pose, taken) {
                continue;
            }
            // The pack draws this unit's pose as another one, whatever art the pose has, unless it draws the pose
            // itself for the unit
            if !self.drawn_itself(pose, &rows[n])
                && let Some((whole, at)) = self.stand_in_for(pose, &rows[n], true)
            {
                taken |= pose.sprites & !pose.excluded;
                placed[n] = Some((whole, at));
                sources[n] = ArtSource::Held;
                continue;
            }
            let unit = self.unit_for(pose, &rows[n]);
            let (best, mirrored) = self.exact_art(pose, &rows[n], unit.as_ref());
            let (best, mirrored) = match best.filter(|_| pose.field && !mirrored) {
                Some(at) => self.figures_own_art(at, pose, &rows[n]),
                None => (best, mirrored),
            };
            // A cropped picture may have art of its own. Prefer the whole figure's art when
            // the pack has no variant for the crop.
            if let Some(at) = best
                && self.variant_file(at, pose).is_none()
                && let Some((whole, own)) = self
                    .own_pose_at_the_edge(pose, &rows[n], view)
                    .or_else(|| self.field_figure_at_bottom(pose, at, &rows[n]))
            {
                taken |= pose.sprites & !pose.excluded;
                placed[n] = Some((self.placed(&whole, own, &rows[n], false), own));
                sources[n] = ArtSource::Held;
                continue;
            }
            if let Some(at) = best {
                taken |= pose.sprites & !pose.excluded;
                let placed_at = if mirrored { at | MIRROR } else { at };
                placed[n] = Some((self.placed(pose, at, &rows[n], false), placed_at));
                sources[n] = if mirrored { ArtSource::Mirror } else { ArtSource::Exact };
            } else if let Some((whole, at)) = self.stand_in_for(pose, &rows[n], false) {
                // Before the poses found by their shape or as a part: the pack names this one
                taken |= pose.sprites & !pose.excluded;
                placed[n] = Some((whole, at));
                sources[n] = ArtSource::Held;
            }
        }
        for (n, pose) in found.iter().enumerate() {
            if pose.shadow && free(pose, taken) {
                taken |= pose.sprites;
                placed[n] = Some((pose.clone(), SHADOW));
            }
        }
        // A fighter with art of its unit's own, cut by an edge of the screen into a pose the index does not hold: the
        // game would show it in the sprites of the unit it borrows its picture from. Before the poses found by their shape or
        // as a part: the same sprites are also read as a group of the field, which cut by the edge would take them for the
        // art of a field group
        for (n, pose) in found.iter().enumerate() {
            if placed[n].is_some() || pose.shadow || !free(pose, taken) || is_picture(pose) {
                continue;
            }
            if let Some((whole, at)) = self.own_pose_at_the_edge(pose, &rows[n], view) {
                taken |= pose.sprites;
                placed[n] = Some((self.placed(&whole, at, &rows[n], false), at));
                sources[n] = ArtSource::Held;
            }
        }
        for (n, pose) in found.iter().enumerate() {
            if placed[n].is_some() || pose.shadow || !free(pose, taken) || is_picture(pose) {
                continue;
            }
            // In a battle the sprites are also read as groups of the field: those are no field figure, and are
            // never taken for a picture of the field by its shape or as a part of it (an energy ball is as round
            // as a spaceship seen from far)
            if pose.field && self.conditions.battle {
                continue;
            }
            // Palettes 1 and 2 also produce a fighter group on the map. A teleport uses the
            // field group and hides alternate columns. The looser fighter test would mistake
            // sparse map objects with some solid areas for stripes.
            let fade = if field {
                pose.field && stats[n].stripy == FULL_PERMILLE
            } else {
                pose.fighter && stats[n].stripy >= STRIPY_PARTIAL
            };
            // A pose of the sprites of a colour variant (their tiles are the same, the key is
            // not: an effect's reads its colours) is the pose of the same shape
            let (found_pose, at, shaped) =
                match self.shaped(pose).filter(|&at| self.may_stand_for(at, pose)) {
                    Some(at) => (pose.clone(), at, true),
                    // Only a pose the capture would have left out is a part of another one: a fade-in's
                    // stripes or a sprite the screen's edge cuts. A whole pose that has no art (a spike
                    // of Porunga's shoulder) is missing, never drawn as some other fighter's piece
                    None if (pose.cut || fade) && stats[n].opaque >= partial::MIN_OPAQUE => {
                        // A figure of the field the screen's edge cuts, not a fade's stripes, is taken
                        // for a picture only when it can be no other
                        let found = if pose.cut && stats[n].stripy < STRIPY_PARTIAL {
                            self.cut_figure(pose, &rows[n], view)
                        } else {
                            self.holding(pose, &rows[n])
                        };
                        match found {
                            Some((held, at)) => (held, at, false),
                            None => continue,
                        }
                    }
                    None => continue,
                };
            taken |= pose.sprites;
            placed[n] = Some((self.placed(&found_pose, at, &rows[n], shaped), at));
            sources[n] = if shaped { ArtSource::Shaped } else { ArtSource::Held };
        }
        // A fighter thrown about is drawn upside down, whole or leaving the screen, and the HD art has few poses
        // seen so: in a session with stand-ins it is drawn from the art of the pose the right way up, turned
        if !field && !self.pack.stand_ins.is_empty() {
            for (n, pose) in found.iter().enumerate() {
                if placed[n].is_some() || !pose.fighter || !free(pose, taken) || is_picture(pose) {
                    continue;
                }
                if let Some((whole, at)) = self.upside_down_art(pose, &rows[n]) {
                    taken |= pose.sprites;
                    placed[n] = Some((whole, at));
                    sources[n] = ArtSource::Held;
                }
            }
        }
        // Art that cannot be loaded (a missing or unreadable file) draws nothing, and its sprites
        // are not hidden: they stay as the game draws them
        let wanted: Vec<(Pose, u32)> = placed
            .iter()
            .flatten()
            .filter(|(_, at)| *at != SHADOW && at & KEYED == 0)
            .cloned()
            .collect();
        self.prefetch(&std::collections::BTreeSet::new(), &wanted);
        let mut matches: Vec<(Pose, u32)> = Vec::new();
        for (n, slot) in placed.into_iter().enumerate() {
            if let Some((pose, at)) = slot {
                if at != SHADOW && at & KEYED == 0 && self.object(at).is_none() {
                    continue;
                }
                stats[n].matched = true;
                stats[n].recoloured = pose.recolour.is_some();
                if at != SHADOW && at & KEYED != 0 {
                    stats[n].source = sources[n];
                    let index = (at & !KEYED) as usize;
                    stats[n].variant = Some(self.pack.variants[index].file.clone());
                } else if at != SHADOW {
                    stats[n].source = sources[n];
                    stats[n].art = Some(real(at) as u32);
                    stats[n].variant = self.variant_file(at, &pose);
                }
                matches.push((pose, at));
            }
        }
        // The art of the layers draws under a fighter drawn as BG tiles that the art draws
        for (pose, _) in matches.iter().filter(|(pose, at)| pose.bg && *at != SHADOW) {
            for n in (0..pose.arr.len()).filter(|&n| pose.arr[n] != 0) {
                let (fx, fy) =
                    (pose.org.0 + (n % pose.w) as i32, pose.org.1 + (n / pose.w) as i32 - 1);
                let at = fy as usize * self.width + fx as usize;
                if let Some(pixel) = self.pixels.get_mut(at)
                    && pixel.bg.kind == bgart::Kind::Under
                {
                    pixel.bg.kind = bgart::Kind::Layer;
                }
            }
        }
        if self.tally_on {
            for (n, pose) in found.iter().enumerate() {
                if !stats[n].matched {
                    let shape = PoseShape {
                        key: pose.key,
                        fighter: pose.fighter,
                        field: pose.field,
                        shadow: pose.shadow,
                        fate: Fate::Missing,
                        w: pose.w,
                        h: pose.h,
                        arr: pose.arr.clone(),
                        rgba: pose.rgba.clone(),
                        org: pose.org,
                        palette: pose.palette,
                        row: rows[n],
                    };
                    self.dumps.push((n, shape));
                }
            }
        }
        // Pixels by what became of the sprite that shows them: art beats missing beats partial
        let mut masks = [[0_u128; 5]; 3];
        let mut drawn_by_any = 0_u128;
        for (pose, _) in &matches {
            drawn_by_any |= pose.sprites;
        }
        for (stat, (mask, kind)) in stats.iter().zip(&all_masks) {
            let kind = *kind as usize;
            let class =
                if stat.matched || (kind == Kind::Field as usize && mask & !drawn_by_any == 0) {
                    0
                } else if stat.opaque >= 40 && stat.stripy < STRIPY_PARTIAL {
                    1
                } else {
                    2
                };
            masks[kind][class] |= mask;
            masks[kind][3] |= mask;
            if stat.recoloured {
                masks[kind][4] |= mask;
            }
        }
        let width = self.width.max(1);
        let cut_without_art = found
            .iter()
            .zip(&stats)
            .filter(|(pose, stat)| {
                pose.field && (pose.cut || pose.at_vertical_edge()) && !stat.matched
            })
            .fold(0_u128, |all, (pose, _)| all | pose.sprites);
        for (at, pixel) in self.pixels.iter().enumerate().filter(|(_, p)| p.oam != crate::NO_OBJECT)
        {
            let bit = 1_u128 << pixel.oam;
            let mut any = [0_u128; 5];
            for (kind, mask) in masks.iter().enumerate() {
                if mask[3] & bit == 0 {
                    continue;
                }
                let counts = match kind {
                    0 => &mut self.stats.fighters,
                    1 => &mut self.stats.effects,
                    _ => &mut self.stats.field,
                };
                count_pixel(counts, mask, bit, pixel);
                for (all, one) in any.iter_mut().zip(mask) {
                    *all |= one;
                }
            }
            // A sprite no pose holds (the capture left groups of fewer than 40 pixels out: what is
            // left of an object cut by the view's edge) is left out too
            if (cut_without_art & bit != 0 || any[3] & bit == 0) && pixel.picture == NO_PICTURE {
                self.stats.sprites_cut += 1;
                continue;
            }
            let region = if view.in_margin((at % width) as i32) {
                &mut self.stats.sprites_margin
            } else {
                &mut self.stats.sprites_window
            };
            count_pixel(region, &any, bit, pixel);
        }
        self.pose_sprites = all_masks.iter().map(|&(mask, _)| mask).collect();
        self.stats.poses = stats;
        matches
    }

    /// Draws the art of the frame over `hd`, the picture of `frame` (the 1x frame with its
    /// sprites): the pictures, then the poses `found`. `x_offset` is where the window starts in
    /// the frame, `clip` the part of it the poses may draw on (left, top, right, bottom).
    pub(crate) fn compose(
        &mut self,
        hd: &mut crate::HdFrame,
        frame: &crate::Frame,
        found: &[(Pose, u32)],
        x_offset: i32,
        clip: (i32, i32, i32, i32),
    ) {
        let scale = self.scale;
        let hidden = found.iter().fold(0_u128, |all, (pose, _)| all | pose.sprites);
        self.repair_portraits();
        let ground_shadows = bgshadow::find(frame, &mut self.pixels);
        self.draw_backgrounds(hd, hidden, x_offset);
        if self.backgrounds_only {
            return;
        }
        let mut images = FxHashMap::default();
        let mut recoloured = std::collections::BTreeSet::new();
        let wanted_rows: std::collections::BTreeSet<(u32, u8)> = self
            .pixels
            .iter()
            .filter(|p| p.picture != NO_PICTURE)
            .map(|p| (p.picture, p.row))
            .collect();
        let wanted: std::collections::BTreeSet<u32> =
            wanted_rows.iter().map(|&(at, _)| at).collect();
        self.prefetch(&wanted, found);
        for (at, row) in wanted_rows {
            if let Some(image) = self.picture(at) {
                let made = self.picture_variant(at, row, Arc::clone(&image));
                if !Arc::ptr_eq(&made, &image) {
                    recoloured.insert((at, row));
                }
                images.insert((at, row), made);
            }
        }
        self.stats.picture_pixels =
            draw_pictures(&mut hd.rgba, scale, self.width, &self.pixels, &images);
        self.stats.picture_recoloured = if recoloured.is_empty() {
            0
        } else {
            let drawn = |p: &&ArtPixel| p.picture != NO_PICTURE;
            self.pixels
                .iter()
                .filter(drawn)
                .filter(|p| recoloured.contains(&(p.picture, p.row)))
                .count() as u64
        };
        // The shadows go under the fighters
        let shadows: Vec<&Pose> =
            found.iter().filter(|(_, at)| *at == SHADOW).map(|(pose, _)| pose).collect();
        let others = found
            .iter()
            .filter(|(_, at)| *at != SHADOW)
            .fold(0_u128, |all, (pose, _)| all | pose.sprites);
        draw_shadows(&mut hd.rgba, scale, frame, &self.pixels, &shadows, others, x_offset, clip);
        bgshadow::draw(&mut hd.rgba, scale, frame, &self.pixels, &ground_shadows, others, clip);
        let mut placed: Vec<Placed<'_>> = Vec::new();
        // The poses a pose variant replaces: drawn by the variant, after the others
        let mut replaced: Vec<(&Pose, Arc<Image>, i32)> = Vec::new();
        for (pose, at) in found.iter().filter(|(_, at)| *at != SHADOW) {
            if at & KEYED != 0 {
                if let Some((image, margin)) = self.keyed_image((at & !KEYED) as usize, pose) {
                    replaced.push((pose, image, margin));
                }
                continue;
            }
            if let Some((image, margin)) = self.pose_variant(*at, pose) {
                replaced.push((pose, image, margin));
                continue;
            }
            // A stand-in is another pose than the sprites': drawn whole, as a variant is
            if at & STAND_IN != 0 {
                if let Some(image) = self.object(*at) {
                    replaced.push((pose, image, 0));
                }
                continue;
            }
            let luma = self.pack.art.objects()[real(*at)].luma;
            if let Some(image) = self.object(*at) {
                let image = match &pose.recolour {
                    Some(variant) => self.object_variant(pose, *at, image, variant),
                    None => image,
                };
                placed.push((pose, image, luma));
            }
        }
        let measure = self.measure;
        let drawn = draw_objects(
            &mut hd.rgba,
            scale,
            frame,
            &self.pixels,
            &placed,
            x_offset,
            clip,
            measure,
        );
        // A portrait that shares its palette with other sprites is drawn from its picture, not from the
        // art of the cluster the exact pass matched
        let portraits = self.portraits_in_clusters(&placed);
        if portraits != 0 {
            draw::draw_pictures_where(
                &mut hd.rgba,
                scale,
                self.width,
                &self.pixels,
                &images,
                |p| p.oam != crate::NO_OBJECT && portraits >> (p.oam & 127) & 1 != 0,
            );
        }
        let under = shadows.iter().fold(0_u128, |all, pose| all | pose.sprites);
        for (pose, image, margin) in &replaced {
            let x_offset = if pose.bg { 0 } else { x_offset };
            let origin = (pose.org.0 + x_offset - margin, pose.org.1 + ROW_OF_CAPTURE - margin);
            // (a variant's figure may reach past the original's, over its ground shadow: the shadows
            // are under the fighters, so the variant covers them as its own sprites)
            let sprites = (pose.sprites & !pose.excluded) | under;
            draw_variant(&mut hd.rgba, scale, frame, &self.pixels, sprites, image, origin, clip);
        }
        if measure {
            self.stats.drawn = placed
                .iter()
                .zip(drawn)
                .map(|(&(pose, _, luma), drawn)| DrawnPose {
                    key: pose.key,
                    fighter: pose.fighter,
                    field: pose.field,
                    luma,
                    drawn,
                })
                .collect();
        }
    }

    /// The sprites of the portraits that a cluster of the poses `placed` took with it: a cluster drawn from the art
    /// made for its exact pixels (or for their mirror image) in which the pixels of a picture are more than half of
    /// what its sprites show, and not all of it (the rest is another sprite of the same palette, such as a speed line
    /// beside a portrait). The cluster's art draws a face of its own over the portrait, one for each phase of the
    /// effect, so the portrait is drawn again from its picture, as it is in every other frame. A cluster that is all
    /// portrait is a figure of the field drawn whole from its art, and is left as it is.
    fn portraits_in_clusters(&self, placed: &[Placed<'_>]) -> u128 {
        let exact = |sprites: u128, org: (i32, i32)| {
            self.stats.poses.iter().any(|stat| {
                stat.matched
                    && matches!(stat.source, ArtSource::Exact | ArtSource::Mirror)
                    && stat.sprites == sprites
                    && stat.org == org
            })
        };
        let clusters: Vec<u128> = placed
            .iter()
            .map(|(pose, ..)| (pose.sprites & !pose.excluded, pose.org))
            .filter(|&(sprites, org)| sprites != 0 && exact(sprites, org))
            .map(|(sprites, _)| sprites)
            .collect();
        if clusters.is_empty() || self.pixels.iter().all(|p| p.picture == NO_PICTURE) {
            return 0;
        }
        let (mut shown, mut pictured) = ([0_u32; 128], [0_u32; 128]);
        for pixel in self.pixels.iter().filter(|p| p.oam != crate::NO_OBJECT) {
            let at = usize::from(pixel.oam) & 127;
            shown[at] += 1;
            pictured[at] += u32::from(pixel.picture != NO_PICTURE);
        }
        let count = |counts: &[u32; 128], sprites: u128| -> u32 {
            (0..128).filter(|&at| sprites >> at & 1 != 0).map(|at| counts[at]).sum()
        };
        clusters
            .into_iter()
            .filter(|&sprites| {
                let (all, own) = (count(&shown, sprites), count(&pictured, sprites));
                own * 2 > all && own < all
            })
            .fold(0, |all, sprites| all | sprites)
    }

    /// Draws the art of the background layers over `hd`, where the original showed a layer, the
    /// backdrop or an object that an HD pose hides (`hidden`), and counts the pixels of battle
    /// backgrounds and the ones drawn.
    fn draw_backgrounds(&mut self, hd: &mut crate::HdFrame, hidden: u128, x_offset: i32) {
        self.stats.bg_pixels = self.pixels.iter().filter(|p| p.bg.battle).count() as u64;
        let slots = self.lookup.bg_slots.clone();
        if slots.is_empty() || self.tally_on {
            return;
        }
        let images: Vec<Option<Arc<BgImage>>> = slots
            .iter()
            .enumerate()
            .map(|(j, slot)| {
                if slot.is_plane() {
                    None
                } else if slot.field {
                    self.field_image(slot, j)
                } else {
                    self.bg_image(slot)
                }
            })
            .collect();
        if let Some(j) = slots.iter().position(Slot::is_plane)
            && let Some(plane) = self.plane.take()
        {
            let entry = slots[j].entry;
            let replaces = entry & CLOSE_UP_ENTRY != 0;
            let art = if replaces {
                self.close_up_art((entry & !CLOSE_UP_ENTRY) as usize, &plane.vram)
            } else {
                self.plane_art(entry)
            };
            if let Some(art) = art {
                draw::draw_plane(
                    &mut hd.rgba,
                    self.scale,
                    self.width,
                    &self.pixels,
                    &draw::PlaneDraw {
                        frame: &plane,
                        cgram: &self.cgram,
                        art: &art,
                        replaces,
                        x_offset,
                        slot: j,
                        hidden,
                    },
                );
            }
            self.plane = Some(plane);
        }
        let fills: Vec<bool> = slots.iter().map(|slot| slot.fill).collect();
        let colourings = self.colourings(&images, hidden);
        self.stats.bg_art = draw::draw_backgrounds(
            &mut hd.rgba,
            self.scale,
            self.width,
            &self.pixels,
            &images,
            &colourings,
            &fills,
            hidden,
        );
    }

    /// How the colours of each slot's art are transferred to the frame's (see [`crate::transfer`]). A table transfer of a
    /// whole picture is applied to the picture's own colours, once each (see [`Colours`]), the picture numbered once
    /// (`numbered`); a fade, a tiled art and a picture with too many colours are applied to each colour as it is drawn.
    /// With `transfer_cache` off every table transfer is applied so: the reference `bench-hd --check` compares with.
    fn colourings(&mut self, images: &[Option<Arc<BgImage>>], hidden: u128) -> Vec<Colouring> {
        let mut colourings = Vec::with_capacity(images.len());
        for (slot, image) in images.iter().enumerate() {
            let Some(image) = image else {
                colourings.push(Colouring::Same);
                continue;
            };
            let pairs = draw::pairs_of(image, slot, &self.pixels, hidden);
            if pairs.is_identity() {
                colourings.push(Colouring::Same);
                continue;
            }
            let transfer = pairs.transfer();
            let numbered = match &transfer {
                Transfer::Table(_) if self.transfer_cache => self.numbered_colours(image),
                _ => None,
            };
            colourings.push(match numbered {
                Some(colours) => {
                    let transferred = colours.transferred(&transfer);
                    Colouring::Numbered { colours, transferred }
                }
                None => Colouring::Each(transfer),
            });
        }
        colourings
    }

    /// The colours of a picture of a layer's art, numbered (see [`Colours`]): `None` for a tiled art and for a picture
    /// with too many colours. The last pictures numbered are kept, so a picture is numbered once while it is drawn.
    fn numbered_colours(&mut self, image: &Arc<BgImage>) -> Option<Arc<Colours>> {
        if let Some((_, colours)) =
            self.numbered.iter().find(|(source, _)| Arc::ptr_eq(source, image))
        {
            return colours.clone();
        }
        let colours = match &image.art {
            BgArt::Whole(art) => Colours::of(art).map(Arc::new),
            BgArt::Tiled(_) => None,
        };
        if self.numbered.len() >= NUMBERED_PICTURES {
            self.numbered.remove(0);
        }
        self.numbered.push((Arc::clone(image), colours.clone()));
        colours
    }

    /// Numbers the layers' art by its colours (`on`, the default), or applies each table transfer to each colour as it
    /// is drawn (off: the reference that `bench-hd --check` compares with; the pictures are the same).
    pub(crate) fn set_transfer_cache(&mut self, on: bool) {
        self.transfer_cache = on;
        self.numbered.clear();
    }

    /// Picture `at` in the colours of CGRAM row `row` (see [`ArtPixel::row`]) when the picture was
    /// made for other colours: its art recoloured, or `image` itself.
    fn picture_variant(&mut self, at: u32, row: u8, image: Arc<Image>) -> Arc<Image> {
        let base = usize::from(row) * 16;
        let Some(words) = self.cgram.get(base..base + 16) else { return image };
        let colours: [[u8; 3]; 16] = std::array::from_fn(|n| poses::rgb555(words[n]));
        let palette = self.pack.art.pictures()[at as usize].palette;
        self.variant((true, at, 0), image, &palette, &colours)
    }

    /// Object `at` drawn for `pose` in the colours of `variant`: recoloured from the palette it
    /// was made for, or from the palette its art has when the pose says which index is which.
    fn object_variant(
        &mut self,
        pose: &Pose,
        at: u32,
        image: Arc<Image>,
        variant: &recolour::Variant,
    ) -> Arc<Image> {
        let object = &self.pack.art.objects()[real(at)];
        if !variant.derive {
            let palette = object.palette;
            return self.variant((false, at, 0), image, &palette, &variant.row);
        }
        if let Some(found) = self.variants.get(&(false, at, pose.key, variant.row)) {
            return Arc::clone(found);
        }
        let palette = recolour::derive_palette(&image, &pose.arr, pose.w, pose.h, self.scale);
        self.variant((false, at, pose.key), image, &palette, &variant.row)
    }

    /// The art `image` (of picture or object `key.1`, made for `palette`) in the colours `row`,
    /// kept while the pictures that need it are drawn.
    fn variant(
        &mut self,
        key: (bool, u32, u64),
        image: Arc<Image>,
        palette: &Palette,
        row: &[[u8; 3]; 16],
    ) -> Arc<Image> {
        let key = (key.0, key.1, key.2, *row);
        if let Some(found) = self.variants.get(&key) {
            return Arc::clone(found);
        }
        if !recolour::differs(palette, row) {
            return image;
        }
        let made = Arc::new(recolour::recolour(&image, palette, row));
        if self.variant_bytes > VARIANT_BYTES {
            self.variants.clear();
            self.variant_bytes = 0;
        }
        self.variant_bytes += made.rgba.len();
        self.variants.insert(key, Arc::clone(&made));
        made
    }

    /// Loads the art a frame needs and the cache lacks, all at once on the thread pool: the first
    /// sight of a pose costs the decoding of its file, and a frame can bring several.
    fn prefetch(&mut self, pictures: &std::collections::BTreeSet<u32>, found: &[(Pose, u32)]) {
        let new_pictures: Vec<u32> =
            pictures.iter().copied().filter(|at| !self.pictures.contains_key(at)).collect();
        let new_objects: std::collections::BTreeSet<u32> = found
            .iter()
            .map(|(_, at)| *at)
            .filter(|at| *at != SHADOW && at & KEYED == 0 && !self.objects.contains_key(at))
            .collect();
        if new_pictures.len() + new_objects.len() < 2 {
            return;
        }
        let (loaded_pictures, loaded_objects): (Vec<_>, Vec<_>) = rayon::join(
            || new_pictures.par_iter().map(|&at| (at, self.load_picture(at))).collect(),
            || {
                new_objects
                    .iter()
                    .copied()
                    .collect::<Vec<u32>>()
                    .par_iter()
                    .map(|&at| (at, self.load_object(at)))
                    .collect()
            },
        );
        for (at, image) in loaded_pictures {
            self.pictures.insert(at, image);
        }
        for (at, image) in loaded_objects {
            self.remember_object(at, image);
        }
    }

    fn load_picture(&self, at: u32) -> Option<Arc<Image>> {
        let side = 32 * self.scale;
        self.load(&self.pack.art.pictures()[at as usize].art, side, side)
    }

    fn load_object(&self, at: u32) -> Option<Arc<Image>> {
        let object = &self.pack.art.objects()[real(at)];
        let (w, h) =
            (usize::from(object.width) * self.scale, usize::from(object.height) * self.scale);
        let image = self.load(&object.art, w, h)?;
        if at & (MIRROR | FLIP) == 0 {
            return Some(image);
        }
        Some(Arc::new(turned((*image).clone(), at)))
    }

    /// The picture of a pose variant of `object` at the scale, mirrored when the pose faces the other way (as the object's own
    /// picture is). The file must be the object's picture grown by the margin, four art pixels to a game pixel: a file that is
    /// missing or of another size is not drawn, and the log says why.
    fn load_variant(
        &self,
        variant: &PoseVariant,
        object: &crate::art_index::Object,
        at: u32,
    ) -> Option<Arc<Image>> {
        let size = (usize::from(object.width), usize::from(object.height));
        self.load_boxed(variant, size, at)
    }

    /// The picture of a variant over a box of `size` game pixels, as [`ArtState::load_variant`] reads it.
    fn load_boxed(
        &self,
        variant: &PoseVariant,
        size: (usize, usize),
        at: u32,
    ) -> Option<Arc<Image>> {
        let margin = variant.margin as usize;
        let (w, h) = (size.0 + 2 * margin, size.1 + 2 * margin);
        let refused = |reason: String| {
            log::warn!(
                "the pose variant {} of {} is not drawn: {reason}",
                variant.file,
                variant.art
            );
        };
        let bytes = match std::fs::read(self.pack.dir.join(&variant.file)) {
            Ok(bytes) => bytes,
            Err(error) => {
                refused(error.to_string());
                return None;
            }
        };
        let (pw, ph, rgba) = match crate::png::read_rgba(&bytes) {
            Ok(picture) => picture,
            Err(error) => {
                refused(error);
                return None;
            }
        };
        if (pw as usize, ph as usize) != (w * 4, h * 4) {
            refused(format!("it is {pw} x {ph} pixels, not {} x {}", w * 4, h * 4));
            return None;
        }
        let picture = Image::new(pw as usize, ph as usize, rgba);
        let image = resample::resize(&picture, w * self.scale, h * self.scale);
        Some(Arc::new(turned(image, at)))
    }

    /// The pose the packs draw `pose` as, when they name it (`[[pose_stand_in]]`), facing the way `pose` faces:
    /// of the entries with a condition that holds (`conditional`), or of those without one.
    fn stand_in(&self, pose: &Pose, conditional: bool) -> Option<resolve::PoseRef> {
        if self.pack.stand_ins.is_empty() || pose.field {
            return None;
        }
        let mirror = pose.mirror_key();
        let middle = self.width as i32 / 2;
        self.pack.stand_ins.iter().find_map(|entry| {
            let wanted = match entry.when {
                Some(when) => conditional && self.conditions.holds(when, pose, middle),
                None => !conditional,
            };
            if !wanted {
                return None;
            }
            let (key, other) = if pose.key == entry.key {
                (entry.draw, entry.as_mirrored)
            } else if mirror == Some(entry.key) {
                (entry.as_mirrored, entry.draw)
            } else {
                return None;
            };
            Some(resolve::PoseRef { key, mirror: Some(other), field: false })
        })
    }

    /// Whether the data packs have a drawing of their own for the art of `pose` under a condition that holds: it
    /// comes before a stand-in, which is for a unit with no drawing of the pose. Which poses have one depends on the
    /// HD pack: a newer one holds more of them.
    fn drawn_itself(&self, pose: &Pose, row: &[[u8; 3]; 16]) -> bool {
        let unit = self.unit_for(pose, row);
        let (Some(at), _) = self.exact_art(pose, row, unit.as_ref()) else {
            return false;
        };
        let id = &self.pack.art.objects()[at as usize].id;
        self.chosen_variant(&self.pack.variants, id, pose)
            .is_some_and(|n| self.pack.variants[n].when != ssd_mod::pose::Condition::Always)
    }

    /// The art of the stand-in of `pose` and the pose to draw it as: the whole object, its bottom edge on the bottom
    /// edge of `pose` and its middle on the middle of `pose`.
    fn stand_in_for(
        &self,
        pose: &Pose,
        row: &[[u8; 3]; 16],
        conditional: bool,
    ) -> Option<(Pose, u32)> {
        let wanted = self.stand_in(pose, conditional)?;
        let resolver = self.resolver();
        let unit = resolver.unit_for(&wanted, row);
        let (at, mirrored) = resolver.exact_art(&wanted, row, unit.as_ref());
        let at = at?;
        let object = &self.pack.art.objects()[at as usize];
        let offset = (
            (i32::from(object.width) - pose.w as i32) / 2,
            i32::from(object.height) - pose.h as i32,
        );
        let whole = self.placed(&self.whole_pose(pose, at, offset), at, row, false);
        Some((whole, at | STAND_IN | if mirrored { MIRROR } else { 0 }))
    }

    /// The art of `pose` seen upside down: of the pose it is when turned the right way up, or of the one it is a
    /// part of, drawn turned.
    fn upside_down_art(&mut self, pose: &Pose, row: &[[u8; 3]; 16]) -> Option<(Pose, u32)> {
        // (the menus' sprites below the battle's picture are no part of the fighter)
        let bottom = pose.org.1 + pose.h as i32 >= BATTLE_BOTTOM_CUT;
        let pose = &if bottom { above(pose, BATTLE_BOTTOM_CUT)? } else { pose.clone() };
        let arr: Vec<u8> = pose.arr.chunks(pose.w).rev().flatten().copied().collect();
        let key = resolve::pose_key(&arr, pose.w, pose.h);
        let turned = Pose { key, arr, ..pose.clone() };
        let unit = self.unit_for(&turned, row);
        let (at, mirrored, whole) = match self.exact_art(&turned, row, unit.as_ref()) {
            (Some(at), mirrored) => (at, mirrored, self.placed(pose, at, row, false)),
            (None, _) => {
                let (held, at) = self.holding(&turned, row)?;
                // Where the whole pose lies once turned back: as many lines below `pose` as it had above it
                let above = turned.org.1 - held.org.1;
                let org = (held.org.0, pose.org.1 + pose.h as i32 - held.h as i32 + above);
                (at, false, self.placed(&Pose { org, ..held }, at, row, false))
            }
        };
        let mirrored = if mirrored { MIRROR } else { 0 };
        Some((whole, at | STAND_IN | FLIP | mirrored))
    }

    /// The picture of the pose variant the pack gives the object `at` while the conditions of the frame hold for the pose
    /// `pose` that shows it, and its margin
    /// in game pixels: of the object's variants that hold, one for a specific condition before an `always` one
    /// ([`ssd_mod::pose::drawn`]). A data pack's variants ([`Pack::variants`]) come before the pack's own bigger art
    /// ([`Pack::pose_art`]): the own art is drawn only where no data pack's variant of the object holds, or its picture is not
    /// drawn (see [`ArtState::load_variant`]). `None` when no variant holds for the object, or no picture is drawn: the object
    /// is then drawn as it is.
    /// The art made for the field pose `pose`, and whether it is drawn mirrored, when the data packs redraw it for the
    /// one who leads (`leader N`).
    fn leaders_figure(&self, pose: &Pose, row: &[[u8; 3]; 16]) -> Option<(u32, bool)> {
        self.conditions.leader?;
        let unit = self.unit_for(pose, row);
        let (at, mirrored) = self.exact_art(pose, row, unit.as_ref());
        let at = at?;
        let id = &self.pack.art.objects()[at as usize].id;
        let index = self.chosen_variant(&self.pack.variants, id, pose)?;
        matches!(self.pack.variants[index].when, ssd_mod::pose::Condition::Leader(_))
            .then_some((at, mirrored))
    }

    /// The data packs' variant that names `pose` by its key and holds, when its picture can be drawn over it.
    fn keyed_variant(&mut self, pose: &Pose) -> Option<u32> {
        let index = self.chosen_variant(&self.pack.variants, &keyed_name(pose.key), pose)?;
        self.keyed_image(index, pose)?;
        u32::try_from(index).ok()
    }

    /// The picture of the data packs' variant `index` over the box of `pose`, and its margin.
    fn keyed_image(&mut self, index: usize, pose: &Pose) -> Option<(Arc<Image>, i32)> {
        let pack = Arc::clone(&self.pack);
        let variant = &pack.variants[index];
        let loaded = match self.pose_images.get(&(index, KEYED)) {
            Some(loaded) => loaded.clone(),
            None => {
                let loaded = self.load_boxed(variant, (pose.w, pose.h), 0);
                self.pose_images.insert((index, KEYED), loaded.clone());
                loaded
            }
        };
        loaded.map(|image| (image, variant.margin as i32))
    }

    fn pose_variant(&mut self, at: u32, pose: &Pose) -> Option<(Arc<Image>, i32)> {
        let pack = Arc::clone(&self.pack);
        let object = &pack.art.objects()[real(at)];
        let turn = at & (MIRROR | FLIP);
        // The variants are numbered: the data packs' first, then the pack's own
        let own = pack.variants.len();
        for (variants, first) in [(&pack.variants, 0), (&pack.pose_art, own)] {
            let Some(index) = self.chosen_variant(variants, &object.id, pose) else {
                continue;
            };
            let variant = &variants[index];
            let margin = variant.margin as i32;
            let loaded = match self.pose_images.get(&(first + index, turn)) {
                Some(loaded) => loaded.clone(),
                None => {
                    let loaded = self.load_variant(variant, object, turn);
                    self.pose_images.insert((first + index, turn), loaded.clone());
                    loaded
                }
            };
            if let Some(image) = loaded {
                return Some((image, margin));
            }
        }
        None
    }

    /// The variant of `variants` that draws the object `id` for `pose` under the frame's conditions; with none for the
    /// units on screen, the one of the form a unit has just left ([`Conditions::before_the_change`]).
    fn chosen_variant(&self, variants: &[PoseVariant], id: &str, pose: &Pose) -> Option<usize> {
        let chosen = |conditions: Conditions| {
            let holding: Vec<usize> = (0..variants.len())
                .filter(|&index| {
                    let variant = &variants[index];
                    variant.art == id && conditions.holds(variant.when, pose, self.width as i32 / 2)
                })
                .collect();
            let drawn = ssd_mod::pose::drawn(holding.iter().map(|&index| variants[index].when))?;
            Some(holding[drawn])
        };
        chosen(self.conditions).or_else(|| chosen(self.conditions.before_the_change()?))
    }

    /// The file of the variant [`ArtState::pose_variant`] draws for `pose` from object `at` (a data pack's before the
    /// pack's own), without reading it.
    fn variant_file(&self, at: u32, pose: &Pose) -> Option<String> {
        let id = &self.pack.art.objects()[real(at)].id;
        [&self.pack.variants, &self.pack.pose_art].into_iter().find_map(|variants| {
            self.chosen_variant(variants, id, pose).map(|index| variants[index].file.clone())
        })
    }

    /// Keeps `image` as the art of object `at`, the least recently used one making room.
    fn remember_object(&mut self, at: u32, image: Option<Arc<Image>>) {
        if self.recent.len() >= OBJECT_CACHE
            && let Some(oldest) = self.recent.pop_front()
        {
            self.objects.remove(&oldest);
        }
        self.recent.push_back(at);
        self.objects.insert(at, image);
    }

    /// The unit of the fighter `pose` and the art the packs give it, when they give it any.
    fn art_of_the_unit(&self, pose: &Pose) -> Option<(u8, std::collections::HashSet<&str>)> {
        if !pose.fighter || pose.bg || pose.field {
            return None;
        }
        let unit = (*self.conditions.units.get(usize::from(pose.palette))?)?;
        let own = ssd_mod::pose::Condition::Unit(unit);
        let drawn: std::collections::HashSet<&str> =
            self.pack.variants.iter().filter(|v| v.when == own).map(|v| v.art.as_str()).collect();
        (!drawn.is_empty()).then_some((unit, drawn))
    }

    /// Whether the art `at` may stand for `pose` when it is not the art made for its pixels: a fighter whose unit has
    /// art of its own is never drawn as anyone else (a fade's stripes fit into many poses).
    fn may_stand_for(&self, at: u32, pose: &Pose) -> bool {
        self.art_of_the_unit(pose).is_none_or(|(_, drawn)| {
            drawn.contains(self.pack.art.objects()[at as usize].id.as_str())
        })
    }

    /// The pose of the index that holds the partial `pose` (see [`partial::containing`]),
    /// as the pose to draw: the holding pose's silhouette placed where the partial one's pixels
    /// fall on it, with the art's object index. The answer is kept by the partial pose's key.
    fn holding(&mut self, pose: &Pose, row: &[[u8; 3]; 16]) -> Option<(Pose, u32)> {
        let unit = self.art_of_the_unit(pose).map(|(unit, _)| unit);
        let memo = (pose.key, pose.field, unit);
        let found = match self.partials.get(&memo) {
            Some(found) => *found,
            None => {
                // A fade's stripes span the figure they are cut from: for a unit with art of its own, the pose
                // that holds them has about their box, never a much bigger one (a close-up whose two hands hold them)
                let fade = stripy_permille(pose) >= STRIPY_PARTIAL;
                let fits = |object: &crate::art_index::Object| {
                    !fade
                        || usize::from(object.width) <= pose.w * 5 / 4 + FADE_SLACK
                            && usize::from(object.height) <= pose.h * 5 / 4 + FADE_SLACK
                };
                let found = match self.art_of_the_unit(pose) {
                    Some((_, drawn)) => either_facing(&self.pack.art, pose, |seen, _| {
                        partial::containing_among(&self.pack.art, row, seen, |object| {
                            drawn.contains(object.id.as_str()) && fits(object)
                        })
                    })
                    // (the closest drawing is within a few pixels of the pose's box: never a much bigger one)
                    .or_else(|| closest_stripes(&self.pack.art, pose, &drawn)),
                    None if pose.field && fade => {
                        partial::containing_among(&self.pack.art, row, pose, fits)
                    }
                    None => partial::containing(&self.pack.art, row, pose),
                };
                if self.partials.len() >= PARTIAL_CACHE {
                    self.partials.clear();
                }
                self.partials.insert(memo, found);
                found
            }
        };
        let (at, dx, dy) = found?;
        // (a unit with art of its own is looked for among its own drawings alone)
        let at = if unit.is_none() { self.as_the_whole_pose(at, row) } else { at };
        let object = &self.pack.art.objects()[real(at)];
        // A sprite the screen's edge cuts shows a good part of its pose: a few pixels that fit
        // into some big art (a speed line's end) are not a piece of it
        if stripy_permille(pose) < STRIPY_PARTIAL {
            let shown = pose.arr.iter().filter(|&&c| c != 0).count() as u32;
            if shown * 100 < object.opaque() * CUT_MIN_SHARE {
                return None;
            }
        }
        Some((self.whole_pose(pose, at, (dx, dy)), at))
    }

    /// The art that draws the field pose `pose`, of which `at` is the art made for its pixels, and whether it is mirrored:
    /// a picture made apart ([`APART`]) gives way to the drawing of the figure's own set for the other step of its walk,
    /// when the pose has the mirrored silhouette of that one. The two steps would else be drawn in two styles in turn.
    fn figures_own_art(&self, at: u32, pose: &Pose, row: &[[u8; 3]; 16]) -> (Option<u32>, bool) {
        let apart = self.pack.art.objects()[at as usize].id.starts_with(APART);
        if !apart || self.variant_file(at, pose).is_some() {
            return (Some(at), false);
        }
        let whole = self.as_the_whole_pose(at, row);
        (Some(real(whole) as u32), whole & MIRROR != 0)
    }

    /// When a map object scrolls off the bottom, the game stops placing its lower tiles.
    /// Keep the full drawing instead of switching to a separate drawing of the remaining rows.
    fn field_figure_at_bottom(
        &self,
        pose: &Pose,
        at: u32,
        row: &[[u8; 3]; 16],
    ) -> Option<(Pose, u32)> {
        if !pose.field
            || self.field_frame != Some(true)
            || pose.org.1 + poses::ROW_OF_CAPTURE + (pose.h as i32) < self.height as i32
            || !self.pack.art.objects()[at as usize].id.starts_with(APART)
        {
            return None;
        }
        let (whole, left) = partial::top_of_figure(&self.pack.art, row, pose)?;
        Some((self.whole_pose(pose, whole, (left, 0)), whole))
    }

    /// The object that draws the whole pose object `at` was made for, as [`ArtState::exact_art`] chooses it (with
    /// [`MIRROR`] when it was made for the pose facing the other way): a pose can have several drawings, and a
    /// fighter that fades in, whole in one frame and in stripes in the next, is drawn from one of them.
    fn as_the_whole_pose(&self, at: u32, row: &[[u8; 3]; 16]) -> u32 {
        let index = &self.pack.art;
        let object = &index.objects()[at as usize];
        let (w, h) = (usize::from(object.width), usize::from(object.height));
        let mirrors = |other: &crate::art_index::Object| {
            (0..w * h)
                .all(|n| other.opaque_at(n % w, n / w) == object.opaque_at(w - 1 - n % w, n / w))
        };
        // The index has no key of the mirrored pose: it is the one of the same colours and the mirrored silhouette
        // (a silhouette that is its own mirror image, as a plain block, says nothing of what is in it)
        let mirror = index
            .objects_shaped(object.width, object.height, object.opaque())
            .iter()
            .map(|&other| &index.objects()[other as usize])
            .filter(|_| object.palette.mask != 0 && !mirrors(object))
            .find(|other| {
                other.field() == object.field() && other.palette == object.palette && mirrors(other)
            })
            .map(|other| other.key);
        let pose = resolve::PoseRef { key: object.key, mirror, field: object.field() };
        let resolver = self.resolver();
        let unit = resolver.unit_for(&pose, row);
        match resolver.exact_art(&pose, row, unit.as_ref()) {
            (Some(whole), mirrored) => whole | if mirrored { MIRROR } else { 0 },
            (None, _) => at,
        }
    }

    /// For a fighter whose unit the packs give variants (`unit N`), that crosses a side of `view` or the top or bottom of
    /// the battle's picture: the pose it is cut from, among the objects with a variant of that unit, every pixel the fighter
    /// lacks being past that edge.
    fn own_pose_at_the_edge(
        &mut self,
        pose: &Pose,
        row: &[[u8; 3]; 16],
        view: &poses::View,
    ) -> Option<(Pose, u32)> {
        if !pose.fighter || pose.bg || pose.field {
            return None;
        }
        let unit = (*self.conditions.units.get(usize::from(pose.palette))?)?;
        let own = ssd_mod::pose::Condition::Unit(unit);
        let past = |x: i32| x < view.left || x >= view.right;
        let side = past(pose.org.0 - 1) || past(pose.org.0 + pose.w as i32);
        let top = pose.org.1 <= BATTLE_TOP_CUT;
        let bottom = pose.org.1 + pose.h as i32 >= BATTLE_BOTTOM_CUT;
        if !(side || top || bottom) {
            return None;
        }
        // The sprites of the menus below can be read as part of a falling fighter: they are not looked for
        let shown = if bottom { above(pose, BATTLE_BOTTOM_CUT)? } else { pose.clone() };
        let memo = (pose.key, own, pose.org);
        let found = match self.own_cuts.get(&memo) {
            Some(found) => *found,
            None => {
                let drawn: std::collections::HashSet<&str> = self
                    .pack
                    .variants
                    .iter()
                    .filter(|v| v.when == own)
                    .map(|v| v.art.as_str())
                    .collect();
                let enough =
                    shown.arr.iter().filter(|&&c| c != 0).count() >= partial::MIN_OPAQUE as usize;
                let found = if enough && !drawn.is_empty() {
                    either_facing(&self.pack.art, &shown, |seen, mirrored| {
                        partial::covered(
                            &self.pack.art,
                            row,
                            seen,
                            OWN_CUT_MIN_SHARE,
                            |object| drawn.contains(object.id.as_str()),
                            |x, y| {
                                let x = if mirrored { seen.w as i32 - 1 - x } else { x };
                                past(shown.org.0 + x)
                                    || top && shown.org.1 + y < pose.org.1
                                    || bottom && shown.org.1 + y >= BATTLE_BOTTOM_CUT
                            },
                        )
                    })
                } else {
                    None
                };
                if self.own_cuts.len() >= PARTIAL_CACHE {
                    self.own_cuts.clear();
                }
                self.own_cuts.insert(memo, found);
                found
            }
        };
        let (at, dx, dy) = found?;
        Some((self.whole_pose(&shown, at, (dx, dy)), at))
    }

    /// The pose of the index that the field figure `pose`, cut by an edge of `view` or of the
    /// picture, is a part of (see [`partial::cut`]): `None`, and the game's own pixels, when no
    /// pose is certainly it.
    fn cut_figure(
        &mut self,
        pose: &Pose,
        row: &[[u8; 3]; 16],
        view: &poses::View,
    ) -> Option<(Pose, u32)> {
        // (where the pose stands decides what is past the edge)
        let memo = (pose.key, pose.org);
        let found = match self.cut_figures.get(&memo) {
            Some(found) => *found,
            None => {
                let found = partial::cut(&self.pack.art, row, pose, CUT_MIN_SHARE, |x, y| {
                    past_the_edge(pose, view, x, y)
                });
                if self.cut_figures.len() >= PARTIAL_CACHE {
                    self.cut_figures.clear();
                }
                self.cut_figures.insert(memo, found);
                found
            }
        };
        let (at, dx, dy) = found?;
        let at = self.as_the_whole_pose(at, row);
        Some((self.whole_pose(pose, at, (dx, dy)), at))
    }

    /// The pose of object `at` (mirrored when `at` says so) placed so that `pose`'s top-left pixel falls on its pixel
    /// `(dx, dy)`.
    fn whole_pose(&self, pose: &Pose, at: u32, (dx, dy): (i32, i32)) -> Pose {
        let object = &self.pack.art.objects()[real(at)];
        let (w, h) = (usize::from(object.width), usize::from(object.height));
        let mirrored = at & MIRROR != 0;
        let column = |x: usize| if mirrored { w - 1 - x } else { x };
        let arr = (0..h * w).map(|n| u8::from(object.opaque_at(column(n % w), n / w))).collect();
        Pose { arr, w, h, org: (pose.org.0 - dx, pose.org.1 - dy), ..pose.clone() }
    }

    /// `pose` as drawn from object `at`: with the colours of `row` when the art was made for
    /// another palette (see [`ArtState::variant_row`]).
    fn placed(&self, pose: &Pose, at: u32, row: &[[u8; 3]; 16], shaped: bool) -> Pose {
        let mut placed = pose.clone();
        placed.recolour = self.variant_row(at, row, shaped);
        placed
    }

    /// The colours to draw object `at` in when it was made for a palette other than `row`.
    /// `shaped`: the object was found by its shape, not its key, so its colours are not known to
    /// differ and its palette may be unknown (it is then read from the pose).
    fn variant_row(&self, at: u32, row: &[[u8; 3]; 16], shaped: bool) -> Option<recolour::Variant> {
        let object = &self.pack.art.objects()[real(at)];
        if object.luma {
            return None;
        }
        let derive = object.palette.mask == 0;
        let variant = recolour::Variant { row: *row, derive };
        if derive {
            shaped.then_some(variant)
        } else {
            recolour::differs(&object.palette, row).then_some(variant)
        }
    }

    /// The object of the index with the silhouette of `pose` (the same box and the same opaque
    /// pixels), when the pose is one a palette variant could be: big enough, of several
    /// colours, and not a plain block. The answer is kept by the pose's key.
    fn shaped(&mut self, pose: &Pose) -> Option<u32> {
        let memo = pose.key ^ if pose.field { 0x5EED_F1E1_D000_0000 } else { 0 };
        if let Some(found) = self.shapes.get(&memo) {
            return *found;
        }
        let found = self.resolver().shaped(&pose.arr, pose.w, pose.h, pose.field);
        if self.shapes.len() >= PARTIAL_CACHE {
            self.shapes.clear();
        }
        self.shapes.insert(memo, found);
        found
    }

    /// The lookup of the index's art for a pose (see [`resolve`]).
    fn resolver(&self) -> resolve::Resolver<'_> {
        resolve::Resolver::new(&self.pack.art, self.conditions.super_saiyan_goku, &self.unit_sizes)
    }

    fn pose_ref(pose: &Pose) -> resolve::PoseRef {
        resolve::PoseRef { key: pose.key, mirror: pose.mirror_key(), field: pose.field }
    }

    /// The art made for exactly the pixels of `pose`, or for them mirrored left to right (drawn
    /// mirrored: the second answer), among the objects of the pose's kind: the art of `unit` when
    /// one is given, in the palette closest to `row`; the art of the pose's own facing before the
    /// art of the other one.
    fn exact_art(
        &self,
        pose: &Pose,
        row: &[[u8; 3]; 16],
        unit: Option<&String>,
    ) -> (Option<u32>, bool) {
        self.resolver().exact_art(&Self::pose_ref(pose), row, unit)
    }

    /// The objects of the pose's kind made for its pixels, and for them mirrored (`true`).
    fn candidates(&self, pose: &Pose) -> Vec<(u32, bool)> {
        self.resolver().candidates(&Self::pose_ref(pose))
    }

    /// The unit whose art draws a pose that more than one unit has art for (see
    /// [`resolve::Resolver::unit_for`]); `None` when one unit (or none) has art for it.
    fn unit_for(&self, pose: &Pose, row: &[[u8; 3]; 16]) -> Option<String> {
        self.resolver().unit_for(&Self::pose_ref(pose), row)
    }

    fn bg_palette_row(log: &FrameLog, palette: u8) -> [[u8; 3]; 16] {
        let mut row = [[0_u8; 3]; 16];
        for (index, color) in row.iter_mut().enumerate() {
            *color = poses::rgb555(log.cgram_start[usize::from(palette & 7) * 16 + index]);
        }
        row
    }

    /// The fighters the frame draws as four-bit BG tiles in front of the art's layers (BG1: the end
    /// slots of a formation of five enemies are drawn that way): the clusters of such pixels (at
    /// most 2 pixels apart) read as poses by their palette indexes, kept when the art index has
    /// art for their pixels or their mirror image. The pixels of a picture (a portrait) are never one. A cluster without any is, when sprites or windows cover
    /// all it lacks of a pose of the index ([`partial::behind`]), that whole pose: the fighters
    /// of the sprite slots stand in front of these two. Their `org` is in frame coordinates.
    fn bg_fighters(&mut self, log: &FrameLog) -> Vec<Pose> {
        let (width, height) = (self.width, self.pixels.len() / self.width.max(1));
        let candidate = |at: usize| {
            let p = &self.pixels[at];
            // A portrait's tiles are BG1 too, and a square: read as a covered fighter it fits any solid
            // silhouette of the index, whose art would be drawn over the face
            p.bg4
                && p.oam == crate::NO_OBJECT
                && p.bg.kind == bgart::Kind::Under
                && p.picture == NO_PICTURE
        };
        let points: Vec<usize> = (0..self.pixels.len()).filter(|&at| candidate(at)).collect();
        if points.len() < 40 {
            return Vec::new();
        }
        let mut label: FxHashMap<usize, usize> = FxHashMap::default();
        let mut groups: Vec<Vec<usize>> = Vec::new();
        for &start in &points {
            if label.contains_key(&start) {
                continue;
            }
            let id = groups.len();
            let mut stack = vec![start];
            label.insert(start, id);
            let mut members = Vec::new();
            while let Some(at) = stack.pop() {
                members.push(at);
                let (x, y) = ((at % width) as i32, (at / width) as i32);
                for dy in -2_i32..=2 {
                    for dx in -2_i32..=2 {
                        let (nx, ny) = (x + dx, y + dy);
                        if nx < 0 || ny < 0 || nx >= width as i32 || ny >= height as i32 {
                            continue;
                        }
                        let near = ny as usize * width + nx as usize;
                        if candidate(near) && !label.contains_key(&near) {
                            label.insert(near, id);
                            stack.push(near);
                        }
                    }
                }
            }
            groups.push(members);
        }
        let mut out = Vec::new();
        for members in groups {
            if members.len() < 40 {
                continue;
            }
            let x0 = members.iter().map(|at| at % width).min().unwrap_or(0);
            let x1 = members.iter().map(|at| at % width).max().unwrap_or(0) + 1;
            let y0 = members.iter().map(|at| at / width).min().unwrap_or(0);
            let y1 = members.iter().map(|at| at / width).max().unwrap_or(0) + 1;
            let (w, h) = (x1 - x0, y1 - y0);
            let mut arr = vec![0_u8; w * h];
            for &at in &members {
                let p = &self.pixels[at];
                let (col, row) = (usize::from(p.bg_pos & 7), usize::from(p.bg_pos >> 3 & 7));
                let base = usize::from(p.bg_char);
                let Some(data) = log.vram.get(base..base + 16) else { continue };
                let bit = 7 - col;
                let mut color = 0_u8;
                for plane in 0..2_usize {
                    let word = data[row + 8 * plane];
                    color |= u8::from((word >> bit) & 1 != 0) << (2 * plane);
                    color |= u8::from((word >> (bit + 8)) & 1 != 0) << (2 * plane + 1);
                }
                arr[(at / width - y0) * w + (at % width - x0)] = color;
            }
            let palette = self.pixels[members[0]].bg_palette;
            let pose = poses::bg_pose(arr, w, h, (x0 as i32, y0 as i32 + 1), palette);
            if !self.candidates(&pose).is_empty() {
                out.push(pose);
            } else if let Some(whole) = self.whole_behind(log, &pose) {
                out.push(whole);
            }
        }
        out
    }

    /// The whole pose of the index that the BG fighter `pose` shows the uncovered part of (see [`partial::behind`]): its
    /// silhouette placed where the part's pixels fall on it, with its key, so that its art is found as the exact art.
    fn whole_behind(&mut self, log: &FrameLog, pose: &Pose) -> Option<Pose> {
        // What covers the part changes from frame to frame, so the part's key alone is not enough: an answer is kept
        // with the part's place, and only an answer that was found.
        let place = (pose.key, pose.org);
        let found = match self.behinds.get(&place) {
            Some(&found) => Some(found),
            None => {
                let row = Self::bg_palette_row(log, pose.palette);
                let (width, pixels) = (self.width as i32, &self.pixels);
                let found = partial::behind(&self.pack.art, &row, pose, |x, y| {
                    // (a pose's `org` is in the capture's rows, one below the frame's)
                    let (fx, fy) = (pose.org.0 + x, pose.org.1 + y + poses::ROW_OF_CAPTURE);
                    (0..width).contains(&fx)
                        && usize::try_from(fy * width + fx)
                            .ok()
                            .and_then(|at| pixels.get(at))
                            .is_some_and(|pixel| {
                                // A sprite, a window of the battle, or other BG1 pixels: a sprite in front can cut
                                // a piece of the fighter off from the rest. Only the background is not in front.
                                pixel.oam != crate::NO_OBJECT
                                    || pixel.bg.kind == bgart::Kind::Hidden
                                    || (pixel.bg4 && pixel.bg.kind == bgart::Kind::Under)
                            })
                });
                if let Some(found) = found {
                    if self.behinds.len() >= PARTIAL_CACHE {
                        self.behinds.clear();
                    }
                    self.behinds.insert(place, found);
                }
                found
            }
        };
        let (at, dx, dy) = found?;
        let object = &self.pack.art.objects()[at as usize];
        let (w, h) = (usize::from(object.width), usize::from(object.height));
        let arr = (0..h * w).map(|n| u8::from(object.opaque_at(n % w, n / w))).collect();
        let org = (pose.org.0 - dx, pose.org.1 - dy);
        Some(Pose { key: object.key, arr, w, h, org, ..pose.clone() })
    }

    fn object_palette_row(log: &FrameLog, palette: u8) -> [[u8; 3]; 16] {
        let mut row = [[0_u8; 3]; 16];
        for (index, color) in row.iter_mut().enumerate() {
            *color = poses::rgb555(log.cgram_start[128 + usize::from(palette) * 16 + index]);
        }
        row
    }
}

/// The record of the pixels of some rows of a frame, filled by one thread: the rows of
/// [`ArtState::pixels`] that a segment of lines draws.
pub(crate) struct Rows<'a> {
    lookup: &'a Lookup,
    pixels: &'a mut [ArtPixel],
    width: usize,
    /// The 1-based line of the first row of `pixels`.
    first_line: usize,
    memo: Memo,
    /// Characters of portraits that had no picture.
    pub(crate) portrait: u64,
}

impl<'a> Rows<'a> {
    /// The background layers of the frame (see [`ArtState::bg_slots`]).
    pub(crate) fn bg_slots(&self) -> &[Slot] {
        &self.lookup.bg_slots
    }

    pub(crate) fn new(
        lookup: &'a Lookup,
        pixels: &'a mut [ArtPixel],
        width: usize,
        first_line: usize,
    ) -> Self {
        Self { lookup, pixels, width, first_line, memo: None, portrait: 0 }
    }

    /// Records pixel `x` of line `line` (1-based), resolved as `rendered`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn put(
        &mut self,
        line: usize,
        x: usize,
        probe: &Probe<'_>,
        regs: &LineRegs,
        cgram: &[u16; 256],
        binder: &Binder<'_>,
    ) {
        let pixel =
            self.lookup.pixel(probe, regs, cgram, binder, &mut self.memo, &mut self.portrait);
        self.pixels[(line - self.first_line) * self.width + x] = pixel;
    }
}

/// The memo of [`Lookup::pixel`]: the last character asked about, and the answer.
pub(crate) type Memo = Option<((bool, u16, u8, u32), Choice)>;

/// What the capture of pixels reads of the pack: which pictures cover which characters.
pub(crate) struct Lookup {
    pack: Arc<Pack>,
    /// Whether the pixels record what they show for the tally.
    track: bool,
    /// For each asset of the pack's index, the pictures that cover it.
    asset_pictures: Vec<Vec<u32>>,
    /// The assets that are portraits or faces (they hold pictures somewhere).
    portrait_asset: Vec<bool>,
    /// The pack's background layers by class, and the ones the frame being captured shows.
    bg_classes: bgart::Classes,
    bg_slots: Vec<Slot>,
}

impl Lookup {
    /// What the art passes need of one resolved pixel. `portrait` counts the characters of
    /// portraits that have no picture.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn pixel(
        &self,
        probe: &Probe<'_>,
        regs: &LineRegs,
        cgram: &[u16; 256],
        binder: &Binder<'_>,
        memo: &mut Memo,
        portrait: &mut u64,
    ) -> ArtPixel {
        let rendered = probe.rendered;
        let object = rendered.layer == Layer::Obj;
        let mut pixel = ArtPixel {
            oam: if object { rendered.oam } else { crate::NO_OBJECT },
            prio: rendered.priority,
            mode_01: regs.bg_mode < 2,
            brightness: regs.brightness,
            ..ArtPixel::NONE
        };
        if regs.bg_mode < 2 || regs.bg_mode == 7 {
            pixel.bg = bgart::record(&self.bg_slots, probe, regs);
        }
        if object {
            pixel.plan = probe.plan();
        }
        let bg = match rendered.layer {
            Layer::Bg1 => Some(0),
            Layer::Bg2 => Some(1),
            Layer::Bg3 => Some(2),
            Layer::Bg4 => Some(3),
            _ => None,
        };
        let four_bit = match bg {
            Some(bg) => regs.bg_mode == 1 && bg < 2,
            None => object,
        };
        if four_bit && bg.is_some() {
            pixel.bg4 = true;
            pixel.bg_char = rendered.char;
            pixel.bg_pos = rendered.pos;
            pixel.bg_palette = rendered.palette;
        }
        if self.track {
            pixel.shown = match rendered.layer {
                Layer::Backdrop => Shown::Nothing,
                Layer::Obj => Shown::Obj,
                _ if regs.bg_mode == 7 => Shown::Plane,
                _ => Shown::Bg,
            };
            pixel.char = rendered.char;
            if matches!(pixel.shown, Shown::Bg | Shown::Obj) {
                pixel.bpp = if four_bit { 4 } else { 2 };
                if let Some(tile) = binder.tile(pixel.bpp, rendered.char) {
                    pixel.asset = tile.asset;
                    pixel.tile = tile.tile;
                }
            }
        }
        if !four_bit || self.pack.art.pictures().is_empty() {
            return pixel;
        }
        // The eight pixels of a character in a row share the answer, unless the palette decides
        let key = (object, rendered.char, rendered.palette, binder.epoch());
        let choice = match *memo {
            Some((last, choice)) if last == key => choice,
            _ => {
                let (choice, from_palette) =
                    self.choose(binder, cgram, object, rendered.char, rendered.palette);
                *memo = (!from_palette).then_some((key, choice));
                choice
            }
        };
        match choice {
            Choice::None => {}
            Choice::Portrait => *portrait += 1,
            Choice::Picture(at, cell) => {
                pixel.picture = at;
                pixel.row = rendered.palette + if object { 8 } else { 0 };
                pixel.cell = cell;
                pixel.pos = rendered.pos;
                if !object {
                    pixel.plan = probe.plan();
                }
            }
        }
        pixel
    }

    /// The picture a four-bit character shows a cell of, if the pack has one; and whether the
    /// character's palette decided between several.
    fn choose(
        &self,
        binder: &Binder<'_>,
        cgram: &[u16; 256],
        object: bool,
        char: u16,
        palette: u8,
    ) -> (Choice, bool) {
        let Some(tile) = binder.tile(4, char) else { return (Choice::None, false) };
        let candidates = &self.asset_pictures[tile.asset as usize];
        if candidates.is_empty() {
            let portrait = self.portrait_asset[tile.asset as usize];
            return (if portrait { Choice::Portrait } else { Choice::None }, false);
        }
        let mut covering: Vec<(u32, u8)> = Vec::new();
        for &at in candidates {
            let tiles = &self.pack.art.pictures()[at as usize].tiles;
            if let Some(cell) = tiles.iter().position(|&t| u32::from(t) == tile.tile) {
                covering.push((at, cell as u8));
            }
        }
        let (choice, from_palette) = match covering.as_slice() {
            [] => (None, false),
            [only] => (Some(*only), false),
            many => {
                let base = if object { 0x80 } else { 0 } + usize::from(palette) * 16;
                let mut row = [[0_u8; 3]; 16];
                for (index, color) in row.iter_mut().enumerate() {
                    *color = poses::rgb555(cgram[base + index]);
                }
                let best = many
                    .iter()
                    .min_by_key(|&&(at, _)| {
                        let palette = &self.pack.art.pictures()[at as usize].palette;
                        (palette.distance(&row), u8::from(palette.mask == 0))
                    })
                    .copied();
                (best, true)
            }
        };
        match choice {
            Some((at, cell)) => (Choice::Picture(at, cell), from_palette),
            None if self.portrait_asset[tile.asset as usize] => (Choice::Portrait, from_palette),
            None => (Choice::None, from_palette),
        }
    }
}

/// Counts a pixel that a sprite of a pose of the kind shows, by what became of the pose: `mask`
/// holds the sprites (a bit for each OAM entry) of the poses with art (0), the missing (1) and the
/// partial ones (2), all (3) and the recoloured (4).
fn count_pixel(counts: &mut KindPixels, mask: &[u128; 5], bit: u128, pixel: &ArtPixel) {
    counts.total += 1;
    if mask[0] & bit != 0 {
        counts.art += 1;
        counts.recoloured += u64::from(mask[4] & bit != 0);
    } else if pixel.picture != NO_PICTURE {
        // A face or portrait drawn as sprites: the picture's art covers them
        counts.art += 1;
    } else if mask[1] & bit != 0 {
        counts.missing += 1;
    } else {
        counts.partial += 1;
    }
}

/// The frame rows the picture under the matched poses is needed for: their boxes and the margin
/// the art grows into, as `(first, past the last)`; `None` when there is no pose.
pub(crate) fn pose_rows(found: &[(Pose, u32)], height: usize) -> Option<(usize, usize)> {
    let mut rows: Option<(i32, i32)> = None;
    for (pose, _) in found {
        let first = pose.org.1 + poses::ROW_OF_CAPTURE;
        let span = (first - draw::GROWTH - 1, first + pose.h as i32 + draw::GROWTH + 1);
        rows = Some(rows.map_or(span, |(a, b)| (a.min(span.0), b.max(span.1))));
    }
    rows.map(|(a, b)| (a.clamp(0, height as i32) as usize, b.clamp(0, height as i32) as usize))
}

/// The art that holds the piece of a fighter `pose` as it is seen or facing the other way, as `find` looks for it (given
/// the pose to look for and whether it is the mirrored one): the smaller silhouette of the two answers, the pose as seen
/// among equals. The HD art of a body was captured facing one way, and a unit that borrows it may face the other. A
/// mirrored answer has [`MIRROR`] on the object, and its place is in the object's box mirrored.
fn either_facing(
    index: &crate::art_index::ArtIndex,
    pose: &Pose,
    find: impl Fn(&Pose, bool) -> Option<(u32, i32, i32)>,
) -> Option<(u32, i32, i32)> {
    let seen = find(pose, false);
    let other = find(&flipped(pose), true).map(|(at, dx, dy)| {
        let width = i32::from(index.objects()[at as usize].width);
        (at | MIRROR, width - pose.w as i32 - dx, dy)
    });
    let size = |found: &(u32, i32, i32)| index.objects()[real(found.0)].opaque();
    match (seen, other) {
        (Some(seen), Some(other)) => Some(if size(&other) < size(&seen) { other } else { seen }),
        (seen, other) => seen.or(other),
    }
}

/// For a fade's stripes that no drawing of the unit holds whole (a frame the HD art has no picture of): the unit's
/// drawing that holds most of them, either way round (see [`partial::closest`]), so that the borrowed fighter never shows.
fn closest_stripes(
    index: &crate::art_index::ArtIndex,
    pose: &Pose,
    drawn: &std::collections::HashSet<&str>,
) -> Option<(u32, i32, i32)> {
    if stripy_permille(pose) < STRIPY_PARTIAL {
        return None;
    }
    let find = |seen: &Pose| {
        partial::closest(index, seen, CLOSEST_MIN_SHARE, |object| {
            drawn.contains(object.id.as_str())
        })
    };
    let straight = find(pose);
    let other = find(&flipped(pose)).map(|(held, at, dx, dy)| {
        let width = i32::from(index.objects()[at as usize].width);
        (held, at | MIRROR, width - pose.w as i32 - dx, dy)
    });
    let best = match (straight, other) {
        (Some(a), Some(b)) => Some(if b.0 > a.0 { b } else { a }),
        (a, b) => a.or(b),
    };
    best.map(|(_, at, dx, dy)| (at, dx, dy))
}

/// `pose` facing the other way: its rows read right to left.
fn flipped(pose: &Pose) -> Pose {
    let mut flipped = pose.clone();
    flipped.arr = pose.arr.chunks(pose.w).flat_map(|row| row.iter().rev()).copied().collect();
    flipped
}

/// The part of `pose` above the picture's line `line`, in the box of its opaque pixels. `None` when it has none there.
fn above(pose: &Pose, line: i32) -> Option<Pose> {
    let rows = usize::try_from(line - pose.org.1).unwrap_or(0).min(pose.h);
    let opaque = |&(x, y): &(usize, usize)| pose.arr[y * pose.w + x] != 0;
    let points: Vec<(usize, usize)> =
        (0..rows).flat_map(|y| (0..pose.w).map(move |x| (x, y))).filter(opaque).collect();
    let (x0, x1) = (points.iter().map(|p| p.0).min()?, points.iter().map(|p| p.0).max()?);
    let (y0, y1) = (points.iter().map(|p| p.1).min()?, points.iter().map(|p| p.1).max()?);
    let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
    let arr = (0..w * h).map(|n| pose.arr[(y0 + n / w) * pose.w + x0 + n % w]).collect();
    Some(Pose { arr, w, h, org: (pose.org.0 + x0 as i32, pose.org.1 + y0 as i32), ..pose.clone() })
}

/// The share of a pose's opaque pixels with no opaque pixel to their left or right, per mille.
fn stripy_permille(pose: &Pose) -> u32 {
    let mut total = 0_u32;
    let mut alone = 0_u32;
    for y in 0..pose.h {
        for x in 0..pose.w {
            if pose.arr[y * pose.w + x] == 0 {
                continue;
            }
            total += 1;
            let left = x > 0 && pose.arr[y * pose.w + x - 1] != 0;
            let right = x + 1 < pose.w && pose.arr[y * pose.w + x + 1] != 0;
            if !left && !right {
                alone += 1;
            }
        }
    }
    (alone * FULL_PERMILLE).checked_div(total).unwrap_or(0)
}

/// The resolver priority of an object with OAM priority bits `bits` (lower is in front).
pub(crate) fn object_priority(mode_01: bool, bits: u8) -> u8 {
    match (mode_01, bits) {
        (_, 3) => 0,
        (true, 2) => 3,
        (true, 1) => 6,
        (true, _) => 9,
        (false, 2) => 2,
        (false, 1) => 4,
        (false, _) => 6,
    }
}

pub use draw::{COLOUR_CLASSES, Drawn, colour_class};
pub(crate) use draw::{Placed, draw_objects, draw_pictures, draw_shadows, draw_variant};
