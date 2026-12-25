//! "Perfect Cell" (`examples/story-trunks`, chapter `cell`), the second part against the real game, headless: from the end of
//! the first part (Kame House) to the chapter's end, every fight played by the game with a player's input, the Room's
//! ladder with one trial lost on purpose, the remote's two answers and the Final Flash's interlude; then the whole chapter
//! from a new start.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test cell_play2_real_rom -- --ignored --nocapture`.
//! `SSD_FRAMES=<dir>` writes the Enhanced frames (`look`), `SSD_CLASSIC=<dir>` the Classic ones, `SSD_PLAY_STATES=<dir>` the
//! machine's states at the events.

mod cell_walk;
mod look;
mod nav;

use cell_walk::fights::{Driver, Kind};
use cell_walk::{self as walk, Play, Setup};
use ssd_game::mods::state;
use ssd_oracle::Joypad;

const GOKU: u8 = 0;
const GOHAN: u8 = 1;
const PICCOLO: u8 = 2;
const KRILLIN: u8 = 3;
const TIEN: u8 = 4;
const YAMCHA: u8 = 5;
const VEGETA: u8 = 7;
const SIXTEEN: u8 = 8;
const TRUNKS: u8 = 9;
/// The Final Flash, Super Vegeta's move (`cell-tables.toml`).
const FINAL_FLASH: u8 = 121;

/// The end of the first part, made the way the first part's walk leaves it: its flags, Piccolo fused, Vegeta in the
/// party, and the passage (scene 87) that takes the party to Kame House.
// The scripted opening's level is the one the whole chapter's play shows at the first part's end: 77 for the party, Vegeta
// joining at 74 (`join_below`).
const AFTER_SLICE_1: &str = "scene intro:\n    flagx.set 100\n    flagx.set 101\n    flagx.set 102\n    \
                             flagx.set 103\n    flagx.set 104\n    unit.fuse 2, 121\n    join 7\n    scene 87\n";

/// The save loaded and bound on the frame it is loaded, as the menu driver does it.
fn bind(play: &mut Play) {
    let mut bound = false;
    for _ in 0..600 {
        play.step(Joypad::default());
        if !bound && play.byte(walk::PARTY_COUNT) != 0 && play.byte(walk::PARTY) >= 0xC0 {
            bound = true;
            play.bind_sidecar();
        }
    }
    assert!(bound, "the save was loaded");
}

/// Whether a `choose` window is up (the selector's phase in the mod state block).
fn choosing(play: &Play) -> bool {
    let at = state::BLOCK + 0xC0;
    play.bytes(at, 4) == *b"SSDg" && play.byte(at + 4) == 4
}

/// Presses A until the window of a `choose` is up, then Down `downs` times and A.
fn choose(play: &mut Play, what: &str, downs: u32) {
    let mut up = false;
    for frame in 0..30_000_u32 {
        if choosing(play) {
            up = true;
            break;
        }
        play.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
    }
    assert!(up, "{what}: the choice comes up");
    play.wait(40);
    play.picture(&format!("choice-{what}"));
    for _ in 0..downs {
        for _ in 0..4 {
            play.step(walk::down());
        }
        play.wait(20);
    }
    play.picture(&format!("chosen-{what}"));
    play.press_a(30);
}

/// A battle of the party whose fighters have 1 HP: the trial is lost on purpose.
fn fight_lost(play: &mut Play, name: &str) -> walk::Fought {
    assert!(play.mash_until(4_000, Play::in_battle), "{name}: the battle starts");
    play.wait(60);
    for slot in 0..u32::from(play.byte(walk::PARTY_COUNT)) {
        play.machine.write_wram(walk::PARTY + 0x20 * slot + 3, &1_u16.to_le_bytes()).unwrap();
    }
    // The plain player: a card of a form gives its fighter full HP, and this trial is to be lost.
    play.fight_as(name, Driver::Plain)
}

