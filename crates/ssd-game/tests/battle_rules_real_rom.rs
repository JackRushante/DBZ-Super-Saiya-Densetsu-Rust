//! The rules a player adds to the battles (`docs/re/data/battle.md`, "The rules a player adds") against the real game, in a
//! random battle met and played as the reference script does: a new game, the flight east, the battle, and the party back
//! on the map. The state of the game after it is read: the items in the list, the zeni, the EXP of the party.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test battle_rules_real_rom -- --ignored --nocapture`.

use ssd_game::mods::{BattleChoices, battle_choices_event};
use ssd_game::scripts::battle_input;
use ssd_menus::cheats::{Cheats, Setting};
use ssd_oracle::{
    Color, DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
    Stopped, Stops,
};

const PARTY: u32 = 0x7E_0B00;
const ENEMIES: u32 = 0x7E_0E00;
const RECORD: u32 = 0x20;
const GROUP: u32 = 0x7E_0EA3;
/// The main loop's state: on the map, and a battle's first screen (the commands).
const GAME_MODE: u32 = 0x7E_0024;
const MAP: u8 = 0;
const COMMANDS: u8 = 2;
/// The return from the pick of a random encounter's group (`02:D34A`, called at `02:D250`).
const PICKED: u32 = 0x02_D254;
/// The builder of a battle's records, and the mark the pick has left for it by then: a story battle is built without a pick.
const BUILD: u32 = 0x01_F4A2;
const PICK_MARK: u32 = 0x7F_FB54;
/// The HP and the BP (24 bits) of a record.
const HP: u32 = 3;
const BP: u32 = 7;
/// The level of a record, and its EXP (24 bits).
const LEVEL: u32 = 2;
const EXP: u32 = 0x0F;
const FIELD_STATE: u32 = 0x7E_0025;
const SCOUTER: u32 = 0x7E_01AE;
/// The state that ends a battle, won.
const PHASE: u32 = 0x7E_00AB;
const PHASE_STATE: u32 = 0x7E_00AC;
const VICTORY: u8 = 0x13;
/// The BP the party is given to win with, unless a case gives another.
const STRONG: u32 = 100_000;
/// The first line of the picture under the sky of a battle: the faces and the message box.
const MESSAGE_TOP: usize = 167;
const ZENI: u32 = 0x7E_01B4;
const ITEM_LIST: u32 = 0x7E_0100;
const ITEM_COUNT: u32 = 0x7E_01B2;
/// The original's groups' drops, in the ROM, and three groups: with one object, with two and with none; and
/// a group of five weak enemies.
const DROP_TABLE: usize = 0x1D * 0x8000 + 0x134E;
const ONE_OBJECT: u8 = 3;
const TWO_OBJECTS: u8 = 11;
const NO_OBJECT: u8 = 18;
const FIVE_ENEMIES: u8 = 22;
/// The frame of [`battle_input`] at which the party is in flight and has met nothing yet.
const IN_FLIGHT: u64 = 4_000;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let rom = ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// A battle to play: the player's choices, the group met instead of the one the game picks, and the frames to wait in
/// flight before it (the game's random bytes move with them), the zeni in the purse, whether the battle is a story's,
/// whether the Scouter is worn, and the party's BP.
#[derive(Clone, Copy)]
struct Case {
    choices: BattleChoices,
    group: u8,
    delay: u64,
    purse: u16,
    story: bool,
    scouter: bool,
    bp: u32,
}

impl Default for Case {
    fn default() -> Self {
        Self {
            choices: BattleChoices::default(),
            group: ONE_OBJECT,
            delay: 0,
            purse: 0,
            story: false,
            scouter: false,
            bp: STRONG,
        }
    }
}

/// What a battle left behind.
#[derive(Debug, PartialEq, Eq)]
struct Outcome {
    items: Vec<u8>,
    exp: u32,
    zeni: u16,
}

struct Game {
    machine: Machine,
    /// The state in flight, from which every case starts.
    flight: Vec<u8>,
}

impl Game {
    fn new() -> Self {
        Self::with(None, &Cheats::neutral())
    }

