//! The field map: the game's own lookup from a world pixel to a tile map word, ported from
//! `06:F089`, and the state it reads (`docs/re/data/graphics.md`, "The field map").
//!
//! The field's BG2 is not a stored picture. The game keeps a header per map (its size in blocks
//! of 256 x 256 pixels, a grid of block ids, a metatile table) and builds the 32 words of a map
//! column through this lookup as the camera crosses a tile boundary, so VRAM holds only about 35
//! columns of the map. The lookup is a pure function of those pointers and ROM tables, so a wider
//! view can ask for the columns VRAM does not hold.

/// The cartridge image (`LoROM`, no copier header).
#[derive(Debug, Clone, Copy)]
pub struct Rom<'a>(pub &'a [u8]);

impl Rom<'_> {
    /// The byte at `bank:address`; 0 where the address is not ROM or is past the image.
    #[must_use]
    pub fn byte(&self, bank: u8, address: u16) -> u8 {
        if address < 0x8000 {
            return 0;
        }
        let offset = usize::from(bank & 0x7F) * 0x8000 + usize::from(address - 0x8000);
        self.0.get(offset).copied().unwrap_or(0)
    }

    /// The little-endian word at `bank:address`.
    #[must_use]
    pub fn word(&self, bank: u8, address: u16) -> u16 {
        u16::from(self.byte(bank, address))
            | u16::from(self.byte(bank, address.wrapping_add(1))) << 8
    }
}

// Work RAM variables the field reads (`$7E:xxxx`).
pub(crate) const GAME_MODE: usize = 0x24;
const CAMERA_X: usize = 0x33;
const CAMERA_Y: usize = 0x35;
const MAP_ID: usize = 0x1A0;
const COPY_SELECT: usize = 0x1E7;
const MAP_HEIGHT: usize = 0x702;
const MAP_WIDTH: usize = 0x703;
const MAP_GRID: usize = 0x704;
const MAP_METATILES: usize = 0x707;
const FRAME_COUNTER: usize = 0x4F;
const WALKERS: usize = 0x0C43;
const OBJECTS: usize = 0x1000;
const NPCS: usize = 0x1180;
/// Map objects: 6 bytes each, up to 32.
pub(crate) const OBJECT_COUNT: usize = 32;
pub(crate) const OBJECT_SIZE: usize = 6;
/// The people and places of a map (cave mouths among them): 7 bytes each, 16 slots.
pub(crate) const NPC_COUNT: usize = 16;
pub(crate) const NPC_SIZE: usize = 7;
type NpcSlots = [[u8; NPC_SIZE]; NPC_COUNT];
/// The animals that roam a map: 5 bytes each, 8 slots.
pub(crate) const WALKER_COUNT: usize = 8;
pub(crate) const WALKER_SIZE: usize = 5;

/// Table of the block definitions' locations (`06:F1EE`, a word per block id).
const BLOCK_TABLE: u16 = 0xF1EE;
const BLOCK_TABLE_BANK: u8 = 0x06;

/// Whether `game_mode` (`$24`, bit 7 set while the state was just entered) is a main loop state that
/// shows the field's map: `$00` (the map after a load, a battle or a scene), `$06` (the map after a
/// flight), `$05`, the map the party walks back to after a building (`$01`, the town's and the
/// interiors' state), and `$03`, the map after the menu's Status screen (the screen's own state,
/// which the game does not leave when it closes); the last two last until the next battle. The
/// Status screen itself and Continue's lists are `$03` too: their layers and BG2 tell them apart.
#[must_use]
pub fn is_field_mode(game_mode: u8) -> bool {
    matches!(game_mode & 0x7F, 0x00 | 0x03 | 0x05 | 0x06)
}

/// The main loop's state of a town and its rooms.
pub(super) const TOWN_MODE: u8 = 0x01;
/// The first map id of the rooms of the towns (the ids below it are the field maps).
pub const FIRST_ROOM: u8 = 48;
/// The table of the map headers (`06:F2DE`, a word per map id: the record of the map's width and
/// height in blocks, then its grid of block ids).
const MAP_TABLE: u16 = 0xF2DE;
const MAP_TABLE_BANK: u8 = 0x06;

/// A map header as `00:8E26` leaves it in work RAM.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldMap {
    /// The map's id (`$01A0`): a pack map's block definitions past its first file are found by it.
    id: u8,
    /// Width and height in blocks of 256 x 256 pixels.
    pub blocks: (u8, u8),
    /// The grid of block ids, a byte per block, row by row (bank, address).
    grid: (u8, u16),
    /// The metatile table: four tile map words per metatile (bank, address).
    metatiles: (u8, u16),
}

