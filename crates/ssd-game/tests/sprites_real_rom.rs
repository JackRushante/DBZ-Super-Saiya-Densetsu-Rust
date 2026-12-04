//! The sprite sets of a pack map (`sprites_like`) against the real game: a chapter's save is loaded as a chapter's
//! session starts, and the walking figure, the objects' tiles and the sprite palettes are those the game loads for the map
//! the pack map names. And how a scene of a pack changes the walking figure. And a battle with new units that borrow a
//! sprite: they stand drawn as the units they borrow it from, and the battle goes on.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test sprites_real_rom -- --ignored --nocapture`.

use ssd_game::scripts::parse_timeline;
use ssd_oracle::{DEFAULT_WRAM_SEED, HookTable, Joypad, Machine, MemorySaveStore, NullAudio};
use std::fmt::Write as _;

const MAP_ID: usize = 0x01A0;
/// The sprite sets in use: the walking figure's (0 Goku, 1 Gohan, 2 Piccolo) and the map objects'.
const WALKER: usize = 0x01D2;
const OBJECT_SET: usize = 0x01D3;
/// The byte that names the walking figure of every map load while its bit 7 is set.
const WALKER_OVERRIDE: usize = 0x01D4;
const GOHAN: u8 = 1;
const PICCOLO: u8 = 2;
/// The object sets of map 9 (Bulma, the Namekians, Zarbon, Dodoria...) and of map 5.
const MAP_9_OBJECTS: u8 = 11;
const MAP_5_OBJECTS: u8 = 9;
/// No input: the chapter's session goes past the title into its save. Time for the map to load and for a scene to run.
const LOAD: &str = "1200 -
";
/// The follower and the leader of a test chapter on the pack map: object record 11 (Bulma) stands beside them.
const FOLLOWER: (u16, u16) = (128, 128);
const LEADER: (u16, u16) = (256, 248);

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// A 2 x 2 pack map of block 1 with object record 11 and `palette_like = 5`; `sprites` is its `sprites_like`.
fn pack_map(sprites: Option<u8>, zones: &str) -> String {
    let sprites = sprites.map_or_else(String::new, |like| {
        format!(r#", {{ "name": "sprites_like", "type": "int", "value": {like} }}"#)
    });
    r#"{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 2, "tilewidth": 256, "tileheight": 256,
  "properties": [ { "name": "music_like", "type": "int", "value": 5 },
    { "name": "palette_like", "type": "int", "value": 5 } SPRITES ],
  "tilesets": [ { "firstgid": 1, "name": "blocks", "tilecount": 120 } ],
  "layers": [ { "type": "tilelayer", "name": "blocks", "width": 2, "height": 2, "data": [2, 2, 2, 2] },
    { "type": "objectgroup", "name": "objects", "objects": [ { "x": 304, "y": 248, "properties": [
      { "name": "object", "type": "int", "value": 11 }, { "name": "message", "type": "int", "value": 0 } ] } ] },
    { "type": "objectgroup", "name": "zones", "objects": [ZONES] },
    { "type": "objectgroup", "name": "start", "objects": [ { "name": "start", "x": 256, "y": 248 } ] } ] }"#
        .replace("SPRITES", &sprites)
        .replace("ZONES", zones)
}

/// Where a test chapter starts, and the scene (if any) that a trigger around its leader starts.
struct Start<'a> {
    map: u8,
    leader: (u16, u16),
    follower: (u16, u16),
    sprites: Option<u8>,
    scene: Option<&'a str>,
    /// A tables file of the pack.
    tables: Option<&'a str>,
    /// The zones of the pack map, as the Tiled layer's objects.
    zones: &'a str,
    /// Further tables of `pack.toml`.
    manifest: &'a str,
}

impl Start<'_> {
    /// On the pack map 64, whose `sprites_like` is `sprites`.
    fn on_pack(sprites: Option<u8>) -> Self {
        Self {
            map: 64,
            leader: LEADER,
            follower: FOLLOWER,
            sprites,
            scene: None,
            tables: None,
            zones: "",
            manifest: "",
        }
    }
}

