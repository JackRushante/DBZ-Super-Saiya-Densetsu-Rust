//! The rules of a pack's attacks and the units that regenerate (`docs/mods/tables.md`) in battles the game plays: a test
//! chapter's scene starts a battle and the party's commands are taken with A, as a player would. The turns are seen at
//! the game's own turn check (`05:85BB`), the attacks at their end (`05:9FA8`) and the rounds at theirs (`05:855D`).
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test cell_battles_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, Joypad, Machine, MemorySaveStore, NullAudio, Stopped, Stops,
};

const GAME_MODE: usize = 0x24;
const BATTLE: u8 = 0x02;
const GAME_OVER: u8 = 0x0D;
const MAP_ID: u32 = 0x7E_01A0;
const SCENE_ID: u32 = 0x7E_01D8;
const SCENE_STATE: u32 = 0x7E_1648;
const FLAGS: u32 = 0x7E_0170;
const ENEMIES: u32 = 0x7E_0E00;
const SIDE_A: u32 = 0x7E_1400;
const SIDE_B: u32 = 0x7E_1440;
const ACTIVE_SIDE: u32 = 0x7E_14C2;
const PROTECTION: u32 = 0x7E_1700;
const RESULT: u32 = 0x7E_15FA;
/// The result of a battle the party lost.
const PARTY_LOST: u8 = 0x81;
/// Battle message 85, "{name:1} can't move!".
const CANNOT_MOVE: u16 = 85;
/// The unit of Piccolo's side record, and the party's plain attack (the command A takes).
const PICCOLO_UNIT: u8 = 1;
const PLAIN_ATTACK: u8 = 0;

/// The turn check: the branch of a fighter who can't move (battle message 85), and the one of a fighter who acts.
const TURN_LOST: u32 = 0x05_85CC;
const TURN_PLAYED: u32 = 0x05_85D3;
/// The checks at the end of an attack, and the jump that ends a round (both hooked; a breakpoint stops before them).
const ATTACK_OVER: u32 = 0x05_9FA8;
const ROUND_OVER: u32 = 0x05_855D;

/// The test pack's units, moves, groups and scenes.
const STINGER: u8 = 105;
const DUMMY: u8 = 106;
const HEALER: u8 = 107;
const STING: u8 = 69;
const POKE: u8 = 70;
const STINGER_GROUP: u8 = 112;
const DUMMY_GROUP: u8 = 113;
const HEALER_GROUP: u8 = 114;
const STUNNED: u8 = 82;
const STUNNING: u8 = 83;
const REGENERATING: u8 = 84;
const WON_FLAG: u8 = 40;
const LOST_FLAG: u8 = 41;
/// The healer's maximum HP, the share of `battle.until` and the percent it regains a round.
const HEALER_HP: u32 = 12000;
const UNTIL: u32 = 60;
const REGENERATES: u32 = 3;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// A unit of the pack: its HP, its one command and the factor of its attack, and the rest of its row.
fn unit(id: u8, name: &str, hp: u32, command: u8, extra: &str) -> String {
    format!(
        "[[unit]]\nid = {id}\nname = \"{name}\"\nclass = 1\nlevel = 1\nhp = {hp}\nbp = 1000\nki = 50\n\
         defence = 30\ntie = 7\nexp = 5\nsprite_like = 4\n{extra}\n\
         [[unit.command]]\nid = {command}\nattr = 16\nfactor = 1\n\n"
    )
}

