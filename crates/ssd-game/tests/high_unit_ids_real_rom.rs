//! A pack's unit from 128 up is the same unit as one under 128 (`docs/mods/tables.md`, "Units from 128 up"): the game
//! keeps a unit id in one byte, and some of its code doubles it in 8 bits, tests its bit 7 or masks it to 7 bits. This
//! test gives a pack the same unit twice, once at an id under 128 and once at an id from 128 up (the same row, commands,
//! picture, rules and drop), and plays the same battle with the same input and the same random numbers against each
//! twin: every frame must be the same, the picture and the battle's state (the records but their unit ids, the zeni, the
//! bag). Enemy groups of one, two, three and five, every slot; and a party member turned into the unit (`unit.set`), as a
//! chapter's cast slot is.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test high_unit_ids_real_rom -- --ignored --nocapture`.
//! With `SSD_HIGH_IDS_SHOTS=<dir>` the two pictures of the first frame that differs are written there (PPM).

use ssd_catalogue::Game;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    Ctx, DEFAULT_WRAM_SEED, HookAction, HookEntry, HookMode, HookTable, Joypad, Machine,
    MemorySaveStore, NullAudio, ReturnKind,
};
use std::collections::hash_map::DefaultHasher;
use std::fmt::Write as _;
use std::hash::{Hash, Hasher};

const GAME_MODE: usize = 0x24;
const SCENE_STATE: u32 = 0x7E_1648;
const SCENE_ID: u32 = 0x7E_01D8;
const FLAGS: u32 = 0x7E_0170;
const PARTY: usize = 0x0B00;
const ENEMIES: usize = 0x0E00;
/// The bag (count and ids) and the zeni.
const BAG: std::ops::Range<usize> = 0x0100..0x01B6;
const WON_FLAG: u8 = 40;
const LOST_FLAG: u8 = 41;
const TO_THE_MAP: u32 = 600;
/// The longest fight, in frames.
const FIGHT_FRAMES: u32 = 30_000;

/// The twins: (the id under 128, the id from 128 up, the borrowed picture). The ids under 128 are all different, as the
/// ids from 128 up are, so a group of twins has the same shape of equal and different ids on both sides.
const TWINS: [(u8, u8, u8); 5] =
    [(105, 128, 4), (106, 129, 56), (107, 200, 30), (108, 230, 14), (109, 254, 1)];

/// The enemy groups, as indices of [`TWINS`]: one, two, three and five units, every slot.
const SHAPES: [&[usize]; 5] = [&[2], &[0, 1], &[4, 2, 0], &[0, 1, 2, 3, 4], &[3, 4]];

/// The group of a shape's low twins, and of its high ones.
fn group(shape: usize, high: bool) -> u8 {
    120 + 2 * shape as u8 + u8::from(high)
}

/// The scene of a shape's fight (enemies), or of the party's fight (`None`, the unit given to Goku).
fn scene(shape: Option<usize>, high: bool) -> u8 {
    match shape {
        Some(shape) => 82 + 2 * shape as u8 + u8::from(high),
        None => 100 + u8::from(high),
    }
}

/// The group the party's fight is against: one of the twins under 128.
const PARTY_FIGHT_GROUP: u8 = 140;
const PARTY_FIGHT_UNIT: u8 = 106;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

fn unit(id: u8, sprite: u8) -> String {
    format!(
        "[[unit]]\nid = {id}\nname = \"Twin {sprite}\"\nclass = 2\nlevel = 20\nhp = 260\nbp = 2400\nki = 300\n\
         defence = 30\ntie = 7\nexp = 150\nsprite_like = {sprite}\nregenerates = 2\ndrop = 3\ndrop_chance = 100\n\
         [[unit.command]]\nid = 0\nattr = 16\nfactor = 3\n\
         [[unit.command]]\nid = 76\nattr = 14\nfactor = 6\n\
         [[unit.command]]\nid = 79\nattr = 16\nfactor = 5\n\n"
    )
}

