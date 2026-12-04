//! A pack map with a field set against the real game: its tiles in VRAM and on the screen, the collision and the ground of its
//! own table, a battle and its return, a menu, and a map of the original after it (its tiles intact).
//!
//! The pack is made here: a set `city` of three stamps drawn in code (a floor, a wall and a fence), a 2 x 2 map of one new
//! block, a weak group for the battle, and scenes that start the battle and go to the original's map 5 and back. With
//! `SSD_STAMPS` set to the folder `tools/mods/field-stamps.py` writes (stamps `asphalt` and `house`, and `city.toml`), the set
//! is read from there instead, drawn from a street and a house (the fence is then left out).
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test field_set_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    Color, DEFAULT_WRAM_SEED, HookTable, Joypad, Machine, MemorySaveStore, NullAudio,
};

const GAME_MODE: usize = 0x24;
const BATTLE: u8 = 0x02;
const MAP_ID: u32 = 0x7E_01A0;
const LEADER: u32 = 0x7E_01A2;
/// The shadow of the background palette's row 4 (colours 0 to 15, `$0280-$029F`).
const ROW_4: u32 = 0x7E_0280;
const FIELD_STATE: u32 = 0x7E_0025;
const SCENE_STATE: u32 = 0x7E_1648;
const SCENE_ID: u32 = 0x7E_01D8;
const FLAGS: u32 = 0x7E_0170;
/// The pointer to the metatile table the game keeps (`$0707-$0709`).
const TABLE_POINTER: u32 = 0x7E_0707;
/// The frames from the power-on, with no input, by which a chapter's save is on its map.
const TO_THE_MAP: u32 = 600;
const MAP: u8 = 64;
/// The scenes: a battle on the map, to the original's map 5, and back to the pack map.
const FIGHT: u8 = 82;
const TO_ORIGINAL: u8 = 83;
const TO_PACK: u8 = 84;
const WEAK: u8 = 113;
const WON_FLAG: u8 = 40;
/// Where the map's cells are: the wall row, in 16-pixel cells of the block (16 x 16 of them).
const WALL_ROW: usize = 10;
/// The row of fences (their upper quarters are walls, the lower ones free) in the left half, and of walls in the right.
const FENCE_ROW: usize = 3;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// The colour of palette row `row` (2 to 5), index `i`: distinct for every row and index, never zero.
fn colour(row: u16, i: u16) -> u16 {
    row * 0x100 + i
}

/// The RGBA the picture of such a colour holds (the pack reads it back with a shift of three).
fn rgba(colour: u16) -> [u8; 4] {
    [(colour & 31) as u8, (colour >> 5 & 31) as u8, (colour >> 10 & 31) as u8]
        .map(|v| v << 3)
        .into_iter()
        .chain([255])
        .collect::<Vec<_>>()
        .try_into()
        .unwrap()
}

/// A picture of `cols` x 1 cells of palette row `row`, with a pattern of colours that `seed` changes.
fn picture(cols: u32, row: u16, seed: u32) -> Vec<u8> {
    let (width, height) = (16 * cols, 16);
    let mut pixels = Vec::new();
    for y in 0..height {
        for x in 0..width {
            let index = 1 + ((x / 2 + (y / 2) * seed + seed) % 15) as u16;
            pixels.extend(rgba(colour(row, index)));
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
    out
}

/// The set's files: the set file, the palette and the pictures, by name. The stamps are `asphalt`, `house` and `fence`.
fn set_files() -> Vec<(String, Vec<u8>)> {
    if let Ok(dir) = std::env::var("SSD_STAMPS") {
        return std::fs::read_dir(dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| {
                entry.file_name().to_string_lossy().ends_with(".png")
                    || entry.file_name().to_string_lossy().ends_with(".toml")
            })
            .map(|entry| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    std::fs::read(entry.path()).unwrap(),
                )
            })
            .collect();
    }
    let rows: Vec<String> = (2..6_u16)
        .map(|r| {
            let colours: Vec<String> = (0..16_u16)
                .map(|i| if i == 0 { "0".into() } else { colour(r, i).to_string() })
                .collect();
            format!("[{}]", colours.join(", "))
        })
        .collect();
    let set = "palette = \"city.pal.toml\"\n\n\
        [[stamp]]\nname = \"asphalt\"\npicture = \"asphalt.png\"\nrow = 3\nwalk = [\"free free\", \"free free\"]\nground = \"plain\"\n\n\
        [[stamp]]\nname = \"house\"\npicture = \"house.png\"\nrow = 2\nwalk = [\"wall wall\", \"wall wall\"]\nground = \"plain\"\n\n\
        [[stamp]]\nname = \"fence\"\npicture = \"fence.png\"\nrow = 2\nwalk = [\"wall wall\", \"free free\"]\nground = \"plain\"\n\n\
        ";
    vec![
        ("city.toml".to_owned(), set.as_bytes().to_vec()),
        ("city.pal.toml".to_owned(), format!("rows = [{}]", rows.join(", ")).into_bytes()),
        ("asphalt.png".to_owned(), picture(1, 3, 1)),
        ("house.png".to_owned(), picture(1, 2, 3)),
        ("fence.png".to_owned(), picture(1, 2, 7)),
    ]
}

