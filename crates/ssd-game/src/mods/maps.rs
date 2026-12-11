//! The pack maps (`ssd_mod::map`): the redirectors that give the original's map code a pack map's header, grid, new block
//! definitions, objects, zones, palettes and start, read from the directory of the image (`docs/re/data/maps.md`,
//! sections 1 to 10). Every wrapper declines (`resume_at` its own key, nothing written) for an id below
//! [`ssd_mod::map::FIRST_ID`], so an original map runs the original's code.
//!
//! The keys, and what each does for a pack map (id `64` to `127`):
//!
//! - `00:8E26`, the map header lookup: writes the height, the width, the grid's 24-bit address (`$0704-$0706`) and the
//!   music byte (`$01E7`, from the original's `02:E41B` at the pack's music map), and returns without the original. A map
//!   with a field set also gets the set's metatile table pointer (`super::field_set`).
//! - `06:F0E6`, the block word of `06:F089` (the pixel to tile word): a block id of `$78` or more gets the word the
//!   table `06:F1EE` would hold, `(bank << 8) | middle byte` of its definition, which the original then reads.
//! - `03:93FA`, the object loader: fills the 16 slots of `$1180` from the pack's objects and returns. An object whose
//!   `shown_if` flag is clear or whose `hidden_if` flag is set leaves its slot empty ([`load_objects`]): the slots keep
//!   the numbers of the records, which the talk (`super::talk`) and a scene's slot numbers rely on, and the original's
//!   loops over the sixteen slots skip one whose byte 0 has bit 7 clear. The flags are read when the loader runs, so a
//!   change shows at the next load of the objects.
//! - `02:D38B`, the encounter zone: tests the pack's zones (the first whose blocks hold the camera), and sets the zone
//!   and the encounter level the way the original does; `02:D428`, the post-load reset, does not zero them for a pack
//!   map (the original zeroes every id from `$20` up).
//! - `02:D379`, the group of a random encounter (the original's `STA` of the group): one of the zone's eight picks, by
//!   the low three bits of the game's random byte (`$2F`). The original picks with `$51`, but an encounter is only
//!   tested on frames where `$51` is even (`02:D204`), which would leave half a zone's picks unused.
//! - `06:EB82`, `06:EB04` and `06:EB34`, the background of a battle outside a scene and its colours: the original looks
//!   them up by map id in tables of the original maps, so a pack map is looked up as its `palette_like`.
//! - the sprite sets: `00:877E` reads the map's two set numbers (`$01D2`, the walking figure; `$01D3`, the objects),
//!   which pick the sprite tiles (`00:87F9`) and the sprite palettes (`00:8921`); for a pack map the two reads see the
//!   pack's `sprites_like` (`00:879A`, `00:87C6`). While a scene runs the original skips the table and keeps the sets of
//!   the map before, so at `00:87AE`, where the two paths meet, a pack map gets its own sets (before `$01D4`, whose bit 7
//!   names the walking figure).
//! - the background: the original reads the background palette and the face palette of the map id; for a pack map the
//!   read sees the pack's `palette_like` instead (`00:8E01` with the palette map's `$03`, `00:86DB`).
//!   `06:EB31` (the same palette read) has no JSL caller in the ROM and is not hooked.
//! - `00:9345` and `00:935E`, the start of the mode 6 init (`00:933A`): the pack's start x and y.
//! - `03:F198`, the per-map trigger dispatch: a pack map runs no original trigger routine; its triggers are the pack's
//!   (`mods::triggers`, at `03:F163`).
//! - `03:92CF`, the entrance entities: a pack map has none (no landing spot), so its entity slots are cleared.

use super::redirect::overlay;
use super::scene_ext::{self, Bus, Cpu};
use ssd_mod::Family;
use ssd_mod::map::{FIRST_ID, NEW_BLOCK_BASE, NO_FLAG, ZONE_PICKS};
use ssd_oracle::Ctx;