fn files(rom: &[u8]) -> Vec<(String, String)> {
    let mut manifest = format!(
        "[pack]\nid = \"test.twins\"\nname = \"Twins\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
         [[tables]]\nfile = \"tables.toml\"\n\n[[chapters]]\nfile = \"chapters.toml\"\n\n\
         [[feature]]\nname = \"battle_money\"\non = 1\n\n",
        ssd_rom::crc32(rom)
    );
    let mut tables = String::new();
    for (low, high, sprite) in TWINS {
        tables.push_str(&unit(low, sprite));
        tables.push_str(&unit(high, sprite));
    }
    for (index, shape) in SHAPES.iter().enumerate() {
        for high in [false, true] {
            let units: Vec<u8> = shape
                .iter()
                .map(|&twin| if high { TWINS[twin].1 } else { TWINS[twin].0 })
                .collect();
            writeln!(tables, "[[group]]\nid = {}\nunits = {units:?}\n", group(index, high))
                .unwrap();
        }
    }
    writeln!(tables, "[[group]]\nid = {PARTY_FIGHT_GROUP}\nunits = [{PARTY_FIGHT_UNIT}]\n")
        .unwrap();
    let mut files = Vec::new();
    let mut add_scene = |id: u8, body: String| {
        write!(manifest, "[[scene]]\nid = {id}\nfile = \"{id}.scene\"\n").unwrap();
        let script = format!(
            "scene fight:\n{body}won:\n    setflag {WON_FLAG}\n    end\nlost:\n    setflag {LOST_FLAG}\n    end\n"
        );
        files.push((format!("{id}.scene"), script));
    };
    for index in 0..SHAPES.len() {
        for high in [false, true] {
            add_scene(
                scene(Some(index), high),
                format!("    battle.lose {}, $00, won, lost\n", group(index, high)),
            );
        }
    }
    for (high, id) in [(false, TWINS[2].0), (true, TWINS[2].1)] {
        add_scene(
            scene(None, high),
            format!("    unit.set 0, {id}\n    battle.lose {PARTY_FIGHT_GROUP}, $00, won, lost\n"),
        );
    }
    let chapters = "[[chapter]]\nid = \"twins\"\nname = \"Twins\"\nmap = 5\nleader = [1024, 768]\n\
                    follower = [896, 648]\nparty = [{ character = 0, level = 24 }, \
                    { character = 1, level = 22 }, { character = 2, level = 23 }]\n";
    files.extend([
        ("pack.toml".to_owned(), manifest),
        ("tables.toml".to_owned(), tables),
        ("chapters.toml".to_owned(), chapters.to_owned()),
    ]);
    files
}

/// `00:80CE`: the main loop's idle wait, which draws random numbers until the next frame (`00:80DA`): how many it draws
/// depends on how long the frame's work took, and a pack unit's twins do not take the same time where the original reads
/// its own tables past their end (the BP of a record is turned into decimal digits from the row at the unit id before the
/// pack's row replaces it). The test leaves those draws out, so both twins get the same random numbers.
const IDLE_DRAWS: u32 = 0x00_80CE;
const IDLE_TEST: u32 = 0x00_80DA;

fn no_idle_draws(ctx: &mut Ctx<'_>) {
    ctx.resume_at(IDLE_TEST);
}

