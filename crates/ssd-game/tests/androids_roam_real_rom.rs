//! Free roam after "The Androids" (`examples/story-trunks`, `triggers.toml`, "After the end") on the real game: with the
//! story's flags set, the party goes from the old town to the island city and back, to the Lookout and through the cave and
//! the lab's three floors, every way with its way back. The leader is put on each exit, as the door tests do;
//! that the exits can be walked to is `tools/mods/map-verify.py`'s check.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test androids_roam_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use std::path::PathBuf;

const MAP_ID: usize = 0x01A0;
const LEADER: usize = 0x01A2;
/// The frame the mod state of the chapter's start is put in (the title is gone by), and the frame the field is up.
const STATE_AT: u32 = 700;
const BOOTED: u32 = 1500;
/// Frames of a change of map: the fade out, the load and the fade in.
const CHANGE: u32 = 240;

/// `(map, a place on its exit, the map it leads to, where the party arrives)`.
type Way = (u8, (u16, u16), u8, (u16, u16));

/// From the end of the chapter to the island city and back, then the Lookout and the cave and the lab.
const WAYS: &[Way] = &[
    (72, (16, 328), 71, (888, 200)),
    (71, (16, 488), 70, (632, 168)),
    (70, (96, 392), 67, (584, 232)),
    (67, (128, 752), 66, (320, 648)),
    (66, (16, 360), 65, (888, 472)),
    (65, (1000, 470), 66, (136, 360)),
    (66, (256, 648), 67, (136, 648)),
    (67, (152, 176), 68, (40, 296)),
    // Gero's lab, floor by floor down and up again
    (68, (648, 300), 77, (40, 264)),
    (77, (724, 224), 78, (40, 264)),
    (78, (724, 224), 69, (136, 216)),
    (69, (96, 216), 78, (632, 264)),
    (78, (16, 264), 77, (632, 264)),
    (77, (16, 264), 68, (632, 344)),
    (68, (12, 296), 67, (152, 200)),
    (67, (648, 264), 70, (136, 392)),
    (70, (752, 168), 71, (136, 488)),
    (71, (1012, 200), 72, (88, 328)),
    (72, (752, 360), 76, (360, 168)),
    (76, (496, 256), 72, (552, 360)),
];

fn word(machine: &Machine, at: usize) -> u16 {
    u16::from_le_bytes([machine.wram()[at], machine.wram()[at + 1]])
}

fn run(machine: &mut Machine, frames: u32) {
    for _ in 0..frames {
        machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
    }
}