impl FieldMap {
    /// Size of the map in pixels.
    #[must_use]
    pub fn size(&self) -> (i32, i32) {
        (i32::from(self.blocks.0) * 256, i32::from(self.blocks.1) * 256)
    }

    /// Where the map's data sits in the ROM: the grid of block ids and the metatile table, as
    /// `(bank, address)` each. Two maps with the same size and the same two pointers are the same
    /// layer.
    #[must_use]
    pub fn layout(&self) -> ((u8, u16), (u8, u16)) {
        (self.grid, self.metatiles)
    }

    /// Whether the world pixel is inside the map.
    #[must_use]
    pub fn contains(&self, x: i32, y: i32) -> bool {
        let (width, height) = self.size();
        (0..width).contains(&x) && (0..height).contains(&y)
    }

    /// The tile map word of the 8 x 8 tile that holds world pixel `(x, y)`, as `06:F089` gives
    /// it: a pixel outside the map gives 0 (tile 0, palette 0).
    #[must_use]
    pub fn tile_word(&self, rom: Rom<'_>, x: i32, y: i32) -> u16 {
        if !self.contains(x, y) {
            return 0;
        }
        let (x, y) = (x as u32, y as u32);
        let (block_x, block_y) = (x >> 8, y >> 8);
        let (grid_bank, grid_address) = self.grid;
        let id = rom.byte(
            grid_bank,
            grid_address.wrapping_add((block_y * u32::from(self.blocks.0) + block_x) as u16),
        );
        // The block's definition: 16 x 16 cells of 16 x 16 pixels, a word each (the metatile). A block of a pack map
        // from `$78` is not in the game's table (which ends there): its definition follows the grid in the pack's data.
        let definition = if id >= ssd_mod::map::NEW_BLOCK_BASE {
            let grid = u32::from(grid_bank) << 16 | u32::from(grid_address);
            let cells = usize::from(self.blocks.0) * usize::from(self.blocks.1);
            let chunk = |chunk: u8| {
                let slot = ssd_mod::map::chunk_slot(self.id, chunk);
                ssd_mod::find(
                    |bus| rom.byte((bus >> 16) as u8, bus as u16),
                    ssd_mod::Family::MapBlocksMore,
                    slot,
                )
            };
            // A block the image does not define reads as cell 0 (the definition is outside the ROM).
            ssd_mod::map::block_definition_word(grid, cells, id, chunk).unwrap_or(0)
        } else {
            rom.word(BLOCK_TABLE_BANK, BLOCK_TABLE.wrapping_add(u16::from(id) * 2))
        };
        let (definition_bank, definition_address) = ((definition >> 8) as u8, definition << 8);
        let cell = (y & 0xF0) | ((x & 0xFF) >> 4);
        let metatile =
            rom.word(definition_bank, definition_address.wrapping_add((cell * 2) as u16));
        // Four words a metatile with a row stride of 0x40 bytes; bit 3 of the pixel picks the
        // quarter. The words are stored high byte first.
        let (bank, address) = self.metatiles;
        let table = u32::from(address) + ((u32::from(metatile) & 0x3FDE) << 1);
        let bank = bank.wrapping_add((table >> 16) as u8);
        let quarter = (((x & 8) >> 2) | ((y & 8) << 3)) & 0x42;
        let address = ((table & 0xFFFF) as u16).wrapping_add(quarter as u16);
        u16::from(rom.byte(bank, address)) << 8 | u16::from(rom.byte(bank, address.wrapping_add(1)))
    }
}

/// The NPC slots from before the last script step. Feed each frame to [`FieldHistory::capture`],
/// including frames that are not drawn.
#[derive(Default)]
pub struct FieldHistory {
    previous: Option<(u8, u8, NpcSlots)>,
}

impl FieldHistory {
    /// The field for the next NMI. `03:94A7` builds the NPC poses before a script can move or
    /// turn anyone and before the tick advances. A map load can replace the slots without a tick.
    pub fn capture(&mut self, wram: &[u8]) -> Option<FieldState> {
        let previous = self.previous.take();
        let mut state = FieldState::from_wram(wram)?;
        let tick = wram[FRAME_COUNTER];
        self.previous = Some((state.map_id, tick, state.npcs));
        if let Some((map, last, npcs)) = previous
            && map == state.map_id
            && last == tick.wrapping_sub(1)
        {
            state.npcs = npcs;
        }
        Some(state)
    }
}

