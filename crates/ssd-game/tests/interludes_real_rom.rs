//! Interludes (`battle.interlude`, `docs/mods/scenes.md`, "Interludes") against the real game, played: a test chapter's
//! scenes start story battles with interludes, and the party fights them with A pressed now and then, as a player on Auto
//! would. The scene inside the battle is the mods' own runner on the battle's machine; the test reads what the game shows.
//!
//! With `SSD_FRAMES=<dir>` the frames of each battle are written there (`<dir>/<test>/`): the Classic picture, and with
//! `SSD_HD_PACK` (or the installed HD pack) the Enhanced picture with the still, at every event of an interlude.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test interludes_real_rom -- --ignored --nocapture`.

mod look;

use ssd_catalogue::Game;
use ssd_mod::chapter::Source;
use ssd_oracle::{DEFAULT_WRAM_SEED, HookTable, Joypad, Machine, MemorySaveStore, NullAudio};
use std::fmt::Write as _;
use std::path::PathBuf;

const GAME_MODE: usize = 0x24;
const BATTLE: u8 = 0x02;
const GAME_OVER: u8 = 0x0D;
const SCENE_STATE: u32 = 0x7E_1648;
const SCENE_ID: u32 = 0x7E_01D8;
const FLAGS: u32 = 0x7E_0170;
const PARTY: u32 = 0x7E_0B00;
const ENEMY: u32 = 0x7E_0E00;
const SIDE_A: u32 = 0x7E_1400;
const PHASE: u32 = 0x7E_00AB;
const ACTIVE_SIDE: u32 = 0x7E_14C2;
const MESSAGE_STATE: u32 = 0x7E_071B;
const MESSAGE_TABLE: u32 = 0x7E_0733;
const MESSAGE_STRING: u32 = 0x7E_0723;
/// Where the battle's window is given a string made by the mods (the wrap's scratch).
const SCRATCH: u32 = 0x7F_F700;
/// The interludes' state (`interludes::STATE`): the marker, the rounds over, the due and played bits; the entry playing.
const INTERLUDES: u32 = 0x7F_F990;
const PLAYED: u32 = INTERLUDES + 6;
const ACTIVE: u32 = INTERLUDES + 31;
/// The won and the lost label of the scenes.
const WON_FLAG: u8 = 40;
const LOST_FLAG: u8 = 41;
/// Flags the interludes set.
const SEEN_FLAG: u8 = 42;
const TO_THE_MAP: u32 = 600;
const HAND: u32 = 0x7E_0140;
/// The mod state block, and in it the mark and the kind of the turn of a charged move (1 it gathers, 2 it strikes).
const BLOCK: u32 = 0x7F_FB00;
const TURN_MARK: u32 = BLOCK + 0x5E;
const TURN_KIND: u32 = BLOCK + 0x5F;
const GATHERS: u8 = 1;
const STRIKES: u8 = 2;
/// The charged move of the test pack, and its KI.
const FLASH: u8 = 121;
const FLASH_KI: u16 = 20;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// The units: (id, name, level, HP, sprite).
const UNITS: [(u8, &str, u8, u16, u8); 3] =
    [(105, "Larva", 20, 3000, 4), (106, "Imago", 24, 4000, 53), (107, "Wall", 20, 9000, 30)];

/// The group of one unit: past the original's scripted story fights.
fn group_of(unit: u8) -> u8 {
    unit + 15
}