/// The chapter started in the old town with the story done: the flags 20 to 54 and the finds' 120 to 134.
fn finished() -> Machine {
    let rom = ssd_rom::normalize(
        &std::fs::read(std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH")).unwrap(),
        None,
    )
    .unwrap()
    .bytes;
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks");
    let packs = [ssd_mod::Pack::open(&dir).unwrap()];
    let image = ssd_mod::build(&rom, &packs, Some("androids")).unwrap().bytes;
    let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
    let mut chapter = chapters.iter().find(|c| c.id == "androids").unwrap().clone();
    chapter.map = 72;
    (chapter.leader.x, chapter.leader.y) = (552, 360);
    (chapter.follower.x, chapter.follower.y) = (552 - 128, 360 - 120);
    let objects = ssd_mod::pack_objects(&packs, Some("androids")).unwrap();
    let game = Game::from_rom(&rom)
        .unwrap()
        .with_image(&image)
        .with_objects(objects.iter().map(|o| (o.row.id, o.row.attributes)));
    let synthesized = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap();
    let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
    let bytes = synthesized.save.as_bytes();
    let sum = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let side = ssd_menus::mods_state::ModsSidecar::from_bytes(&synthesized.sidecar().unwrap())
        .unwrap()
        .entry_for(0, sum)
        .unwrap()
        .clone();
    let mut saves = MemorySaveStore::default();
    saves.0.insert("sav".to_owned(), bytes.to_vec());
    let mut machine =
        Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
            .unwrap();
    let mut table = HookTable::new();
    ssd_game::mods::install(&mut table);
    machine.set_hook_table(Some(table));
    run(&mut machine, STATE_AT);
    for event in ssd_game::mods::state::apply_events(&side) {
        if let HostEvent::Wram { address, bytes } = event {
            machine.write_wram(address, &bytes).unwrap();
        }
    }
    let mut flags = [0_u8; 256];
    for flag in (20..=54_usize).chain(120..=124).chain(130..=134) {
        flags[flag / 8] |= 1 << (flag % 8);
    }
    machine.write_wram(ssd_game::mods::state::FLAGS_MARKER_AT, b"SSDf").unwrap();
    machine.write_wram(ssd_game::mods::state::FLAGS, &flags).unwrap();
    run(&mut machine, BOOTED - STATE_AT);
    machine
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_finished_chapter_is_walked_to_the_island_city_and_back() {
    let mut machine = finished();
    assert_eq!(machine.wram()[MAP_ID], 72, "the chapter's end is in the old town");
    for &(from, (x, y), to, arrival) in WAYS {
        assert_eq!(machine.wram()[MAP_ID], from, "before the way to {to}");
        machine.write_wram(0x7E_0000 + LEADER as u32, &x.to_le_bytes()).unwrap();
        machine.write_wram(0x7E_0002 + LEADER as u32, &y.to_le_bytes()).unwrap();
        run(&mut machine, CHANGE);
        if asks(&machine) {
            choose(&mut machine, 0);
        }
        assert_eq!(machine.wram()[MAP_ID], to, "from map {from} at ({x}, {y})");
        let leader = (word(&machine, LEADER), word(&machine, LEADER + 2));
        println!("map {from} ({x}, {y}) -> map {to} {leader:?}");
        assert_eq!(
            leader, arrival,
            "the arrival from map {from} on map {to}, with no way taken at once"
        );
    }
}

/// Whether the window of a `choose` is up (the selector's phase in the mod state block).
fn asks(machine: &Machine) -> bool {
    let at = (ssd_game::mods::state::BLOCK + 0xC0 - 0x7E_0000) as usize;
    machine.wram()[at..at + 5] == *b"SSDg\x04"
}

/// Moves to the row `downs` below the first, takes it with A, and lets the map change.
fn choose(machine: &mut Machine, downs: u32) {
    let mut press = |pad: Joypad| {
        for _ in 0..4 {
            machine.run_frame(pad, &mut NullAudio).unwrap();
        }
        run(machine, 12);
    };
    for _ in 0..downs {
        press(Joypad { down: true, ..Joypad::default() });
    }
    press(Joypad { a: true, ..Joypad::default() });
    run(machine, CHANGE);
}

/// After the end the ways off the island and out of the old town's east side lead to two places each: the party is asked,
/// on a screen that is not dark yet, each row leads where it says and the last one stays. From the far places there is a way back.
/// `SSD_FRAMES=<dir>` writes the pictures of the two questions.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn after_the_end_the_party_says_where_it_flies() {
    // The map, a place on its way out, the places of the rows, and the way back from the second one.
    type Question = (u8, (u16, u16), [u8; 2], (u16, u16), u8);
    const QUESTIONS: &[Question] =
        &[(81, (384, 480), [72, 79], (16, 392), 81), (72, (752, 360), [76, 83], (400, 496), 72)];
    let mut machine = finished();
    let start = machine.save_state();
    for &(from, exit, rows, way_back, back) in QUESTIONS {
        machine.load_state(&start).unwrap();
        go(&mut machine, from, exit);
        choose(&mut machine, 2);
        assert_eq!(machine.wram()[MAP_ID], from, "map {from}: the last row stays");
        assert!(!asks(&machine), "map {from}: whoever stays is not asked again on the spot");
        for (row, to) in (0_u32..).zip(rows) {
            machine.load_state(&start).unwrap();
            go(&mut machine, from, exit);
            assert!(asks(&machine), "map {from}: the party is asked");
            assert_eq!(machine.wram()[MAP_ID], from, "map {from}: it has not flown yet");
            let frame = machine.frame();
            let size = (frame.size.width * frame.size.height) as usize;
            let lit = frame.pixels[..size].iter().filter(|c| c.r | c.g | c.b != 0).count();
            if let Some(dir) = std::env::var_os("SSD_FRAMES") {
                let rgba: Vec<u8> =
                    frame.pixels[..size].iter().flat_map(|c| [c.r, c.g, c.b, 255]).collect();
                let png =
                    ssd_hd::png::encode_rgba_compressed(frame.size.width, frame.size.height, &rgba);
                std::fs::write(PathBuf::from(dir).join(format!("question-{from}.png")), png)
                    .unwrap();
            }
            assert!(
                lit > size / 2,
                "map {from}: the question is asked in the dark ({lit} of {size})"
            );
            choose(&mut machine, row);
            assert_eq!(machine.wram()[MAP_ID], to, "map {from}, row {row}");
            if row == 1 {
                go(&mut machine, to, way_back);
                assert_eq!(machine.wram()[MAP_ID], back, "the way back from map {to}");
            }
        }
    }
}

/// The doors drawn on the chapter's houses, caves and vaults: `(map, the drawn door's middle, the foot of what is drawn of
/// it (the sill or its steps), the map behind it)`, read off the maps' HD art.
const DRAWN_DOORS: &[(u8, u16, u16, u8)] = &[
    (65, 526, 255, 120),
    (65, 543, 419, 121),
    (65, 102, 574, 122),
    (65, 631, 430, 123),
    (67, 160, 170, 68),
    (68, 648, 319, 77),
    (77, 728, 239, 78),
    (78, 728, 239, 69),
    (71, 392, 142, 73),
    (71, 464, 431, 74),
    (72, 138, 287, 126),
    (72, 109, 495, 75),
    (79, 240, 254, 124),
    (80, 120, 274, 125),
    (81, 383, 234, 82),
];

/// Puts the party on `map` with the leader at `(x, y)`, as a door of the pack does.
fn go(machine: &mut Machine, map: u8, (x, y): (u16, u16)) {
    let mut put = |at: u32, bytes: &[u8]| machine.write_wram(0x7E_0000 + at, bytes).unwrap();
    put(MAP_ID as u32, &[map]);
    put(0x01A6, &x.saturating_sub(0x80).to_le_bytes());
    put(0x01A8, &y.saturating_sub(0x78).to_le_bytes());
    put(0x01AA, &x.to_le_bytes());
    put(0x01AC, &y.to_le_bytes());
    put(0x164B, &[0x80]);
    put(0x0716, &[0xA1]);
    put(0x0025, &[3]);
    put(0x0024, &[0]);
    run(machine, CHANGE);
}

/// Walks up for two seconds: the leader's last place on `map`, and whether a door took the party away from it.
fn walk_up(machine: &mut Machine, map: u8) -> ((u16, u16), bool) {
    let mut last = (word(machine, LEADER), word(machine, LEADER + 2));
    for _ in 0..120 {
        let pad = Joypad { up: true, ..Joypad::default() };
        machine.run_frame(pad, &mut NullAudio).unwrap();
        if machine.wram()[MAP_ID] != map {
            return (last, true);
        }
        last = (word(machine, LEADER), word(machine, LEADER + 2));
    }
    (last, false)
}

/// A door opens where it is drawn: walking up under it goes in, with the figure (drawn round the leader's point) at the
/// door and not a cell in front of it, and walking up 20 pixels to either side of it does not.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_door_opens_where_it_is_drawn() {
    let mut machine = finished();
    let start = machine.save_state();
    let mut faults = Vec::new();
    for &(map, middle, foot, to) in DRAWN_DOORS {
        for (x, enters) in [(middle, true), (middle - 20, false), (middle + 20, false)] {
            machine.load_state(&start).unwrap();
            go(&mut machine, map, (x, foot + 40));
            assert_eq!(machine.wram()[MAP_ID], map, "the party is put on map {map}");
            let (last, left) = walk_up(&mut machine, map);
            if left {
                run(&mut machine, CHANGE);
            }
            let now = machine.wram()[MAP_ID];
            println!("map {map} -> {to}: up from x {x}: last {last:?}, map {now}");
            if enters && !(left && now == to && last.1 <= foot + 12) {
                faults.push(format!("map {map} -> {to}: under the door, last {last:?}, map {now}"));
            } else if !enters && left {
                faults.push(format!(
                    "map {map} -> {to}: beside the door (x {x}) it opens at {last:?}"
                ));
            }
        }
    }
    assert!(faults.is_empty(), "{faults:#?}");
}