/// The work RAM variables the field's world is built from, copied out of the machine.
///
/// Take it from the work RAM as it stood when the frame's NMI ran, which is the end of the
/// previous frame's run. For a sequence of frames use [`FieldHistory`] to follow the NPCs too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldState {
    /// `$24`: the main loop's state (bit 7: just entered).
    pub game_mode: u8,
    /// `$01A0`.
    pub map_id: u8,
    /// `$01E7`; bit 7 selects the other object-drawing path.
    pub copy_select: u8,
    pub map: FieldMap,
    /// The camera in world pixels (`$33`, `$35`).
    pub camera: (u16, u16),
    /// The map object table (`$1000`).
    pub(crate) objects: [[u8; OBJECT_SIZE]; OBJECT_COUNT],
    /// The second object list (`$1180`).
    pub(crate) npcs: NpcSlots,
    /// The roaming animals (`$0C43`).
    pub(crate) walkers: [[u8; WALKER_SIZE]; WALKER_COUNT],
    /// The second list's animation offset, from bit 4 of `$4F` when the game built the poses now on screen.
    pub(crate) npc_frame: u8,
}

impl FieldState {
    /// Reads the field variables out of the 128 KiB of work RAM (`$7E:0000` is index 0). `None`
    /// when there is no map header (no size).
    #[must_use]
    pub fn from_wram(wram: &[u8]) -> Option<Self> {
        if wram.len() < OBJECTS + OBJECT_COUNT * OBJECT_SIZE {
            return None;
        }
        let word = |at: usize| u16::from(wram[at]) | u16::from(wram[at + 1]) << 8;
        let (height, width) = (wram[MAP_HEIGHT], wram[MAP_WIDTH]);
        if width == 0 || height == 0 {
            return None;
        }
        let map = FieldMap {
            id: wram[MAP_ID],
            blocks: (width, height),
            grid: (wram[MAP_GRID + 2], word(MAP_GRID)),
            metatiles: (wram[MAP_METATILES + 2], word(MAP_METATILES)),
        };
        let mut objects = [[0; OBJECT_SIZE]; OBJECT_COUNT];
        for (index, object) in objects.iter_mut().enumerate() {
            let at = OBJECTS + index * OBJECT_SIZE;
            object.copy_from_slice(&wram[at..at + OBJECT_SIZE]);
        }
        let mut npcs = [[0; NPC_SIZE]; NPC_COUNT];
        for (index, npc) in npcs.iter_mut().enumerate() {
            let at = NPCS + index * NPC_SIZE;
            npc.copy_from_slice(&wram[at..at + NPC_SIZE]);
        }
        let mut walkers = [[0; WALKER_SIZE]; WALKER_COUNT];
        for (index, walker) in walkers.iter_mut().enumerate() {
            let at = WALKERS + index * WALKER_SIZE;
            walker.copy_from_slice(&wram[at..at + WALKER_SIZE]);
        }
        Some(Self {
            game_mode: wram[GAME_MODE],
            map_id: wram[MAP_ID],
            copy_select: wram[COPY_SELECT],
            map,
            camera: (word(CAMERA_X), word(CAMERA_Y)),
            objects,
            npcs,
            walkers,
            // The NMI uploads the previous OAM before 03:94A7 builds the next poses.
            npc_frame: (wram[FRAME_COUNTER].wrapping_sub(1) >> 3) & 2,
        })
    }

    /// Whether the main loop is in a state that shows the field (see [`is_field_mode`]).
    #[must_use]
    pub fn is_field(&self) -> bool {
        is_field_mode(self.game_mode)
    }