/// The header lookup's entry (`00:8E26`, a whole routine that returns with RTL).
pub(super) const HEADER_KEY: u32 = 0x00_8E26;
/// `06:F0E6`, the `STA $08` after the block word is loaded (16-bit A).
pub(super) const BLOCK_KEY: u32 = 0x06_F0E6;
/// The object loader's entry (`03:93FA`).
pub(super) const OBJECTS_KEY: u32 = 0x03_93FA;
/// The encounter zone's entry (`02:D38B`) and the post-load reset's (`02:D428`).
pub(super) const ZONE_KEY: u32 = 0x02_D38B;
pub(super) const RESET_KEY: u32 = 0x02_D428;
/// `02:D379`, the `STA $0EA3` of the group pick (8-bit A).
pub(super) const GROUP_KEY: u32 = 0x02_D379;
/// The keys of the reads that see another map: `00:879A` and `00:87C6` (the `ASL` after the map id is loaded in
/// `00:877E`: the sprite sets), `00:8E01` (the `STA $03` of `00:8DFA`: the background palette) and `00:86DB` (the `LSR`
/// of `00:86C8`: the face palette).
pub(super) const PALETTE_KEYS: [u32; 4] = [0x00_879A, 0x00_87C6, 0x00_8E01, 0x00_86DB];
/// `00:87AE`, the `LDA $01D4` of `00:877E` that the table's path and a running scene's path both reach (8-bit A).
pub(super) const SPRITE_SETS_KEY: u32 = 0x00_87AE;
/// `00:9345` and `00:935E`, the loads of the start's x and y word in `00:933A` (16-bit A).
pub(super) const START_X_KEY: u32 = 0x00_9345;
pub(super) const START_Y_KEY: u32 = 0x00_935E;
/// `03:F198`, the `LDA #$00` that starts the dispatch of the per-map triggers (the field, not flying).
pub(super) const TRIGGER_KEY: u32 = 0x03_F198;
/// `03:92CF`, the entrance entities' entry (a whole routine that returns with RTL).
pub(super) const ENTRANCE_KEY: u32 = 0x03_92CF;
/// `06:EC12`, the field's per-map list of the mode 0 init (a whole routine that returns with RTL).
pub(super) const LIST_KEY: u32 = 0x06_EC12;
/// `00:8CD3`, the `LDA #$08` after the map load copies the camera's spot (`$01A6`, `$01A8`) to the camera.
pub(super) const CAMERA_KEY: u32 = 0x00_8CD3;

/// Work RAM (`$7E:xxxx`).
const MAP_ID: u32 = 0x7E_01A0;
/// The town flag (`$01A1`: bit 7 a town screen).
const TOWN_FLAGS: u32 = 0x7E_01A1;
/// The sprite sets in use (`$01D2` the walking figure's, with its mirror `$01E2`; `$01D3` the objects') and the byte
/// whose bit 7 keeps the walking figure a scene set (`$01D7`).
const WALKER_SET: u32 = 0x7E_01D2;
const WALKER_SET_MIRROR: u32 = 0x7E_01E2;
const OBJECT_SET: u32 = 0x7E_01D3;
const WALKER_HELD: u32 = 0x7E_01D7;
/// The original's two sprite sets per map (`02:8484`).
const MAP_SETS: u32 = 0x02_8484;
/// The offsets of `palette_like`, `sprites_like` and the map of the battle background in a pack map's header.
const PALETTE_LIKE_AT: u32 = 3;
const SPRITES_LIKE_AT: u32 = 8;
const BATTLE_LIKE_AT: u32 = 9;
/// The list `06:EC12` copies for the map (`$074C`, words, `$FFFF` ends it).
const MAP_LIST: u32 = 0x7E_074C;
const COPY_SELECT: u32 = 0x7E_01E7;
const MAP_HEIGHT: u32 = 0x7E_0702;
const MAP_WIDTH: u32 = 0x7E_0703;
const MAP_GRID: u32 = 0x7E_0704;
/// The block id `06:F089` stores before it reads the block word (`$71`).
const BLOCK_ID: u32 = 0x7E_0071;
/// The camera's block coordinates (the high bytes of the camera, `$34` and `$36`).
const CAMERA_X: u32 = 0x7E_0034;
const CAMERA_Y: u32 = 0x7E_0036;
/// The camera's words (`$33`, `$35`).
const CAMERA_LEFT: u32 = 0x7E_0033;
const CAMERA_TOP: u32 = 0x7E_0035;
/// The game's state byte the zone test reads (`$28`: bit 7 stops the encounters).
const STATE_28: u32 = 0x7E_0028;
/// The encounter flags (`$01BC`: bit 0 flying, bit 6 the second bonus) and the forced-encounter counter (`$01BF`).
const GATE_FLAGS: u32 = 0x7E_01BC;
const FORCED: u32 = 0x7E_01BF;
/// The encounter timer (`$AA`), the encounter zone (`$0D8B`) and the encounter level (`$0D8A`).
const TIMER: u32 = 0x7E_00AA;
const ZONE: u32 = 0x7E_0D8B;
const LEVEL: u32 = 0x7E_0D8A;
/// The reads of the map id for a battle's background: the `TAX` before the table `02:E44B` for the picture
/// (`06:EB82`) and for its colours (`06:EB04`), and the `STA $03` of the colours of the background 3, which are the
/// map's own (`06:EB34`).
pub(super) const BACKGROUND_KEYS: [u32; 3] = [0x06_EB82, 0x06_EB04, 0x06_EB34];
const BACKGROUNDS: u32 = 0x02_E44B;
/// The attack animations' setup (`05:98C8`) picks their background by the place byte (`$01E7`), and for an indoor place by
/// the map id: the instructions after its three reads of the byte (`05:98CE`, `05:98DE`, `05:9927`) and after its read of
/// the map id (`05:98E6`).
pub(super) const PLACE_KEYS: [u32; 3] = [0x05_98D1, 0x05_98E1, 0x05_992A];
pub(super) const PLACE_MAP_KEY: u32 = 0x05_98E9;
/// The object slots of the loader (`$1180`, 7 bytes each, 16 slots) and the entrance entities (`$1000`, 6 bytes, 32).
pub(super) const OBJECT_SLOTS: u32 = 0x7E_1180;
const ENTITIES: u32 = 0x7E_1000;
/// The original's tables the wrappers read: the music byte of a map (`02:E41B`) and the object records (`02:EB67`).
const MUSIC_BYTES: u32 = 0x02_E41B;
const OBJECT_RECORDS: u32 = 0x02_EB67;