    /// A game of the image `pack` (none: the original's), with these cheats.
    fn with(pack: Option<Vec<u8>>, cheats: &Cheats) -> Self {
        let rom = rom();
        let crc = ssd_rom::crc32(&rom);
        let saves = Box::new(MemorySaveStore::default());
        let image = pack.unwrap_or(rom);
        let mut machine = Machine::with_image(image, crc, saves, DEFAULT_WRAM_SEED).unwrap();
        let mut table = HookTable::new();
        ssd_game::cheats::install(&mut table);
        ssd_game::mods::install(&mut table);
        machine.set_hook_table(Some(table));
        while machine.frame_count() < IN_FLIGHT {
            let pad = battle_input(machine.frame_count());
            machine.run_frame(pad, &mut NullAudio).unwrap();
        }
        let mut game = Self { machine, flight: Vec::new() };
        game.apply(ssd_game::cheats::block_events(cheats));
        game.flight = game.machine.save_state();
        game
    }

    fn apply(&mut self, events: Vec<HostEvent>) {
        for event in events {
            if let HostEvent::Wram { address, bytes } = event {
                self.machine.write_wram(address, &bytes).unwrap();
            }
        }
    }

    /// A frame of a Remastered run: the host's writes, then the frame. The random encounter it picks is `case`'s.
    fn step(&mut self, case: Case, pad: Joypad) {
        let mut events = ssd_game::cheats::frame_events(self.machine.wram());
        events.extend(battle_choices_event(self.machine.wram(), case.choices));
        self.apply(events);
        self.machine.set_breakpoint(PICKED);
        self.machine.set_breakpoint(BUILD);
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        loop {
            let stopped = self.machine.run(&stops, &mut |_| pad, &mut NullAudio, 1).unwrap();
            match stopped {
                Stopped::Breakpoint { key: PICKED } => {
                    self.machine.write_wram(GROUP, &[case.group]).unwrap();
                }
                Stopped::Breakpoint { .. } if case.story => {
                    self.machine.write_wram(PICK_MARK, &[0]).unwrap();
                }
                Stopped::Breakpoint { .. } => {}
                _ => break,
            }
        }
    }

    fn byte(&self, address: u32) -> u8 {
        self.machine.wram()[(address - 0x7E_0000) as usize]
    }

    fn exp(&self) -> u32 {
        (0..3).map(|k| u32::from(self.byte(PARTY + EXP + k)) << (8 * k)).sum()
    }

    fn items(&self) -> Vec<u8> {
        let count = u32::from(self.byte(ITEM_COUNT));
        (0..count).map(|k| self.byte(ITEM_LIST + 2 * k)).collect()
    }

    fn zeni(&self) -> u16 {
        u16::from_le_bytes([self.byte(ZENI), self.byte(ZENI + 1)])
    }

    fn mode(&self) -> u8 {
        self.byte(GAME_MODE) & 0x7F
    }

    /// The bytes of the leader's record that no battle changes: all but the HP, the KI, the BP, the EXP it gives, and the
    /// card (`+14` to `+16`) and the command (`+1D` to `+1F`) of the last round, which every round sets anew.
    fn leader(&self) -> Vec<u8> {
        (0..RECORD)
            .filter(|k| !matches!(k, 3..=9 | 0x0F..=0x11 | 0x14..=0x16 | 0x1D..=0x1F))
            .map(|k| self.byte(PARTY + k))
            .collect()
    }

    /// Whether the battle's commands are on the screen, for the player to choose.
    fn commands(&self) -> bool {
        self.byte(GAME_MODE) == COMMANDS && self.byte(FIELD_STATE) == COMMANDS
    }

    /// A frame of `case` with the party as strong as it asks.
    fn play(&mut self, case: Case, pad: Joypad) {
        self.machine.write_wram(PARTY + BP, &case.bp.to_le_bytes()[..3]).unwrap();
        self.step(case, pad);
    }

    /// From the state in flight on until a battle is met.
    fn meet(&mut self, case: Case) {
        self.machine.load_state(&self.flight.clone()).unwrap();
        self.machine.write_wram(ZENI, &case.purse.to_le_bytes()).unwrap();
        self.machine.write_wram(SCOUTER, &[if case.scouter { 0x81 } else { 0 }]).unwrap();
        for _ in 0..case.delay {
            self.play(case, Joypad::default());
        }
        self.meet_next(case);
    }

    /// On until the next battle is met: east, and back and forth when that leads nowhere.
    fn meet_next(&mut self, case: Case) {
        let met = self.machine.frame_count();
        while self.mode() != COMMANDS {
            let frame = self.machine.frame_count() - met;
            assert!(frame < 12_000, "a battle is met");
            let left = frame / 1_000 % 2 == 1;
            self.play(case, Joypad { right: !left, left, ..Joypad::default() });
        }
    }