/// The files of the test pack: a chapter on map 5 with Goku, Gohan and Piccolo, the units and a group of one of each, the
/// scenes of the story battles (`scenes`: id and the lines before the battle, its unit) and the scenes inside them.
fn files(rom: &[u8], scenes: &[(u8, &str, u8)], inside: &[(u8, &str)]) -> Vec<(String, Vec<u8>)> {
    let mut manifest = format!(
        "[pack]\nid = \"test.interludes\"\nname = \"Interludes\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
         [[tables]]\nfile = \"tables.toml\"\n\n[[chapters]]\nfile = \"chapters.toml\"\n\n\
         [[messages]]\nfile = \"messages.toml\"\n\n[[still]]\nid = 1\nfile = \"still.png\"\n\n",
        ssd_rom::crc32(rom)
    );
    let mut tables = String::new();
    for (id, name, level, hp, sprite) in UNITS {
        write!(
            tables,
            "[[unit]]\nid = {id}\nname = \"{name}\"\nclass = 1\nlevel = {level}\nhp = {hp}\nbp = 2000\nki = 50\n\
             defence = 30\ntie = 7\nexp = 10\nsprite_like = {sprite}\n\n\
             [[unit.command]]\nid = 0\nattr = 16\nfactor = 1\n\n[[group]]\nid = {group}\nunits = [{id}]\n\n",
            group = group_of(id)
        )
        .unwrap();
    }
    let mut files = Vec::new();
    for &(scene, before, unit) in scenes {
        write!(manifest, "[[scene]]\nid = {scene}\nfile = \"{scene}.scene\"\n").unwrap();
        let group = group_of(unit);
        let script = format!(
            "scene fight:\n{before}    battle.lose {group}, $00, won, lost\nwon:\n    setflag {WON_FLAG}\n    end\n\
             lost:\n    setflag {LOST_FLAG}\n    end\n"
        );
        files.push((format!("{scene}.scene"), script.into_bytes()));
    }
    for &(scene, script) in inside {
        write!(manifest, "[[scene]]\nid = {scene}\nfile = \"{scene}.scene\"\n").unwrap();
        files.push((format!("{scene}.scene"), script.as_bytes().to_vec()));
    }
    let chapters = "[[chapter]]\nid = \"interludes\"\nname = \"Interludes\"\nmap = 5\nleader = [1024, 768]\n\
                    follower = [896, 648]\nparty = [{ character = 0, level = 22 }, \
                    { character = 1, level = 20 }, { character = 2, level = 21 }]\n";
    let messages = r#"[[message]]
id = 400
window = "dialogue"
pages = [["\"So this is the", "power of the other", "one!\""]]

[[message]]
id = 401
window = "narration"
pages = [["The monster swallows", "the android whole."], ["Its body grows and", "changes."]]

[[message]]
id = 402
window = "dialogue"
pages = [["\"Half of me gone?", "It grows back!\""]]

[[message]]
id = 403
window = "narration"
pages = [["The round is over."]]
"#;
    // A still of the smallest size the pack takes: a dark field with a lighter band.
    let (width, height) = (1024_usize, 896_usize);
    let mut rgba = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let band = (y / 112) % 2 == 0;
            rgba.extend([if band { 180 } else { 40 }, (x / 8) as u8, 90, 255]);
        }
    }
    let png = ssd_hd::png::encode_rgba_compressed(width as u32, height as u32, &rgba);
    files.extend([
        ("pack.toml".to_owned(), manifest.into_bytes()),
        ("tables.toml".to_owned(), tables.into_bytes()),
        ("chapters.toml".to_owned(), chapters.as_bytes().to_vec()),
        ("messages.toml".to_owned(), messages.as_bytes().to_vec()),
        ("still.png".to_owned(), png),
    ]);
    files
}

/// What a fight showed.
#[derive(Debug, Default)]
struct Fight {
    /// The units of slot 0, in order, with the HP and the maximum each had on its first frame.
    units: Vec<(u8, u16, u16)>,
    /// The texts of the battle's window, in order.
    texts: Vec<String>,
    won: bool,
    /// The actions of the party seen in phase 3: the character and the command.
    moves: Vec<(u8, u8)>,
    /// The frames an interlude held the battle, and its phase then.
    held: u32,
    phases: Vec<u8>,
    played: u8,
    /// Slot 0's HP on each frame an interlude held the battle.
    during: Vec<u16>,
    /// For each interlude, whether the battle was taken up as it was left.
    resumed: Vec<bool>,
    /// The lowest HP each unit of slot 0 had (the last unit's).
    lowest: Option<(u8, u16)>,
}