/// The length of an object slot and of the object record of a pack map (`MapObjects`: object, x, y, message).
const SLOT_LEN: u32 = 7;
const PACK_OBJECT_LEN: u32 = 7;
/// The length of an object's flags after the records: `shown_if` and `hidden_if`, a word each.
const OBJECT_FLAGS_LEN: u32 = 4;
/// The number of entrance entities the original keeps (`$1000`, 6 bytes each).
const ENTITY_SLOTS: u32 = 32;
const ENTITY_LEN: u32 = 6;
/// The zone record of a pack map (`MapZones`): x0, x1, y0, y1, level and the eight picks of its groups.
const ZONE_LEN: u32 = 5 + ZONE_PICKS as u32;
/// The game's random byte (`rng_seed_a`), a pack zone's pick.
const PICK: u32 = 0x7E_002F;
/// The encounter level the forced encounter uses (the original's `$0F`).
const FORCED_LEVEL: u8 = 0x0F;
/// The timer the forced encounter sets (the original's `$5B`).
const FORCED_TIMER: u8 = 0x5B;

/// Whether `map` is a pack map (its id is one of the pack's).
pub(super) fn is_pack(map: u8) -> bool {
    map >= FIRST_ID
}

/// `map` as the directory's id.
pub(super) fn slot(map: u8) -> u16 {
    u16::from(map)
}

/// The header lookup (`00:8E26`): a pack map gets its size, its grid and its music byte from the pack, and the routine
/// returns without the original (which would read a header of the original table, past its end).
pub(super) fn header_wrapper(ctx: &mut Ctx<'_>) {
    let map = ctx.peek8(MAP_ID);
    let header = overlay(ctx, Family::MapHeader, slot(map));
    let grid = overlay(ctx, Family::MapBlocks, slot(map));
    let (Some(header), Some(grid), true) = (header, grid, is_pack(map)) else {
        ctx.resume_at(HEADER_KEY);
        return;
    };
    let width = ctx.peek8(header);
    let height = ctx.peek8(header + 1);
    let music = ctx.peek8(header + 2);
    ctx.write8(MAP_WIDTH, width);
    ctx.write8(MAP_HEIGHT, height);
    for (k, byte) in pointer_bytes(grid).into_iter().enumerate() {
        ctx.write8(MAP_GRID + k as u32, byte);
    }
    let copy = ctx.peek8(MUSIC_BYTES + u32::from(music));
    ctx.write8(COPY_SELECT, copy);
    super::field_set::point_table(ctx, map);
}

/// The map load's camera (`00:8CD3`): the load takes the spot as it is, and only a step of the walk keeps it in the map, so
/// an arrival nearer to an edge than half a screen showed what lies past it until the leader walked.
pub(super) fn camera_wrapper(ctx: &mut Ctx<'_>) {
    keep_camera_in_map(&mut Cpu(ctx));
    ctx.resume_at(CAMERA_KEY);
}

/// Keeps the camera (`$33`, `$35`) at `0 ..= (blocks - 1) * 256` on each axis, as the walk does.
fn keep_camera_in_map(bus: &mut impl Bus) {
    for (at, blocks) in [(CAMERA_LEFT, MAP_WIDTH), (CAMERA_TOP, MAP_HEIGHT)] {
        let camera = u16::from_le_bytes([bus.read(at), bus.read(at + 1)]);
        let most = u16::from(bus.read(blocks).saturating_sub(1)) << 8;
        let kept = bounded(camera, most);
        for (k, byte) in kept.to_le_bytes().into_iter().enumerate() {
            bus.write(at + k as u32, byte);
        }
    }
}

/// `camera` in `0 ..= most`. A spot left of or above the map has wrapped round the word: bit 15 means outside (as in
/// `06:F089`), and a map is at most 128 blocks.
fn bounded(camera: u16, most: u16) -> u16 {
    if camera >= 0x8000 { 0 } else { camera.min(most) }
}

/// The block word of `06:F089` (`06:F0E6`): a block id of `$78` or more of a pack map takes the word of its definition in
/// the pack's data (`ssd_mod::map::block_definition_word`, the rule the HD picture reads too). Any other block is left to the original.
pub(super) fn block_wrapper(ctx: &mut Ctx<'_>) {
    let map = ctx.peek8(MAP_ID);
    let block = ctx.peek8(BLOCK_ID);
    if !is_pack(map) || block < NEW_BLOCK_BASE {
        ctx.resume_at(BLOCK_KEY);
        return;
    }
    let grid = u32::from(ctx.peek16(MAP_GRID)) | u32::from(ctx.peek8(MAP_GRID + 2)) << 16;
    let cells = usize::from(ctx.peek8(MAP_WIDTH)) * usize::from(ctx.peek8(MAP_HEIGHT));
    let chunk =
        |chunk: u8| overlay(ctx, Family::MapBlocksMore, ssd_mod::map::chunk_slot(map, chunk));
    if let Some(word) = ssd_mod::map::block_definition_word(grid, cells, block, chunk) {
        ctx.set_a(word);
    }
    ctx.resume_at(BLOCK_KEY);
}