/// The files of the test pack: a chapter on map 5 with Goku, Gohan and Piccolo, the units and the scenes. `party_move` is
/// the command the party's fighters take with A, which the party's stun test gives the rule `stun`.
fn pack_files(rom: &[u8], party_move: Option<u8>) -> Vec<(String, String)> {
    let manifest = format!(
        "[pack]\nid = \"test.cell.battles\"\nname = \"Battles\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
         [[tables]]\nfile = \"tables.toml\"\n\n[[chapters]]\nfile = \"chapters.toml\"\n\n\
         [[scene]]\nid = {STUNNED}\nfile = \"stunned.scene\"\n[[scene]]\nid = {STUNNING}\nfile = \"stunning.scene\"\n\
         [[scene]]\nid = {REGENERATING}\nfile = \"regenerating.scene\"\n",
        ssd_rom::crc32(rom)
    );
    let mut tables = unit(STINGER, "Stinger", 30000, STING, "")
        + &unit(DUMMY, "Dummy", 30000, POKE, "")
        + &unit(HEALER, "Healer", HEALER_HP, POKE, &format!("regenerates = {REGENERATES}"))
        + &format!(
            "[[attack]]\nid = {STING}\nname = \"Sting\"\nki = 0\nanimation_like = 0\nstun = true\n\n\
             [[attack]]\nid = {POKE}\nname = \"Poke\"\nki = 0\nanimation_like = 0\n\n\
             [[group]]\nid = {STINGER_GROUP}\nunits = [{STINGER}]\n\n[[group]]\nid = {DUMMY_GROUP}\nunits = [{DUMMY}]\n\n\
             [[group]]\nid = {HEALER_GROUP}\nunits = [{HEALER}]\n"
        );
    if let Some(id) = party_move {
        tables = format!(
            "{tables}\n[[attack]]\nid = {id}\nname = \"Attack\"\nki = 0\nanimation_like = 0\nstun = true\n"
        );
    }
    let chapters =
        "[[chapter]]\nid = \"fights\"\nname = \"Fights\"\nmap = 5\nleader = [1024, 768]\n\
                    follower = [896, 648]\nparty = [{ character = 0, level = 20 }, \
                    { character = 1, level = 18 }, { character = 2, level = 19 }]\n"
            .to_owned();
    let labels =
        format!("won:\n    setflag {WON_FLAG}\n    end\nlost:\n    setflag {LOST_FLAG}\n    end\n");
    vec![
        ("pack.toml".to_owned(), manifest),
        ("tables.toml".to_owned(), tables),
        ("chapters.toml".to_owned(), chapters),
        (
            "stunned.scene".to_owned(),
            format!(
                "scene stunned:\n    battle.with 2, {STINGER_GROUP}, won\n    jump lost\n{labels}"
            ),
        ),
        (
            "stunning.scene".to_owned(),
            format!(
                "scene stunning:\n    battle.with 2, {DUMMY_GROUP}, won\n    jump lost\n{labels}"
            ),
        ),
        (
            "regenerating.scene".to_owned(),
            format!(
                "scene regenerating:\n    battle.until {UNTIL}\n    battle.lose {HEALER_GROUP}, $00, won, lost\n{labels}"
            ),
        ),
    ]
}

/// What the run saw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    /// A fighter's turn at the turn check: the enemy's or the party's, the unit of its side record, whether it was lost,
    /// the battle message the lost turn shows (`Y`), and the first enemy's HP.
    Turn { enemy: bool, unit: u8, lost: bool, message: u16, hp: u16 },
    /// The end of an attack: the first enemy's HP and whether it stands.
    Attack { hp: u16, stands: bool },
    /// The end of a round, before what runs there: the first enemy's HP.
    Round { hp: u16 },
}

struct Run {
    machine: Machine,
}

impl Run {
    /// Powers on with the chapter's fresh save and no input, until the chapter's start is on its map.
    fn start(party_move: Option<u8>) -> Self {
        let rom = rom();
        let dir = std::env::temp_dir().join(format!(
            "ssd-cell-battles-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in pack_files(&rom, party_move) {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let pack = ssd_mod::Pack::open(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let packs = [pack.unwrap()];
        let options =
            ssd_mod::CheckOptions { chapter: Some("fights".to_owned()), ..Default::default() };
        ssd_mod::check_set(&rom, &packs, options).expect("accepted");
        let image = ssd_mod::build(&rom, &packs, Some("fights")).unwrap().bytes;
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let game = Game::from_rom(&rom).unwrap().with_image(&image);
        let save = ssd_mod::chapter::synthesize(&game, &chapters[0], &Source::Fresh).unwrap().save;
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), save.as_bytes().to_vec());
        let mut machine =
            Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
                .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        machine.set_hook_table(Some(table));
        for address in [TURN_LOST, TURN_PLAYED, ATTACK_OVER, ROUND_OVER] {
            machine.set_breakpoint(address);
        }
        let mut run = Self { machine };
        for _ in 0..600 {
            run.frame(&mut Vec::new());
        }
        assert_eq!((run.mode(), run.byte(MAP_ID)), (0, 5), "the chapter's map, with no input");
        run
    }

    fn bytes(&self, address: u32, len: usize) -> Vec<u8> {
        let at = (address - 0x7E_0000) as usize;
        self.machine.wram()[at..at + len].to_vec()
    }

    fn byte(&self, address: u32) -> u8 {
        self.bytes(address, 1)[0]
    }

    fn word(&self, address: u32) -> u16 {
        let b = self.bytes(address, 2);
        u16::from_le_bytes([b[0], b[1]])
    }

    fn mode(&self) -> u8 {
        self.machine.wram()[GAME_MODE]
    }