struct Run {
    machine: Machine,
    image: Vec<u8>,
    dir: PathBuf,
    /// The Enhanced picture's captures (`look`) and the Classic picture's folder, with `SSD_FRAMES`.
    look: Option<look::Look>,
    classic: Option<PathBuf>,
    /// The page last captured in the Classic picture, the frames it has stayed, and the entry playing the frame before.
    /// Whether a page was held up on the frame before.
    page_held: bool,
    held: u32,
    was_active: u8,
    /// Whether every card of the party's hand is a special-move card, so that its fighters use their listed move.
    special_cards: bool,
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Run {
    /// A run of the test chapter whose frames, with `SSD_FRAMES`, go to `<SSD_FRAMES>/<name>` (the Enhanced picture) and
    /// `<SSD_FRAMES>/<name>-classic`.
    fn start(name: &str, scenes: &[(u8, &str, u8)], inside: &[(u8, &str)]) -> Self {
        let rom = rom();
        let files = files(&rom, scenes, inside);
        Self::start_pack(name, &rom, files)
    }

    /// [`Run::start`] with the files of the test pack given.
    fn start_pack(name: &str, rom: &[u8], files: Vec<(String, Vec<u8>)>) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "ssd-interludes-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, bytes) in files {
            std::fs::write(dir.join(name), bytes).unwrap();
        }
        let packs = [ssd_mod::Pack::open(&dir).unwrap()];
        let options =
            ssd_mod::CheckOptions { chapter: Some("interludes".to_owned()), ..Default::default() };
        ssd_mod::check_set(rom, &packs, options).expect("accepted");
        let built = ssd_mod::build(rom, &packs, Some("interludes")).unwrap();
        let image = built.bytes.clone();
        let look = look::Look::from_env(name, rom, &built, &dir);
        let classic = std::env::var_os("SSD_FRAMES").map(|frames| {
            let classic = PathBuf::from(frames).join(format!("{name}-classic"));
            std::fs::create_dir_all(&classic).unwrap();
            classic
        });
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let game = Game::from_rom(rom).unwrap().with_image(&image);
        let save = ssd_mod::chapter::synthesize(&game, &chapters[0], &Source::Fresh).unwrap().save;
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), save.as_bytes().to_vec());
        let mut machine = Machine::with_image(
            image.clone(),
            ssd_rom::crc32(rom),
            Box::new(saves),
            DEFAULT_WRAM_SEED,
        )
        .unwrap();
        let mut hooks = HookTable::new();
        ssd_game::mods::install(&mut hooks);
        machine.set_hook_table(Some(hooks));
        machine.set_line_log(classic.is_some());
        for _ in 0..TO_THE_MAP {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        assert_eq!(machine.wram()[GAME_MODE], 0, "the chapter's map");
        Self {
            machine,
            image,
            dir,
            look,
            classic,
            page_held: false,
            held: 0,
            was_active: 0,
            special_cards: false,
        }
    }

    /// Runs a frame with A pressed or not, and looks at it.
    fn frame(&mut self, a: bool) {
        if self.special_cards && self.machine.wram()[GAME_MODE] & 0x7F == BATTLE {
            for card in 0..5 {
                if self.byte(HAND + 6 * card) != 0x80 {
                    self.machine.write_wram(HAND + 6 * card + 5, &[5]).unwrap();
                }
            }
        }
        self.machine.run_frame(Joypad { a, ..Joypad::default() }, &mut NullAudio).unwrap();
        if let Some(look) = &mut self.look {
            look.after_frame(&self.machine);
        }
        if self.classic.is_none() {
            return;
        }
        // The Classic picture: an interlude's start and end, 30 frames after each, and each page once written.
        let active = if self.byte(INTERLUDES) == b'S' { self.byte(ACTIVE) } else { 0 };
        let mut events = Vec::new();
        if active != self.was_active {
            events.push(if active != 0 {
                format!("interlude-{active}-start")
            } else {
                "interlude-end".to_owned()
            });
            self.held = 1;
        } else if self.held > 0 {
            self.held += 1;
            if self.held == 31 {
                events.push(if active != 0 {
                    "interlude+30".to_owned()
                } else {
                    "interlude-end+30".to_owned()
                });
                self.held = 0;
            }
        }
        self.was_active = active;
        // A page once written: the engine holds it up for the player's A.
        let held = self.byte(MESSAGE_STATE) & 0x0F == 0x06 && self.word(0x7E_0726) == 0xFFFF;
        if active != 0 && held && !self.page_held {
            events.push("page".to_owned());
        }
        self.page_held = held;
        if events.is_empty() {
            return;
        }
        let Some(log) = self.machine.frame_log() else { return };
        let Ok(frame) = ssd_hd::Renderer::new().render(log) else { return };
        let rgba: Vec<u8> = frame.pixels.iter().flat_map(|c| [c.r, c.g, c.b, 255]).collect();
        let png =
            ssd_hd::png::encode_rgba_compressed(frame.width as u32, frame.height as u32, &rgba);
        let name = format!("f{:07}-{}.png", self.machine.frame_count(), events.join("-"));
        std::fs::write(self.classic.as_ref().unwrap().join(name), png).unwrap();
    }

    fn byte(&self, address: u32) -> u8 {
        self.machine.wram()[(address - 0x7E_0000) as usize]
    }

    fn word(&self, address: u32) -> u16 {
        u16::from_le_bytes([self.byte(address), self.byte(address + 1)])
    }

    fn flag(&self, flag: u8) -> bool {
        self.byte(FLAGS + u32::from(flag / 8)) & (1 << (flag % 8)) != 0
    }

    fn set_flag(&mut self, flag: u8, set: bool) {
        let at = FLAGS + u32::from(flag / 8);
        let byte = self.byte(at) & !(1 << (flag % 8)) | u8::from(set) << (flag % 8);
        self.machine.write_wram(at, &[byte]).unwrap();
    }

    /// Slot 0's unit, HP and maximum HP.
    fn enemy(&self) -> (u8, u16, u16) {
        (self.byte(ENEMY + 1), self.word(ENEMY + 3), self.word(ENEMY + 0x0A))
    }

    /// Starts scene `id` as the game's own triggers start one, after two seconds on the map.
    fn begin(&mut self, id: u8) {
        let mut on_the_map = 0;
        for frame in 0..6000_u32 {
            if on_the_map == 120 {
                break;
            }
            on_the_map = if self.machine.wram()[GAME_MODE] == 0 { on_the_map + 1 } else { 0 };
            self.frame(frame % 32 < 4);
        }
        assert_eq!(on_the_map, 120, "back on the map");
        self.machine.write_wram(ENEMY, &[0]).unwrap();
        self.machine.write_wram(SCENE_ID, &[id]).unwrap();
        self.machine.write_wram(SCENE_STATE, &[0x80]).unwrap();
        for flag in [WON_FLAG, LOST_FLAG, SEEN_FLAG] {
            self.set_flag(flag, false);
        }
    }

    /// Plays the fight of scene `id` until one of its labels is taken, A pressed now and then.
    fn fight(&mut self, id: u8) -> Fight {
        self.begin(id);
        self.play(Fight::default(), |_| false).0
    }

    /// Plays on until one of the labels is taken, or until `stop` holds (then the fight is not over).
    fn play(&mut self, mut fight: Fight, mut stop: impl FnMut(&Self) -> bool) -> (Fight, bool) {
        let mut in_battle = false;
        let mut phase3 = false;
        let (mut candidate, mut steady) = (None::<String>, 0);
        // What the battle held on the first and on the last frame an interlude held it (the frame that takes it up runs a
        // step of the battle at once).
        let mut kept: Option<Vec<u8>> = None;
        let mut last: Option<Vec<u8>> = None;
        for frame in 0..80_000_u32 {
            if self.flag(WON_FLAG) || self.flag(LOST_FLAG) {
                fight.won = self.flag(WON_FLAG);
                return (fight, true);
            }
            if stop(self) {
                return (fight, false);
            }
            assert_ne!(self.machine.wram()[GAME_MODE], GAME_OVER, "no Game Over");
            in_battle |= self.machine.wram()[GAME_MODE] & 0x7F == BATTLE;
            if in_battle && self.byte(ENEMY) & 0x40 != 0 {
                let enemy = self.enemy();
                if fight.units.last().is_none_or(|&(unit, ..)| unit != enemy.0) {
                    fight.units.push(enemy);
                }
                if fight.lowest.is_none_or(|(unit, hp)| unit != enemy.0 || enemy.1 < hp) {
                    fight.lowest = Some((enemy.0, enemy.1));
                }
            }
            let phase = self.byte(PHASE);
            if in_battle && phase == 3 && !phase3 && self.byte(ACTIVE_SIDE) & 3 == 0 {
                fight.moves.push((self.byte(SIDE_A + 0x1C), self.byte(SIDE_A + 0x12)));
            }
            phase3 = phase == 3;
            let active = self.byte(ACTIVE) != 0 && self.byte(INTERLUDES) == b'S';
            if active {
                fight.held += 1;
                if fight.phases.last() != Some(&phase) {
                    fight.phases.push(phase);
                }
                kept.get_or_insert_with(|| self.kept());
                last = Some(self.kept());
                fight.during.push(self.enemy().1);
            } else if let Some(before) = kept.take() {
                // The battle is taken up where it stopped: the party, the phase and its state, the turn, the rounds.
                let after = last.take().unwrap_or_default();
                let changed: Vec<(usize, u8, u8)> = (0..before.len())
                    .filter(|&k| before[k] != after[k])
                    .map(|k| (k, before[k], after[k]))
                    .collect();
                if !changed.is_empty() {
                    eprintln!("changed by the interlude: {changed:?}");
                }
                fight.resumed.push(changed.is_empty());
            }
            if self.byte(INTERLUDES) == b'S' {
                fight.played = self.byte(PLAYED);
            }
            // A page counts once it has stayed on screen for ten frames (the first frames of a message show the last one).
            let text = self.text();
            steady = if text.is_some() && text == candidate { steady + 1 } else { 0 };
            candidate = text;
            if steady == 10
                && let Some(text) = &candidate
                && fight.texts.last() != Some(text)
            {
                fight.texts.push(text.clone());
            }
            self.frame(frame % 32 < 4);
        }
        panic!("the fight did not end: {fight:?}");
    }

    /// What an interlude leaves as it was: the party's records, the battle's phase and state, the side that acts and the
    /// turn's offsets, the story battle's rounds.
    fn kept(&self) -> Vec<u8> {
        let wram = self.machine.wram();
        let range = |from: u32, to: u32| {
            wram[(from - 0x7E_0000) as usize..(to - 0x7E_0000) as usize].to_vec()
        };
        [
            range(PARTY, PARTY + 9 * 0x20),
            range(PHASE, PHASE + 2),
            range(ACTIVE_SIDE, ACTIVE_SIDE + 6),
            range(0x7F_F987, 0x7F_F988),
            // The mods' own state of the battle: the charges, the forms, the party of the moment. Left out: the high BP of
            // the two side records, copies that a scene which changes a fighter's form writes with the record.
            range(BLOCK, BLOCK + 0x1C),
            range(BLOCK + 0x20, BLOCK + 0x100),
        ]
        .concat()
    }

    /// The page of the battle's window, the strings the mods make among them.
    fn text(&self) -> Option<String> {
        let wram = self.machine.wram();
        if self.byte(MESSAGE_TABLE) != 1 || self.byte(MESSAGE_STATE) == 0 {
            return None;
        }
        // The pages of an interlude are battle string 61 sent to the scratch.
        if self.word(MESSAGE_STRING) == 61 && self.byte(ACTIVE) != 0 {
            let scratch = (SCRATCH - 0x7E_0000) as usize;
            let string = &wram[scratch..scratch + 128];
            let text = ssd_catalogue::engine::own_page_text(&self.image, wram, string, false);
            if !text.is_empty() {
                return Some(text);
            }
        }
        ssd_catalogue::engine::page_text(&self.image, wram, None).filter(|text| !text.is_empty())
    }
}