/// The object loader (`03:93FA`): a pack map's objects fill the slots, and the routine returns without the original.
pub(super) fn objects_wrapper(ctx: &mut Ctx<'_>) {
    let map = ctx.peek8(MAP_ID);
    let Some(list) = overlay(ctx, Family::MapObjects, slot(map)).filter(|_| is_pack(map)) else {
        ctx.resume_at(OBJECTS_KEY);
        return;
    };
    load_objects(&mut Cpu(ctx), list);
}

/// Fills the object slots from the compiled objects of a pack map at `list` (`MapObjects`, see
/// `ssd_mod::map::MapData`): record `n` goes to slot `n`, and the slot of an object that is not shown
/// ([`object_shown`]) stays empty.
fn load_objects(bus: &mut impl Bus, list: u32) {
    // The original clears the 112 bytes of the slots first (and writes the terminator at the end of the list).
    for k in 0..SLOT_LEN * ssd_mod::map::MAX_OBJECTS as u32 {
        bus.write(OBJECT_SLOTS + k, 0);
    }
    let records = u32::from(bus.read(list));
    let count = records.min(ssd_mod::map::MAX_OBJECTS as u32);
    // The flags of the objects follow the last record.
    let flags = list + 1 + PACK_OBJECT_LEN * records;
    for index in 0..count {
        if !object_shown(bus, flags + OBJECT_FLAGS_LEN * index) {
            continue;
        }
        let record = list + 1 + PACK_OBJECT_LEN * index;
        let object = bus.read(record);
        let kind = bus.read(OBJECT_RECORDS + 5 * u32::from(object));
        let at = OBJECT_SLOTS + SLOT_LEN * index;
        bus.write(at, 0x80 | (kind & 0x7F));
        bus.write(at + 1, object.wrapping_add(0x30));
        // x and y, as the record holds them.
        for k in 0..4 {
            let byte = bus.read(record + 1 + k);
            bus.write(at + 2 + k, byte);
        }
        // The slot's flag is 2 when the original's record has its bit 7 (the object's own flag).
        bus.write(at + 6, if kind & 0x80 != 0 { 2 } else { 0 });
    }
    bus.write(OBJECT_SLOTS + SLOT_LEN * count, 0);
}

/// Whether the object whose two flag words (`shown_if`, `hidden_if`) are at `at` is shown now: its `shown_if` extended
/// flag, if it has one, is set, and its `hidden_if` flag, if it has one, is clear.
fn object_shown(bus: &impl Bus, at: u32) -> bool {
    let word = |at: u32| u16::from_le_bytes([bus.read(at), bus.read(at + 1)]);
    let (shown_if, hidden_if) = (word(at), word(at + 2));
    (shown_if == NO_FLAG || scene_ext::is_set(bus, shown_if))
        && (hidden_if == NO_FLAG || !scene_ext::is_set(bus, hidden_if))
}

/// The zone test (`02:D38B`): a pack map's zones are tested with the camera's block, as the original tests its own
/// rectangles (`02:D3A9..D3D7`); see [`zone_at`] and [`encounter_level`] for the rules, which the original's code
/// follows. The routine returns without the original.
pub(super) fn zone_wrapper(ctx: &mut Ctx<'_>) {
    let map = ctx.peek8(MAP_ID);
    if !is_pack(map) {
        ctx.resume_at(ZONE_KEY);
        return;
    }
    let (x, y) = (ctx.peek8(CAMERA_X), ctx.peek8(CAMERA_Y));
    let zones = read_zones(ctx, map);
    let Some((number, zone)) = zone_at(&zones, x, y) else {
        // No zone holds the camera: this map has no random battles here.
        ctx.write8(ZONE, 0);
        ctx.write8(LEVEL, 0);
        return;
    };
    ctx.write8(ZONE, number);
    // The original's tail after the match: an encounter with a zone's level unless the state stops them, the timer of
    // the forced encounter otherwise (level 15).
    if ctx.peek8(STATE_28) & 0x80 != 0 {
        return;
    }
    if ctx.peek8(FORCED) & 0x80 == 0 {
        let flags = ctx.peek8(GATE_FLAGS);
        ctx.write8(LEVEL, encounter_level(zone.level, flags));
        return;
    }
    ctx.write8(TIMER, 0);
    let counter = ctx.peek8(FORCED).wrapping_sub(1);
    ctx.write8(FORCED, counter);
    if counter & 0x80 == 0 {
        ctx.write8(FORCED, 0);
        ctx.write8(TIMER, FORCED_TIMER);
    }
    ctx.write8(LEVEL, FORCED_LEVEL);
}