/// Whether the set's fence is there (the real stamps have none).
fn has_fence() -> bool {
    std::env::var("SSD_STAMPS").is_err()
}

/// The 2 x 2 map of one new block: asphalt, a row of wall across it and a row of fences.
fn pack_map() -> String {
    let mut cells = Vec::new();
    for row in 0..16 {
        for column in 0..16 {
            let cell = if row == WALL_ROW {
                "house:0"
            } else if row == FENCE_ROW {
                if has_fence() && column < 8 { "fence:0" } else { "house:0" }
            } else {
                "asphalt:0"
            };
            cells.push(cell);
        }
    }
    format!(
        r#"{{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 2, "tilewidth": 256, "tileheight": 256,
  "properties": [ {{ "name": "music_like", "type": "int", "value": 5 }}, {{ "name": "palette_like", "type": "int", "value": 5 }},
    {{ "name": "field_set", "type": "string", "value": "city" }} ],
  "tilesets": [ {{ "firstgid": 1, "name": "blocks", "tilecount": 120 }},
    {{ "firstgid": 121, "name": "new", "tilecount": 1, "tiles": [ {{ "id": 0, "properties": [ {{ "name": "metatiles", "type": "string", "value": "{}" }} ] }} ] }} ],
  "layers": [ {{ "type": "tilelayer", "name": "blocks", "width": 2, "height": 2, "data": [121, 121, 121, 121] }},
    {{ "type": "objectgroup", "name": "objects", "objects": [] }},
    {{ "type": "objectgroup", "name": "zones", "objects": [] }},
    {{ "type": "objectgroup", "name": "start", "objects": [ {{ "name": "start", "x": 64, "y": 8 }} ] }} ] }}"#,
        cells.join(",")
    )
}

/// The files of the test pack.
fn pack_files(rom: &[u8]) -> Vec<(String, Vec<u8>)> {
    let manifest = format!(
        "[pack]\nid = \"test.fieldset\"\nname = \"Field set\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
         [[field_set]]\nid = \"city\"\nfile = \"city.toml\"\n\n[[map]]\nid = {MAP}\nfile = \"map.tmj\"\n\n\
         [[tables]]\nfile = \"tables.toml\"\n\n[[chapters]]\nfile = \"chapters.toml\"\n\n\
         [[scene]]\nid = {FIGHT}\nfile = \"fight.scene\"\n[[scene]]\nid = {TO_ORIGINAL}\nfile = \"to-original.scene\"\n\
         [[scene]]\nid = {TO_PACK}\nfile = \"to-pack.scene\"\n",
        ssd_rom::crc32(rom)
    );
    let tables = format!(
        "[[unit]]\nid = 105\nname = \"Weakling\"\nclass = 1\nlevel = 1\nhp = 1\nbp = 1000\nki = 50\ndefence = 30\n\
         tie = 7\nexp = 5\nsprite_like = 4\n\n[[unit.command]]\nid = 0\nattr = 16\nfactor = 1\n\n\
         [[group]]\nid = {WEAK}\nunits = [105]\n"
    );
    let chapters = format!(
        "[[chapter]]\nid = \"city\"\nname = \"City\"\nmap = {MAP}\nleader = [200, 130]\nfollower = [72, 10]\n\
         party = [{{ character = 0, level = 20 }}]\n"
    );
    let mut files = vec![
        ("pack.toml".to_owned(), manifest.into_bytes()),
        ("tables.toml".to_owned(), tables.into_bytes()),
        ("chapters.toml".to_owned(), chapters.into_bytes()),
        ("map.tmj".to_owned(), pack_map().into_bytes()),
        (
            "fight.scene".to_owned(),
            format!("scene fight:\n    battle {WEAK}, $00, won\n    end\nwon:\n    setflag {WON_FLAG}\n    end\n")
                .into_bytes(),
        ),
        (
            "to-original.scene".to_owned(),
            b"scene away:\n    gomap $80, 5, 1024, 768\n    end\n".to_vec(),
        ),
        (
            "to-pack.scene".to_owned(),
            format!("scene back:\n    gomap $80, {MAP}, 72, 10\n    end\n").into_bytes(),
        ),
    ];
    files.extend(set_files());
    files
}