/// The themes the private music pack has a track for (bit `code - 1`): every one but `battle` and `victory`.
const TRACKS: u16 = 0b11_0111_0111;
const FIELD: u8 = 3;
const BOSS: u8 = 5;
const HYPE: u8 = 10;
const MENACE: u8 = 9;
const STORY: u8 = 2;

/// One frame as the app of a player with a music pack runs it: the theme whose track the host is to play.
fn listen(machine: &mut Machine, pad: Joypad) -> Option<u8> {
    if let Some(HostEvent::Wram { address, bytes }) =
        ssd_game::mods::music::host_write(machine.wram(), TRACKS)
    {
        machine.write_wram(address, &bytes).unwrap();
    }
    machine.run_frame(pad, &mut NullAudio).unwrap();
    ssd_game::mods::music::playing(machine.wram())
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn vegetas_arrival_has_a_track_from_its_first_line_to_the_fight() {
    let mut machine = finished();
    // The story stops after Goku's fight: Vegeta's arrival starts on the ruins' ground (`triggers.toml`).
    let mut flags = [0_u8; 256];
    for flag in 20..=22_usize {
        flags[flag / 8] |= 1 << (flag % 8);
    }
    machine.write_wram(ssd_game::mods::state::FLAGS, &flags).unwrap();
    go(&mut machine, 66, (696, 336));
    let mut heard: Vec<(u8, Option<u8>)> = Vec::new();
    for frame in 0..6_000_u32 {
        let theme = listen(&mut machine, Joypad { a: frame % 32 < 4, ..Joypad::default() });
        let w = machine.wram();
        let (scene, mode) = (w[0x01D8], w[0x24] & 0x7F);
        if mode == 2 {
            break;
        }
        if w[0x1648] != 0 && matches!(scene, 91 | 92) && heard.last() != Some(&(scene, theme)) {
            println!(
                "frame {frame}: scene {scene}, track of theme {theme:?}, song {:#04x}",
                w[0x1307]
            );
            heard.push((scene, theme));
        }
    }
    assert_eq!(heard, [(91, Some(HYPE)), (92, Some(HYPE))], "one track, no song of the original");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_maps_track_goes_on_through_a_house_and_out_again() {
    let mut machine = finished();
    // The shop of the island city: in by its door, out by the mat.
    go(&mut machine, 65, (526, 280));
    for _ in 0..60 {
        listen(&mut machine, Joypad::default());
    }
    let mut maps = vec![65];
    for (pad, frames) in [
        (Joypad { up: true, ..Joypad::default() }, 60),
        (Joypad::default(), CHANGE),
        (Joypad { down: true, ..Joypad::default() }, 90),
        (Joypad::default(), CHANGE),
    ] {
        for _ in 0..frames {
            assert_eq!(listen(&mut machine, pad), Some(FIELD), "on map {}", machine.wram()[MAP_ID]);
            if maps.last() != Some(&machine.wram()[MAP_ID]) {
                maps.push(machine.wram()[MAP_ID]);
            }
        }
    }
    assert_eq!(maps, [65, 120, 65], "into the shop and out");
}

/// Sets the chapter's flags to those of `set`, and no other.
fn set_flags(machine: &mut Machine, set: impl IntoIterator<Item = usize>) {
    let mut flags = [0_u8; 256];
    for flag in set {
        flags[flag / 8] |= 1 << (flag % 8);
    }
    machine.write_wram(ssd_game::mods::state::FLAGS, &flags).unwrap();
}

/// Plays on, A pressed now and then, until `done`: the themes of the host's track, each with the scene it began in. After
/// the first frames a frame without a track is only one of a battle, so no song of the original and no restart between
/// the scenes' lines.
fn heard_until(
    machine: &mut Machine,
    frames: u32,
    done: impl Fn(&[u8]) -> bool,
) -> Vec<(u8, Option<u8>)> {
    let mut heard: Vec<(u8, Option<u8>)> = Vec::new();
    let mut last = None;
    for frame in 0..frames {
        let theme = listen(machine, Joypad { a: frame % 32 < 4, ..Joypad::default() });
        let w = machine.wram();
        let scene = if w[0x1648] == 0 { 0 } else { w[0x01D8] };
        // The map, the scene, the theme asked and the track.
        let now = (w[MAP_ID], scene, w[0x1F9CA], theme);
        if last != Some(now) {
            println!("frame {frame}: map, scene, theme asked, track {now:?}");
            last = Some(now);
        }
        // The first frames after the party is put on a map have what played before.
        if frame >= 60 {
            let battle = matches!(w[0x24] & 0x7F, 2 | 4 | 0x0C);
            assert!(theme.is_some() || battle, "no track at frame {frame}: {now:?}");
            if heard.last().is_none_or(|&(_, t)| t != theme) {
                heard.push((scene, theme));
            }
        }
        if done(w) {
            return heard;
        }
    }
    panic!("not done in {frames} frames: {last:?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn vegetas_victory_has_the_games_jingle_and_the_scene_its_track_again() {
    let mut machine = finished();
    set_flags(&mut machine, 20..=22);
    go(&mut machine, 66, (696, 336));
    // Scene 93 follows the won fight. The victory has no track: the boss's ends there; back on the field the scene's
    // `theme hype` is heard.
    let heard = heard_until(&mut machine, 60_000, |w| {
        w[0x1648] != 0 && w[0x01D8] == 93 && w[0x24] & 0x7F == 0
    });
    assert_eq!(
        heard,
        [(91, Some(HYPE)), (92, Some(BOSS)), (92, None), (92, Some(HYPE)), (93, Some(MENACE))]
    );
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_story_dialogue_in_a_house_has_the_story_track() {
    let mut machine = finished();
    // The party brings the medicine to Goku's house (scene 114).
    set_flags(&mut machine, 20..=32);
    go(&mut machine, 71, (392, 176));
    for _ in 0..30 {
        listen(&mut machine, Joypad::default());
    }
    for _ in 0..60 {
        listen(&mut machine, Joypad { up: true, ..Joypad::default() });
    }
    let heard = heard_until(&mut machine, 8_000, |w| w[MAP_ID] == 81 && w[0x1648] == 0);
    assert_eq!(heard, [(0, Some(FIELD)), (114, Some(STORY)), (0, Some(FIELD))]);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_lookouts_talk_and_fusion_have_their_tracks() {
    let mut machine = finished();
    // The old town's track plays; then Karin's room, his gift not yet given.
    for _ in 0..30 {
        listen(&mut machine, Joypad::default());
    }
    set_flags(&mut machine, (20..=34).chain(40..=54));
    go(&mut machine, 84, (256, 256));
    let heard = heard_until(&mut machine, 20_000, |w| w[MAP_ID] == 72 && w[0x1648] == 0);
    assert_eq!(heard, [(106, Some(STORY)), (106, Some(HYPE)), (0, Some(FIELD))]);
}

/// `join_below = 3`: with the party at level 70, Vegeta arrives at 67 (scene 91).
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn vegeta_joins_three_levels_under_the_partys_highest() {
    const PARTY: usize = 0x0B00;
    let mut machine = finished();
    set_flags(&mut machine, 20..=22);
    for slot in 0..9_usize {
        let at = PARTY + 32 * slot;
        if machine.wram()[at] >= 0xC0 {
            machine.write_wram(0x7E_0000 + at as u32 + 2, &[70]).unwrap();
        }
    }
    go(&mut machine, 66, (696, 336));
    let vegeta = |machine: &Machine| {
        (0..9)
            .map(|slot| PARTY + 32 * slot)
            .find(|&at| machine.wram()[at] >= 0xC0 && machine.wram()[at + 0x1C] == 7)
    };
    for frame in 0..8_000_u32 {
        listen(&mut machine, Joypad { a: frame % 32 < 4, ..Joypad::default() });
        if let Some(at) = vegeta(&machine) {
            assert_eq!(machine.wram()[at + 2], 67);
            return;
        }
    }
    panic!("Vegeta does not join");
}