/// The post-load reset (`02:D428`): the original zeroes the zone and the level of every id from `$20` up, which would
/// take the pack's zones away, so a pack map keeps them and the routine returns.
pub(super) fn reset_wrapper(ctx: &mut Ctx<'_>) {
    if is_pack(ctx.peek8(MAP_ID)) {
        return;
    }
    ctx.resume_at(RESET_KEY);
}

/// The group of a random encounter (`02:D379`): a pick of the zone's groups, in place of the original's list (which a
/// pack map has not). A pack map with no zone keeps the accumulator.
pub(super) fn group_wrapper(ctx: &mut Ctx<'_>) {
    let map = ctx.peek8(MAP_ID);
    if is_pack(map) {
        let number = ctx.peek8(ZONE);
        if let Some(zone) = zone_record(ctx, map, number) {
            let random = ctx.peek8(PICK);
            ctx.set_al(zone.pick(random));
        }
    }
    ctx.resume_at(GROUP_KEY);
}

/// A read of the original by map id, at `key`: a pack map reads the row of the map its header names at offset `like_at`
/// ([`PALETTE_LIKE_AT`], [`SPRITES_LIKE_AT`] or [`BATTLE_LIKE_AT`]), in place of its own id, which the original would look up past its table.
fn like_wrapper(ctx: &mut Ctx<'_>, key: u32, like_at: u32) {
    if let Some(like) = like_of(ctx, like_at) {
        ctx.set_al(like);
    }
    ctx.resume_at(key);
}

/// The map the header of the current map names at offset `like_at`, for a pack map.
fn like_of(ctx: &mut Ctx<'_>, like_at: u32) -> Option<u8> {
    let map = ctx.peek8(MAP_ID);
    if !is_pack(map) {
        return None;
    }
    let header = overlay(ctx, Family::MapHeader, slot(map))?;
    Some(ctx.peek8(header + like_at))
}

/// `00:879A`, the sprite sets of `00:877E` (the field's `ASL` of the map id): both.
pub(super) fn palette_879a(ctx: &mut Ctx<'_>) {
    like_wrapper(ctx, PALETTE_KEYS[0], SPRITES_LIKE_AT);
}

/// `00:87C6`, the read of the objects' set alone (a scene holds the walking figure's).
pub(super) fn palette_87c6(ctx: &mut Ctx<'_>) {
    like_wrapper(ctx, PALETTE_KEYS[1], SPRITES_LIKE_AT);
}

/// `00:87AE`: a pack map on the field takes its own two sets, the walking figure's unless a scene holds it (`$01D7`).
/// After the table's read this writes what it wrote; a load while a scene runs, which skips the table, would keep the
/// sets of the map before.
pub(super) fn sprite_sets_wrapper(ctx: &mut Ctx<'_>) {
    if ctx.peek8(TOWN_FLAGS) & 0x80 == 0
        && let Some(like) = like_of(ctx, SPRITES_LIKE_AT)
    {
        let row = MAP_SETS + 2 * u32::from(like);
        if ctx.peek8(WALKER_HELD) & 0x80 == 0 {
            let walker = ctx.peek8(row);
            ctx.write8(WALKER_SET, walker);
            ctx.write8(WALKER_SET_MIRROR, walker);
        }
        let objects = ctx.peek8(row + 1);
        ctx.write8(OBJECT_SET, objects);
    }
    super::walker::choose(ctx);
    ctx.resume_at(SPRITE_SETS_KEY);
}

/// `00:8E01`, the `STA $03` of `00:8DFA`: the map whose background palette the copy of `00:88AE` reads.
pub(super) fn palette_8e01(ctx: &mut Ctx<'_>) {
    like_wrapper(ctx, PALETTE_KEYS[2], PALETTE_LIKE_AT);
}

/// `00:86DB`, the `LSR` of `00:86C8`: the face palette's index.
pub(super) fn palette_86db(ctx: &mut Ctx<'_>) {
    like_wrapper(ctx, PALETTE_KEYS[3], PALETTE_LIKE_AT);
}

/// [`BACKGROUND_KEYS`]: the map id about to look up a battle's background, for its picture, its colours or, for the
/// background 3, the map's own colours. A battle outside a scene, the random one among them, takes its background from a
/// table of the original's maps. A pack map is looked up as the map of its header's battle background: the `like` of its
/// `[[battle_background]]`, else its `palette_like`.
pub(super) fn background_wrapper<const KEY: u32>(ctx: &mut Ctx<'_>) {
    like_wrapper(ctx, KEY, BATTLE_LIKE_AT);
}

/// [`PLACE_KEYS`]: the place byte the animations have just read. A pack map's is the one of its battle background's map,
/// so that the animations show the place the command screen does.
pub(super) fn place_wrapper<const KEY: u32>(ctx: &mut Ctx<'_>) {
    if let Some(like) = like_of(ctx, BATTLE_LIKE_AT) {
        let place = ctx.peek8(MUSIC_BYTES + u32::from(like));
        ctx.set_al(place);
        // `05:98E1` branches on the flags of the load.
        ctx.set_nz8(place);
    }
    ctx.resume_at(KEY);
}