struct Run {
    machine: Machine,
    /// The set's data as the builder gives it, for the checks.
    built: ssd_mod::field_set::Built,
}

impl Run {
    fn start() -> Self {
        let rom = rom();
        let dir = std::env::temp_dir().join(format!(
            "ssd-field-set-pack-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, bytes) in pack_files(&rom) {
            std::fs::write(dir.join(name), bytes).unwrap();
        }
        let pack = ssd_mod::Pack::open(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let packs = [pack.unwrap()];
        let options =
            ssd_mod::CheckOptions { chapter: Some("city".to_owned()), ..Default::default() };
        ssd_mod::check_set(&rom, &packs, options).expect("accepted");
        let image = ssd_mod::build(&rom, &packs, Some("city")).unwrap().bytes;
        // The data the game must show: what the builder makes of the set for the map.
        let sets = packs[0].field_sets().unwrap();
        let map = packs[0].map(&packs[0].manifest.map[0]).unwrap().unwrap();
        let built = ssd_mod::field_set::build_set(&rom, &sets[0], &[(MAP, &map)]).unwrap();
        let chapter = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap().remove(0);
        let game = Game::from_rom(&rom).unwrap().with_image(&image);
        let save = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap().save;
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), save.as_bytes().to_vec());
        let mut machine =
            Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
                .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        ssd_game::cheats::install(&mut table);
        machine.set_hook_table(Some(table));
        let mut run = Self { machine, built };
        run.wait(TO_THE_MAP);
        assert_eq!((run.mode(), run.byte(MAP_ID)), (0, MAP), "the chapter's map, with no input");
        run
    }

    fn step(&mut self, pad: Joypad) {
        self.machine.run_frame(pad, &mut NullAudio).unwrap();
    }

    fn wait(&mut self, frames: u32) {
        for _ in 0..frames {
            self.step(Joypad::default());
        }
    }

    fn press(&mut self, pad: Joypad, frames: u32) {
        for _ in 0..frames {
            self.step(pad);
        }
    }

    fn bytes(&self, address: u32, len: usize) -> Vec<u8> {
        let at = (address - 0x7E_0000) as usize;
        self.machine.wram()[at..at + len].to_vec()
    }

    fn byte(&self, address: u32) -> u8 {
        self.bytes(address, 1)[0]
    }

    fn mode(&self) -> u8 {
        self.machine.wram()[GAME_MODE]
    }

    fn leader(&self) -> (u16, u16) {
        let bytes = self.bytes(LEADER, 4);
        (u16::from_le_bytes([bytes[0], bytes[1]]), u16::from_le_bytes([bytes[2], bytes[3]]))
    }

    fn flag(&self, flag: u8) -> bool {
        self.byte(FLAGS + u32::from(flag / 8)) & (1 << (flag % 8)) != 0
    }

    fn start_scene(&mut self, id: u8) {
        self.machine.write_wram(SCENE_ID, &[id]).unwrap();
        self.machine.write_wram(SCENE_STATE, &[0x80]).unwrap();
    }

    /// The VRAM words of the field's tile set, `$3000` on, as many as the set's tiles.
    fn tile_words(&self) -> Vec<u16> {
        self.machine.vram()[0x3000..0x3000 + 16 * self.built.tile_count()].to_vec()
    }

