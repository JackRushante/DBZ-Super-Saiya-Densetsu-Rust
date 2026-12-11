//! The walking figure of the party's first fighter (`leader_walks`) on the free field: a first fighter who changes without a
//! map load, as the Order screen and a scene's `leave` change them, walks at once.
//!
//! With `SSD_FRAMES=<dir>` the Enhanced pictures are written to `<dir>/walker/`, with `SSD_CLASSIC=<dir>` the Classic ones.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test walker_real_rom -- --ignored --nocapture`.

mod look;

use ssd_mod::chapter::Source;
use ssd_mod::{Pack, build};
use ssd_oracle::{DEFAULT_WRAM_SEED, HookTable, Joypad, Machine, MemorySaveStore, NullAudio};
use std::path::PathBuf;

const RECORDS: u32 = 0x7E_0B00;
const SCENE_STATE: u32 = 0x7E_1648;
const FIELD_STATE: u32 = 0x7E_0025;
const WALKER_SET: u32 = 0x7E_01D2;
const SPRITE_PALETTES: u32 = 0x7E_0380;
/// The figure's own tiles: VRAM words from `$0300`, Gohan's `$840` bytes at the least.
const TILES: std::ops::Range<usize> = 0x300..0x720;
/// The same for the largest figure, Piccolo's `$11A0` bytes (Goku's are `$C00`): the flight is at the end of them.
const ALL_TILES: std::ops::Range<usize> = 0x300..0xBD0;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

fn pack_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks")
}

/// The story pack with the start scene of "Perfect Cell" replaced by `body`.
fn pack(body: &str) -> Pack {
    let mut pack = Pack::open(&pack_dir()).expect("the pack opens");
    let script = format!("scene intro:\n    flagx.set 100\n{body}    end\n");
    let file = "scenes/082-cell-intro.scene";
    assert!(pack.files.insert(file.to_owned(), script.into_bytes()).is_some());
    pack
}

struct Play {
    /// The image the pack built, for a run of the Enhanced renderer of the test's own.
    image: ssd_mod::Image,
    machine: Machine,
    look: Option<look::Look>,
}

impl Play {
    fn start(rom: &[u8], body: &str) -> Self {
        Self::start_led_by(rom, body, None)
    }

    /// The same with the first record's character set before the map is loaded, so that the load picks his figure.
    fn start_led_by(rom: &[u8], body: &str, leader: Option<u8>) -> Self {
        let chapters = {
            let pack = pack(body);
            pack.chapters(&pack.manifest.chapters[0]).unwrap().unwrap()
        };
        let cell = chapters.into_iter().find(|c| c.id == "cell").unwrap();
        let packs = [pack(body)];
        let built = build(rom, &packs, Some("cell")).unwrap();
        let image = built.clone();
        let look = look::Look::from_env("walker", rom, &built, &pack_dir());
        let objects = ssd_mod::pack_objects(&packs, Some("cell")).unwrap();
        let game = ssd_catalogue::Game::from_rom(rom)
            .unwrap()
            .with_image(&built.bytes)
            .with_objects(objects.iter().map(|object| (object.row.id, object.row.attributes)));
        let synthesized = ssd_mod::chapter::synthesize(&game, &cell, &Source::Fresh).unwrap();
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), synthesized.save.as_bytes().to_vec());
        let mut machine = Machine::with_image(
            built.bytes,
            ssd_rom::crc32(rom),
            Box::new(saves),
            DEFAULT_WRAM_SEED,
        )
        .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        ssd_game::cheats::install(&mut table);
        machine.set_hook_table(Some(table));
        machine.set_line_log(look.is_some());
        let mut play = Self { image, machine, look };
        // Through the title and the load, until the field is free.
        let mut free = 0;
        for frame in 0..6_000 {
            let loaded = play.byte(RECORDS) >= 0xC0
                && play.byte(SCENE_STATE) == 0
                && play.byte(FIELD_STATE) == 0;
            free = if loaded { free + 1 } else { 0 };
            if free == 200 {
                return play;
            }
            if let Some(character) = leader.filter(|_| play.byte(RECORDS) >= 0xC0 && free == 0) {
                play.machine.write_wram(RECORDS + 0x1C, &[character]).unwrap();
            }
            let a = !loaded && frame % 40 < 4;
            play.step(Joypad { a, ..Joypad::default() });
        }
        panic!(
            "no free field: record {:#x} scene {:#x} field {:#x} mode {:#x}",
            play.byte(RECORDS),
            play.byte(SCENE_STATE),
            play.byte(FIELD_STATE),
            play.byte(0x7E_0024)
        );
    }

    fn step(&mut self, pad: Joypad) {
        self.machine.run_frame(pad, &mut NullAudio).unwrap();
        if let Some(look) = self.look.as_mut() {
            look.after_frame(&self.machine);
        }
    }

    fn wait(&mut self, frames: u32, pad: Joypad) {
        for _ in 0..frames {
            self.step(pad);
        }
    }

    fn byte(&self, address: u32) -> u8 {
        self.machine.wram()[(address - 0x7E_0000) as usize]
    }

    fn bytes(&self, address: u32, len: u32) -> Vec<u8> {
        (0..len).map(|i| self.byte(address + i)).collect()
    }

    fn tiles(&self) -> Vec<u16> {
        self.machine.vram()[TILES].to_vec()
    }

    fn characters(&self) -> Vec<u8> {
        (0..9)
            .map(|row| RECORDS + 0x20 * row)
            .filter(|&at| self.byte(at) >= 0xC0)
            .map(|at| self.byte(at + 0x1C))
            .collect()
    }

    /// The records of two rows exchanged, as the original's Order screen copies them.
    fn exchange(&mut self, a: u32, b: u32) {
        let (a, b) = (RECORDS + 0x20 * a, RECORDS + 0x20 * b);
        let (first, second) = (self.bytes(a, 32), self.bytes(b, 32));
        self.machine.write_wram(a, &second).unwrap();
        self.machine.write_wram(b, &first).unwrap();
    }

    /// The figure seen from the front, the back and the side, each pictured.
    fn pictures(&mut self, name: &str) {
        let pads = [
            ("down", Joypad { down: true, ..Joypad::default() }),
            ("up", Joypad { up: true, ..Joypad::default() }),
            ("left", Joypad { left: true, ..Joypad::default() }),
        ];
        for (way, pad) in pads {
            self.wait(6, pad);
            self.wait(10, Joypad::default());
            classic(&self.machine, &format!("{name}-{way}"));
            if let Some(look) = self.look.as_mut() {
                look.sample(&format!("{name}-{way}"));
            }
            self.wait(4, Joypad::default());
        }
    }
}