fn characters(fought: &walk::Fought) -> Vec<u8> {
    let mut who: Vec<u8> = Vec::new();
    for &(character, _) in &fought.units {
        // A fighter who changes form (the Final Flash's interlude) shows twice, with two units.
        if !who.contains(&character) {
            who.push(character);
        }
    }
    who
}

/// One of the Room's trials, won: its group, its fighters, and the flag it sets.
fn trial(play: &mut Play, what: &str, group: u8, fighters: &[u8], flag: usize) {
    let fought = play.fight(what);
    walk::told(play, what, &fought, group);
    assert_eq!(characters(&fought), fighters, "{what}: who fights");
    assert!(play.mash_until(6_000, |p| p.flagx(flag)), "{what}: flag {flag}");
}

fn level_of(play: &Play, character: u8) -> u8 {
    play.record_of(character)
        .unwrap_or_else(|| panic!("character {character} is not in the party"))
        .1
}

/// The second part, from the end of the first (the passage into Kame House) to the chapter's end. `remote_row` is the row
/// the player takes at the remote (0 press it, 1 do not); `moves` that the fights see Tien's Kikoho and Vegeta's Final Flash.
fn second_part(play: &mut Play, remote_row: u32, moves: bool) {
    // Kame House: Bulma (still 49), then the flight to the Lookout and Goku (still 50): the party is the pair.
    let roster = play.order();
    // (The random battles of the first part, in a walk that came through it, are not this part's.)
    play.random.clear();
    play.through("Kame House and the Lookout", 60_000, |p| p.flagx(106) && p.map() == 99);
    assert!(play.flagx(105) && play.stills.contains(&49) && play.stills.contains(&50));
    assert_eq!(play.order(), [VEGETA, TRUNKS], "the party of the moment is the pair");
    play.note(format!("at the Room: roster {roster:?}, party {:?}", play.order()));
    let before = (level_of(play, VEGETA), level_of(play, TRUNKS));
    play.note(format!("the pair goes in at levels {before:?}"));

    // The Room: the door, the void (still 51), the ladder.
    play.door("the door of the void", [240, 160, 32, 16], 100);
    play.through("the void", 8_000, |p| p.flagx(260));
    assert!(play.stills.contains(&51));
    play.meet("the trials", [288, 416, 192, 128], 217);
    trial(play, "trial 1 (Frieza)", 180, &[VEGETA, TRUNKS], 225);
    // The second trial is lost on purpose, and tried again.
    let lost = fight_lost(play, "trial 2 lost");
    assert_eq!(lost.group, 181, "the lost trial");
    assert!(play.mash_until(6_000, Play::in_battle), "a trial lost is tried again");
    assert!(!play.flagx(226), "a lost trial gives nothing");
    trial(play, "trial 2 (King Cold)", 181, &[VEGETA, TRUNKS], 226);
    trial(play, "trial 3 (Android 19)", 182, &[VEGETA, TRUNKS], 227);
    trial(play, "trial 4 (Android 18)", 183, &[VEGETA, TRUNKS], 228);
    trial(play, "trial 5 (Trunks against Vegeta)", 191, &[TRUNKS], 229);
    let trunks_after = level_of(play, TRUNKS);
    let fought = play.fight("trial 6 (Vegeta against Trunks)");
    walk::told(play, "trial 6 (Vegeta against Trunks)", &fought, 192);
    assert_eq!(characters(&fought), [VEGETA]);
    assert!(play.mash_until(6_000, |p| p.flagx(220) && p.flagx(221)), "the cards are given");
    let after = (level_of(play, VEGETA), trunks_after);
    play.note(format!("the pair after the trials: {after:?}"));
    play.through("the Room ends", 60_000, |p| p.flagx(107) && p.map() == 101);
    assert_eq!(play.order(), [PICCOLO], "the story's party of the moment on the islands");
    play.note(format!(
        "roster {roster:?}; party of the moment {:?}; levels {after:?}",
        play.order()
    ));

    // The western island: Piccolo against 17, against Cell, then 16 against Cell and the absorption (stills 52, 53).
    play.meet("the western clearing", [288, 240, 208, 144], 220);
    let fought = play.fight("piccolo against 17");
    walk::told(play, "piccolo against 17", &fought, 184);
    assert_eq!(characters(&fought), [PICCOLO]);
    assert!(fought.rounds <= 5, "held for four rounds: {}", fought.rounds);
    let fought = play.fight("piccolo against Cell");
    walk::told(play, "piccolo against Cell", &fought, 185);
    assert_eq!(characters(&fought), [PICCOLO]);
    let fought = play.fight("sixteen against Cell");
    walk::told(play, "sixteen against Cell", &fought, 186);
    assert_eq!(characters(&fought), [SIXTEEN]);
    play.through("to the eastern island", 60_000, |p| p.flagx(261) && p.map() == 102);
    for id in [52, 53] {
        assert!(play.stills.contains(&id), "still {id}");
    }
    assert_eq!(play.order(), [TIEN]);

    // The eastern island: Tien and the Kikoho (still 54), Goku's rescue (still 64), the Lookout.
    play.meet("the eastern clearing", [400, 320, 208, 144], 223);
    let fought = play.fight("tien against Cell");
    walk::told(play, "tien against Cell", &fought, 187);
    assert_eq!(characters(&fought), [TIEN]);
    play.through("Goku's rescue", 60_000, |p| p.flagx(108) && p.map() == 104);
    for id in [54, 64] {
        assert!(play.stills.contains(&id), "still {id}");
    }
    let order = play.order();
    // The whole party is back, on both openings: those who fell on the first part's last runway came back with scene 87.
    assert_eq!(order.len(), 8, "the whole party is back: {order:?} (it was {roster:?})");
    for member in [GOHAN, PICCOLO, KRILLIN, TIEN, YAMCHA, GOKU, VEGETA, TRUNKS] {
        assert!(order.contains(&member), "{member} in {order:?}");
    }
    let (vegeta, trunks) = (level_of(play, VEGETA), level_of(play, TRUNKS));
    assert_eq!((vegeta, trunks), after, "the pair keeps what it gained");

    // The coast: Super Vegeta (still 55) with Trunks and Krillin against the second Cell.
    walk::fly(play, "to the coast", [480, 336, 64, 32], 215, 0, 103);
    assert_eq!(play.order(), [VEGETA, TRUNKS, KRILLIN]);
    play.meet("Super Vegeta's clearing", [192, 176, 208, 144], 228);
    let fought = play.fight("the second Cell");
    walk::told(play, "the second Cell", &fought, 188);
    assert!(
        fought.units.contains(&(VEGETA, 132)),
        "Vegeta fights as Super Vegeta: {:?}",
        fought.units
    );
    // The remote: the game asks, and either answer ends with it broken.
    choose(play, "remote", remote_row);
    play.through("Eighteen absorbed", 60_000, |p| p.flagx(264));
    assert!(play.flagx(262) && play.flagx(263), "the second Cell fell and the remote is broken");
    for id in [55, 56, 57, 58, 59] {
        assert!(play.stills.contains(&id), "still {id}");
    }

    // The perfect Cell: Vegeta alone (the Final Flash's interlude), Trunks with the Ultra card, the announcement.
    play.meet("the perfect Cell", [352, 448, 208, 144], 230);
    let fought = play.fight("vegeta against the perfect Cell");
    walk::told(play, "vegeta against the perfect Cell", &fought, 189);
    assert_eq!(characters(&fought), [VEGETA]);
    let fought = play.fight("trunks against the perfect Cell");
    walk::told(play, "trunks against the perfect Cell", &fought, 190);
    assert_eq!(characters(&fought), [TRUNKS]);
    assert!(
        fought.units.contains(&(TRUNKS, 133)),
        "Trunks fights as Ultra Trunks: {:?}",
        fought.units
    );
    assert!(
        play.mash_until(60_000, |p| p.flagx(109)
            && p.end.is_some()
            && p.byte(walk::SCENE_STATE) == 0)
    );
    play.wait(60);
    // The Final Flash's interlude plays when Vegeta uses it: within the fight's six rounds Auto may draw no card that opens
    // his moves.
    let flashed = play.table.iter().any(|row| {
        row.name == "vegeta against the perfect Cell"
            && row.moves.iter().any(|&(who, command, ..)| who == VEGETA && command == FINAL_FLASH)
    });
    if moves && flashed {
        for id in [60, 61] {
            assert!(play.stills.contains(&id), "the Final Flash's interlude: still {id}");
        }
    }
    for id in [62, 63] {
        assert!(play.stills.contains(&id), "still {id}");
    }
    // The chapter is complete: the party is back without Goku and Gohan, who are in the Room.
    let order = play.order();
    assert!(!order.contains(&GOKU) && !order.contains(&GOHAN), "{order:?}");
    assert_eq!(order.len(), 6, "{order:?}");
    for member in [PICCOLO, KRILLIN, TIEN, YAMCHA, VEGETA, TRUNKS] {
        assert!(order.contains(&member), "{member} in {order:?}");
    }
    assert!(play.end.take().unwrap().0.is_some(), "an end save");
    let randoms = std::mem::take(&mut play.random);
    assert!(randoms.is_empty(), "no random battle in this part");
    if let Some(look) = &play.look {
        look.finish();
    }
}

