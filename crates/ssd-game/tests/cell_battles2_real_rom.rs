//! The fights of the second slice of "Perfect Cell" (groups 184 to 192 of `examples/story-trunks`), played in the real
//! game: the chapter's first scene is replaced by one that sets the fight's party and starts the battle, and the party
//! fights with A pressed now and then. A fighter's move other than the plain blow is tried by making it his only one.
//!
//! With `SSD_FRAMES=<dir>` the Enhanced pictures of each fight are written to `<dir>/<test>/` (`look`);
//! `SSD_SAMPLE=<n>` adds one every `n` frames of the battle and `SSD_BATTLE_ART=room|islands|coast` fights before that
//! background, whose maps are not in the pack yet.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test cell_battles2_real_rom -- --ignored --nocapture`.

mod look;

use ssd_catalogue::Game;
use ssd_game::mods::state;
use ssd_menus::mods_state::ModsSidecar;
use ssd_mod::chapter::Source;
use ssd_mod::{Pack, build};
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use ssd_oracle::{Stopped, Stops};
use std::path::PathBuf;

const GAME_MODE: usize = 0x24;
const BATTLE: u8 = 0x02;
const GAME_OVER: u8 = 0x0D;
const FLAGS: u32 = 0x7E_0170;
const PARTY: u32 = 0x7E_0B00;
const PARTY_COUNT: u32 = 0x7E_01BB;
const ENEMY: u32 = 0x7E_0E00;
const WON_FLAG: u8 = 40;
const LOST_FLAG: u8 = 41;
/// The frames a fight may take.
const LONGEST: u32 = 150_000;
/// The jump that ends a round (hooked; a breakpoint stops before it).
const ROUND_OVER: u32 = 0x05_855D;

const KRILLIN: u8 = 3;
const TRUNKS: u8 = 9;
const VEGETA: u8 = 7;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks")
}

/// A fight of the story.
struct Fight {
    name: &'static str,
    /// The lines before the battle: the party, its forms and the objectives.
    before: &'static str,
    group: u8,
    /// The party's level; the others of the chapter are at 76. A fighter listed who joins on the way (Vegeta) is in
    /// the party from the start instead, at that level. Trunks is a slot of the cast, which starts at the highest level
    /// of the rest of the party: when he is listed, the others not listed are at his level.
    levels: &'static [(u8, u8)],
    /// (unit, command, factor): the unit's list is this one move.
    only: &'static [(u8, u8, u8)],
    /// A scene an interlude of the fight plays (id 200).
    inside: Option<&'static str>,
}

const fn fight(name: &'static str, before: &'static str, group: u8) -> Fight {
    Fight { name, before, group, levels: &[], only: &[], inside: None }
}