    fn flag(&self, flag: u8) -> bool {
        self.byte(FLAGS + u32::from(flag / 8)) & (1 << (flag % 8)) != 0
    }

    fn write(&mut self, address: u32, bytes: &[u8]) {
        self.machine.write_wram(address, bytes).unwrap();
    }

    /// One frame with A pressed now and then, noting what the breakpoints see.
    fn frame(&mut self, seen: &mut Vec<Seen>) {
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        loop {
            let input = &mut |frame: u64| Joypad { a: frame % 32 < 4, ..Joypad::default() };
            let stopped = self.machine.run(&stops, input, &mut NullAudio, 1).unwrap();
            match stopped {
                Stopped::Breakpoint { .. } => seen.push(self.what()),
                Stopped::FrameEnd => return,
                other => panic!("{other:?}"),
            }
        }
    }

    /// What the breakpoint the run stopped at sees.
    fn what(&self) -> Seen {
        let registers = self.machine.cpu_registers();
        let at = u32::from(registers.pbr) << 16 | u32::from(registers.pc);
        let enemy = self.byte(ACTIVE_SIDE) & 1 != 0;
        let side = if enemy { SIDE_B } else { SIDE_A };
        match at {
            TURN_LOST | TURN_PLAYED => {
                let message = if at == TURN_LOST { registers.y } else { 0 };
                let (unit, lost, hp) =
                    (self.byte(side + 1), at == TURN_LOST, self.word(ENEMIES + 3));
                Seen::Turn { enemy, unit, lost, message, hp }
            }
            ATTACK_OVER => {
                Seen::Attack { hp: self.word(ENEMIES + 3), stands: self.byte(ENEMIES) & 0x40 != 0 }
            }
            ROUND_OVER => Seen::Round { hp: self.word(ENEMIES + 3) },
            other => panic!("a stop at ${other:06X}"),
        }
    }

    /// Starts scene `id` as the game's own triggers do, and plays until the battle is on.
    fn battle(&mut self, id: u8) {
        self.write(SCENE_ID, &[id]);
        self.write(SCENE_STATE, &[0x80]);
        for _ in 0..2_000 {
            if self.mode() & 0x7F == BATTLE {
                return;
            }
            self.frame(&mut Vec::new());
        }
        panic!("the battle of scene {id} does not start");
    }

    /// Plays until `done` holds of what was seen, at most `frames` frames; whether it came.
    fn play(
        &mut self,
        frames: u32,
        seen: &mut Vec<Seen>,
        done: impl Fn(&Self, &[Seen]) -> bool,
    ) -> bool {
        for _ in 0..frames {
            if done(self, seen) {
                return true;
            }
            assert_ne!(self.mode(), GAME_OVER, "no Game Over: {seen:?}");
            self.frame(seen);
        }
        false
    }
}

/// The index of the first turn in `seen` after `from` that `which` takes.
fn turn_after(seen: &[Seen], from: usize, which: impl Fn(bool, bool) -> bool) -> Option<usize> {
    seen.iter()
        .enumerate()
        .skip(from + 1)
        .find(|(_, s)| matches!(s, Seen::Turn { enemy, lost, .. } if which(*enemy, *lost)))
        .map(|(k, _)| k)
}

/// Plays the battle of `scene` until a fighter of the side `enemy` loses a turn, then lets the story protect that side (so
/// that no blow stuns it again) and plays on until both sides have had a turn after it. Returns what was seen and the index
/// of the lost turn.
fn a_lost_turn(scene: u8, party_move: Option<u8>, enemy: bool) -> (Run, Vec<Seen>, usize) {
    let mut run = Run::start(party_move);
    run.battle(scene);
    let mut seen = Vec::new();
    let lost = |seen: &[Seen]| {
        seen.iter()
            .position(|s| matches!(s, Seen::Turn { enemy: e, lost: true, .. } if *e == enemy))
    };
    assert!(run.play(30_000, &mut seen, |_, seen| lost(seen).is_some()), "a lost turn: {seen:?}");
    let at = lost(&seen).unwrap();
    // `$1700`: 1 protects the party (side A), 2 the enemies (side B).
    run.write(PROTECTION, &[if enemy { 2 } else { 1 }]);
    let both = |seen: &[Seen]| {
        turn_after(seen, at, |e, _| e == enemy).is_some()
            && turn_after(seen, at, |e, _| e != enemy).is_some()
    };
    assert!(run.play(30_000, &mut seen, |_, seen| both(seen)), "the turns after it: {seen:?}");
    (run, seen, at)
}