/// The levels the plays start from: `SSD_PLAY_ABOVE` adds to them (the party above the chapter's floor, for the
/// measure).
fn above() -> u8 {
    std::env::var("SSD_PLAY_ABOVE").ok().and_then(|n| n.parse().ok()).unwrap_or(0)
}

/// The setup of the second part's plays: the scripted end of the first part.
fn second_setup() -> Setup<'static> {
    Setup {
        opening: Some(AFTER_SLICE_1),
        keep_passage: true,
        level: Some(77 + above()),
        edit: None,
    }
}

/// The setup of a play from a new start.
fn first_setup() -> Setup<'static> {
    Setup { level: (above() > 0).then(|| 72 + above()), ..Setup::default() }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_first_part_with_its_fights() {
    let mut play = Play::start_with(first_setup());
    walk::begin(&mut play);
    walk::slice_1(&mut play);
    walk::fights::print_table(&play.table);
    let wrong = walk::fights::out_of_bounds(&play.table, KINDS, false);
    assert!(wrong.is_empty(), "broken fights: {wrong:#?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_second_part_from_the_end_of_the_first_to_the_chapters_end() {
    let mut play = Play::start_with(second_setup());
    bind(&mut play);
    second_part(&mut play, 0, true);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_remote_broken_the_other_way() {
    let mut play = Play::start_with(Setup {
        opening: Some(AFTER_SLICE_1),
        keep_passage: true,
        level: Some(77),
        edit: None,
    });
    bind(&mut play);
    second_part(&mut play, 1, true);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_whole_chapter_from_a_new_start() {
    let mut play = Play::start_with(Setup::default());
    walk::begin(&mut play);
    assert_eq!(play.map(), 91);
    walk::slice_1(&mut play);
    second_part(&mut play, 0, true);
    // A filmed play (`SSD_FILM_EVERY`) ends here: it is for pictures, not for the fights' numbers.
    if std::env::var_os("SSD_FILM_EVERY").is_some() {
        return;
    }
    // The same fights again with the plain player, each from the state it began at.
    let mut rows = std::mem::take(&mut play.table);
    rows.extend(play.fights_again(Driver::Plain));
    walk::fights::print_table(&rows);
    // One run proves the story's ends and that no fight is broken; the bounds of each fight are `the_fights_over_many_runs`'.
    let wrong = walk::fights::out_of_bounds(&rows, KINDS, false);
    assert!(wrong.is_empty(), "broken fights: {wrong:#?}");
}

/// The story fights of the chapter and their bounds (`fights::out_of_bounds`): the fights the party must win end in 4 to
/// 10 rounds, the bosses in 6 to 12; the fights the story decides in 4 to 6 by their rule.
const KINDS: &[(&str, Kind)] = &[
    ("piccolo-against-cell", Kind::Story(4, 6)),
    ("sparring", Kind::Spar(4, 6)),
    ("the-party-against-cell", Kind::Win(6, 12)),
    ("trial 1 (Frieza)", Kind::Trial(4, 10)),
    ("trial 2 (King Cold)", Kind::Trial(4, 10)),
    ("trial 3 (Android 19)", Kind::Trial(4, 10)),
    ("trial 4 (Android 18)", Kind::Trial(4, 10)),
    ("trial 5 (Trunks against Vegeta)", Kind::Trial(4, 10)),
    ("trial 6 (Vegeta against Trunks)", Kind::Trial(4, 10)),
    ("piccolo against 17", Kind::Story(4, 6)),
    ("piccolo against Cell", Kind::Story(4, 6)),
    ("sixteen against Cell", Kind::Story(4, 6)),
    ("tien against Cell", Kind::Story(4, 6)),
    ("the second Cell", Kind::Win(6, 12)),
    ("vegeta against the perfect Cell", Kind::Story(4, 6)),
    ("trunks against the perfect Cell", Kind::Story(4, 6)),
];

/// The states of `dir` a fight began at (`<fight>-before@<frame>.state`), in the order of the play, of the fights whose
/// names hold one of `SSD_PLAY_FIGHTS`' words (all of them with none).
fn before_states(dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let words: Vec<String> = std::env::var("SSD_PLAY_FIGHTS")
        .map(|w| w.split(',').map(str::to_owned).collect())
        .unwrap_or_default();
    let mut states: Vec<(u64, String, Vec<u8>)> = std::fs::read_dir(dir)
        .unwrap()
        .filter_map(|entry| {
            let path = entry.unwrap().path();
            let file = path.file_stem()?.to_str()?.to_owned();
            let (name, frame) = file.split_once("-before@")?;
            // The trial lost on purpose is not a fight of the table.
            let wanted = KINDS.iter().any(|k| k.0 == name)
                && (words.is_empty() || words.iter().any(|w| name.contains(w.as_str())));
            let frame: u64 = frame.parse().ok()?;
            wanted.then(|| (frame, name.to_owned(), std::fs::read(&path).unwrap()))
        })
        .collect();
    states.sort();
    states.into_iter().map(|(_, name, bytes)| (name, bytes)).collect()
}

fn drivers() -> Vec<Driver> {
    match std::env::var("SSD_PLAY_DRIVER").as_deref() {
        Ok("plain") => vec![Driver::Plain],
        Ok("sensible") => vec![Driver::Sensible],
        _ => vec![Driver::Sensible, Driver::Plain],
    }
}

/// The threads of the measure unless told: the machine's less two.
fn threads() -> u32 {
    std::thread::available_parallelism().map_or(8, |n| n.get() as u32).saturating_sub(2)
}

fn number(name: &str, default: u32) -> u32 {
    std::env::var(name).ok().and_then(|n| n.parse().ok()).unwrap_or(default)
}

/// The measure of the fights' lengths: every fight of the states in `SSD_PLAY_STATES` (the first part's, or a whole
/// play's) and `SSD_PLAY_STATES_SECOND` (those of `the_second_part_from_the_end_of_the_first_to_the_chapters_end`), with
/// both players, over `SSD_PLAY_RUNS` runs (6) of the game's random numbers, on `SSD_PLAY_JOBS` threads (the machine's less two). Prints the
/// least, the median and the most rounds of each fight (also to `SSD_PLAY_TABLE`) and holds them to [`KINDS`]. States
/// made by a build of the pack with the same layout serve: a change of the tables' numbers needs no new ones.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH) and the states of a play (SSD_PLAY_STATES)"]
fn the_fights_over_many_runs() {
    let mut fights: Vec<(bool, String, Vec<u8>)> = Vec::new();
    for (var, second) in [("SSD_PLAY_STATES", false), ("SSD_PLAY_STATES_SECOND", true)] {
        if let Some(dir) = std::env::var_os(var) {
            let dir = std::path::PathBuf::from(dir);
            fights.extend(before_states(&dir).into_iter().map(|(n, s)| (second, n, s)));
        }
    }
    if fights.is_empty() {
        println!("no SSD_PLAY_STATES: nothing to measure");
        return;
    }
    let (runs, jobs) = (number("SSD_PLAY_RUNS", 6), number("SSD_PLAY_JOBS", threads()).max(1));
    let mut work = Vec::new();
    for (k, fight) in fights.iter().enumerate() {
        for driver in drivers() {
            for run in 0..runs {
                work.push((k, fight, driver, run));
            }
        }
    }
    let next = std::sync::atomic::AtomicUsize::new(0);
    let rows = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                // One machine of each image a thread needs.
                let mut plays: Vec<Option<Play>> = vec![None, None];
                loop {
                    let at = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    let Some(&(k, (second, name, state), driver, run)) = work.get(at) else {
                        break;
                    };
                    let play = plays[usize::from(*second)].get_or_insert_with(|| {
                        let setup = if *second { second_setup() } else { first_setup() };
                        let mut play = Play::start_with(setup);
                        play.states = None;
                        // Nothing here looks at a picture or hears a sound.
                        play.machine.set_compose_pixels(false);
                        play.machine.set_audio_resampling(false);
                        play
                    });
                    play.load_before(state, run);
                    play.table.clear();
                    play.fight_states.clear();
                    play.fight_as(name, driver);
                    let row = play.table.pop().expect("the fight's row");
                    rows.lock().unwrap().push((run, k, driver != Driver::Sensible, row));
                }
            });
        }
    });
    let mut rows = rows.into_inner().unwrap();
    rows.sort_by_key(|r| (r.1, r.2, r.0));
    let by_run: Vec<Vec<walk::fights::Row>> = (0..runs)
        .map(|run| rows.iter().filter(|r| r.0 == run).map(|r| r.3.clone()).collect())
        .collect();
    let spread = walk::fights::spread_table(&by_run);
    println!("{spread}");
    if let Some(path) = std::env::var_os("SSD_PLAY_TABLE") {
        std::fs::write(path, &spread).unwrap();
    }
    let mut wrong: Vec<String> =
        by_run.iter().flat_map(|rows| walk::fights::out_of_bounds(rows, KINDS, true)).collect();
    wrong.sort();
    wrong.dedup();
    assert!(wrong.is_empty(), "fights out of their bounds: {wrong:#?}");
}