/// The pack with the fight in the chapter's first scene.
fn pack(fight: &Fight) -> Pack {
    let mut pack = Pack::open(&folder()).expect("the pack opens");
    // Groups 180 to 183, 191 and 192 are the Room's trials 1 to 6, run as the chapter runs them.
    let trial = match fight.group {
        180..=183 => Some(fight.group - 179),
        191 | 192 => Some(fight.group - 186),
        _ => None,
    };
    let command = match trial {
        Some(trial) => format!("trial 1, {trial}, won, lost"),
        None => format!("battle.lose {}, $00, won, lost", fight.group),
    };
    let script = format!(
        "scene intro:\n    unit.fuse 2, 121\n{}    {command}\nwon:\n    setflag {WON_FLAG}\n    \
         end\nlost:\n    setflag {LOST_FLAG}\n    end\n",
        fight.before
    );
    pack.files.insert("scenes/082-cell-intro.scene".to_owned(), script.into_bytes());
    if let Some(inside) = fight.inside {
        pack.manifest.scene.push(ssd_mod::SceneEntry {
            id: 200,
            file: "inside.scene".to_owned(),
            chapters: vec!["cell".to_owned()],
        });
        pack.files.insert("inside.scene".to_owned(), inside.as_bytes().to_vec());
    }
    for &(id, command, factor) in fight.only {
        // The unit's row is in one of the chapter's two tables of fighters.
        let (name, mut tables) = ["cell-tables.toml", "androids-tables.toml"]
            .into_iter()
            .map(|name| {
                let text = pack.files.get(name).cloned();
                let text = text.unwrap_or_else(|| std::fs::read(folder().join(name)).unwrap());
                (name, String::from_utf8(text).unwrap().parse::<toml::Table>().unwrap())
            })
            .find(|(_, t)| {
                t["unit"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|u| u["id"].as_integer() == Some(id.into()))
            })
            .unwrap_or_else(|| panic!("unit {id}"));
        let unit = tables["unit"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .filter_map(toml::Value::as_table_mut)
            .find(|u| u["id"].as_integer() == Some(id.into()))
            .unwrap();
        if unit.remove("commands_append").is_some() {
            unit.insert("commands_only".to_owned(), true.into());
        }
        let only: toml::Table = format!(
            "id = {command}
attr = 14
factor = {factor}"
        )
        .parse()
        .unwrap();
        unit.insert("command".to_owned(), vec![toml::Value::Table(only)].into());
        pack.files.insert(name.to_owned(), toml::to_string(&tables).unwrap().into_bytes());
    }
    if let Ok(art) = std::env::var("SSD_BATTLE_ART") {
        // The start's map fights before the background asked for.
        for entry in &mut pack.manifest.battle_background {
            if entry.maps.contains(&91)
                && entry.chapters.iter().any(|c| c == "cell")
                && let (Some(file), Some(layer)) = (&mut entry.file, &entry.replaces)
            {
                let kind = if layer.starts_with("far-") { "far" } else { "cmd" };
                *file = format!("art/hd/battle/{art}-{kind}.webp");
            }
        }
    }
    pack
}

/// What a fight showed.
#[derive(Debug, Default)]
struct Seen {
    won: bool,
    /// The party at the battle's first frame: (character, level), by slot.
    levels: Vec<(u8, u8)>,
    frames: u32,
    rounds: u32,
    /// The units of the enemy's slot 0, in order.
    units: Vec<u8>,
    /// The enemy's HP at the start and its losses, hit by hit.
    enemy_hp: u16,
    dealt: Vec<u16>,
    /// The losses of the party's fighters, hit by hit.
    taken: Vec<u16>,
    /// The same, summed by the party's slot.
    by: [u32; 9],
}

fn play(fight: &Fight) -> Seen {
    let rom = rom();
    let pack = pack(fight);
    let chapters = pack.chapters(&pack.manifest.chapters[0]).unwrap().unwrap();
    let mut chapter = chapters.into_iter().find(|c| c.id == "cell").unwrap();
    let others = fight.levels.iter().find(|l| l.0 == TRUNKS).map_or(76, |l| l.1);
    for member in &mut chapter.party {
        member.level = Some(others);
    }
    for &(character, level) in fight.levels {
        match chapter.party.iter_mut().find(|m| m.character == character) {
            Some(member) => member.level = Some(level),
            None => {
                let mut member = chapter.party[0];
                (member.character, member.level) = (character, Some(level));
                chapter.party.push(member);
                chapter.roster.retain(|&who| who != character);
            }
        }
    }
    let packs = [pack];
    let built = build(&rom, &packs, Some("cell")).unwrap();
    let mut look = look::Look::from_env(fight.name, &rom, &built, &folder());
    let objects = ssd_mod::pack_objects(&packs, Some("cell")).unwrap();
    let game = Game::from_rom(&rom)
        .unwrap()
        .with_image(&built.bytes)
        .with_objects(objects.iter().map(|object| (object.row.id, object.row.attributes)));
    let synthesized = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap();
    let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
    let bytes = synthesized.save.as_bytes();
    let checksum = u16::from_le_bytes([bytes[at], bytes[at + 1]]);
    let mod_state = synthesized.sidecar().and_then(|sidecar| {
        ModsSidecar::from_bytes(&sidecar).unwrap().entry_for(0, checksum).cloned()
    });
    let mut saves = MemorySaveStore::default();
    saves.0.insert("sav".to_owned(), bytes.to_vec());
    let mut machine = Machine::with_image(
        built.bytes.clone(),
        ssd_rom::crc32(&rom),
        Box::new(saves),
        DEFAULT_WRAM_SEED,
    )
    .unwrap();
    let mut table = HookTable::new();
    ssd_game::mods::install(&mut table);
    machine.set_hook_table(Some(table));
    machine.set_line_log(look.is_some());
    machine.set_breakpoint(ROUND_OVER);
    let sample: u32 = std::env::var("SSD_SAMPLE").ok().and_then(|v| v.parse().ok()).unwrap_or(0);

    let mut seen = Seen::default();
    let mut bound = false;
    let (mut enemy, mut party) = (0_u16, [0_u16; 9]);
    for frame in 0..LONGEST {
        let wram = machine.wram();
        let byte = |address: u32| wram[(address - 0x7E_0000) as usize];
        let word = |address: u32| u16::from_le_bytes([byte(address), byte(address + 1)]);
        let flag = |flag: u8| byte(FLAGS + u32::from(flag / 8)) & (1 << (flag % 8)) != 0;
        if !bound && frame > 0 && byte(PARTY_COUNT) != 0 && byte(PARTY) >= 0xC0 {
            bound = true;
            for event in mod_state.iter().flat_map(state::apply_events) {
                if let HostEvent::Wram { address, bytes } = event {
                    machine.write_wram(address, &bytes).unwrap();
                }
            }
            continue;
        }
        if bound && !seen.units.is_empty() && (flag(WON_FLAG) || flag(LOST_FLAG)) {
            seen.won = flag(WON_FLAG);
            seen.frames = frame;
            return seen;
        }
        assert_ne!(wram[GAME_MODE], GAME_OVER, "no Game Over");
        let battle = wram[GAME_MODE] & 0x7F == BATTLE;
        // The actions have screens of their own: any mode but the map's, once the battle has begun.
        if (battle || (!seen.units.is_empty() && wram[GAME_MODE] != 0)) && byte(ENEMY) & 0x40 != 0 {
            let (unit, hp) = (byte(ENEMY + 1), word(ENEMY + 3));
            if seen.units.is_empty() {
                seen.levels = (0..u32::from(byte(PARTY_COUNT)))
                    .map(|slot| PARTY + 0x20 * slot)
                    .map(|record| (byte(record + 0x1C), byte(record + 2)))
                    .collect();
            }
            if seen.units.last() != Some(&unit) {
                seen.units.push(unit);
                if seen.units.len() == 1 {
                    seen.enemy_hp = hp;
                }
            } else if hp < enemy {
                seen.dealt.push(enemy - hp);
            }
            enemy = hp;
            for slot in 0..u32::from(byte(PARTY_COUNT)).min(9) {
                let hp = word(PARTY + 0x20 * slot + 3);
                if hp < party[slot as usize] {
                    seen.taken.push(party[slot as usize] - hp);
                    seen.by[slot as usize] += u32::from(party[slot as usize] - hp);
                }
                party[slot as usize] = hp;
            }
        }
        if sample != 0
            && battle
            && frame % sample == 0
            && let Some(look) = &mut look
        {
            look.sample("sample");
        }
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        let input = &mut |_| Joypad { a: frame % 32 < 4, ..Joypad::default() };
        while machine.run(&stops, input, &mut NullAudio, 1).unwrap() != Stopped::FrameEnd {
            seen.rounds += 1;
        }
        if frame % 6000 == 0 && std::env::var_os("SSD_PROGRESS").is_some() {
            eprintln!("{} frame {frame}: {seen:?}", fight.name);
        }
        if let Some(look) = &mut look {
            look.after_frame(&machine);
        }
    }
    panic!("{}: no end in time: {seen:?}", fight.name);
}

fn report(fight: &Fight) -> Seen {
    let seen = play(fight);
    let mean = |v: &[u16]| v.iter().map(|&n| u32::from(n)).sum::<u32>() / v.len().max(1) as u32;
    println!(
        "{}: {} in {} s, {} rounds, party {:?}, units {:?}, enemy HP {}; dealt {} hits of {} (total {}), taken {} hits of {} (total {})",
        fight.name,
        if seen.won { "won" } else { "lost" },
        seen.frames / 60,
        seen.rounds,
        seen.levels,
        seen.units,
        seen.enemy_hp,
        seen.dealt.len(),
        mean(&seen.dealt),
        seen.dealt.iter().map(|&n| u32::from(n)).sum::<u32>(),
        seen.taken.len(),
        mean(&seen.taken),
        seen.taken.iter().map(|&n| u32::from(n)).sum::<u32>(),
    );
    seen
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn group_184_piccolo_holds_android_17_as_an_equal() {
    let f = Fight { ..fight("g184", "    party.set 2\n    battle.hold 4\n", 184) };
    let seen = report(&f);
    // A held fight ends at the lost label: Piccolo stands after the four rounds, with most of his HP.
    assert!(!seen.won && seen.rounds == 4, "{seen:?}");
    assert!(seen.taken.iter().map(|&n| u32::from(n)).sum::<u32>() < 1200, "{seen:?}");
    assert_eq!(seen.units, [118]);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn group_185_the_first_cell_beats_piccolo() {
    // The scene's limit of six rounds: Piccolo falls in them or stands worn out at their end.
    let seen = report(&fight("g185", "    party.set 2\n    battle.hold 6\n", 185));
    assert!(!seen.won && (4..=6).contains(&seen.rounds), "{seen:?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn group_186_cell_becomes_the_second_against_16_and_beats_him() {
    let f = Fight {
        inside: Some("scene inside:\n    battle.form 0, 138\n    end\n"),
        ..fight(
            "g186",
            "    party.set 8\n    battle.interlude 200, round, 2, 0\n    battle.hold 6\n",
            186,
        )
    };
    let seen = report(&f);
    assert!(!seen.won && seen.rounds <= 6, "{seen:?}");
    assert_eq!(seen.units, [143, 138]);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn group_187_tien_holds_the_second_cell_with_the_kikoho_or_without() {
    // Tien as the play brings him to the islands: level 77, battle power 8 680 140 (chapter's curve, the five stronger).
    let kikoho = Fight {
        levels: &[(4, 77)],
        only: &[(11, 120, 120)],
        ..fight("g187", "    party.set 4\n    battle.hold 4\n", 187)
    };
    let seen = report(&kikoho);
    assert_eq!(seen.units, [144]);
    assert!(!seen.won && seen.rounds == 4, "held for the scene's four rounds: {seen:?}");
    // With the plain blow alone Tien stands through them too: the story's hold does not hang on the player's choice.
    let blows = Fight { name: "g187-blows", only: &[], ..kikoho };
    let seen = report(&blows);
    assert!(!seen.won && seen.rounds == 4, "{seen:?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn group_188_super_vegeta_trunks_and_krillin_beat_the_second_cell() {
    let f = Fight {
        // The levels the play from a new start brings to the coast: Vegeta and Trunks 99 (the Room), Krillin 77.
        levels: &[(VEGETA, 99), (TRUNKS, 99), (KRILLIN, 77)],
        ..fight("g188", "    flagx.set 220\n    party.set 7 9 3\n    saiyan.next 7\n", 188)
    };
    let seen = report(&f);
    // With A now and then; the play checks the rounds with Auto's choice (6 to 12).
    assert!(seen.won && seen.rounds <= 20, "{seen:?}");
    // Cell hurts Trunks and Krillin, and hardly Vegeta (the party's slots in order).
    assert!(seen.by[0] * 2 < seen.by[1] + seen.by[2], "{seen:?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn group_189_vegeta_alone_cannot_beat_the_perfect_cell() {
    let blows = Fight {
        levels: &[(VEGETA, 99)],
        ..fight(
            "g189",
            "    flagx.set 220\n    party.set 7\n    saiyan.next 7\n    battle.hold 6\n",
            189,
        )
    };
    let seen = report(&blows);
    assert!(!seen.won && seen.rounds <= 6, "{seen:?}");
    // The Final Flash every other turn does not do it either.
    let flash = Fight { name: "g189-flash", only: &[(132, 121, 90)], ..blows };
    let seen = report(&flash);
    assert!(!seen.won && seen.rounds <= 6, "{seen:?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn group_190_ultra_trunks_cannot_beat_the_perfect_cell() {
    let f = Fight {
        levels: &[(TRUNKS, 99)],
        ..fight(
            "g190",
            "    flagx.set 221\n    party.set 9\n    saiyan.next 9\n    battle.hold 6\n",
            190,
        )
    };
    let seen = report(&f);
    assert!(!seen.won && seen.rounds <= 6, "{seen:?}");
    // "Almost never lands": at most a hit in three rounds.
    assert!(seen.dealt.len() as u32 * 3 <= seen.rounds + 3, "{seen:?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_rooms_six_trials_are_won_by_the_pair() {
    // Four phantoms against the pair, then each of the two alone against the other. With A now and then; the play checks
    // their rounds with Auto's choice (4 to 10) and with A alone (20 at most).
    // The levels are those of a play of the chapter: the pair goes in at 74 and 77 (Vegeta, Trunks), the trials give 5,
    // 5, 6 and 6, so Trunks fights his partner at 99, the level cap, and Vegeta, who sat that one out, his at 96.
    type Trial = (&'static str, u8, &'static str, &'static [(u8, u8)]);
    const PAIR: &str = "    party.set 7 9\n";
    let trials: [Trial; 6] = [
        ("trial1", 180, PAIR, &[(VEGETA, 74), (TRUNKS, 77)]),
        ("trial2", 181, PAIR, &[(VEGETA, 79), (TRUNKS, 82)]),
        ("trial3", 182, PAIR, &[(VEGETA, 84), (TRUNKS, 87)]),
        ("trial4", 183, PAIR, &[(VEGETA, 90), (TRUNKS, 93)]),
        ("trial5", 191, "    party.set 9\n", &[(TRUNKS, 99)]),
        ("trial6", 192, "    party.set 7\n", &[(VEGETA, 96)]),
    ];
    let mut wrong = Vec::new();
    for (name, group, before, levels) in trials {
        let seen = report(&Fight { levels, ..fight(name, before, group) });
        assert_eq!(seen.levels, levels, "{name}: the levels the pair fights at");
        if !seen.won || seen.rounds > 20 {
            wrong.push((name, seen.won, seen.rounds));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}