    /// The BP of the records from `first` on that stand, in all.
    fn standing_bp(&self, first: u32, count: u32) -> u32 {
        (0..count)
            .map(|slot| first + slot * RECORD)
            .filter(|&record| self.byte(record) & 0x40 != 0)
            .flat_map(|record| (0..3).map(move |k| (record + BP + k, 8 * k)))
            .map(|(at, shift)| u32::from(self.byte(at)) << shift)
            .sum()
    }

    /// Whether the battle of `case` is fought (its commands come up) and not won at once (its victory does), and the BP
    /// of its enemies and of the leader's companions, in all.
    fn is_fought(&mut self, case: Case) -> (bool, u32, u32) {
        self.meet(case);
        self.opens(case)
    }

    /// The same of the battle just met.
    fn opens(&mut self, case: Case) -> (bool, u32, u32) {
        let start = self.machine.frame_count();
        let (mut enemies, mut others) = (0, 0);
        loop {
            assert!(self.machine.frame_count() < start + 1_000, "the battle opens");
            if self.standing_bp(ENEMIES, 5) > 0 {
                enemies = self.standing_bp(ENEMIES, 5);
                others = self.standing_bp(PARTY + RECORD, 8);
            }
            if self.commands() {
                return (true, enemies, others);
            }
            if self.mode() == 4 && self.byte(PHASE) == VICTORY {
                return (false, enemies, others);
            }
            self.play(case, Joypad::default());
        }
    }

    /// The faces and the message box of the victory of `case`, with its second message, the EXP and the zeni, written: the
    /// pixels under the battle's sky. (The first has two wordings, by how many of the party had a turn.)
    fn victory_message(&mut self, case: Case) -> Vec<Color> {
        self.meet(case);
        let start = self.machine.frame_count();
        let mut shown = 0;
        while shown < 150 {
            let frame = self.machine.frame_count() - start;
            assert!(frame < 9_000, "the battle is won");
            let won = self.mode() == 4 && self.byte(PHASE) == VICTORY;
            let told = won && self.byte(PHASE_STATE) == 2;
            shown = if told { shown + 1 } else { 0 };
            for slot in 0..5 {
                if self.byte(ENEMIES + slot * RECORD) & 0x40 != 0 {
                    self.machine.write_wram(ENEMIES + slot * RECORD + HP, &[1, 0]).unwrap();
                }
            }
            self.machine.write_wram(PARTY + HP, &[60, 0]).unwrap();
            self.play(case, Joypad { a: !told && frame % 16 < 4, ..Joypad::default() });
        }
        let frame = self.machine.frame();
        let width = frame.size.width as usize;
        frame.pixels[MESSAGE_TOP * width..frame.size.height as usize * width].to_vec()
    }

    /// Meets the battle of `case` and wins it with the buttons (its enemies are left with 1 HP and the party is kept on
    /// its feet and strong), until the party is on the map again.
    fn win(&mut self, case: Case) -> Outcome {
        self.meet(case);
        self.finish(case)
    }

    /// The same of the battle just met.
    fn finish(&mut self, case: Case) -> Outcome {
        let (exp, items, zeni) = (self.exp(), self.items(), self.zeni());
        let start = self.machine.frame_count();
        while self.mode() != MAP {
            let frame = self.machine.frame_count() - start;
            assert!(frame < 9_000, "the battle ends");
            for slot in 0..5 {
                let hp = ENEMIES + slot * RECORD + HP;
                if self.byte(hp) > 1 || self.byte(hp + 1) > 0 {
                    self.machine.write_wram(hp, &[1, 0]).unwrap();
                }
            }
            self.machine.write_wram(PARTY + HP, &[60, 0]).unwrap();
            self.play(case, Joypad { a: frame % 16 < 4, ..Joypad::default() });
        }
        assert_eq!(self.byte(GROUP), case.group);
        Outcome {
            items: self.items().split_off(items.len()),
            exp: self.exp() - exp,
            zeni: self.zeni() - zeni,
        }
    }
}

const QUICK: BattleChoices = BattleChoices {
    original_enemies: false,
    battle_zeni: false,
    quick_win: true,
    always_drop: false,
    field_cards: false,
    enemy_number: 0,
};

