//! Themed music against the real game (`docs/mods/music.md`): a pack map with a theme, a scene with a `theme` command and
//! a boss battle, once with no music pack (the fallback songs play) and once as a host with the tracks (the game's music
//! is silent, its effects are not).
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test music_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_game::mods::music;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    AudioSink, DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore,
};

const GAME_MODE: usize = 0x24;
const MAP_ID: usize = 0x01A0;
/// The last command the game's sound sender gave the music port, and the queue of the effects.
const SENT: usize = 0x1307;
const EFFECT: u32 = 0x7E_1309;
const SCENE_STATE: u32 = 0x7E_1648;
const SCENE_ID: u32 = 0x7E_01D8;
const FLAGS: usize = 0x0170;
const MAP: u8 = 64;
const SCENE: u8 = 82;
const BOSS_GROUP: u8 = 113;
const WON_FLAG: u8 = 40;
const TENSION: u8 = 6;
const BOSS: u8 = 5;
const SAD: u8 = 7;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let rom = ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

fn pack_files(rom: &[u8]) -> Vec<(&'static str, String)> {
    let manifest = format!(
        "[pack]\nid = \"test.music\"\nname = \"Music\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
         [[map]]\nid = {MAP}\nfile = \"map.tmj\"\n[[tables]]\nfile = \"tables.toml\"\n\
         [[chapters]]\nfile = \"chapters.toml\"\n[[scene]]\nid = {SCENE}\nfile = \"fight.scene\"\n\
         [[themes]]\nfile = \"themes.toml\"\n",
        ssd_rom::crc32(rom)
    );
    let map = r#"{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 2, "tilewidth": 256, "tileheight": 256,
      "properties": [ { "name": "music_like", "type": "int", "value": 5 }, { "name": "palette_like", "type": "int", "value": 5 } ],
      "tilesets": [ { "firstgid": 1, "name": "blocks", "tilecount": 120 } ],
      "layers": [ { "type": "tilelayer", "name": "blocks", "width": 2, "height": 2, "data": [1, 1, 1, 1] },
        { "type": "objectgroup", "name": "objects", "objects": [] },
        { "type": "objectgroup", "name": "zones", "objects": [] },
        { "type": "objectgroup", "name": "start", "objects": [ { "name": "start", "x": 64, "y": 8 } ] } ] }"#;
    vec![
        ("pack.toml", manifest),
        ("map.tmj", map.to_owned()),
        (
            "tables.toml",
            format!(
                "[[unit]]\nid = 105\nname = \"Weakling\"\nclass = 1\nlevel = 1\nhp = 1\nbp = 1000\nki = 50\n\
                 defence = 30\ntie = 7\nexp = 5\nsprite_like = 4\n\n[[unit.command]]\nid = 0\nattr = 16\n\
                 factor = 1\n\n[[group]]\nid = {BOSS_GROUP}\nunits = [105]\n"
            ),
        ),
        (
            "chapters.toml",
            format!(
                "[[chapter]]\nid = \"tune\"\nname = \"Tune\"\nmap = {MAP}\nleader = [200, 130]\n\
                 follower = [72, 10]\nparty = [{{ character = 0, level = 20 }}]\n"
            ),
        ),
        (
            "fight.scene",
            format!(
                "scene fight:\n    theme sad\n    wait $f0\n    theme auto\n    battle {BOSS_GROUP}, $00, won\n    \
                 end\nwon:\n    setflag {WON_FLAG}\n    end\n"
            ),
        ),
        (
            "themes.toml",
            format!(
                "[fallback]\ntension = 12\nboss = 6\nsad = 7\n[[map]]\nmaps = [{MAP}]\ntheme = \"tension\"\n\
                 [[battle]]\ngroups = [{BOSS_GROUP}]\ntheme = \"boss\"\n"
            ),
        ),
    ]
}

struct Level(f64, u64);

impl AudioSink for Level {
    fn push(&mut self, left: f32, right: f32) {
        self.0 += f64::from(left * left + right * right);
        self.1 += 2;
    }
}

/// The last command sent to the music port and the theme the host is told to play.
type Heard = (u8, Option<u8>);

struct Run {
    machine: Machine,
    /// The tracks the host says it has (bit `code - 1`), as the app writes it.
    mask: u16,
}

impl Run {
    fn start(mask: u16) -> Self {
        let rom = rom();
        let dir =
            std::env::temp_dir().join(format!("ssd-music-pack-{}-{mask}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in pack_files(&rom) {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let pack = ssd_mod::Pack::open(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let packs = [pack.unwrap()];
        let options =
            ssd_mod::CheckOptions { chapter: Some("tune".to_owned()), ..Default::default() };
        ssd_mod::check_set(&rom, &packs, options).expect("accepted");
        let image = ssd_mod::build(&rom, &packs, Some("tune")).unwrap().bytes;
        let chapter = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap().remove(0);
        let game = Game::from_rom(&rom).unwrap().with_image(&image);
        let save = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap().save;
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), save.as_bytes().to_vec());
        let mut machine =
            Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
                .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        ssd_game::cheats::install(&mut table);
        machine.set_hook_table(Some(table));
        let mut run = Self { machine, mask };
        run.listen(600, Joypad::default());
        assert_eq!((run.byte(GAME_MODE), run.byte(MAP_ID)), (0, MAP), "the chapter's map");
        run
    }