/// The game on the pack's image, on the chapter's save.
fn play(start: &Start<'_>) -> Machine {
    let rom = rom();
    let mut manifest = format!(
        "[pack]\nid = \"test.sprites\"\nname = \"Sprites\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
         [[map]]\nid = 64\nfile = \"map.tmj\"\n\n[[chapters]]\nfile = \"chapters.toml\"\n",
        ssd_rom::crc32(&rom)
    );
    let chapter = format!(
        "[[chapter]]\nid = \"sprites\"\nname = \"Sprites\"\nmap = {}\nleader = [{}, {}]\nfollower = [{}, {}]\n\
         party = [{{ character = 0 }}]\n",
        start.map, start.leader.0, start.leader.1, start.follower.0, start.follower.1
    );
    let dir = std::env::temp_dir().join(format!(
        "ssd-sprites-pack-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    if let Some(scene) = start.scene {
        manifest.push_str(
            "\n[[scene]]\nid = 82\nfile = \"go.scene\"\n\n[[triggers]]\nfile = \"triggers.toml\"\n",
        );
        std::fs::write(dir.join("go.scene"), scene).unwrap();
        let trigger = format!(
            "[[trigger]]\nmap = {}\nrect = [{}, {}, 64, 64]\nscene = 82\n",
            start.map,
            start.leader.0 - 32,
            start.leader.1 - 32
        );
        std::fs::write(dir.join("triggers.toml"), trigger).unwrap();
    }
    if let Some(tables) = start.tables {
        manifest.push_str(
            "
[[tables]]
file = \"tables.toml\"
",
        );
        std::fs::write(dir.join("tables.toml"), tables).unwrap();
    }
    manifest.push_str(start.manifest);
    std::fs::write(dir.join("pack.toml"), manifest).unwrap();
    std::fs::write(dir.join("map.tmj"), pack_map(start.sprites, start.zones)).unwrap();
    std::fs::write(dir.join("chapters.toml"), chapter).unwrap();
    let pack = ssd_mod::Pack::open(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    let packs = [pack.unwrap()];
    let options =
        ssd_mod::CheckOptions { chapter: Some("sprites".to_owned()), ..Default::default() };
    ssd_mod::check_set(&rom, &packs, options).expect("accepted");
    let image = ssd_mod::build(&rom, &packs, Some("sprites")).unwrap();
    let chapter = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap().remove(0);
    let game = ssd_catalogue::Game::from_rom(&rom).unwrap().with_image(&image.bytes);
    let synthesized =
        ssd_mod::chapter::synthesize(&game, &chapter, &ssd_mod::chapter::Source::Fresh).unwrap();
    let mut saves = MemorySaveStore::default();
    saves.0.insert("sav".to_owned(), synthesized.save.as_bytes().to_vec());
    let mut machine = Machine::with_image(
        image.bytes.clone(),
        ssd_rom::crc32(&rom),
        Box::new(saves),
        DEFAULT_WRAM_SEED,
    )
    .unwrap();
    let mut table = HookTable::new();
    ssd_game::mods::install(&mut table);
    machine.set_hook_table(Some(table));
    for joypad in parse_timeline(LOAD).unwrap() {
        machine.run_frame(joypad, &mut NullAudio).unwrap();
    }
    machine
}

/// The map, the walking figure and the object set the machine has.
fn sets(machine: &Machine) -> (u8, u8, u8) {
    let wram = machine.wram();
    (wram[MAP_ID], wram[WALKER], wram[OBJECT_SET])
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_pack_map_with_sprites_like_loads_the_sprites_of_that_map() {
    let nine = play(&Start {
        map: 9,
        leader: (1152, 1144),
        follower: (1024, 1024),
        sprites: None,
        scene: None,
        tables: None,
        zones: "",
        manifest: "",
    });
    assert_eq!(sets(&nine), (9, GOHAN, MAP_9_OBJECTS), "map 9 itself");
    let pack = play(&Start::on_pack(Some(9)));
    assert_eq!(sets(&pack), (64, GOHAN, MAP_9_OBJECTS), "Gohan walks, the objects of map 9");
    // The walking figure and object record 11 (Bulma) are drawn from the sprite tiles (`OBSEL` 0: VRAM words
    // `$0000-$1FFF`) with the sprite palettes.
    let differing =
        pack.vram()[..0x2000].iter().zip(&nine.vram()[..0x2000]).filter(|(a, b)| a != b).count();
    assert_eq!(differing, 0, "sprite tile words that differ from map 9's");
    assert_eq!(pack.cgram()[128..], nine.cgram()[128..], "the sprite palettes");
    // The background palette stays the one of `palette_like`.
    let five = play(&Start::on_pack(None));
    // Rows 2, 3 and 5: the game cycles some colours of row 4.
    for row in [32..64, 80..96] {
        assert_eq!(
            pack.cgram()[row.clone()],
            five.cgram()[row],
            "the background palettes of map 5"
        );
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn without_sprites_like_a_pack_map_loads_the_sprites_of_its_palette_map() {
    let pack = play(&Start::on_pack(None));
    assert_eq!(sets(&pack), (64, PICCOLO, MAP_5_OBJECTS));
}

/// A scene that sends the party to the pack map: the map loads its own sprites.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_scene_that_goes_to_a_pack_map_loads_its_sprites() {
    let arrived = play(&Start {
        map: 0,
        leader: (2160, 2688),
        follower: (2032, 2560),
        sprites: Some(9),
        scene: Some("scene go:\n    gomap 0, 64, 128, 128\n    end\n"),
        tables: None,
        zones: "",
        manifest: "",
    });
    assert_eq!(sets(&arrived), (64, GOHAN, MAP_9_OBJECTS));
}

/// The scene's `fade` must leave the sprite tiles alone. The original's `$28` is a battle's fade: it also copies 2 KiB of
/// a work RAM buffer over OBJ tiles `$41-$80`, which on the field are the walking figure's last frames, the flying ones
/// among them.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_fade_of_a_pack_scene_leaves_the_sprite_tiles() {
    let loaded = play(&Start::on_pack(Some(9)));
    let faded = play(&Start {
        scene: Some(
            "scene go:
    fade $8f
    wait $10
    gomap $80, 64, 128, 128
    fade $0f
    wait $10
    end
",
        ),
        ..Start::on_pack(Some(9))
    });
    let differing: Vec<usize> =
        (0..0x1000).filter(|&word| faded.vram()[word] != loaded.vram()[word]).collect();
    assert!(
        differing.is_empty(),
        "{} sprite tile words differ, from {:#06x}",
        differing.len(),
        differing[0]
    );
}

/// `$01D4` with bit 7 set names the walking figure of the map loads: the original's own scenes write it.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_scene_names_the_walking_figure_with_poke() {
    let poked = play(&Start {
        scene: Some("scene go:\n    poke $01d4, $82\n    gomap 0, 64, 128, 128\n    end\n"),
        ..Start::on_pack(Some(9))
    });
    assert_eq!(poked.wram()[WALKER_OVERRIDE], 0x82, "the scene ran");
    assert_eq!(sets(&poked), (64, PICCOLO, MAP_9_OBJECTS), "Piccolo walks, the objects stay");
}

/// The battle's start and its first round: A pressed 2 frames of every 40. How long a round takes depends on the game's
/// random rolls: one against three of a strong unit can take some 6 000 frames, so the limit is twice that, and the run
/// stops when a round comes back to the command screen.
const MASH: &str = "repeat 300\n2 a\n38 -\nend\n";
/// The frames of [`MASH`] before the first action: the opening and the command screen.
const FORMATION: usize = 300;
/// The units' rows (`02:B214`, 14 bytes a unit) in the ROM file.
const UNIT_ROWS: usize = 2 * 0x8000 + 0x3214;
const GAME_MODE: usize = 0x0024;
/// `game_mode` without its fade bit: the command screen of a round, and an action.
const COMMAND_SCREEN: u8 = 2;
const ACTION: u8 = 4;

/// A battle against three of `unit`: the original unit itself, or (`copy`) a new unit 105 with its row, its name and its
/// command list that borrows its sprite. The pictures every 20 frames of the formation view, whether an action led back
/// to a command screen, and whether the party is on the map again at the end (the battle is won).
fn battle(unit: u16, name: &str, copy: bool) -> (Vec<Vec<ssd_oracle::Color>>, bool, bool) {
    let rom = rom();
    let row = &rom[UNIT_ROWS + 14 * usize::from(unit)..][..14];
    let word = |at: usize| u32::from(row[at]) | u32::from(row[at + 1]) << 8;
    let mut tables = format!(
        "[[unit]]\nid = 105\nname = \"{name}\"\nclass = {}\nlevel = {}\nhp = {}\nbp = {}\nki = {}\n\
         defence = {}\ntie = {}\nexp = {}\nsprite_like = {unit}\n",
        row[0],
        row[1],
        word(2),
        word(4) | u32::from(row[6]) << 16,
        word(7),
        row[9],
        row[10],
        word(11),
    );
    for [id, attr, factor] in ssd_mod::tables::original_command_list(&rom, unit).unwrap() {
        writeln!(
            tables,
            "[[unit.command]]
id = {id}
attr = {attr}
factor = {factor}"
        )
        .unwrap();
    }
    let member = if copy { 105 } else { unit };
    writeln!(
        tables,
        "[[group]]
id = 112
units = [{member}, {member}, {member}]"
    )
    .unwrap();
    let mut machine = play(&Start {
        scene: Some("scene go:\n    battle 112, $04, won\n    end\nwon:\n    end\n"),
        tables: Some(&tables),
        ..Start::on_pack(Some(9))
    });
    let mut pictures = Vec::new();
    let (mut last, mut round) = (COMMAND_SCREEN, false);
    for (frame, joypad) in parse_timeline(MASH).unwrap().into_iter().enumerate() {
        machine.run_frame(joypad, &mut NullAudio).unwrap();
        if frame % 20 == 0 && frame < FORMATION {
            pictures.push(machine.frame().pixels.to_vec());
        }
        let mode = machine.wram()[GAME_MODE] & 0x7F;
        if mode == COMMAND_SCREEN || mode == ACTION {
            round = last == ACTION && mode == COMMAND_SCREEN;
            last = mode;
        }
        if round {
            break;
        }
    }
    let won = machine.wram()[GAME_MODE] == 0 && machine.wram()[MAP_ID] == 64;
    (pictures, round, won)
}

/// Three enemies stand in slots 0, 3 and 4, and the last two are drawn on a background layer, by other routines than
/// the first: a new unit must borrow its sprite in each of them. And a battle with new units must go on: their
/// actions, and the choice of their moves, read tables of the original's units, so a round must come back to the command
/// screen (or the battle be won).
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn new_units_that_borrow_a_sprite_stand_and_fight_as_the_unit_they_borrow_it_from() {
    for (unit, name) in [(48, "Strock"), (18, "Appule"), (54, "Frieza"), (50, "Gur")] {
        let (original, ..) = battle(unit, name, false);
        let (borrowed, round, won) = battle(unit, name, true);
        let differing: Vec<usize> = (0..original.len())
            .filter(|&at| original[at] != borrowed[at])
            .map(|at| at * 20)
            .collect();
        assert!(differing.is_empty(), "unit {unit}: the pictures differ at frames {differing:?}");
        assert!(
            round || won,
            "unit {unit}: no round came back to the command screen, and the battle is not won"
        );
    }
}

/// A zone over the whole test map, of the level every roll passes, whose battle is group 112.
const EVERYWHERE: &str = r#"{ "x": 0, "y": 0, "width": 512, "height": 512, "properties": [
    { "name": "level", "type": "int", "value": 255 }, { "name": "group", "type": "int", "value": 112 } ] }"#;