/// The machine on the chapter's map, every fight's start.
fn start() -> Machine {
    let rom = rom();
    let dir = std::env::temp_dir().join(format!("ssd-twins-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (name, text) in files(&rom) {
        std::fs::write(dir.join(name), text).unwrap();
    }
    let pack = ssd_mod::Pack::open(&dir);
    std::fs::remove_dir_all(&dir).unwrap();
    let packs = [pack.unwrap()];
    let options = ssd_mod::CheckOptions { chapter: Some("twins".to_owned()), ..Default::default() };
    ssd_mod::check_set(&rom, &packs, options).expect("accepted");
    let image = ssd_mod::build(&rom, &packs, Some("twins")).unwrap().bytes;
    let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
    let game = Game::from_rom(&rom).unwrap().with_image(&image);
    let save = ssd_mod::chapter::synthesize(&game, &chapters[0], &Source::Fresh).unwrap().save;
    let mut saves = MemorySaveStore::default();
    saves.0.insert("sav".to_owned(), save.as_bytes().to_vec());
    let mut machine =
        Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
            .unwrap();
    let mut hooks = HookTable::new();
    ssd_game::mods::install(&mut hooks);
    hooks.insert(HookEntry {
        name: "test_no_idle_draws".to_owned(),
        key: IDLE_DRAWS,
        mode: HookMode::Patch,
        action: HookAction::Routine { func: no_idle_draws, ret: ReturnKind::Rtl },
        entry_m8: None,
        entry_x8: None,
        flags_mask: 0,
        verify_sample: 1,
        cycles: Some(0),
        bound: None,
        budget_frames: None,
    });
    machine.set_hook_table(Some(hooks));
    for _ in 0..TO_THE_MAP {
        machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
    }
    assert_eq!(machine.wram()[GAME_MODE], 0, "the chapter's map");
    machine
}

/// A frame of a fight: the picture and the state's hash.
struct Frame {
    pixels: Vec<[u8; 3]>,
    width: usize,
    state: u64,
}

fn flag(machine: &Machine, flag: u8) -> bool {
    machine.wram()[(FLAGS - 0x7E_0000) as usize + usize::from(flag / 8)] & (1 << (flag % 8)) != 0
}

/// The battle's state that does not name a unit: the party's and the enemies' records but their unit ids (`+01`, and an
/// enemy's copy at `+1C`), the bag and the zeni.
fn state(wram: &[u8]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for record in 0..9 {
        let at = PARTY + 0x20 * record;
        let mut bytes = wram[at..at + 0x20].to_vec();
        bytes[1] = 0;
        bytes.hash(&mut hasher);
    }
    for record in 0..5 {
        let at = ENEMIES + 0x20 * record;
        let mut bytes = wram[at..at + 0x20].to_vec();
        bytes[1] = 0;
        bytes[0x1C] = 0;
        bytes.hash(&mut hasher);
    }
    wram[BAG].hash(&mut hasher);
    hasher.finish()
}

/// Runs one frame, A pressed now and then as a player on Auto.
fn step(machine: &mut Machine, frame: u32) -> Frame {
    let a = frame % 32 < 4;
    machine.run_frame(Joypad { a, ..Joypad::default() }, &mut NullAudio).unwrap();
    let picture = machine.frame();
    let width = picture.size.width as usize;
    let pixels = picture.pixels[..width * picture.size.height as usize]
        .iter()
        .map(|c| [c.r, c.g, c.b])
        .collect();
    Frame { pixels, width, state: state(machine.wram()) }
}

/// How two fights compared: the frames played, the first that differs (and in what; the comparison stops there), the
/// label.
#[derive(Debug)]
struct Comparison {
    frames: u32,
    first: Option<(u32, &'static str)>,
    won: Option<bool>,
}

/// Plays the fights of the scenes `low` and `high` from two copies of the start side by side, with the same input, frame by frame, until
/// both have taken a label or they differ. The two pictures of the first frame that differs go to `SSD_HIGH_IDS_SHOTS` when it is set.
fn compare(mut machines: [Machine; 2], name: &str, low: u8, high: u8) -> Comparison {
    for (machine, id) in machines.iter_mut().zip([low, high]) {
        machine.write_wram(SCENE_ID, &[id]).unwrap();
        machine.write_wram(SCENE_STATE, &[0x80]).unwrap();
    }
    let mut comparison = Comparison { frames: 0, first: None, won: None };
    for frame in 0..FIGHT_FRAMES {
        let ended =
            machines.each_ref().map(|machine| flag(machine, WON_FLAG) || flag(machine, LOST_FLAG));
        if ended[0] && ended[1] {
            comparison.won = Some(flag(&machines[0], WON_FLAG));
            break;
        }
        let [one, other] = &mut machines;
        let (one, other) = (step(one, frame), step(other, frame));
        comparison.frames = frame + 1;
        let part = if one.pixels != other.pixels {
            "picture"
        } else if one.state != other.state {
            "state"
        } else {
            continue;
        };
        comparison.first = Some((frame, part));
        if let Ok(dir) = std::env::var("SSD_HIGH_IDS_SHOTS") {
            for (side, picture) in [("low", &one), ("high", &other)] {
                let height = picture.pixels.len() / picture.width;
                let mut ppm = format!(
                    "P6 {} {height} 255
",
                    picture.width
                )
                .into_bytes();
                ppm.extend(picture.pixels.iter().flatten());
                let path = std::path::Path::new(&dir).join(format!("{name}-{frame}-{side}.ppm"));
                std::fs::write(path, ppm).unwrap();
            }
        }
        break;
    }
    comparison
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_units_id_from_128_up_plays_as_the_same_unit_under_128() {
    let start = start();
    let mut cases: Vec<(String, Option<usize>)> = (0..SHAPES.len())
        .map(|shape| (format!("enemies{}", SHAPES[shape].len()), Some(shape)))
        .collect();
    cases.push(("party".to_owned(), None));
    let results: Vec<(String, Comparison)> = std::thread::scope(|scope| {
        let handles: Vec<_> = cases
            .iter()
            .enumerate()
            .map(|(index, (name, shape))| {
                let machines = [start.snapshot(), start.snapshot()];
                scope.spawn(move || {
                    let name = format!("{index}-{name}");
                    let comparison =
                        compare(machines, &name, scene(*shape, false), scene(*shape, true));
                    (name, comparison)
                })
            })
            .collect();
        handles.into_iter().map(|handle| handle.join().unwrap()).collect()
    });
    let mut failures = Vec::new();
    for (name, comparison) in results {
        eprintln!("{name}: {comparison:?}");
        if comparison.first.is_some() || comparison.won.is_none() {
            failures.push(format!("{name}: {comparison:?}"));
        }
    }
    assert!(failures.is_empty(), "the twins differ: {failures:#?}");
}