/// The image of the example pack `free-progression`.
fn free_progression() -> Vec<u8> {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/free-progression");
    ssd_mod::build(&rom(), &[ssd_mod::Pack::open(&dir).unwrap()], None).unwrap().bytes
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn with_always_drop_a_won_battle_leaves_every_object_of_its_group() {
    let table = rom();
    // The objects of a group's row that have a chance at all.
    let can_leave = |group: u8| -> Vec<u8> {
        let row = &table[DROP_TABLE + 4 * usize::from(group)..][..4];
        row.chunks(2).filter(|pair| pair[0] > 0).map(|pair| pair[1]).collect()
    };
    let always = BattleChoices { always_drop: true, ..BattleChoices::default() };
    let mut game = Game::new();
    // A lone enemy with one object, a group with two, and one that leaves nothing.
    let mut rolled_less = false;
    for (group, count) in [(ONE_OBJECT, 1), (TWO_OBJECTS, 2), (NO_OBJECT, 0)] {
        assert_eq!(can_leave(group).len(), count, "group {group}");
        let case = Case { group, ..Case::default() };
        let off = game.win(case);
        let on = game.win(Case { choices: always, ..case });
        println!("group {group}: off {off:?}, on {on:?}");
        assert_eq!(on.items, can_leave(group), "group {group}: everything, once");
        assert_eq!(on.exp, off.exp, "group {group}: nothing else changes");
        assert!(off.items.iter().all(|item| on.items.contains(item)));
        rolled_less |= off.items.len() < on.items.len();
    }
    assert!(rolled_less, "without the cheat the original's roll decides");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_won_random_battle_pays_zeni_by_its_enemies_up_to_the_games_limit() {
    let pays = BattleChoices { battle_zeni: true, ..BattleChoices::default() };
    let mut game = Game::new();
    for (group, enemies, zeni) in [(ONE_OBJECT, 1, 1), (FIVE_ENEMIES, 5, 3)] {
        let case = Case { group, ..Case::default() };
        let off = game.win(case);
        let on = game.win(Case { choices: pays, ..case });
        println!("group {group}, {enemies} enemies: off {off:?}, on {on:?}");
        assert_eq!((off.zeni, on.zeni), (0, zeni), "group {group}");
        assert_eq!((on.items, on.exp), (off.items, off.exp), "group {group}: nothing else changes");
    }
    let case = Case { choices: pays, group: FIVE_ENEMIES, ..Case::default() };
    assert_eq!(game.win(Case { purse: 998, ..case }).zeni, 1, "the purse holds 999");
    assert_eq!(game.win(Case { purse: 999, ..case }).zeni, 0, "and no more");
    assert_eq!(game.win(Case { story: true, ..case }).zeni, 0, "a story battle pays none");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_random_battle_of_weak_enemies_is_won_at_once_and_gives_what_a_fought_one_gives() {
    let fought = BattleChoices { battle_zeni: true, always_drop: true, ..BattleChoices::default() };
    let quick = BattleChoices { quick_win: true, ..fought };
    let mut game = Game::new();
    for group in [ONE_OBJECT, TWO_OBJECTS, NO_OBJECT, FIVE_ENEMIES] {
        let case = Case { group, choices: fought, ..Case::default() };
        assert!(game.is_fought(case).0, "group {group}: off, it is fought");
        let off = game.win(case);
        let leader = game.leader();
        let case = Case { choices: quick, ..case };
        assert!(!game.is_fought(case).0, "group {group}: on, it is won at once");
        let on = game.win(case);
        println!("group {group}: fought {off:?}, won at once {on:?}");
        assert!(off.exp > 0 && off.zeni > 0);
        assert_eq!(on, off, "group {group}: the EXP, the objects and the zeni of a fought one");
        assert_eq!(
            game.leader(),
            leader,
            "group {group}: the party is as a fought battle leaves it"
        );
    }
    // What the player sees of it is the victory of a fought one too: the winner's face, the box and its message.
    let case = Case { choices: fought, ..Case::default() };
    let shown = game.victory_message(case);
    let at_once = game.victory_message(Case { choices: quick, ..case });
    let apart = shown.iter().zip(&at_once).filter(|(fought, quick)| fought != quick).count();
    assert!(apart <= 64, "the same picture, but for the arrow that blinks: {apart} pixels");
    // The battle after it, against enemies the party is no match for (and which so do not run away from it): fought.
    let case = Case { choices: quick, ..Case::default() };
    let first = game.win(case);
    let case = Case { bp: 200, ..case };
    game.meet_next(case);
    assert!(game.opens(case).0, "the next battle is fought");
    assert_eq!(game.finish(case), first, "and gives the same");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn only_an_ordinary_random_battle_under_half_the_partys_bp_is_won_at_once() {
    let mut game = Game::new();
    for group in [ONE_OBJECT, FIVE_ENEMIES] {
        let case = Case { group, choices: QUICK, bp: 1, ..Case::default() };
        let (fought, enemies, others) = game.is_fought(case);
        println!("group {group}: {enemies} BP, the leader's companions {others}");
        assert!(fought && 2 * enemies > others && others > 0);
        let half = 2 * enemies - others;
        for (bp, fought) in [(half, true), (half + 1, false)] {
            let opened = game.is_fought(Case { bp, ..case });
            assert_eq!(opened, (fought, enemies, others), "group {group}, leader {bp}");
        }
    }
    let case = Case { choices: QUICK, ..Case::default() };
    assert!(!game.is_fought(case).0);
    assert!(game.is_fought(Case { story: true, ..case }).0, "a story battle is fought");
    assert!(game.is_fought(Case { scouter: true, ..case }).0, "and one the Scouter reads");
    assert!(game.is_fought(Case { choices: BattleChoices::default(), ..case }).0);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_rules_work_with_the_cheats_and_with_the_free_progression_pack() {
    let all = BattleChoices { battle_zeni: true, always_drop: true, ..QUICK };
    let case = Case { group: TWO_OBJECTS, choices: all, ..Case::default() };
    let plain = Game::new().win(case);
    let mut cheats = Cheats::neutral();
    let exp = Setting::Exp;
    cheats.set_index(exp, cheats.index(exp) + 2);
    let times = cheats.multiplier(exp).scale(plain.exp, u32::MAX);
    let mut game = Game::with(None, &cheats);
    let quick = game.win(case);
    println!("plain {plain:?}, with more EXP {quick:?}");
    assert!(times > plain.exp);
    assert_eq!(quick, Outcome { exp: times, items: plain.items.clone(), ..plain });
    let fought = BattleChoices { quick_win: false, ..all };
    assert_eq!(game.win(Case { choices: fought, ..case }), quick);

    // More enemies, twice as strong, and twice the money: the same won at once as fought, and a level on the way.
    let mut cheats = Cheats::neutral();
    for setting in [Setting::Enemies, Setting::Power] {
        cheats.set_index(setting, cheats.index(setting) + 1);
    }
    cheats.set_money_index(cheats.money_index() + 1);
    let mut game = Game::with(None, &cheats);
    // One EXP short of the first character's second level.
    let characters = ssd_catalogue::Catalogue::from_rom(&rom()).unwrap().characters;
    let short = (characters[0].levels[1].exp_start - 1).to_le_bytes();
    game.machine.write_wram(PARTY + EXP, &short[..3]).unwrap();
    game.flight = game.machine.save_state();
    let case = Case { group: ONE_OBJECT, ..case };
    let level = game.byte(PARTY + LEVEL);
    let (off, off_level) = (game.win(Case { choices: fought, ..case }), game.byte(PARTY + LEVEL));
    let (quick, quick_level) = (game.win(case), game.byte(PARTY + LEVEL));
    println!("more and stronger: {off:?} level {off_level}, {quick:?} level {quick_level}");
    assert_eq!((&quick, quick_level), (&off, off_level));
    assert!(quick.exp > 9 && quick.zeni > 1 && quick_level > level);

    let case = Case { group: TWO_OBJECTS, ..case };
    let mut game = Game::with(Some(free_progression()), &Cheats::neutral());
    for original_enemies in [false, true] {
        let case = Case { choices: BattleChoices { original_enemies, ..all }, ..case };
        assert!(!game.is_fought(case).0);
        let quick = game.win(case);
        let fought = BattleChoices { quick_win: false, ..case.choices };
        let fought = game.win(Case { choices: fought, ..case });
        println!("Free Progression, original enemies {original_enemies}: {quick:?}, {fought:?}");
        assert_eq!(quick, fought);
        assert_eq!((quick.items.len(), quick.zeni), (2, plain.zeni));
        assert!(game.is_fought(Case { story: true, ..case }).0);
    }
}