/// The lines of a battle's formation picture above the message and the command windows: the background and the enemies.
const BACKGROUND_LINES: usize = 150;

/// The top of the picture of the battle that starts on the test pack map, some frames into its opening: `walk` walks
/// until the map's roll starts one, else the scene's own starts.
fn opening(scene: Option<&str>, walk: bool) -> Vec<ssd_oracle::Color> {
    opening_with("", scene, walk)
}

/// [`opening`] with further tables in `pack.toml`.
fn opening_with(manifest: &str, scene: Option<&str>, walk: bool) -> Vec<ssd_oracle::Color> {
    let tables = "[[group]]\nid = 112\nunits = [4]\n";
    let zones = if walk { EVERYWHERE } else { "" };
    let start = Start { scene, tables: Some(tables), zones, manifest, ..Start::on_pack(Some(9)) };
    let mut machine = play(&start);
    if walk {
        let steps = parse_timeline("repeat 40\n40 right\n40 left\nend\n").unwrap();
        for joypad in steps {
            if machine.wram()[GAME_MODE] & 0x7F == COMMAND_SCREEN {
                break;
            }
            machine.run_frame(joypad, &mut NullAudio).unwrap();
        }
    }
    // The opening plays up to its message, which waits for a button.
    for joypad in parse_timeline("900 -\n").unwrap() {
        machine.run_frame(joypad, &mut NullAudio).unwrap();
    }
    assert_eq!(machine.wram()[GAME_MODE] & 0x7F, COMMAND_SCREEN, "a battle is on");
    let frame = machine.frame();
    frame.pixels[..frame.pixels.len() / 224 * BACKGROUND_LINES].to_vec()
}

