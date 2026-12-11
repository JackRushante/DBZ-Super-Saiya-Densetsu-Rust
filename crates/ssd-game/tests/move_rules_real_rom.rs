//! The attacks with `hp_cost`, `charge` and `first` (`docs/mods/tables.md`, "Attack rules") in battles the game plays,
//! with the player's buttons: Piccolo fights alone, uses the move from his list (his cards are all made special-move cards,
//! so that the list opens), and enemies whose one move it is use it too. Each runs with the original's menus and
//! with the HD's driver. The turns are seen at the game's turn check, the picks at the call that picks who acts next.
//!
//! `SSD_FRAMES=<dir>` writes the pictures of each run (`look`) to `<dir>/<run>/`.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test move_rules_real_rom -- --ignored --nocapture`.

mod look;

use look::Look;
use ssd_catalogue::Game;
use std::fmt::Write as _;

use ssd_game::menu::driver::Driver;
use ssd_menus::Labels;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio, Stopped,
    Stops,
};

const GAME_MODE: usize = 0x24;
const BATTLE: u8 = 0x02;
const SCENE_ID: u32 = 0x7E_01D8;
const SCENE_STATE: u32 = 0x7E_1648;
const MENU_STEP: u32 = 0x7E_0D68;
/// The steps of the commands menu that open and run the list of moves.
const MOVE_LIST: [u8; 2] = [5, 6];
const HAND: u32 = 0x7E_0140;
const PARTY: u32 = 0x7E_0B00;
const ENEMIES: u32 = 0x7E_0E00;
const SIDE_A: u32 = 0x7E_1400;
const SIDE_B: u32 = 0x7E_1440;
const ACTIVE_SIDE: u32 = 0x7E_14C2;

const PICK: u32 = 0x05_84DA;
const TURN_SAID: u32 = 0x05_85CC;
const TURN_PLAYED: u32 = 0x05_85D3;
const ATTACK_OVER: u32 = 0x05_9FA8;
const ROUND_OVER: u32 = 0x05_855D;

const PLAIN: u8 = 119;
const KIKOHO: u8 = 120;
const FLASH: u8 = 121;
const BANG: u8 = 122;
const GATHERS: u16 = 3340;
const CANNOT_MOVE: u16 = 85;
/// The enemy units, one for each move, and their groups and scenes in the same order.
const UNITS: u8 = 105;
const GROUPS: u8 = 112;
const SCENES: u8 = 82;
const MOVES: [u8; 4] = [PLAIN, KIKOHO, FLASH, BANG];

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// The test pack: Piccolo's one move is `party_move`, and enemy unit `105 + k` has the move `MOVES[k]` alone.
fn pack_files(rom: &[u8], party_move: u8) -> Vec<(String, String)> {
    let mut manifest = format!(
        "[pack]\nid = \"test.move.rules\"\nname = \"Moves\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
         [[tables]]\nfile = \"tables.toml\"\n\n[[messages]]\nfile = \"messages.toml\"\n\n\
         [[chapters]]\nfile = \"chapters.toml\"\n\n",
        ssd_rom::crc32(rom)
    );
    let command = |id: u8| format!("[[unit.command]]\nid = {id}\nattr = 16\nfactor = 6\n\n");
    let mut tables =
        format!("[[unit]]\nid = 1\ncommands_only = true\n\n{}", command(0)) + &command(party_move);
    let mut files = Vec::new();
    for (k, id) in (0..).zip(MOVES) {
        let _ = write!(
            tables,
            "[[unit]]\nid = {}\nname = \"Foe\"\nclass = 1\nlevel = 1\nhp = 30000\nbp = 3000\nki = 200\n\
             defence = 30\ntie = 7\nexp = 5\nsprite_like = 4\n\n{}\
             [[group]]\nid = {}\nunits = [{}]\n\n",
            UNITS + k,
            command(id),
            GROUPS + k,
            UNITS + k,
        );
        let _ = write!(manifest, "[[scene]]\nid = {}\nfile = \"{k}.scene\"\n", SCENES + k);
        files.push((
            format!("{k}.scene"),
            format!("scene s{k}:\n    battle.with 2, {}, won\nwon:\n    end\n", GROUPS + k),
        ));
    }
    let _ = write!(
        tables,
        "[[attack]]\nid = {PLAIN}\nname = \"Poke\"\nki = 0\nanimation_like = 0\n\n\
         [[attack]]\nid = {KIKOHO}\nname = \"Kikoho\"\nki = 10\nanimation_like = 28\nhp_cost = 15\nstun = true\n\n\
         [[attack]]\nid = {FLASH}\nname = \"Final Flash\"\nki = 20\nanimation_like = 28\ncharge = true\n\
         charge_message = {GATHERS}\n\n\
         [[attack]]\nid = {BANG}\nname = \"Big Bang Attack\"\nki = 5\nanimation_like = 2\nfirst = true\n"
    );
    let messages = format!(
        "[[message]]\nid = {GATHERS}\nwindow = \"narration\"\n\
         pages = [[\"{{name:1}}\", \"gathers power for\", \"{{name:3}}!\"]]\n"
    );
    let chapters = "[[chapter]]\nid = \"fights\"\nname = \"Fights\"\nmap = 5\nleader = [1024, 768]\n\
                    follower = [896, 648]\nparty = [{ character = 0, level = 30 }, \
                    { character = 1, level = 28 }, { character = 2, level = 30 }]\n";
    files.extend([
        ("pack.toml".to_owned(), manifest),
        ("tables.toml".to_owned(), tables),
        ("messages.toml".to_owned(), messages),
        ("chapters.toml".to_owned(), chapters.to_owned()),
    ]);
    files
}