fn classic(machine: &Machine, name: &str) {
    let Some(dir) = std::env::var_os("SSD_CLASSIC").map(PathBuf::from) else { return };
    std::fs::create_dir_all(&dir).unwrap();
    let frame = machine.frame();
    let rgba: Vec<u8> = frame.pixels.iter().flat_map(|c| [c.r, c.g, c.b, 255]).collect();
    let (width, height) = (frame.size.width, frame.size.height);
    let png =
        ssd_hd::png::encode_rgba_compressed(width, height, &rgba[..(width * height * 4) as usize]);
    std::fs::write(dir.join(format!("{name}.png")), png).unwrap();
}

/// Another to the head of the party and back: his figure and its colours are on the field at once, and Gohan's again
/// after.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_new_first_fighter_walks_at_once() {
    let rom = rom();
    let mut play = Play::start(&rom, "");
    let party = play.characters();
    println!("party {party:?}, set {}", play.byte(WALKER_SET));
    // The chapter's party has Gohan at its head; the first record whose figure is Goku's (Goku, Yamcha, Trunks).
    let other = (1..party.len())
        .find(|&row| matches!(party[row], 0 | 6 | 9))
        .expect("a member with Goku's figure") as u32;
    let set = play.byte(WALKER_SET);
    let (tiles, colours) = (play.tiles(), play.bytes(SPRITE_PALETTES, 0x80));
    play.pictures("before");
    play.exchange(0, other);
    play.wait(24, Joypad::default());
    let (now, drawn) = (play.byte(WALKER_SET), play.tiles());
    play.pictures("after");
    assert_ne!(now, set, "Goku's figure is the one drawn");
    assert_ne!(drawn, tiles, "its tiles are in VRAM");
    play.exchange(0, other);
    play.wait(24, Joypad::default());
    assert_eq!(play.byte(WALKER_SET), set);
    assert_eq!(play.tiles(), tiles, "the same tiles as at the map load");
    assert_eq!(play.bytes(SPRITE_PALETTES, 0x80), colours, "and the same colours");
}