/// A battle on a pack map is fought before the background of the map its `palette_like` names: the random one the
/// original takes from a table of its own 48 maps, and `battle.with`. Background 0 is map 5's.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_battle_on_a_pack_map_has_the_background_of_its_palette_map() {
    let named =
        opening(Some("scene go:\n    battle 112, $00, won\n    end\nwon:\n    end\n"), false);
    let random = opening(None, true);
    assert!(random == named, "the random battle's background");
    let with = "scene go:\n    battle.with 0, 112, won\n    end\nwon:\n    end\n";
    assert!(opening(Some(with), false) == named, "battle.with's background");
}

/// A `[[battle_background]]` with `like` gives a pack map the battle background of another original map, here that of
/// map 1, a cave: for the random battle and `battle.with` alike. A scene's `battle` keeps the `$00` it names.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_like_entry_gives_a_pack_map_the_background_of_that_map() {
    let like = "
[[battle_background]]
like = 1
maps = [64]
";
    let with = "scene go:
    battle.with 0, 112, won
    end
won:
    end
";
    let meadow = opening(Some(with), false);
    let cave = opening_with(like, Some(with), false);
    assert!(cave != meadow, "battle.with is before the cave");
    assert!(opening_with(like, None, true) == cave, "and so is the random battle");
}