    /// The tiles of the set as VRAM words.
    fn set_words(&self) -> Vec<u16> {
        self.built.tiles.chunks(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect()
    }

    /// The number of pixels of the screen that have BGR15 `colour` (to five bits a channel).
    fn pixels_of(&self, colour: u16) -> usize {
        let frame = self.machine.frame();
        let wanted = [(colour & 31) as u8, (colour >> 5 & 31) as u8, (colour >> 10 & 31) as u8];
        frame.pixels.iter().filter(|c: &&Color| [c.r >> 3, c.g >> 3, c.b >> 3] == wanted).count()
    }

    /// The pointer to the metatile table, as the game keeps it.
    fn table(&self) -> u32 {
        let bytes = self.bytes(TABLE_POINTER, 3);
        u32::from(bytes[0]) | u32::from(bytes[1]) << 8 | u32::from(bytes[2]) << 16
    }
}

/// The set's tiles are in VRAM and the screen draws the set's colours, not the original map 5's.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_sets_tiles_are_in_vram_and_on_the_screen() {
    let run = Run::start();
    assert_ne!(run.table(), 0x09_EFB0, "the metatile table is the set's");
    assert!(run.built.tile_count() > 0);
    assert_eq!(run.tile_words(), run.set_words(), "the set's tiles from $3000");
    // The floor's colours (row 3) are on the screen; the original's tile art would not have them.
    let seen = (1..16).filter(|&i| run.pixels_of(colour(3, i)) > 0).count();
    if has_fence() {
        assert!(seen >= 5, "the floor's colours are drawn ({seen} of 15)");
    }
}

/// The leader stops at a wall and walks on over free ground; a fence cell (walls above, free below) lets it in by half a
/// cell, which only the quarter's attribute can say.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_leader_stops_at_a_wall_quarter_and_walks_on_free_ones() {
    let mut run = Run::start();
    let (x0, y0) = run.leader();
    // Free ground to the right and back.
    run.press(Joypad { right: true, ..Joypad::default() }, 40);
    let (x1, y1) = run.leader();
    assert!(x1 > x0 + 20 && y1 == y0, "free ground: {x0},{y0} to {x1},{y1}");
    run.press(Joypad { left: true, ..Joypad::default() }, 40);
    assert_eq!(run.leader(), (x0, y0), "back where it started");
    // Down to the wall row, whose first pixel row is `16 * WALL_ROW`.
    run.press(Joypad { down: true, ..Joypad::default() }, 120);
    let (_, y2) = run.leader();
    let wall = 16 * WALL_ROW as u16;
    assert!(y2 > y0 + 10, "it walked down: {y0} to {y2}");
    assert!(
        y2 <= wall + 8 && y2 >= wall - 24,
        "it stopped at the wall that starts at {wall}: {y2}"
    );
    run.press(Joypad { down: true, ..Joypad::default() }, 60);
    assert_eq!(run.leader().1, y2, "and stays there");
    // Up to the wall of the row of fences.
    let mut run = Run::start();
    run.press(Joypad { up: true, ..Joypad::default() }, 200);
    let (_, y_wall) = run.leader();
    let fence_bottom = 16 * (FENCE_ROW as u16 + 1);
    assert!(
        y_wall >= fence_bottom && y_wall <= fence_bottom + 16,
        "it stopped under the wall: {y_wall}"
    );
    if has_fence() {
        // Left to the fences' column, then up: a fence lets the leader in by a quarter's height more than a wall does.
        run.press(Joypad { left: true, ..Joypad::default() }, 90);
        run.press(Joypad { up: true, ..Joypad::default() }, 60);
        let (x, y_fence) = run.leader();
        assert!(x < 16 * 8, "in the left half: {x}");
        assert_eq!(
            y_fence + 8,
            y_wall,
            "a fence's free lower half is walked into: {y_fence} against {y_wall}"
        );
    }
}

/// The hooks sit on the instructions the design read: each key is the store (or the call) the note names.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_hooks_sit_on_the_instructions_the_design_names() {
    let rom = rom();
    let at = |bank: usize, address: usize| bank * 0x8000 + address - 0x8000;
    // `JSL $008DAC` after the field's tile upload, `STA $0D88` of the walk byte, `STA $0736` of the ground byte (after the
    // `LDA $0186D8,X`), and `INC $0715` that ends the palette copy.
    assert_eq!(rom[at(0, 0x8C84)..][..4], [0x22, 0xAC, 0x8D, 0x00]);
    assert_eq!(rom[at(1, 0x84BE)..][..3], [0x8D, 0x88, 0x0D]);
    assert_eq!(rom[at(1, 0x8460)..][..7], [0xBF, 0xD8, 0x86, 0x01, 0x8D, 0x36, 0x07]);
    assert_eq!(rom[at(0, 0x88D4)..][..3], [0xEE, 0x15, 0x07]);
    // `LDA $01A1`, the first instruction of the row-4 palette animation.
    assert_eq!(rom[at(6, 0xEBC1)..][..3], [0xAD, 0xA1, 0x01]);
}