/// The whole of the new figure is loaded, not only what one `VBlank` can take: Goku's is larger than that, and what is
/// left out holds his flight.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_new_figure_is_loaded_whole() {
    let rom = rom();
    // Goku and Piccolo, each with a figure larger than one `VBlank` takes.
    for character in [0, 2] {
        let loaded = Play::start_led_by(&rom, "", Some(character));
        let mut play = Play::start(&rom, "");
        let party = play.characters();
        let other = party.iter().position(|&c| c == character).expect("in the party") as u32;
        play.exchange(0, other);
        play.wait(24, Joypad::default());
        assert_eq!(play.byte(WALKER_SET), loaded.byte(WALKER_SET));
        let (now, wanted) = (&play.machine.vram()[ALL_TILES], &loaded.machine.vram()[ALL_TILES]);
        // Past the figure's end the other keeps what the figure before left there.
        let missing = now.iter().zip(wanted).filter(|(a, b)| a != b && **b != 0).count();
        assert_eq!(
            missing, 0,
            "words of character {character}'s tiles that are not as after a map load"
        );
    }

    // Changed back between two parts: the first one's figure is whole again.
    let mut play = Play::start(&rom, "");
    let tiles = play.tiles();
    let other =
        play.characters().iter().position(|&c| c == 0).expect("Goku is in the party") as u32;
    play.exchange(0, other);
    play.wait(1, Joypad::default());
    play.exchange(0, other);
    play.wait(24, Joypad::default());
    assert_eq!(play.tiles(), tiles, "nothing of the half loaded figure is left");
}

/// A scene's `leave` of the first fighter: the next one walks as soon as the scene ends.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_one_who_leads_after_a_scene_walks() {
    let rom = rom();
    let play = Play::start(&rom, "");
    let party = play.characters();
    let set = play.byte(WALKER_SET);
    let body = format!("    wait $60\n    leave {}\n", party[0]);
    let play = Play::start(&rom, &body);
    println!("party {party:?} -> {:?}", play.characters());
    assert_ne!(play.byte(WALKER_SET), set, "the next one's figure");
}

/// The ground shadow of a flight, by the key of its pixels, and the side of a corner face: neither is the figure.
const SHADOW_KEY: u64 = 0x89a5_48b4_f890_a532;
const FACE_SIDE: usize = 32;
/// The party's place on the map and the camera's, across.
const PARTY_X: u32 = 0x7E_01A2;
const CAMERA_X: u32 = 0x7E_0033;
/// The party's flight bits: bit 0 is set in the air.
const FLIGHT: u32 = 0x7E_01BC;