/// [`PLACE_MAP_KEY`]: the map id the animations have just read, for an indoor place's own background.
pub(super) fn place_map_wrapper(ctx: &mut Ctx<'_>) {
    like_wrapper(ctx, PLACE_MAP_KEY, BATTLE_LIKE_AT);
}

/// The background the original's table gives the map the party is on, with a pack map's battle background map for it. A battle in
/// a scene does not read the table: it takes the number its command puts in `$164B`.
pub(super) fn battle_background(ctx: &mut Ctx<'_>) -> u8 {
    let map = like_of(ctx, BATTLE_LIKE_AT).unwrap_or_else(|| ctx.peek8(MAP_ID));
    ctx.peek8(BACKGROUNDS + u32::from(map))
}

/// The start of the mode 6 init at `key`: a pack map starts where its header says (`offset` is the x word at 4, the y
/// word at 6).
fn start_wrapper(ctx: &mut Ctx<'_>, key: u32, offset: u32) {
    let map = ctx.peek8(MAP_ID);
    if is_pack(map)
        && let Some(header) = overlay(ctx, Family::MapHeader, slot(map))
    {
        let value = ctx.peek16(header + offset);
        ctx.set_a(value);
    }
    ctx.resume_at(key);
}

/// `00:9345`, the load of the start's x word in `00:933A`.
pub(super) fn start_x_wrapper(ctx: &mut Ctx<'_>) {
    start_wrapper(ctx, START_X_KEY, 4);
}

/// `00:935E`, the load of the start's y word in `00:933A`.
pub(super) fn start_y_wrapper(ctx: &mut Ctx<'_>) {
    start_wrapper(ctx, START_Y_KEY, 6);
}

/// The trigger dispatch (`03:F198`): a pack map runs no original trigger routine, so the dispatch returns (the original would
/// index its table by the pack's id, past the table). The pack's triggers run in `mods::triggers`, before this dispatch.
pub(super) fn trigger_wrapper(ctx: &mut Ctx<'_>) {
    if is_pack(ctx.peek8(MAP_ID)) {
        return;
    }
    ctx.resume_at(TRIGGER_KEY);
}

/// The per-map list of the mode 0 init (`06:EC12`): the original copies the list its table `06:FA2D` gives for the map
/// id, which a pack map's id is past (the copy runs on through work RAM). A pack map has no such list: the terminator
/// is written, and the routine returns.
pub(super) fn list_wrapper(ctx: &mut Ctx<'_>) {
    if !is_pack(ctx.peek8(MAP_ID)) {
        ctx.resume_at(LIST_KEY);
        return;
    }
    ctx.write16(MAP_LIST, 0xFFFF);
}

/// The entrance entities (`03:92CF`): a pack map has no entrances, so the entity slots are emptied (the original's
/// loop reads the list of the id from its table, past the end for a pack map).
pub(super) fn entrance_wrapper(ctx: &mut Ctx<'_>) {
    if !is_pack(ctx.peek8(MAP_ID)) {
        ctx.resume_at(ENTRANCE_KEY);
        return;
    }
    for k in 0..ENTITY_SLOTS {
        ctx.write8(ENTITIES + ENTITY_LEN * k, 0);
    }
}

/// The zone records of pack map `map` (count, then records), empty when it has none.
fn read_zones(ctx: &mut Ctx<'_>, map: u8) -> Vec<Zone> {
    let Some(list) = overlay(ctx, Family::MapZones, slot(map)) else { return Vec::new() };
    let count = ctx.peek8(list);
    (0..u32::from(count))
        .map(|k| {
            let at = list + 1 + ZONE_LEN * k;
            Zone {
                x0: ctx.peek8(at),
                x1: ctx.peek8(at + 1),
                y0: ctx.peek8(at + 2),
                y1: ctx.peek8(at + 3),
                level: ctx.peek8(at + 4),
                groups: std::array::from_fn(|pick| ctx.peek8(at + 5 + pick as u32)),
            }
        })
        .collect()
}

/// The record of zone `number` (1-based) of pack map `map`.
fn zone_record(ctx: &mut Ctx<'_>, map: u8, number: u8) -> Option<Zone> {
    let zones = read_zones(ctx, map);
    zones.get(usize::from(number).checked_sub(1)?).copied()
}

/// A zone of a pack map: the rectangle of blocks (inclusive) of the camera's block, the encounter level and the picks
/// of its groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Zone {
    pub x0: u8,
    pub x1: u8,
    pub y0: u8,
    pub y1: u8,
    pub level: u8,
    pub groups: [u8; ZONE_PICKS],
}

impl Zone {
    /// The group of an encounter for the random byte `random`: its low three bits, as many as the picks.
    pub(super) fn pick(&self, random: u8) -> u8 {
        self.groups[usize::from(random) % ZONE_PICKS]
    }
}