/// New attacks of a pack, on a new enemy that uses them in turn: one that borrows the plain blow and two that borrow an
/// energy wave. The battle's messages name the unit and the moves, and the action of a move is chosen by its id: the
/// battle must be won and the scene that started it must go on to its label.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_battle_with_new_attacks_goes_on_and_its_scene_continues() {
    let mut tables = String::from(
        "[[attack]]
id = 69
name = \"Sword Slash\"
ki = 0
animation_like = 0
         [[attack]]
id = 70
name = \"Burning Attack\"
ki = 0
animation_like = 28
         [[attack]]
id = 73
name = \"Cold Blast\"
ki = 0
animation_like = 2
         [[unit]]
id = 105
name = \"Mecha Frieza\"
class = 3
level = 48
hp = 150
bp = 900000
ki = 500
         defence = 0
tie = 3
exp = 1
sprite_like = 54
",
    );
    for id in [69, 73, 70] {
        writeln!(
            tables,
            "[[unit.command]]
id = {id}
attr = 14
factor = 1"
        )
        .unwrap();
    }
    tables.push_str(
        "[[group]]
id = 112
units = [105]
",
    );
    let mut machine = play(&Start {
        scene: Some(
            "scene go:
    battle 112, $00, won
    end
won:
    poke $01d4, $82
    end
",
        ),
        tables: Some(&tables),
        ..Start::on_pack(Some(9))
    });
    let mash = parse_timeline(
        "repeat 900
2 a
38 -
end
",
    )
    .unwrap();
    for joypad in mash {
        if machine.wram()[WALKER_OVERRIDE] == 0x82 {
            break;
        }
        machine.run_frame(joypad, &mut NullAudio).unwrap();
    }
    assert_eq!(
        machine.wram()[WALKER_OVERRIDE],
        0x82,
        "the scene reached its label (mode {:#04x})",
        machine.wram()[GAME_MODE]
    );
}

/// The attack animations pick their background by the place byte (`$01E7`, from the table at `02:E41B`), not by the
/// table of the command screen: a `like` entry gives them the place of its map too. `$14FB` is the picture they load,
/// from the table at `1D:9555`: entry 7 for the meadow of map 5, entry 13 for the cave of map 2.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_like_entry_gives_the_attack_animations_the_place_of_its_map() {
    const ANIMATION: u8 = 0x04;
    let rom = rom();
    let picture = |index: usize| rom[0x1D * 0x8000 + (0x9555 - 0x8000) + index];
    let with = "scene go:\n    battle.with 0, 112, won\n    end\nwon:\n    end\n";
    let shown = |manifest: &str| {
        let tables = "[[group]]\nid = 112\nunits = [4]\n";
        let start =
            Start { scene: Some(with), tables: Some(tables), manifest, ..Start::on_pack(Some(9)) };
        let mut machine = play(&start);
        for frame in 0..6000_u32 {
            if machine.wram()[GAME_MODE] & 0x7F == ANIMATION {
                break;
            }
            let joypad = Joypad { a: frame % 32 < 4, ..Joypad::default() };
            machine.run_frame(joypad, &mut NullAudio).unwrap();
        }
        for _ in 0..30 {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        assert_eq!(machine.wram()[GAME_MODE] & 0x7F, ANIMATION, "an attack is shown");
        machine.wram()[0x14FB]
    };
    assert_eq!(shown(""), picture(7), "the meadow");
    assert_eq!(shown("\n[[battle_background]]\nlike = 2\nmaps = [64]\n"), picture(13), "the cave");
}