/// The checks shared by both sides: the lost turn says "can't move" (battle message 85) after the stunning blow; the
/// stunned fighter's next turn is played; the other side has its turn after the lost one, in the same battle.
fn assert_one_turn_lost(run: &Run, seen: &[Seen], at: usize, enemy: bool, unit: u8) {
    let Seen::Turn { unit: who, message, .. } = seen[at] else { unreachable!() };
    assert_eq!((who, message), (unit, CANNOT_MOVE), "{seen:?}");
    let next = turn_after(seen, at, |e, _| e == enemy).unwrap();
    assert!(
        matches!(seen[next], Seen::Turn { lost: false, .. }),
        "the turn after is played: {seen:?}"
    );
    assert!(turn_after(seen, at, |e, lost| e != enemy && !lost).is_some(), "{seen:?}");
    assert!(
        matches!(run.mode() & 0x7F, BATTLE | 0x04 | 0x0C),
        "the battle goes on: {:#x}",
        run.mode()
    );
    assert_ne!(run.byte(RESULT), PARTY_LOST);
    assert_eq!(run.byte(ENEMIES) & 0x40, 0x40, "the enemy stands");
}

/// Piccolo fights alone against an enemy whose only move stuns: the copy of the side record back to the party's (`$0B00`)
/// and the load of his record for his turn carry the mark, his next turn is lost, the one after is played, and with him the
/// one member standing, stunned, the battle goes on to the enemy's turn and is not lost.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn an_enemys_stun_costs_the_one_member_standing_one_turn_and_the_battle_goes_on() {
    let (run, seen, at) = a_lost_turn(STUNNED, None, false);
    assert_one_turn_lost(&run, &seen, at, false, PICCOLO_UNIT);
    assert!(
        seen[..at]
            .iter()
            .any(|s| matches!(s, Seen::Turn { enemy: true, unit: STINGER, lost: false, .. })),
        "the stinger struck first: {seen:?}"
    );
}

/// The party's move stuns the one enemy: the copy back to the enemies' records (`$0E00`) and the load for its turn carry the
/// mark, its next turn is lost and the one after is played, and the battle goes on to the party's turn and is not won.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_partys_stun_costs_the_one_enemy_one_turn_and_the_battle_goes_on() {
    let (run, seen, at) = a_lost_turn(STUNNING, Some(PLAIN_ATTACK), true);
    assert_one_turn_lost(&run, &seen, at, true, DUMMY);
    assert!(!run.flag(WON_FLAG) && !run.flag(LOST_FLAG));
}

/// A unit that regenerates, fought under `battle.until 60`: each round it ends above the share its regeneration is given
/// and the fight goes on; the fight ends as won on the attack that brings it to the share, before any round's end could
/// give it back HP.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_regenerating_unit_is_brought_down_to_the_share_of_until_by_an_attack() {
    let mut run = Run::start(None);
    run.battle(REGENERATING);
    let mut seen = Vec::new();
    let over = run.play(60_000, &mut seen, |run, _| run.flag(WON_FLAG) || run.flag(LOST_FLAG));
    assert!(over && run.flag(WON_FLAG), "the won label: {seen:?}");
    let share = HEALER_HP * UNTIL / 100;
    let attacks: Vec<(usize, u16, bool)> = (seen.iter().enumerate())
        .filter_map(|(k, s)| match *s {
            Seen::Attack { hp, stands } => Some((k, hp, stands)),
            _ => None,
        })
        .collect();
    let (&(last, hp, stands), earlier) = attacks.split_last().expect("attacks");
    assert!(stands && u32::from(hp) <= share, "the last attack brought it to the share: {seen:?}");
    assert!(earlier.iter().all(|&(_, hp, _)| u32::from(hp) > share), "{seen:?}");
    assert!(!seen[last..].iter().any(|s| matches!(s, Seen::Round { .. })), "no round after it");
    // Each round's end gives back its share of the maximum (3 %), never above it, and the fight goes on: the next turn sees
    // the HP regained.
    let gain = HEALER_HP * REGENERATES / 100;
    let mut regained = 0;
    for (k, s) in seen.iter().enumerate() {
        let Seen::Round { hp } = *s else { continue };
        assert!(u32::from(hp) > share, "a round never ends at the share: {seen:?}");
        let next = seen[k + 1..].iter().find_map(|s| match *s {
            Seen::Turn { hp, .. } => Some(hp),
            _ => None,
        });
        let back = (u32::from(hp) + gain).min(HEALER_HP);
        assert_eq!(next.map(u32::from), Some(back), "round {k}: {seen:?}");
        regained += usize::from(back > u32::from(hp));
    }
    assert!(regained >= 1, "at least one round ended with HP to regain: {seen:?}");
}