/// A battle on the map, its return, a menu, and a trip to an original map and back.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_battle_a_menu_and_a_map_of_the_original_leave_the_tiles_right() {
    let mut run = Run::start();
    let set = run.set_words();
    // A battle.
    run.start_scene(FIGHT);
    let mut seen = false;
    for frame in 0..20_000_u32 {
        if run.flag(WON_FLAG) && run.mode() == 0 {
            break;
        }
        seen |= run.mode() & 0x7F == BATTLE;
        let a = frame % 32 < 4;
        run.step(Joypad { a, ..Joypad::default() });
    }
    assert!(seen && run.flag(WON_FLAG), "the battle is fought and won");
    run.wait(300);
    assert_eq!((run.mode(), run.byte(MAP_ID)), (0, MAP));
    assert_eq!(run.tile_words(), set, "the tiles after the battle's return");
    // A menu: a press of A on the field opens it (the field state changes), B closes it.
    let field_state = run.byte(FIELD_STATE);
    run.press(Joypad { a: true, ..Joypad::default() }, 4);
    run.wait(60);
    let opened = run.byte(FIELD_STATE) != field_state;
    run.press(Joypad { b: true, ..Joypad::default() }, 4);
    run.wait(120);
    assert!(opened, "the menu opened");
    assert_eq!((run.mode(), run.byte(FIELD_STATE)), (0, field_state), "the field again");
    assert_eq!(run.tile_words(), set, "the tiles after the menu");
    // An original map and back.
    run.start_scene(TO_ORIGINAL);
    run.wait(400);
    assert_eq!(run.byte(MAP_ID), 5);
    assert_eq!(run.table(), 0x09_EFB0, "the original's metatile table again");
    let original = run.machine.vram()[0x3000..0x3000 + 16 * 432].to_vec();
    assert_ne!(original[..set.len()], set[..], "the original's tiles are in VRAM");
    run.start_scene(TO_PACK);
    run.wait(400);
    assert_eq!(run.byte(MAP_ID), MAP);
    assert_eq!(run.tile_words(), set, "the set's tiles again");
}

/// The game's row-4 palette animation (`06:EBC1`) runs on map 5 and does not on a map of a set, whose music byte is map 5's: the
/// set's row 4 stays as it was built.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_row_4_cycle_is_off_for_a_map_of_a_set_and_runs_on_the_originals() {
    let mut run = Run::start();
    // The set's palette holds rows 2 to 5, so row 4 is its second 32 bytes after the first two rows' 64.
    let row4 = run.built.palette[64..96].to_vec();
    let mut changed = false;
    for _ in 0..160 {
        run.step(Joypad::default());
        changed |= run.bytes(ROW_4, 32) != row4;
    }
    assert!(!changed, "the set's row 4 is kept");
    run.start_scene(TO_ORIGINAL);
    run.wait(400);
    assert_eq!(run.byte(MAP_ID), 5);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..160 {
        run.step(Joypad::default());
        seen.insert(run.bytes(ROW_4, 32));
    }
    assert!(seen.len() >= 2, "the original's map 5 animates its row 4 ({} states)", seen.len());
}

/// A battle on a map of a set keeps the colours of its background: they go to the rows 4 and 5 by the same copy loop as
/// the field's rows 2 to 5, which the set must not take for the field's.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_battle_on_a_map_of_a_set_keeps_the_colours_of_its_background() {
    let mut run = Run::start();
    run.start_scene(FIGHT);
    for _ in 0..2000 {
        if run.mode() & 0x7F == BATTLE {
            break;
        }
        run.step(Joypad::default());
    }
    run.wait(600);
    assert_eq!(run.mode() & 0x7F, BATTLE, "the command screen");
    // Background 0 (the scene's `$00`) has the colour set 4: its 24-bit pointer in the table at `02:E4AA`.
    let rom = rom();
    let at = 2 * 0x8000 + (0xE4AA - 0x8000) + 4 * 3;
    let (low, high, bank) =
        (usize::from(rom[at]), usize::from(rom[at + 1]), usize::from(rom[at + 2] & 0x7F));
    let colours = bank * 0x8000 + (high << 8 | low) - 0x8000;
    assert_eq!(run.bytes(ROW_4, 128), rom[colours..colours + 128], "the background's colours");
}