/// Walks, takes off, flies every way and lands, once for each way the figure faces at the take-off. In every frame of it
/// the figure is there and is drawn from a picture of the one who leads: never another's, never the console's sprite.
fn flies_as_himself(rom: &[u8], character: u8, name: &str) -> Vec<String> {
    let mut play = Play::start_led_by(rom, "", Some(character));
    play.machine.set_line_log(true);
    let free = play.machine.save_state();
    let a = Joypad { a: true, ..Joypad::default() };
    let none = Joypad::default();
    let down = Joypad { down: true, ..none };
    let up = Joypad { up: true, ..none };
    let left = Joypad { left: true, ..none };
    let right = Joypad { right: true, ..none };
    let options = ssd_hd::HdOptions { scale: 2, look: ssd_hd::Look::Smooth };
    let own = format!("/{name}-");
    // With `SSD_FRAMES`, the first picture of each frame drawn is cut out of the Enhanced picture, four times enlarged.
    let cuts = std::env::var_os("SSD_FRAMES").map(|dir| PathBuf::from(dir).join("walker/flight"));
    let mut cut = std::collections::BTreeSet::new();
    let mut draw = cuts.as_ref().map(|dir| {
        std::fs::create_dir_all(dir).unwrap();
        look::art_run(rom, &play.image, &pack_dir(), false).0
    });
    let mut faults = std::collections::BTreeSet::new();
    for face in [down, up, left, right] {
        play.machine.load_state(&free).unwrap();
        let (mut tally, _) = look::art_run(rom, &play.image, &pack_dir(), true);
        // The map menu, Fly, and the take-off.
        let take_off = [
            (4, a, true),
            (20, none, true),
            (4, down, true),
            (14, none, true),
            (4, down, true),
            (14, none, true),
            (4, a, false),
            (160, none, false),
        ];
        // Walk, take off and land at once, on the ground left behind; walk, take off again and fly every way.
        let mut phases = vec![(14, face, false), (20, none, false)];
        phases.extend(take_off);
        phases.extend([(4, a, true), (20, none, true), (4, a, false), (144, none, false)]);
        let landed = phases.len();
        phases.extend([(20, face, false), (20, none, false)]);
        phases.extend(take_off);
        for way in [left, right, down, up, right, left, up, down] {
            phases.extend([(36, way, false), (24, none, false)]);
        }
        for (at, (frames, pad, menu)) in phases.into_iter().enumerate() {
            if at == landed {
                assert_eq!(play.byte(FLIGHT) & 1, 0, "{name}: landed");
            }
            for _ in 0..frames {
                // A window of the story on the way is closed first.
                let mut tries = 0;
                while !menu
                    && tries < 900
                    && (play.byte(0x7E_071B) & 0x80 != 0 || play.byte(SCENE_STATE) != 0)
                {
                    tries += 1;
                    play.step(if tries % 30 < 4 { a } else { none });
                    let _ = tally.note_hd(play.machine.wram(), play.machine.frame_log(), options);
                }
                play.step(pad);
                let _ = tally.note_hd(play.machine.wram(), play.machine.frame_log(), options);
                let shown = draw.as_mut().and_then(|run| {
                    let options = ssd_hd::HdOptions { scale: 4, look: ssd_hd::Look::Smooth };
                    run.note_hd(play.machine.wram(), play.machine.frame_log(), options)
                });
                if menu {
                    continue;
                }
                let stats = tally.art_stats();
                let mut figures = 0;
                // Where the party stands on the screen: the camera stops at the map's edges.
                let word =
                    |at: u32| i32::from(u16::from_le_bytes([play.byte(at), play.byte(at + 1)]));
                let middle = word(PARTY_X) - word(CAMERA_X) - 8;
                for pose in stats.poses.iter().filter(|pose| {
                    let (x, _) = pose.org;
                    pose.field
                        && pose.key != SHADOW_KEY
                        && pose.size != (FACE_SIDE, FACE_SIDE)
                        && (x + pose.size.0 as i32 / 2 - middle).abs() <= 16
                }) {
                    figures += 1;
                    let stem = pose
                        .variant
                        .as_deref()
                        .and_then(|file| std::path::Path::new(file).file_stem());
                    if let (Some(dir), Some(shown), Some(stem)) = (&cuts, &shown, stem)
                        && cut.insert(stem.to_owned())
                    {
                        let file = dir.join(stem).with_extension("png");
                        cut_out(&shown.picture, pose.org, pose.size, &file);
                    }
                    let drawn = pose.variant.as_deref().map(|file| file.replace('\\', "/"));
                    if !drawn.as_deref().is_some_and(|file| file.contains(&own)) {
                        faults.insert(format!(
                            "{name}: pose {:016x} {}x{} drawn from {drawn:?}",
                            pose.key, pose.size.0, pose.size.1
                        ));
                    }
                }
                if figures == 0 {
                    faults.insert(format!("{name}: no figure at {:?}", play.bytes(0x7E_01A2, 4)));
                }
            }
        }
        assert_eq!(play.byte(FLIGHT) & 1, 1, "{name}: in the air again");
    }
    faults.into_iter().collect()
}

/// 64 x 72 game pixels of the Enhanced picture (at scale 4) around the pose at `org` of `size`, as a PNG.
fn cut_out(
    picture: &ssd_hd::HdFrame,
    org: (i32, i32),
    size: (usize, usize),
    file: &std::path::Path,
) {
    let (width, height) = (picture.width as i32, picture.height as i32);
    // The original's picture starts at `logical` in the wide one.
    let x0 = picture.logical.x as i32 + (org.0 + size.0 as i32 / 2 - 32) * 4;
    let y0 = (org.1 + size.1 as i32 / 2 - 36) * 4;
    let mut rgba = Vec::new();
    for y in y0..y0 + 288 {
        for x in x0..x0 + 256 {
            let at = 4 * (y.clamp(0, height - 1) * width + x.clamp(0, width - 1)) as usize;
            rgba.extend_from_slice(&picture.rgba[at..at + 4]);
        }
    }
    std::fs::write(file, ssd_hd::png::encode_rgba_compressed(256, 288, &rgba)).unwrap();
}

/// The members with figures of their own, each leading: take-off, flights and landing.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH) and the pack's art (tools/mods/story-art.py)"]
fn a_member_takes_off_and_flies_as_himself() {
    let rom = rom();
    let faults: Vec<String> = [
        (3, "krillin"),
        (4, "tien"),
        (6, "yamcha"),
        (7, "vegeta"),
        (8, "android16"),
        (9, "trunks"),
    ]
    .into_iter()
    .flat_map(|(character, name)| flies_as_himself(&rom, character, name))
    .collect();
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