/// A fighter's turn at the turn check: the side, the move in its side record, the battle message of a turn without a move
/// (0: the move is made), and the HP and KI of both sides there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Turn {
    enemy: bool,
    command: u8,
    said: u16,
    hp: u16,
    ki: u16,
    max_hp: u16,
    other_hp: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Seen {
    /// The pick of who acts next.
    Pick,
    /// A round is over.
    Round,
    Turn(Turn),
    /// The end of an attack: the HP and KI of the party's fighter and of the enemy.
    Attack {
        party: (u16, u16),
        enemy: (u16, u16),
    },
}

/// Which side's cards the picks are given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Cards {
    Dealt,
    /// The party's, or the enemy's, are the highest and the other's the lowest.
    High(bool),
}

struct Run {
    machine: Machine,
    driver: Option<Driver>,
    look: Option<Look>,
    cards: Cards,
    /// The times the commands menu has opened its list of moves.
    lists: u32,
    in_list: bool,
    skinned: u32,
    /// Whether the player presses A: not on the field, where it would open the menu.
    playing: bool,
    /// All that was seen since the run began.
    seen: Vec<Seen>,
    dir: std::path::PathBuf,
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Run {
    /// The battle against the enemy with `enemy_move`, Piccolo's list holding `party_move`.
    fn battle(name: &str, party_move: u8, enemy_move: u8, hd: bool) -> Self {
        let rom = rom();
        let name = format!("{name}-{}", if hd { "hd" } else { "classic" });
        let dir = std::env::temp_dir().join(format!("ssd-moves-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (file, text) in pack_files(&rom, party_move) {
            std::fs::write(dir.join(file), text).unwrap();
        }
        let packs = [ssd_mod::Pack::open(&dir).unwrap()];
        let options =
            ssd_mod::CheckOptions { chapter: Some("fights".to_owned()), ..Default::default() };
        ssd_mod::check_set(&rom, &packs, options).expect("accepted");
        let built = ssd_mod::build(&rom, &packs, Some("fights")).unwrap();
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let game = Game::from_rom(&rom).unwrap().with_image(&built.bytes);
        let save = ssd_mod::chapter::synthesize(&game, &chapters[0], &Source::Fresh).unwrap().save;
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), save.as_bytes().to_vec());
        let look = Look::from_env(&name, &rom, &built, &dir);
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
        for address in [PICK, TURN_SAID, TURN_PLAYED, ATTACK_OVER, ROUND_OVER] {
            machine.set_breakpoint(address);
        }
        let driver = hd.then(|| Driver::new(Labels::default()));
        let mut run = Self {
            machine,
            driver,
            look,
            cards: Cards::Dealt,
            lists: 0,
            in_list: false,
            skinned: 0,
            playing: false,
            seen: Vec::new(),
            dir,
        };
        for _ in 0..600 {
            run.frame();
        }
        let scene = SCENES + MOVES.iter().position(|&id| id == enemy_move).unwrap() as u8;
        run.write(SCENE_ID, &[scene]);
        run.write(SCENE_STATE, &[0x80]);
        for _ in 0..2_000 {
            if run.machine.wram()[GAME_MODE] & 0x7F == BATTLE {
                run.playing = true;
                return run;
            }
            run.frame();
        }
        panic!("the battle does not start");
    }

    fn byte(&self, address: u32) -> u8 {
        self.machine.wram()[(address - 0x7E_0000) as usize]
    }

    fn word(&self, address: u32) -> u16 {
        u16::from_le_bytes([self.byte(address), self.byte(address + 1)])
    }

    fn write(&mut self, address: u32, bytes: &[u8]) {
        self.machine.write_wram(address, bytes).unwrap();
    }