/// The first zone whose rectangle holds the camera's block `(x, y)`, with its number (1-based, the zone the original
/// stores in `$0D8B`).
pub(super) fn zone_at(zones: &[Zone], x: u8, y: u8) -> Option<(u8, Zone)> {
    zones
        .iter()
        .enumerate()
        .find(|(_, zone)| zone.x0 <= x && x <= zone.x1 && zone.y0 <= y && y <= zone.y1)
        .map(|(index, zone)| ((index + 1) as u8, *zone))
}

/// The encounter level the original stores for a matched zone of level `level`: none for level 0; with the flying bit
/// (`$01BC` bit 0) one more, and one more again with bit 6 (both only while flying).
pub(super) fn encounter_level(level: u8, flags: u8) -> u8 {
    if level == 0 || flags & 1 == 0 {
        return level;
    }
    level.wrapping_add(1).wrapping_add(u8::from(flags & 0x40 != 0))
}

/// The bytes of a bus address, low byte first (the three bytes of a 24-bit pointer).
fn pointer_bytes(address: u32) -> [u8; 3] {
    [address as u8, (address >> 8) as u8, (address >> 16) as u8]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_map_is_an_id_from_64_and_an_original_one_is_not() {
        assert!(!is_pack(0));
        assert!(!is_pack(47));
        assert!(!is_pack(63));
        assert!(is_pack(64));
        assert!(is_pack(127));
    }

    #[test]
    fn an_encounter_takes_the_pick_the_games_random_byte_names() {
        let zone = Zone { x0: 0, x1: 0, y0: 0, y1: 0, level: 1, groups: [1, 2, 3, 4, 5, 6, 7, 8] };
        assert_eq!(zone.pick(0), 1);
        assert_eq!(zone.pick(7), 8);
        assert_eq!(zone.pick(8), 1, "the low three bits");
        assert_eq!(zone.pick(0xFD), 6);
    }

    #[test]
    fn the_first_zone_that_holds_the_camera_block_is_numbered_from_one() {
        let zones = [
            Zone { x0: 0, x1: 1, y0: 0, y1: 0, level: 5, groups: [3; 8] },
            Zone { x0: 1, x1: 3, y0: 0, y1: 2, level: 9, groups: [7; 8] },
        ];
        assert_eq!(zone_at(&zones, 0, 0).map(|(n, z)| (n, z.level)), Some((1, 5)));
        assert_eq!(
            zone_at(&zones, 1, 0).map(|(n, z)| (n, z.level)),
            Some((1, 5)),
            "the first wins"
        );
        assert_eq!(zone_at(&zones, 2, 2).map(|(n, z)| (n, z.groups[0])), Some((2, 7)));
        assert_eq!(zone_at(&zones, 4, 0), None);
        assert_eq!(zone_at(&[], 0, 0), None, "a map without zones has no battles");
    }

    #[test]
    fn the_encounter_level_adds_the_flying_bonuses_as_the_original_does() {
        assert_eq!(encounter_level(0, 0xFF), 0, "level 0 is no battles");
        assert_eq!(encounter_level(7, 0x00), 7, "on foot");
        assert_eq!(encounter_level(7, 0x40), 7, "bit 6 alone adds nothing");
        assert_eq!(encounter_level(7, 0x01), 8, "flying");
        assert_eq!(encounter_level(7, 0x41), 9, "flying with bit 6");
    }

    #[test]
    fn the_pointer_is_low_byte_first_and_the_bank_last() {
        assert_eq!(pointer_bytes(0x20_9000), [0x00, 0x90, 0x20]);
    }

    /// A bus of sparse bytes: an unwritten address reads zero.
    #[derive(Default)]
    struct Memory(std::collections::BTreeMap<u32, u8>);

    impl Bus for Memory {
        fn read(&self, address: u32) -> u8 {
            self.0.get(&address).copied().unwrap_or(0)
        }

        fn write(&mut self, address: u32, value: u8) {
            self.0.insert(address, value);
        }
    }

    const LIST: u32 = 0x20_9000;

    /// A memory with the compiled objects of `objects` at [`LIST`]: each is a record number and its two flags.
    fn with_objects(objects: &[(u8, Option<u16>, Option<u16>)]) -> Memory {
        let map = ssd_mod::map::PackMap {
            id: 64,
            width: 1,
            height: 1,
            grid: vec![0],
            blocks: Vec::new(),
            music_like: 0,
            palette_like: 0,
            sprites_like: 0,
            start: (0, 0),
            objects: objects
                .iter()
                .map(|&(object, shown_if, hidden_if)| ssd_mod::map::MapObject {
                    object,
                    x: 10 + u16::from(object),
                    y: 20,
                    message: 0,
                    shown_if,
                    hidden_if,
                })
                .collect(),
            zones: Vec::new(),
            field_set: None,
        };
        let mut memory = Memory::default();
        for (k, byte) in map.compile().unwrap().objects.into_iter().enumerate() {
            memory.write(LIST + k as u32, byte);
        }
        memory
    }

    /// The object of each of the first `count` slots, `None` for a slot not in use (its byte 0 has bit 7 clear, which
    /// every loop of the original over the sixteen slots skips).
    fn slots(memory: &Memory, count: u32) -> Vec<Option<u8>> {
        (0..count)
            .map(|index| {
                let at = OBJECT_SLOTS + SLOT_LEN * index;
                (memory.read(at) & 0x80 != 0).then(|| memory.read(at + 1) - 0x30)
            })
            .collect()
    }

    #[test]
    fn an_object_without_flags_is_always_shown() {
        let mut memory = with_objects(&[(5, None, None)]);
        load_objects(&mut memory, LIST);
        assert_eq!(slots(&memory, 1), [Some(5)], "with no extended flag at all");
        scene_ext::set(&mut memory, 0);
        load_objects(&mut memory, LIST);
        assert_eq!(slots(&memory, 1), [Some(5)]);
    }

    #[test]
    fn a_flag_set_shows_and_hides_objects_at_the_next_load_and_each_keeps_its_slot() {
        let mut memory =
            with_objects(&[(5, Some(40), None), (9, None, Some(40)), (11, None, None)]);
        // Power-on bytes in the bank without the marker are no flags.
        memory.write(0x7F_FD05, 0xFF);
        load_objects(&mut memory, LIST);
        assert_eq!(slots(&memory, 3), [None, Some(9), Some(11)]);
        scene_ext::set(&mut memory, 40);
        assert_eq!(slots(&memory, 3), [None, Some(9), Some(11)], "not before the next load");
        load_objects(&mut memory, LIST);
        assert_eq!(slots(&memory, 3), [Some(5), None, Some(11)]);
        // A shown slot is written whole, and the one of a hidden object is empty.
        let first: Vec<u8> = (0..SLOT_LEN).map(|k| memory.read(OBJECT_SLOTS + k)).collect();
        assert_eq!(first[1..6], [0x35, 15, 0, 20, 0]);
        let hidden: Vec<u8> =
            (SLOT_LEN..2 * SLOT_LEN).map(|k| memory.read(OBJECT_SLOTS + k)).collect();
        assert_eq!(hidden, [0; SLOT_LEN as usize]);
    }

    #[test]
    fn with_both_flags_an_object_needs_the_one_set_and_the_other_clear() {
        let mut memory = with_objects(&[(5, Some(1), Some(2))]);
        let shown = |memory: &mut Memory| {
            load_objects(memory, LIST);
            slots(memory, 1)[0].is_some()
        };
        assert!(!shown(&mut memory), "neither set");
        scene_ext::set(&mut memory, 1);
        assert!(shown(&mut memory));
        scene_ext::set(&mut memory, 2);
        assert!(!shown(&mut memory), "hidden wins");
    }

    #[test]
    fn the_camera_of_a_load_stays_in_the_map_on_every_edge() {
        // A map of 3 x 2 blocks: the camera goes to 512 across and to 256 down.
        for (spot, kept) in [
            ((184, 567), (184, 256)),
            ((600, 40), (512, 40)),
            ((0xFFE0, 10), (0, 10)),
            ((10, 0xFF38), (10, 0)),
            ((512, 256), (512, 256)),
        ] {
            let mut memory = Memory::default();
            memory.write(MAP_WIDTH, 3);
            memory.write(MAP_HEIGHT, 2);
            for (at, word) in [(CAMERA_LEFT, spot.0), (CAMERA_TOP, spot.1)] {
                let [low, high] = u16::to_le_bytes(word);
                memory.write(at, low);
                memory.write(at + 1, high);
            }
            keep_camera_in_map(&mut memory);
            let word = |at| u16::from_le_bytes([memory.read(at), memory.read(at + 1)]);
            assert_eq!((word(CAMERA_LEFT), word(CAMERA_TOP)), kept, "{spot:?}");
        }
    }

    #[test]
    fn the_keys_are_distinct_and_are_the_addresses_the_disassembly_gave() {
        let mut keys = vec![
            HEADER_KEY,
            BLOCK_KEY,
            OBJECTS_KEY,
            ZONE_KEY,
            RESET_KEY,
            GROUP_KEY,
            START_X_KEY,
            START_Y_KEY,
            TRIGGER_KEY,
            ENTRANCE_KEY,
            LIST_KEY,
            SPRITE_SETS_KEY,
            BACKGROUND_KEYS[0],
            BACKGROUND_KEYS[1],
            BACKGROUND_KEYS[2],
            PLACE_MAP_KEY,
            CAMERA_KEY,
        ];
        keys.extend(PALETTE_KEYS);
        keys.extend(PLACE_KEYS);
        let count = keys.len();
        keys.sort_unstable();
        keys.dedup();
        assert_eq!(keys.len(), count, "no key is used twice");
        assert_eq!(BLOCK_KEY, 0x06_F0E6);
        assert_eq!(GROUP_KEY, 0x02_D379);
        assert_eq!(BACKGROUND_KEYS, [0x06_EB82, 0x06_EB04, 0x06_EB34]);
        assert_eq!((PLACE_KEYS, PLACE_MAP_KEY), ([0x05_98D1, 0x05_98E1, 0x05_992A], 0x05_98E9));
    }
}