    /// The state of a frame in a town (`$01`) whose room is on screen. The game draws a room
    /// through the same lookup as a field map (map ids `$30` to `$3F` are 1 x 1 rooms in the
    /// same table, `06:F2DE`), but it does not load the room's header into work RAM while it
    /// stays in the town: the size and the grid there are the last field map's. This reads the
    /// room's from its record; the metatile table is the room's own in work RAM. Any other state
    /// is returned as it is.
    #[must_use]
    pub fn in_room(mut self, rom: Rom<'_>) -> Self {
        if self.game_mode & 0x7F != TOWN_MODE || self.map_id < FIRST_ROOM {
            return self;
        }
        let record = rom.word(MAP_TABLE_BANK, MAP_TABLE.wrapping_add(u16::from(self.map_id) * 2));
        let (width, height) =
            (rom.byte(MAP_TABLE_BANK, record), rom.byte(MAP_TABLE_BANK, record.wrapping_add(1)));
        if width == 0 || height == 0 {
            return self;
        }
        self.map.blocks = (width, height);
        self.map.grid = (MAP_TABLE_BANK, record.wrapping_add(2));
        self
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn put(rom: &mut [u8], bank: u8, address: u16, bytes: &[u8]) {
        let offset = usize::from(bank) * 0x8000 + usize::from(address - 0x8000);
        rom[offset..offset + bytes.len()].copy_from_slice(bytes);
    }

    /// The metatile at cell `(cx, cy)` of block `n` in the synthetic ROM.
    fn metatile_of(n: u8, cx: u32, cy: u32) -> u16 {
        (((cx + 16 * cy) * 4 + u32::from(n) * 8) % 0x100) as u16 * 2
    }

    /// A small `LoROM` image holding a map of 2 x 1 blocks (ids 0 and 1, the grid at `04:8000`),
    /// the block table at `06:F1EE` pointing at the definitions in bank 2, and the metatile table
    /// at `03:8000` (the quarters of metatile `m` are the tile words `0x2000 | m & 0x3FDE | q`).
    pub(crate) fn synthetic_rom() -> Vec<u8> {
        let mut rom = vec![0; 0x60000];
        put(&mut rom, 4, 0x8000, &[0, 1]);
        put(&mut rom, 6, BLOCK_TABLE, &[0x82, 0x02, 0x84, 0x02]);
        for n in 0..2_u8 {
            let mut cells = Vec::new();
            for cy in 0..16 {
                for cx in 0..16 {
                    cells.extend_from_slice(&metatile_of(n, cx, cy).to_le_bytes());
                }
            }
            put(&mut rom, 2, 0x8000 + 0x200 * (u16::from(n) + 1), &cells);
        }
        for m in 0..0x200_u16 {
            let masked = m & 0x3FDE;
            for (quarter, offset) in [(0_u16, 0_u16), (1, 2), (2, 0x40), (3, 0x42)] {
                let word = 0x2000 | masked | quarter;
                put(&mut rom, 3, 0x8000 + (masked << 1) + offset, &word.to_be_bytes());
            }
        }
        rom
    }

    pub(crate) fn synthetic_map() -> FieldMap {
        FieldMap { id: 0, blocks: (2, 1), grid: (4, 0x8000), metatiles: (3, 0x8000) }
    }

    #[test]
    fn a_world_pixel_resolves_through_block_cell_and_quarter() {
        let rom = synthetic_rom();
        let map = synthetic_map();
        let points = [(0, 0), (8, 0), (0, 8), (8, 8), (100, 37), (255, 255), (256, 0), (511, 200)];
        for (x, y) in points {
            let (block, cx, cy) = (x / 256, (x % 256) / 16, y / 16);
            let metatile = metatile_of(block as u8, cx as u32, cy as u32);
            let quarter = ((x / 8) & 1) as u16 + 2 * ((y / 8) & 1) as u16;
            let expected = 0x2000 | (metatile & 0x3FDE) | quarter;
            assert_eq!(map.tile_word(Rom(&rom), x, y), expected, "pixel ({x}, {y})");
        }
    }

    #[test]
    fn a_new_block_of_a_pack_map_is_read_from_the_definitions_after_its_grid() {
        let mut rom = synthetic_rom();
        // The grid at 04:8000 holds the original block 0 and the new block $78; the grid pads to 256 bytes, so the
        // definition of $78 is at 04:8100, and its first cells are the metatiles 6 and 0x20 (words 12 and 64).
        put(&mut rom, 4, 0x8000, &[0, 0x78]);
        let mut cells = vec![0_u8; 512];
        cells[..4].copy_from_slice(&[12, 0, 64, 0]);
        put(&mut rom, 4, 0x8100, &cells);
        let map = synthetic_map();
        let expected = |metatile: u16, quarter: u16| 0x2000 | (metatile & 0x3FDE) | quarter;
        assert_eq!(map.tile_word(Rom(&rom), 256, 0), expected(12, 0), "cell 0 of the new block");
        assert_eq!(map.tile_word(Rom(&rom), 256 + 8, 8), expected(12, 3), "its last quarter");
        assert_eq!(map.tile_word(Rom(&rom), 256 + 16, 0), expected(64, 0), "cell 1");
        assert_eq!(
            map.tile_word(Rom(&rom), 256 + 32, 0),
            expected(0, 0),
            "an empty cell is metatile 0"
        );
        // An original block still reads the game's own table
        assert_eq!(map.tile_word(Rom(&rom), 0, 0), expected(metatile_of(0, 0, 0), 0));
    }

    #[test]
    fn a_pixel_outside_the_map_is_tile_zero() {
        let rom = synthetic_rom();
        let map = synthetic_map();
        for (x, y) in [(-1, 0), (0, -1), (512, 0), (0, 256), (i32::MIN, i32::MAX)] {
            assert!(!map.contains(x, y));
            assert_eq!(map.tile_word(Rom(&rom), x, y), 0);
        }
        assert!(map.contains(511, 255));
    }

    #[test]
    fn rom_reads_stay_inside_the_image() {
        let rom = [1_u8, 2, 3];
        let rom = Rom(&rom);
        assert_eq!(rom.byte(0, 0x8001), 2);
        assert_eq!(rom.word(0, 0x8001), 0x0302);
        assert_eq!(rom.byte(0, 0x8003), 0, "past the image");
        assert_eq!(rom.byte(0, 0x7FFF), 0, "not ROM");
    }

    #[test]
    fn the_state_is_read_from_work_ram() {
        let mut wram = vec![0; 0x20000];
        assert_eq!(FieldState::from_wram(&wram), None, "no map size");
        wram[MAP_WIDTH] = 9;
        wram[MAP_HEIGHT] = 11;
        wram[MAP_GRID..MAP_GRID + 3].copy_from_slice(&[0x34, 0x92, 0x0B]);
        wram[MAP_METATILES..MAP_METATILES + 3].copy_from_slice(&[0x00, 0xA0, 0x0C]);
        wram[CAMERA_X..CAMERA_X + 2].copy_from_slice(&0x0123_u16.to_le_bytes());
        wram[CAMERA_Y..CAMERA_Y + 2].copy_from_slice(&0x0456_u16.to_le_bytes());
        wram[GAME_MODE] = 0x86;
        wram[MAP_ID] = 5;
        wram[FRAME_COUNTER] = 1;
        let state = FieldState::from_wram(&wram).unwrap();
        assert_eq!(state.map.blocks, (9, 11));
        assert_eq!(state.map.size(), (2304, 2816));
        assert_eq!(state.map.grid, (0x0B, 0x9234));
        assert_eq!(state.map.metatiles, (0x0C, 0xA000));
        assert_eq!(state.camera, (0x123, 0x456));
        assert!(state.is_field(), "bit 7 only says 'just entered'");
        wram[FRAME_COUNTER] = 16;
        assert_eq!(FieldState::from_wram(&wram).unwrap(), state);
        wram[FRAME_COUNTER] = 17;
        assert_ne!(FieldState::from_wram(&wram).unwrap(), state, "the NPCs change pose");
        wram[GAME_MODE] = 0x05;
        assert!(FieldState::from_wram(&wram).unwrap().is_field(), "the map after a building");
        wram[GAME_MODE] = 0x07;
        assert!(!FieldState::from_wram(&wram).unwrap().is_field());
    }

    #[test]
    fn a_towns_room_is_read_from_its_record_in_the_map_table() {
        let mut rom = synthetic_rom();
        // The record of map 48: 1 x 1 blocks, its grid (one block id) right after
        put(&mut rom, 6, 0xF2DE + 2 * 48, &0xF846_u16.to_le_bytes());
        put(&mut rom, 6, 0xF846, &[1, 1, 0x70]);
        let mut wram = vec![0; 0x20000];
        wram[MAP_WIDTH] = 9;
        wram[MAP_HEIGHT] = 11;
        wram[MAP_GRID..MAP_GRID + 3].copy_from_slice(&[0x60, 0xF3, 0x06]);
        wram[MAP_METATILES..MAP_METATILES + 3].copy_from_slice(&[0x00, 0xFA, 0x08]);
        wram[MAP_ID] = 48;
        wram[GAME_MODE] = 0x01;
        let state = FieldState::from_wram(&wram).unwrap().in_room(Rom(&rom));
        assert_eq!(state.map.blocks, (1, 1));
        assert_eq!(state.map.grid, (6, 0xF848));
        assert_eq!(state.map.metatiles, (8, 0xFA00), "the room's own table is in work RAM");
        wram[GAME_MODE] = 0x06;
        let state = FieldState::from_wram(&wram).unwrap().in_room(Rom(&rom));
        assert_eq!(state.map.blocks, (9, 11), "only a town's frames");
        wram[GAME_MODE] = 0x01;
        wram[MAP_ID] = 0;
        let state = FieldState::from_wram(&wram).unwrap().in_room(Rom(&rom));
        assert_eq!(state.map.blocks, (9, 11), "only a room");
    }
}