    /// One frame with A pressed now and then, as the HD's driver passes it on when there is one.
    fn frame(&mut self) {
        // Every card of the hand is a special-move card (symbol 5): the commands menu opens the list of moves for it.
        if self.machine.wram()[GAME_MODE] & 0x7F == BATTLE {
            for card in 0..5 {
                if self.byte(HAND + 6 * card) != 0x80 {
                    self.write(HAND + 6 * card + 5, &[5]);
                }
            }
        }
        let a = self.playing && self.machine.frame_count() % 32 < 4;
        let mut pad = Joypad { a, ..Joypad::default() };
        if let Some(driver) = &mut self.driver {
            let sram = self.machine.sram().map(<[u8]>::to_vec);
            let frame = driver.frame(self.machine.wram(), sram.as_deref(), pad);
            pad = frame.pad;
            self.skinned += u32::from(driver.skinned(self.machine.wram()));
            for event in &frame.events {
                if let HostEvent::Wram { address, bytes } = event {
                    self.machine.write_wram(*address, bytes).unwrap();
                }
            }
        }
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        loop {
            match self.machine.run(&stops, &mut |_| pad, &mut NullAudio, 1).unwrap() {
                Stopped::Breakpoint { .. } => {
                    let what = self.what();
                    self.seen.push(what);
                }
                Stopped::FrameEnd => break,
                other => panic!("{other:?}"),
            }
        }
        let in_list = self.machine.wram()[GAME_MODE] & 0x7F == BATTLE
            && MOVE_LIST.contains(&self.byte(MENU_STEP));
        self.lists += u32::from(in_list && !self.in_list);
        self.in_list = in_list;
        if let Some(look) = &mut self.look {
            look.after_frame(&self.machine);
        }
    }

    fn what(&mut self) -> Seen {
        let registers = self.machine.cpu_registers();
        let at = u32::from(registers.pbr) << 16 | u32::from(registers.pc);
        match at {
            PICK => {
                if let Cards::High(enemy) = self.cards {
                    let (high, low) = if enemy { (ENEMIES, PARTY) } else { (PARTY, ENEMIES) };
                    self.write(high + 0x14, &[8, 8]);
                    self.write(low + 0x14, &[1, 1]);
                }
                Seen::Pick
            }
            TURN_SAID | TURN_PLAYED => {
                let enemy = self.byte(ACTIVE_SIDE) & 1 != 0;
                let (side, other) = if enemy { (SIDE_B, SIDE_A) } else { (SIDE_A, SIDE_B) };
                Seen::Turn(Turn {
                    enemy,
                    command: self.byte(side + 0x12),
                    said: if at == TURN_SAID { registers.y } else { 0 },
                    hp: self.word(side + 3),
                    ki: self.word(side + 5),
                    max_hp: self.word(side + 0x0A),
                    other_hp: self.word(other + 3),
                })
            }
            ATTACK_OVER => Seen::Attack {
                party: (self.word(SIDE_A + 3), self.word(SIDE_A + 5)),
                enemy: (self.word(SIDE_B + 3), self.word(SIDE_B + 5)),
            },
            ROUND_OVER => Seen::Round,
            other => panic!("a stop at ${other:06X}"),
        }
    }

    /// Plays until the battle's `turns`th turn of the side `enemy` has started and a turn or the round's end has followed
    /// it. All that was seen since the run began.
    fn turns(&mut self, enemy: bool, turns: usize) -> Vec<Seen> {
        for _ in 0..40_000 {
            let of = (self.seen.iter().enumerate())
                .filter(|(_, s)| matches!(s, Seen::Turn(t) if t.enemy == enemy))
                .nth(turns - 1);
            if of.is_some_and(|(k, _)| {
                self.seen[k + 1..].iter().any(|s| matches!(s, Seen::Turn(_) | Seen::Round))
            }) {
                return self.seen.clone();
            }
            self.frame();
        }
        panic!("the turns do not come: {:?}", self.seen);
    }
}

/// The turns of the side `enemy`, each with the end of its attack, when it made one.
fn turns_of(seen: &[Seen], enemy: bool) -> Vec<(Turn, Option<Seen>)> {
    let mut found = Vec::new();
    for (k, s) in seen.iter().enumerate() {
        let Seen::Turn(turn) = *s else { continue };
        if turn.enemy != enemy {
            continue;
        }
        let end = seen[k + 1..]
            .iter()
            .take_while(|s| !matches!(s, Seen::Turn(_)))
            .find(|s| matches!(s, Seen::Attack { .. }))
            .copied();
        found.push((turn, end));
    }
    found
}

fn of_side(seen: Seen, enemy: bool) -> (u16, u16) {
    let Seen::Attack { party, enemy: other } = seen else { panic!("{seen:?}") };
    if enemy { other } else { party }
}

fn moves_of(enemy: bool, used: u8) -> (u8, u8) {
    if enemy { (PLAIN, used) } else { (used, PLAIN) }
}