/// The story fights again from the states a play wrote as each began (`SSD_PLAY_STATES` of a play of
/// `the_whole_chapter_from_a_new_start`, the files `<fight>-before@<frame>.state`), on the pack as it is now: a change of the
/// tables' numbers is measured in minutes. `SSD_PLAY_FIGHTS=<word>,<word>` keeps the fights whose names hold one of the words,
/// `SSD_PLAY_DRIVER` picks the player (both when it is unset), `SSD_PLAY_RUN` the run of the game's random numbers
/// (as `the_fights_over_many_runs` counts them), `SSD_PLAY_TABLE` gets the table. The states of a play of the
/// second part alone are played with `SSD_PLAY_FROM=second`.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH) and the states of a play (SSD_PLAY_STATES)"]
fn each_fight_again_from_its_state() {
    let Some(dir) = std::env::var_os("SSD_PLAY_STATES") else {
        println!("no SSD_PLAY_STATES: nothing to play");
        return;
    };
    let states = before_states(std::path::Path::new(&dir));
    // The states of the second part's plays (`SSD_PLAY_FROM=second`) need its image: the scripted opening.
    let second = std::env::var("SSD_PLAY_FROM").is_ok_and(|from| from == "second");
    let mut play = Play::start_with(if second { second_setup() } else { first_setup() });
    play.run = number("SSD_PLAY_RUN", 0);
    // The states are written by the play itself, so they are not kept again.
    play.states = None;
    play.fight_states = states;
    let mut rows = Vec::new();
    for driver in drivers() {
        rows.extend(play.fights_again(driver));
    }
    walk::fights::print_table(&rows);
    for wrong in walk::fights::out_of_bounds(&rows, KINDS, true) {
        println!("out of bounds: {wrong}");
    }
}