    /// Runs `frames` frames and returns the level (RMS) of their sound.
    fn listen(&mut self, frames: u32, pad: Joypad) -> f64 {
        let mut level = Level(0.0, 0);
        for _ in 0..frames {
            if let Some(HostEvent::Wram { address, bytes }) =
                music::host_write(self.machine.wram(), self.mask)
            {
                self.machine.write_wram(address, &bytes).unwrap();
            }
            self.machine.run_frame(pad, &mut level).unwrap();
        }
        (level.0 / level.1.max(1) as f64).sqrt()
    }

    fn byte(&self, at: usize) -> u8 {
        self.machine.wram()[at]
    }

    fn playing(&self) -> Option<u8> {
        music::playing(self.machine.wram())
    }

    /// Starts the scene, hears its `theme sad`, then fights its battle to the end. Returns what was sent and played
    /// during the scene's talk and during the battle.
    fn fight(&mut self) -> (Heard, Vec<Heard>) {
        self.machine.write_wram(SCENE_ID, &[SCENE]).unwrap();
        self.machine.write_wram(SCENE_STATE, &[0x80]).unwrap();
        self.listen(150, Joypad::default());
        let talk = (self.byte(SENT), self.playing());
        let mut battle: Vec<Heard> = Vec::new();
        let flag =
            |run: &Self| run.byte(FLAGS + usize::from(WON_FLAG / 8)) & (1 << (WON_FLAG % 8)) != 0;
        for frame in 0..20_000_u32 {
            if flag(self) && self.byte(GAME_MODE) == 0 {
                break;
            }
            self.listen(1, Joypad { a: frame % 32 < 4, ..Joypad::default() });
            let now = (self.byte(SENT), self.playing());
            if self.byte(GAME_MODE) & 0x7F == 2 && battle.last() != Some(&now) {
                battle.push(now);
            }
        }
        assert!(flag(self), "the battle is fought and won");
        self.listen(400, Joypad::default());
        (talk, battle)
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn without_tracks_the_fallback_songs_of_the_themes_play() {
    let mut run = Run::start(0);
    assert_eq!((run.byte(SENT), run.playing()), (12, None), "the map's theme falls back");
    assert!(run.listen(120, Joypad::default()) > 0.01, "and is heard");
    let (talk, battle) = run.fight();
    println!("talk {talk:02X?}, battle {battle:02X?}");
    assert_eq!(talk.0, 7, "the scene's `theme sad`");
    assert!(battle.iter().any(|&(sent, _)| sent == 6), "the boss's fallback: {battle:02X?}");
    assert!(!battle.iter().any(|&(sent, _)| sent == 1), "not the game's battle song");
    assert_eq!(run.byte(SENT), 12, "the map's again");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn with_tracks_the_games_music_is_silent_its_effects_are_not_and_the_host_is_told_the_theme() {
    let mut run = Run::start(1 << (TENSION - 1) | 1 << (BOSS - 1) | 1 << (SAD - 1));
    assert_eq!(run.playing(), Some(TENSION));
    let silent = run.listen(120, Joypad::default());
    assert!(silent < 0.002, "the game's music is silent: {silent}");
    run.machine.write_wram(EFFECT, &[0x08]).unwrap();
    let effect = run.listen(60, Joypad::default());
    assert!(effect > 0.01, "an effect is heard: {effect}");
    run.machine.write_wram(EFFECT, &[0x88]).unwrap();
    run.listen(120, Joypad::default());
    let (talk, battle) = run.fight();
    println!("talk {talk:02X?}, battle {battle:02X?}");
    assert_eq!(talk.1, Some(SAD));
    assert!(battle.iter().any(|&(_, theme)| theme == Some(BOSS)), "{battle:02X?}");
    assert!(!battle.iter().any(|&(sent, _)| sent == 1), "the game's battle song never goes out");
    assert_eq!(run.playing(), Some(TENSION), "the map's theme again");
    let silent = run.listen(120, Joypad::default());
    assert!(silent < 0.002, "silent again after the battle: {silent}");
    // A host that has no track any more (the pack turned off, a state loaded): the game's music comes back.
    run.mask = 0;
    run.listen(240, Joypad::default());
    assert_eq!((run.byte(SENT), run.playing()), (12, None));
}

/// The level and theme on the title, the (mode, theme) pairs seen after it, and the last command sent.
type Title = (f64, Option<u8>, Vec<(u8, Option<u8>)>, u8);

/// Boots the game itself (a save in the first slot or none, the music mods in) to its title, goes through its menus by
/// pressing Start, Select and A, and returns what was heard on the title, every new (mode, theme) after the presses and the
/// last command sent.
fn title(mask: u16, save: bool) -> Title {
    let rom = rom();
    let mut saves = MemorySaveStore::default();
    if save {
        let chapter = pack_files(&rom);
        let dir =
            std::env::temp_dir().join(format!("ssd-title-pack-{}-{mask}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in chapter {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let pack = ssd_mod::Pack::open(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let pack = pack.unwrap();
        let chapter = pack.chapters(&pack.manifest.chapters[0]).unwrap().unwrap().remove(0);
        let game = Game::from_rom(&rom).unwrap();
        let save = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap().save;
        saves.0.insert("sav".to_owned(), save.as_bytes().to_vec());
    }
    let image = rom.clone();
    let machine =
        Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
            .unwrap();
    let mut run = Run { machine, mask };
    let mut table = HookTable::new();
    ssd_game::mods::install(&mut table);
    run.machine.set_hook_table(Some(table));
    run.listen(300, Joypad::default());
    let level = run.listen(300, Joypad::default());
    let on_title = run.playing();
    let mut seen: Vec<(u8, Option<u8>)> = Vec::new();
    for frame in 0..3000_u32 {
        // With a save the title has a menu: Start, Start once the title is still, Select to "Continue", Start; then A through the slots and "Load
        // game?". Without one, Start leaves the title for the new game.
        let press = (frame % 120 < 4).then_some(frame / 120);
        let pad = Joypad {
            start: matches!(press, Some(0 | 3 | 5)) || !save && press == Some(1),
            select: save && press == Some(4),
            a: matches!(press, Some(6..)),
            ..Joypad::default()
        };
        run.listen(1, pad);
        let now = (run.byte(GAME_MODE), run.playing());
        if seen.last() != Some(&now) {
            seen.push(now);
        }
    }
    (level, on_title, seen, run.byte(SENT))
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_title_gives_way_to_its_track_only_when_there_is_one() {
    const TITLE: u8 = 11;
    for save in [false, true] {
        let (level, theme, seen, original) = title(0, save);
        println!("save {save}, no track: {level} {theme:?} {seen:02X?}");
        assert!(level > 0.01, "the original's title music: {level}");
        assert!(theme.is_none() && seen.iter().all(|&(_, theme)| theme.is_none()));
        let (level, theme, seen, sent) = title(1 << (TITLE - 1), save);
        println!("save {save}, with the track: {level} {theme:?} {seen:02X?}");
        assert!(level < 0.002, "the title's own music is not sent: {level}");
        assert_eq!(theme, Some(TITLE));
        assert_ne!(seen.last().unwrap().1, Some(TITLE), "the game goes on without it");
        assert_eq!(sent, original, "and with the original's last song");
        if save {
            // "Continue": the saved games and "Load game?" keep the title's track.
            for mode in [0x0E, 0x03] {
                assert!(
                    seen.contains(&(mode, Some(TITLE)))
                        || seen.contains(&(mode | 0x80, Some(TITLE)))
                );
            }
        }
    }
}

/// With a track on the map, the field menu's screens (Cards, Status, Order, Text, Item) leave it playing: the game's
/// song never goes out.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_field_menus_screens_keep_the_maps_track() {
    let mut run = Run::start(1 << (TENSION - 1));
    let a = Joypad { a: true, ..Joypad::default() };
    let b = Joypad { b: true, ..Joypad::default() };
    let down = Joypad { down: true, ..Joypad::default() };
    // The modes seen, and every frame on which the track was not the map's or the game's song went out.
    let mut modes = Vec::new();
    let mut cut = Vec::new();
    let mut press = |run: &mut Run, what: &str, pad: Joypad| {
        for frame in 0..90 {
            run.listen(1, if frame < 4 { pad } else { Joypad::default() });
            let mode = run.byte(GAME_MODE) & 0x7F;
            if !modes.contains(&mode) {
                modes.push(mode);
            }
            let sent = run.byte(SENT);
            if run.playing() != Some(TENSION) || (1..0x80).contains(&sent) {
                cut.push((what.to_owned(), mode, sent, run.playing()));
            }
        }
    };
    // The command menu: Talk, Look, Fly, Item, Menu. The Menu list: Cards, Status, Order, Text, Save.
    for (screen, row) in [("cards", 0), ("status", 1), ("order", 2), ("text", 3)] {
        press(&mut run, screen, a);
        for _ in 0..4 {
            press(&mut run, screen, down);
        }
        press(&mut run, screen, a);
        for _ in 0..row {
            press(&mut run, screen, down);
        }
        // Into the screen, a choice in it, and back out.
        press(&mut run, screen, a);
        press(&mut run, screen, a);
        for _ in 0..4 {
            press(&mut run, screen, b);
        }
    }
    press(&mut run, "item", a);
    for _ in 0..3 {
        press(&mut run, "item", down);
    }
    press(&mut run, "item", a);
    for _ in 0..3 {
        press(&mut run, "item", b);
    }
    println!("modes seen {modes:02X?}, cuts {:02X?}", &cut[..cut.len().min(12)]);
    assert!(modes.contains(&3), "the status page was opened: {modes:02X?}");
    assert!(cut.is_empty(), "{} frames cut the track", cut.len());
}