/// Kikoho: 15 percent of the maximum HP at the turn's start, its KI at the move's end, and the target stunned.
fn hp_cost(enemy: bool, hd: bool) {
    let (party, foe) = moves_of(enemy, KIKOHO);
    let name = if enemy { "kikoho-enemy" } else { "kikoho-party" };
    let mut run = Run::battle(name, party, foe, hd);
    let seen = run.turns(enemy, 1);
    let (turn, end) = turns_of(&seen, enemy)[0];
    assert_eq!((turn.command, turn.said), (KIKOHO, 0), "{seen:?}");
    // Whatever the other side did before it, the cost is 15 percent of the maximum off the HP it had.
    let before = seen
        .iter()
        .take_while(|s| !matches!(s, Seen::Turn(t) if t.enemy == enemy))
        .filter_map(|s| match s {
            Seen::Attack { .. } => Some(of_side(*s, enemy).0),
            _ => None,
        })
        .last()
        .unwrap_or(turn.max_hp);
    let cost = (u32::from(turn.max_hp) * 15 / 100) as u16;
    assert_eq!(turn.hp, before - cost, "{seen:?}");
    let (hp, ki) = of_side(end.expect("an attack"), enemy);
    assert_eq!((hp, ki), (turn.hp, turn.ki - 10), "{seen:?}");
    // The one hit loses a turn, unless the blow was dodged: the fight goes on until it is seen.
    for turns in 1..6 {
        let seen = run.turns(!enemy, turns);
        if turns_of(&seen, !enemy).iter().any(|(t, _)| t.said == CANNOT_MOVE) {
            return;
        }
    }
    panic!("nobody was stunned: {:?}", run.seen);
}

/// Final Flash: a turn of gathering (the line, the KI, no blow), then the blow, unasked and at no further KI.
fn charge(enemy: bool, hd: bool) {
    let (party, foe) = moves_of(enemy, FLASH);
    let name = if enemy { "flash-enemy" } else { "flash-party" };
    let mut run = Run::battle(name, party, foe, hd);
    let seen = run.turns(enemy, 1);
    let (first, end) = turns_of(&seen, enemy)[0];
    assert_eq!((first.command, first.said), (FLASH, CANNOT_MOVE), "{seen:?}");
    assert!(first.ki == 200 - 20 || !enemy, "the KI is paid when he gathers: {seen:?}");
    if let Some(end) = end {
        assert_eq!(of_side(end, !enemy).0, first.other_hp, "no damage: {seen:?}");
    }
    if !enemy {
        assert_eq!(run.lists, 1, "the list of moves was opened for the first turn");
    }
    let seen = run.turns(enemy, 2);
    let (second, end) = turns_of(&seen, enemy)[1];
    assert_eq!((second.command, second.said), (FLASH, 0), "{seen:?}");
    assert_eq!(second.ki, first.ki, "{seen:?}");
    let end = end.expect("the blow");
    assert_eq!(of_side(end, enemy).1, first.ki, "no KI taken twice: {seen:?}");
    if !enemy {
        assert_eq!(run.lists, 1, "and not for the blow: the player is not asked");
        assert!(run.skinned > 0 || !hd, "the HD drew its windows");
    }
}

/// Big Bang Attack: its user acts before the other though the other's card is higher.
fn first(enemy: bool, hd: bool) {
    let (party, foe) = moves_of(enemy, BANG);
    let name = if enemy { "bang-enemy" } else { "bang-party" };
    let mut run = Run::battle(name, party, foe, hd);
    run.cards = Cards::High(!enemy);
    let seen = run.turns(enemy, 3);
    let rounds: Vec<bool> = seen
        .split(|s| *s == Seen::Round)
        .filter_map(|round| {
            round.iter().find_map(|s| match s {
                Seen::Turn(t) => Some(t.enemy),
                _ => None,
            })
        })
        .collect();
    assert!(rounds.len() >= 3, "{seen:?}");
    assert!(rounds[..3].iter().all(|&side| side == enemy), "the first move's user: {seen:?}");
    assert!(turns_of(&seen, !enemy).len() >= 2, "the other acts too: {seen:?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_partys_move_costs_hp_and_stuns() {
    hp_cost(false, false);
    hp_cost(false, true);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn an_enemys_move_costs_hp_and_stuns() {
    hp_cost(true, false);
    hp_cost(true, true);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_party_charges_a_move_and_is_not_asked_for_its_blow() {
    charge(false, false);
    charge(false, true);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn an_enemy_charges_a_move() {
    charge(true, false);
    charge(true, true);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_first_move_of_the_partys_comes_before_a_higher_card() {
    first(false, false);
    first(false, true);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_first_move_of_an_enemys_comes_before_a_higher_card() {
    first(true, false);
    first(true, true);
}