/// The absorption: an enemy under 60 percent, a still, two lines, `battle.form` to a stronger unit, the fight goes on.
const ABSORB: &str = "scene absorb:
    still 1, left
    text 400
    text 401
    battle.form 0, 106
    setflag 42
    still.off
    wait 30
    end
";

/// The Final Flash: in place of Goku's KI attack (command 1), a still, the enemy at half, a line, the enemy full again.
const FINAL_FLASH: &str = "scene flash:
    still 1, none
    battle.hp enemy, 0, 50
    wait 20
    text 402
    battle.hp enemy, 0, 100
    setflag 42
    end
";

fn finish(run: &Run) {
    if let Some(look) = &run.look {
        look.finish();
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_absorption_an_enemy_under_a_share_becomes_a_stronger_unit_and_the_fight_goes_on() {
    let mut run = Run::start(
        "absorption",
        &[(82, "    battle.hold 6\n    battle.interlude 90, enemy, 60, 0\n", 105)],
        &[(90, ABSORB)],
    );
    let fight = run.fight(82);
    eprintln!("{fight:?}");
    finish(&run);
    assert!(run.flag(SEEN_FLAG), "the scene ran to its end: {fight:?}");
    assert_eq!(fight.played, 1, "played once");
    let [(first, ..), (second, hp, maximum)] = fight.units[..] else { panic!("{fight:?}") };
    assert_eq!((first, second, hp, maximum), (105, 106, 4000, 4000), "Imago at its full HP");
    let at = |needle: &str| fight.texts.iter().position(|text| text.contains(needle));
    let line = at("So this is the").unwrap_or_else(|| panic!("the line: {:?}", fight.texts));
    let told = at("swallows").expect("the narration");
    let grows = at("grows and").expect("its second page");
    assert!(line < told && told < grows, "{:?}", fight.texts);
    assert_eq!(fight.resumed, [true], "taken up where it stopped");
    // The fight went on after it: Imago was hit.
    let (unit, lowest) = fight.lowest.unwrap();
    assert!(unit == 106 && lowest < 4000, "{fight:?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_final_flash_a_move_of_a_fighter_plays_in_place_of_its_effect() {
    let mut run = Run::start(
        "final-flash",
        &[(83, "    battle.interlude 91, move_instead, 0, 1\n    battle.hold 4\n", 107)],
        &[(91, FINAL_FLASH)],
    );
    let fight = run.fight(83);
    eprintln!("{fight:?}");
    finish(&run);
    assert!(run.flag(SEEN_FLAG), "the scene ran: {fight:?}");
    assert!(fight.moves.contains(&(0, 1)), "Goku used his KI attack: {fight:?}");
    assert!(fight.during.contains(&4500), "the enemy at half: {fight:?}");
    let full = fight.during.iter().rposition(|&hp| hp == 4500).unwrap() + 1;
    assert_eq!(fight.during.get(full), Some(&9000), "then full again: {fight:?}");
    assert!(fight.texts.iter().any(|text| text.contains("Half of me gone")), "{:?}", fight.texts);
    // In place of the move: Goku's KI attack did no damage, and the fight went on to its rounds.
    assert!(!fight.won, "held for four rounds: {fight:?}");
    assert_eq!(fight.played, 1);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn two_interludes_one_at_the_end_of_a_round_each_played_once() {
    let round = "scene round:\n    text 403\n    end\n";
    let hurt = "scene hurt:\n    setflag 42\n    text 400\n    end\n";
    let mut run = Run::start(
        "two-interludes",
        &[(
            84,
            "    battle.interlude 92, round, 1, 0\n    battle.interlude 93, enemies, 95, 0\n    battle.hold 3\n",
            107,
        )],
        &[(92, round), (93, hurt)],
    );
    let fight = run.fight(84);
    eprintln!("{fight:?}");
    finish(&run);
    assert_eq!(fight.played, 0b11, "both, once: {fight:?}");
    assert!(run.flag(SEEN_FLAG));
    let count = |needle: &str| fight.texts.iter().filter(|text| text.contains(needle)).count();
    assert_eq!((count("The round is over"), count("So this is the")), (1, 1), "{:?}", fight.texts);
    assert_eq!(fight.resumed, [true, true], "{fight:?}");
    assert!(!fight.won, "held for three rounds");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_save_state_made_inside_an_interlude_loads_and_the_battle_goes_on() {
    let scenes: &[(u8, &str, u8)] =
        &[(82, "    battle.hold 6\n    battle.interlude 90, enemy, 60, 0\n", 105)];
    let inside: &[(u8, &str)] = &[(90, ABSORB)];
    let mut run = Run::start("save-state", scenes, inside);
    run.begin(82);
    // Inside the interlude, with its still on screen and its first line written.
    let (fight, over) = run.play(Fight::default(), |run| {
        run.byte(ACTIVE) != 0 && run.text().is_some_and(|text| text.contains("So this is the"))
    });
    assert!(!over, "{fight:?}");
    let state = run.machine.save_state();
    let mut loaded = Run::start("save-state-loaded", scenes, inside);
    loaded.machine.load_state(&state).unwrap();
    assert_ne!(loaded.byte(ACTIVE), 0, "inside the interlude");
    let (fight, over) = loaded.play(fight, |_| false);
    eprintln!("{fight:?}");
    finish(&loaded);
    assert!(over && loaded.flag(SEEN_FLAG), "{fight:?}");
    assert!(fight.units.iter().any(|&(unit, ..)| unit == 106), "{fight:?}");
    assert!(fight.texts.iter().any(|text| text.contains("swallows")), "{:?}", fight.texts);
}

/// The test pack with Goku's one listed move a charged one.
fn charged(rom: &[u8], scenes: &[(u8, &str, u8)], inside: &[(u8, &str)]) -> Vec<(String, Vec<u8>)> {
    let mut files = files(rom, scenes, inside);
    for (name, bytes) in &mut files {
        let more = match name.as_str() {
            "tables.toml" => format!(
                "[[unit]]\nid = 0\ncommands_only = true\n\n\
                 [[unit.command]]\nid = 0\nattr = 16\nfactor = 6\n\n\
                 [[unit.command]]\nid = {FLASH}\nattr = 16\nfactor = 6\n\n\
                 [[attack]]\nid = {FLASH}\nname = \"Final Flash\"\nki = {FLASH_KI}\nanimation_like = 28\n\
                 charge = true\ncharge_message = 404\n"
            ),
            "messages.toml" => "\n[[message]]\nid = 404\nwindow = \"narration\"\n\
                                pages = [[\"{name:1}\", \"gathers power for\", \"{name:3}!\"]]\n"
                .to_owned(),
            _ => continue,
        };
        bytes.extend_from_slice(more.as_bytes());
    }
    files
}

/// A moment of a fight with a charged move: the turn's kind (0: no turn of a charge), the interlude playing, Goku's KI,
/// the enemy's HP and the battle's phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Moment {
    kind: u8,
    interlude: u8,
    ki: u16,
    hp: u16,
    phase: u8,
}

/// Plays the charged fight of scene `id` to its end, with what changed from one moment to the next.
fn charged_fight(run: &mut Run, id: u8) -> (Fight, Vec<Moment>) {
    run.special_cards = true;
    run.begin(id);
    let mut moments: Vec<Moment> = Vec::new();
    let (fight, _) = run.play(Fight::default(), |run| {
        // (the actions have a screen of their own: any mode but the map's)
        if run.machine.wram()[GAME_MODE] != 0 && run.byte(ENEMY) & 0x40 != 0 {
            let moment = Moment {
                kind: if run.byte(TURN_MARK) == b'C' { run.byte(TURN_KIND) } else { 0 },
                interlude: if run.byte(INTERLUDES) == b'S' { run.byte(ACTIVE) } else { 0 },
                ki: run.word(PARTY + 5),
                hp: run.enemy().1,
                phase: run.byte(PHASE),
            };
            if moments.last() != Some(&moment) {
                moments.push(moment);
            }
        }
        false
    });
    (fight, moments)
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_charge_outlasts_an_interlude_and_its_own_move_trigger_waits_for_the_blow() {
    let hurt = "scene hurt:
    text 403
    end
";
    let blow = "scene blow:
    setflag 42
    text 400
    end
";
    let rom = rom();
    let files = charged(
        &rom,
        &[(
            85,
            "    battle.interlude 92, enemies, 99, 0
    battle.interlude 93, move, 0, 121
    battle.hold 4
",
            107,
        )],
        &[(92, hurt), (93, blow)],
    );
    let mut run = Run::start_pack("charge", &rom, files);
    let (fight, moments) = charged_fight(&mut run, 85);
    eprintln!(
        "{fight:?}
{moments:?}"
    );
    finish(&run);
    assert_eq!(fight.played, 0b11, "both: {fight:?}");
    assert_eq!(fight.resumed, [true, true], "taken up where it stopped, the charges too");
    let first = |what: &dyn Fn(&Moment) -> bool| moments.iter().position(what);
    let gathers = first(&|m| m.kind == GATHERS).expect("Goku gathers");
    let strikes = first(&|m| m.kind == STRIKES).expect("and strikes");
    let hurt = first(&|m| m.interlude == 1).expect("the enemy's interlude");
    let blow = first(&|m| m.interlude == 2).expect("the move's interlude");
    assert!(gathers < hurt && hurt < strikes, "an interlude with the charge pending: {moments:?}");
    assert_eq!(
        moments[blow].kind, STRIKES,
        "the move's interlude is the blow's, not the gathering's"
    );
    // The KI is paid once, when he gathers, and the blow is made after its scene.
    let paid = moments[0].ki - FLASH_KI;
    let turn = moments[blow..].iter().take_while(|m| m.kind == STRIKES);
    assert!(turn.clone().any(|m| m.hp < moments[blow].hp), "the blow lands: {moments:?}");
    assert!(moments[hurt..blow].iter().chain(turn).all(|m| m.ki == paid), "{moments:?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn an_interlude_in_place_of_a_charged_blow_spends_the_charge() {
    let instead = "scene instead:\n    setflag 42\n    text 400\n    end\n";
    let rom = rom();
    let files = charged(
        &rom,
        &[(86, "    battle.interlude 94, move_instead, 0, 121\n    battle.hold 4\n", 107)],
        &[(94, instead)],
    );
    let mut run = Run::start_pack("charge-instead", &rom, files);
    let (fight, moments) = charged_fight(&mut run, 86);
    eprintln!("{fight:?}\n{moments:?}");
    finish(&run);
    assert_eq!((fight.played, fight.resumed.as_slice()), (1, [true].as_slice()), "{fight:?}");
    let start = moments.iter().position(|m| m.interlude == 1).expect("the interlude");
    assert_eq!(moments[start].kind, STRIKES, "in place of the blow");
    let end = start + moments[start..].iter().position(|m| m.interlude == 0).unwrap();
    // No damage: the enemy has the same HP until another action reaches its damage.
    let next = moments[end..].iter().skip_while(|m| m.phase == 3).take_while(|m| m.phase != 3);
    assert!(next.clone().all(|m| m.hp == moments[start].hp), "{moments:?}");
    // The charge is spent, at one price: his next turn with the move gathers again.
    assert_eq!(moments[start].ki, moments[0].ki - FLASH_KI);
    let later = &moments[end..];
    let again = later.iter().skip_while(|m| m.kind == STRIKES).position(|m| m.kind != 0);
    let again = later.iter().skip_while(|m| m.kind == STRIKES).skip(again.expect("another turn"));
    assert!(again.clone().next().is_some_and(|m| m.kind == GATHERS), "{moments:?}");
    assert!(again.clone().any(|m| m.ki == moments[0].ki - 2 * FLASH_KI), "{moments:?}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn an_interlude_with_a_guest_leaves_the_guest_fighting_and_the_party_comes_back() {
    let round = "scene round:\n    text 403\n    setflag 42\n    end\n";
    let rom = rom();
    let mut files = files(&rom, &[(87, "", 107)], &[(95, round)]);
    let fight = format!(
        "scene fight:\n    battle.interlude 95, round, 1, 0\n    battle.hold 3\n    battle.guest 106\n    \
         battle.with.lose 0 1, {}, won, lost\nwon:\n    setflag {WON_FLAG}\n    end\n\
         lost:\n    setflag {LOST_FLAG}\n    end\n",
        group_of(107)
    );
    let scene = files.iter_mut().find(|(name, _)| name == "87.scene").unwrap();
    scene.1 = fight.into_bytes();
    let mut run = Run::start_pack("guest", &rom, files);
    let party = |run: &Run| -> Vec<u8> {
        (0..9)
            .map(|slot| PARTY + 0x20 * slot)
            .filter(|&at| run.byte(at) & 0xC0 != 0)
            .map(|at| run.byte(at + 0x1C))
            .collect()
    };
    let before = party(&run);
    run.begin(87);
    // The fighters whose action reaches its damage after the interlude, and who stood in the battle then.
    let (mut after, mut stood) = (Vec::new(), Vec::new());
    let mut phase = 0;
    let (fight, over) = run.play(Fight::default(), |run| {
        let is = run.byte(PHASE);
        if run.byte(INTERLUDES) == b'S'
            && run.byte(PLAYED) != 0
            && run.byte(ACTIVE) == 0
            && run.machine.wram()[GAME_MODE] & 0x7F != 0
        {
            if stood.is_empty() {
                stood = party(run);
            }
            if is == 3 && phase != 3 && run.byte(ACTIVE_SIDE) & 3 == 0 {
                after.push(run.byte(SIDE_A + 0x1C));
            }
        }
        phase = is;
        false
    });
    eprintln!("{fight:?}\nstood {stood:?}, acted after {after:?}");
    finish(&run);
    assert!(over && run.flag(SEEN_FLAG), "{fight:?}");
    assert_eq!(fight.resumed, [true], "{fight:?}");
    assert_eq!(stood, [0, 1, 13], "the two and the guest");
    assert!(after.contains(&13), "the guest acts after the interlude: {after:?}");
    // Back on the map, the party is the one that was there.
    for frame in 0..1200 {
        run.frame(frame % 32 < 4);
    }
    assert_eq!(party(&run), before);
}
