//! The chapter commands of the scene language against the real game (`mods::scene_ext`): a test chapter starts from its
//! own save with no input (`mods::chapter` goes past the title), and a scene of its pack runs `battle.with`, `item.give`
//! or `chapter.end`. A battle of chosen fighters is fought by the game, won and lost; after the loss the chapter's save
//! is loaded again, with the full party. And the way past the title itself: a chapter's start and its saved spot, the
//! original's slot list with two saves, and the main story's title.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test scene_commands_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_game::mods::chapter::{CHAPTER_END_TAG, CHAPTER_ROAM_TAG, chapter_end_events};
use ssd_game::mods::state;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use ssd_save::{Position, SaveFile};

const GAME_MODE: usize = 0x24;
const GAME_OVER: u8 = 0x0D;
const BATTLE: u8 = 0x02;
const TITLE: u8 = 0x87;
const MAP_ID: u32 = 0x7E_01A0;
const LEADER: u32 = 0x7E_01A2;
/// The original's slot list ("Which slot?").
const SLOT_LIST: u8 = 0x0E;
/// The frames from the power-on, with no input, by which a chapter's save is on its map. The title alone takes longer:
/// the main story is still on it after [`ON_THE_TITLE`] frames.
const TO_THE_MAP: u32 = 600;
const ON_THE_TITLE: u32 = 1700;
const SCENE_STATE: u32 = 0x7E_1648;
const SCENE_ID: u32 = 0x7E_01D8;
const FLAGS: u32 = 0x7E_0170;
const PARTY: u32 = 0x7E_0B00;
const PARTY_ORDER: u32 = 0x7E_0190;
const PARTY_COUNT: u32 = 0x7E_01BB;
const ROSTER: u32 = 0x7E_2800;
/// Where Piccolo's record is in the chapter's party: the third slot.
const PICCOLO: u32 = PARTY + 0x40;
const ITEM_LIST: u32 = 0x7E_0100;
const ITEM_COUNT: u32 = 0x7E_01B2;
const MESSAGE_STATE: u32 = 0x7E_071B;
const MESSAGE_NUMBER: u32 = 0x7E_072C;

/// The pack's groups: one enemy that falls at once (its BP well above the small random figure a battle takes from an
/// enemy's, which would wrap a tiny one; a group number whose bytes past the original's drop table always give a drop),
/// and three that no party stands against.
const WEAK: u8 = 113;
const STRONG: u8 = 112;
/// The scenes of the pack.
const WON: u8 = 82;
const LOST: u8 = 83;
const GIFT: u8 = 84;
const END: u8 = 85;
const JOIN: u8 = 86;
const PLAIN: u8 = 87;
const FLEEABLE: u8 = 88;
/// The scenes of the story battles: lost to the giants, won with chosen fighters' loss label, `hold` and `until`
/// against a sparring partner that does no harm, and `hold` after an enemy that falls at once has paid its EXP.
const STORY_LOST: u8 = 89;
const STORY_WON: u8 = 90;
const HELD: u8 = 91;
const BROUGHT_DOWN: u8 = 92;
const HELD_WITH_EXP: u8 = 93;
/// The groups of the sparring partner alone, and of the weak enemy with it.
const SPARRING: u8 = 114;
const PAYING: u8 = 115;
const STILL: u8 = 94;
/// The scene of Piccolo's fusion, and the pack unit it gives him.
const FUSION: u8 = 95;
const FUSED: u8 = 108;
const COMPLETE: u8 = 96;
/// The scene that takes an object out of the item list.
const ITEM_TAKE: u8 = 97;
/// The scene that asks for room before its gift.
const ITEM_ROOM: u8 = 98;
/// The battle's flee byte; with bit 5 set no enemy runs away.
const FLEE_FLAGS: u32 = 0x7E_0EA2;
/// The story flags the scenes set: the battle's won label, the way past it, and the end of the gift.
const WON_FLAG: u8 = 40;
const PAST_FLAG: u8 = 41;
const GIVEN_FLAG: u8 = 42;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// A scene that fights `group` with the characters `fighters` and tells the two ways on apart by a flag.
fn fight(fighters: &str, group: u8) -> String {
    format!(
        "scene fight:\n    battle.with {fighters}, {group}, won\n    setflag {PAST_FLAG}\n    end\nwon:\n    \
         setflag {WON_FLAG}\n    end\n"
    )
}

/// A scene whose party fights `group` with the command `battle`, and tells the two ways on apart by a flag.
fn plain(battle: &str, group: u8) -> String {
    format!(
        "scene plain:
    {battle} {group}, $00, won
    setflag {PAST_FLAG}
    end
won:
             setflag {WON_FLAG}
    end
"
    )
}

/// A scene with a story battle, `lines` its commands, which tells its two ways on apart by a flag: [`WON_FLAG`] the
/// won label, [`PAST_FLAG`] the lost one.
fn story(lines: &str) -> String {
    format!(
        "scene story:\n{lines} won, lost\nwon:\n    setflag {WON_FLAG}\n    end\nlost:\n    \
         setflag {PAST_FLAG}\n    end\n"
    )
}

/// The files of the test pack: a chapter on map 5 with Goku, Gohan and Piccolo, two groups of its own, and the scenes.
fn pack_files(rom: &[u8]) -> Vec<(String, String)> {
    let manifest = format!(
        "[pack]\nid = \"test.scenes\"\nname = \"Scenes\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
         [[tables]]\nfile = \"tables.toml\"\n\n[[chapters]]\nfile = \"chapters.toml\"\n\n\
         [[scene]]\nid = {WON}\nfile = \"won.scene\"\n[[scene]]\nid = {LOST}\nfile = \"lost.scene\"\n\
         [[scene]]\nid = {GIFT}\nfile = \"gift.scene\"\n[[scene]]\nid = {END}\nfile = \"end.scene\"\n[[scene]]\nid = {COMPLETE}\nfile = \"complete.scene\"\n\
         [[scene]]\nid = {JOIN}\nfile = \"join.scene\"\n[[scene]]\nid = {PLAIN}\nfile = \"plain.scene\"\n\
         [[scene]]\nid = {FLEEABLE}\nfile = \"fleeable.scene\"\n\
         [[scene]]\nid = {ITEM_TAKE}\nfile = \"take.scene\"\n\
         [[scene]]\nid = {ITEM_ROOM}\nfile = \"room.scene\"\n\
         [[scene]]
id = {STORY_LOST}
file = \"story-lost.scene\"
         [[scene]]
id = {STORY_WON}
file = \"story-won.scene\"
         [[scene]]
id = {HELD}
file = \"held.scene\"
         [[scene]]
id = {BROUGHT_DOWN}
file = \"brought-down.scene\"
         [[scene]]
id = {HELD_WITH_EXP}
file = \"held-exp.scene\"
         [[scene]]
id = {STILL}
file = \"still.scene\"
[[scene]]
id = {FUSION}
file = \"fusion.scene\"
[[still]]
id = 1
file = \"still.png\"
",
        ssd_rom::crc32(rom)
    );
    let unit = |id: u8, name: &str, hp: u32, bp: u32| {
        format!(
            "[[unit]]\nid = {id}\nname = \"{name}\"\nclass = 1\nlevel = 1\nhp = {hp}\nbp = {bp}\nki = 50\n\
             defence = 30\ntie = 7\nexp = 5\nsprite_like = 4\n\n[[unit.command]]\nid = 0\nattr = 16\nfactor = {}\n\n",
            if hp > 1 { 200 } else { 1 }
        )
    };
    let tables = format!(
        "{}{}{}[[group]]\nid = {WEAK}\nunits = [105]\n\n[[group]]\nid = {STRONG}\nunits = [106, 106, 106]\n\n\
         [[group]]\nid = {SPARRING}\nunits = [107]\n\n[[group]]\nid = {PAYING}\nunits = [105, 107]\n",
        unit(105, "Weakling", 1, 1000),
        unit(106, "Giant", 60000, 16_000_000),
        // Its attack factor is 1: it does next to nothing, and it takes many rounds to fall.
        unit(107, "Partner", 30000, 1000).replace("factor = 200", "factor = 1")
    ) + &unit(FUSED, "Fused Piccolo", 900, 50_000);
    let chapters =
        "[[chapter]]\nid = \"scenes\"\nname = \"Scenes\"\nmap = 5\nleader = [1024, 768]\n\
                    follower = [896, 648]\nparty = [{ character = 0, level = 20 }, \
                    { character = 1, level = 18 }, { character = 2, level = 19 }]\nroster = [3]\n"
            .to_owned();
    vec![
        ("story-lost.scene".to_owned(), story(&format!("    battle.lose {STRONG}, $00,"))),
        ("story-won.scene".to_owned(), story(&format!("    battle.with.lose 2, {WEAK},"))),
        (
            "held.scene".to_owned(),
            story(&format!("    battle.hold 2\n    battle.lose {SPARRING}, $00,")),
        ),
        (
            "brought-down.scene".to_owned(),
            story(&format!("    battle.until 99\n    battle.lose {SPARRING}, $00,")),
        ),
        (
            "held-exp.scene".to_owned(),
            story(&format!("    battle.hold 2\n    battle.lose {PAYING}, $00,")),
        ),
        ("pack.toml".to_owned(), manifest),
        ("tables.toml".to_owned(), tables),
        ("chapters.toml".to_owned(), chapters),
        ("won.scene".to_owned(), fight("2", WEAK)),
        ("lost.scene".to_owned(), fight("2", STRONG)),
        (
            "gift.scene".to_owned(),
            format!("scene gift:\n    item.give 5\n    setflag {GIVEN_FLAG}\n    end\n"),
        ),
        (
            "take.scene".to_owned(),
            format!("scene used:\n    item.take 5\n    setflag {GIVEN_FLAG}\n    end\n"),
        ),
        (
            "room.scene".to_owned(),
            format!(
                "scene asked:\n    item.room 1, full\n    item.give 5\n    setflag {GIVEN_FLAG}\n    end\n\
                 full:\n    setflag {PAST_FLAG}\n    end\n"
            ),
        ),
        ("end.scene".to_owned(), "scene over:\n    chapter.end\n".to_owned()),
        (
            "complete.scene".to_owned(),
            format!("scene done:\n    chapter.complete\n    setflag {GIVEN_FLAG}\n    end\n"),
        ),
        ("plain.scene".to_owned(), plain("battle", WEAK)),
        ("fleeable.scene".to_owned(), plain("battle.fleeable", STRONG)),
        (
            "still.scene".to_owned(),
            format!(
                "scene picture:\n    still 1, right\n    wait 90\n    setflag {WON_FLAG}\n    still.off\n    \
                 wait 90\n    setflag {PAST_FLAG}\n    still 1, none\n    wait 90\n    end\n"
            ),
        ),
        (
            "fusion.scene".to_owned(),
            format!(
                "scene fusion:
    unit.fuse 2, {FUSED}
    setflag {GIVEN_FLAG}
    end
"
            ),
        ),
        (
            "join.scene".to_owned(),
            format!("scene member:\n    join 3\n    setflag {GIVEN_FLAG}\n    end\n"),
        ),
    ]
}

/// A run of the test chapter: the machine on the pack's image, with the chapter's save in the cartridge.
struct Run {
    machine: Machine,
}

impl Run {
    /// Powers on with the chapter's fresh save and no input: the chapter's start on its map.
    fn start() -> Self {
        let mut run = Self::power_on(Some("scenes"), |_| {});
        run.reach_the_map();
        run
    }

    /// Powers on with the chapter's fresh save, `edit`ed, on the image of the session of `chapter` (`None`: the main
    /// story).
    fn power_on(chapter: Option<&str>, edit: impl FnOnce(&mut SaveFile)) -> Self {
        let rom = rom();
        let dir = std::env::temp_dir().join(format!(
            "ssd-scene-pack-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, text) in pack_files(&rom) {
            std::fs::write(dir.join(name), text).unwrap();
        }
        // The still's picture: the checks read its header only.
        let mut header = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
        header.extend([1024_u32, 896].into_iter().flat_map(u32::to_be_bytes));
        header.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        std::fs::write(dir.join("still.png"), header).unwrap();
        let pack = ssd_mod::Pack::open(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let packs = [pack.unwrap()];
        let options =
            ssd_mod::CheckOptions { chapter: chapter.map(str::to_owned), ..Default::default() };
        ssd_mod::check_set(&rom, &packs, options).expect("accepted");
        let image = ssd_mod::build(&rom, &packs, chapter).unwrap().bytes;
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let game = Game::from_rom(&rom).unwrap().with_image(&image);
        let mut save =
            ssd_mod::chapter::synthesize(&game, &chapters[0], &Source::Fresh).unwrap().save;
        edit(&mut save);
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), save.as_bytes().to_vec());
        let mut machine =
            Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
                .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        ssd_game::cheats::install(&mut table);
        machine.set_hook_table(Some(table));
        Self { machine }
    }

    /// No input until the chapter's save is on its map.
    fn reach_the_map(&mut self) {
        self.wait(TO_THE_MAP);
        assert_eq!((self.mode(), self.byte(MAP_ID)), (0, 5), "the chapter's map, with no input");
    }

    fn leader(&self) -> (u16, u16) {
        let bytes = self.bytes(LEADER, 4);
        (u16::from_le_bytes([bytes[0], bytes[1]]), u16::from_le_bytes([bytes[2], bytes[3]]))
    }

    fn step(&mut self, pad: Joypad) {
        self.machine.run_frame(pad, &mut NullAudio).unwrap();
    }

    fn wait(&mut self, frames: u32) {
        for _ in 0..frames {
            self.step(Joypad::default());
        }
    }

    fn press(&mut self, pad: Joypad, frames: u32) {
        for _ in 0..frames {
            self.step(pad);
        }
    }

    fn bytes(&self, address: u32, len: usize) -> Vec<u8> {
        let at = (address - 0x7E_0000) as usize;
        self.machine.wram()[at..at + len].to_vec()
    }

    fn byte(&self, address: u32) -> u8 {
        self.bytes(address, 1)[0]
    }

    fn mode(&self) -> u8 {
        self.machine.wram()[GAME_MODE]
    }

    fn flag(&self, flag: u8) -> bool {
        self.byte(FLAGS + u32::from(flag / 8)) & (1 << (flag % 8)) != 0
    }

    /// The party as it is: the nine records, the order and the count.
    fn party(&self) -> (Vec<u8>, Vec<u8>, u8) {
        let order = self.bytes(PARTY_ORDER, 16);
        let end = order.iter().position(|&id| id == 0xFF).expect("the order ends");
        (self.bytes(PARTY, 0x120), order[..end].to_vec(), self.byte(PARTY_COUNT))
    }

    /// The EXP of the record at `record` (`+0F..11`).
    fn exp(&self, record: u32) -> u32 {
        let bytes = self.bytes(record + 0x0F, 3);
        u32::from_le_bytes([bytes[0], bytes[1], bytes[2], 0])
    }

    /// Runs the won scene to its end. Returns the party's records and wide BP parts at the battle's first frame.
    fn win(&mut self) -> (Vec<u8>, Vec<u8>) {
        self.start_scene(WON);
        let mut seen = Vec::new();
        assert!(
            self.mash_until(2_000, &mut seen, |run| run.mode() & 0x7F == BATTLE),
            "the battle starts"
        );
        let first = (self.bytes(PARTY, 0x120), self.bytes(state::BLOCK, 18));
        let over = self.mash_until(20_000, &mut seen, |run| {
            run.flag(WON_FLAG) || run.flag(PAST_FLAG) || run.mode() == GAME_OVER
        });
        assert!(over, "the battle ends (mode {:#04x}, orders seen {seen:?})", self.mode());
        assert_eq!(seen, [vec![2]], "Piccolo alone");
        assert!(self.flag(WON_FLAG) && !self.flag(PAST_FLAG), "the won label");
        self.wait(300);
        first
    }

    /// Starts scene `id` as the game's own triggers do (`03:F7DE`).
    fn start_scene(&mut self, id: u8) {
        self.machine.write_wram(SCENE_ID, &[id]).unwrap();
        self.machine.write_wram(SCENE_STATE, &[0x80]).unwrap();
    }

    /// Presses A now and then until `done`, at most `frames` frames; whether it came. `seen` collects the party's
    /// order at each frame of a battle.
    fn mash_until(
        &mut self,
        frames: u32,
        seen: &mut Vec<Vec<u8>>,
        done: impl Fn(&Self) -> bool,
    ) -> bool {
        for frame in 0..frames {
            if done(self) {
                return true;
            }
            if self.mode() & 0x7F == BATTLE {
                let order = self.party().1;
                if !seen.contains(&order) {
                    seen.push(order);
                }
            }
            let a = frame % 32 < 4;
            self.step(Joypad { a, ..Joypad::default() });
        }
        false
    }
}

/// A won battle of chosen fighters: Piccolo fights alone, the won label is taken, and the party is back with Piccolo
/// keeping what the battle gave him.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_won_battle_with_chosen_fighters_keeps_their_exp_and_restores_the_party() {
    let mut run = Run::start();
    let before = run.party();
    assert_eq!(before.1, [0, 1, 2], "the chapter's party, on its map (mode {:#04x})", run.mode());
    let exp = run.exp(PICCOLO);
    let items = run.byte(ITEM_COUNT);
    run.win();
    let after = run.party();
    assert_eq!((&after.1, after.2), (&before.1, before.2), "the order and the count");
    assert_eq!(after.0[..0x40], before.0[..0x40], "Goku and Gohan did not fight");
    assert_eq!(after.0[0x60..], before.0[0x60..]);
    assert_eq!(run.byte(PICCOLO + 0x1C), 2, "Piccolo in his slot");
    assert!(run.exp(PICCOLO) > exp, "the EXP of the battle: {exp} then {}", run.exp(PICCOLO));
    assert_eq!(run.byte(SCENE_STATE), 0, "the scene is over");
    assert_eq!(run.byte(ITEM_COUNT), items, "a pack group drops nothing");
}

/// A fighter with no HP left enters the battle with full HP and KI.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_chosen_fighter_without_hp_enters_with_full_hp_and_ki() {
    let mut run = Run::start();
    run.machine.write_wram(PICCOLO + 3, &[0; 4]).unwrap();
    let maxima = run.bytes(PICCOLO + 0x0A, 4);
    assert_ne!(maxima, [0; 4]);
    let (records, _) = run.win();
    assert_eq!(records[3..7], maxima, "HP and KI at the battle's first frame");
}

/// A fighter from the roster with a wide BP (its snapshot's high part) fights with it and has it after the battle.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_roster_fighter_keeps_its_wide_bp_through_a_battle() {
    let mut run = Run::start();
    // Piccolo leaves the party: his record is in the roster only, with a BP of 3 * 2^24 and what it had.
    let record = run.bytes(PICCOLO, 0x20);
    run.machine.write_wram(ROSTER + 0x40, &record).unwrap();
    run.machine.write_wram(PICCOLO, &[0; 0x20]).unwrap();
    run.machine.write_wram(PARTY_ORDER + 2, &[0xFF]).unwrap();
    run.machine.write_wram(PARTY_COUNT, &[2]).unwrap();
    let snapshot = state::BLOCK + state::snapshot_high(2).unwrap() as u32;
    let wide = state::apply_events(&ssd_menus::mods_state::ModState {
        high: Some(vec![0; ssd_menus::mods_state::HIGH_BYTES]),
        ..Default::default()
    });
    for event in wide {
        if let HostEvent::Wram { address, bytes } = event {
            run.machine.write_wram(address, &bytes).unwrap();
        }
    }
    run.machine.write_wram(snapshot, &[3, 0]).unwrap();
    let (records, high) = run.win();
    assert_eq!(records[0x1C], 2);
    assert_eq!(high[..2], [3, 0], "he fights with his wide BP");
    assert_eq!(run.bytes(snapshot, 2), [3, 0], "and has it after");
    assert_eq!(run.bytes(ROSTER + 0x40 + 7, 3), record[7..10], "its low 24 bits too");
    assert_eq!(run.party().1, [0, 1]);
}

/// The `battle` of a pack's scene is a story fight, which no enemy flees, and its won label is taken. Without it the
/// enemies of this weak group may run, and then neither way on is taken.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn no_enemy_flees_the_battle_of_a_packs_scene_and_its_won_label_is_taken() {
    let mut run = Run::start();
    run.start_scene(PLAIN);
    let mut seen = Vec::new();
    assert!(run.mash_until(2_000, &mut seen, |run| run.mode() & 0x7F == BATTLE));
    assert_eq!(run.byte(FLEE_FLAGS) & 0x20, 0x20);
    let over = run.mash_until(20_000, &mut seen, |run| run.flag(WON_FLAG) || run.flag(PAST_FLAG));
    assert!(over && run.flag(WON_FLAG), "the won label (mode {:#04x})", run.mode());
}

/// `battle.fleeable` is the original's `battle` with the enemies free to run: its group, and the same Game Over when
/// the party falls.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_fleeable_battle_leaves_the_enemies_free_to_run() {
    let mut run = Run::start();
    run.start_scene(FLEEABLE);
    let mut seen = Vec::new();
    assert!(run.mash_until(2_000, &mut seen, |run| run.mode() & 0x7F == BATTLE));
    assert_eq!((run.byte(FLEE_FLAGS) & 0x20, run.byte(0x7E_0EA3)), (0, STRONG));
    assert!(
        run.mash_until(20_000, &mut seen, |run| run.mode() == GAME_OVER),
        "{:#04x}",
        run.mode()
    );
}

/// A `join` in a pack's scene: the member is in a slot, counted, and in the party list, so that every reader of the
/// party has it (the Order screen reads the records of the slots counted).
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_join_in_a_pack_scene_puts_the_member_in_the_party_list() {
    let mut run = Run::start();
    run.start_scene(JOIN);
    assert!(run.mash_until(600, &mut Vec::new(), |run| run.flag(GIVEN_FLAG)));
    run.wait(30);
    let (records, order, count) = run.party();
    assert_eq!((order, count), (vec![0, 1, 2, 3], 4));
    assert_eq!((records[0x60], records[0x60 + 0x1C]), (0xC0, 3), "Krillin in the fourth slot");
}

/// Review focus 4: a lost battle of chosen fighters is a Game Over as usual, with the party already back, and the
/// chapter's save, loaded again after it with no title choice, has the full party.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn battle_with_restores_the_party_after_a_loss() {
    let mut run = Run::start();
    let before = run.party();
    run.start_scene(LOST);
    let mut seen = Vec::new();
    let lost = run.mash_until(20_000, &mut seen, |run| run.mode() == GAME_OVER);
    assert!(lost, "the battle is lost (mode {:#04x}, orders seen {seen:?})", run.mode());
    assert_eq!(seen, [vec![2]], "Piccolo alone in the battle");
    let lost = run.party();
    assert_eq!(
        (&lost.1, lost.2),
        (&before.1, before.2),
        "the party is back before the Game Over screen"
    );
    assert_eq!(lost.0[..0x40], before.0[..0x40], "Goku and Gohan as they were");
    // The screen's drawing, then a button (the story fix) to the title: the chapter goes past it into its save.
    run.wait(1_000);
    let mut title = false;
    for frame in 0..900 {
        let a = frame < 8;
        run.step(Joypad { a, ..Joypad::default() });
        title |= run.mode() == TITLE;
        if title {
            break;
        }
    }
    assert!(title, "the boot (mode {:#04x})", run.mode());
    // What the boot left in the party records is not the test's: the way past the title loads the save.
    run.machine.write_wram(PARTY, &[0; 0x120]).unwrap();
    run.reach_the_map();
    let after = run.party();
    assert_eq!((&after.1, after.2), (&before.1, before.2), "Goku, Gohan and Piccolo");
    assert_eq!(after.0, before.0, "their records as the chapter's save keeps them");
}

/// Review focus 3: with 24 entries the gift shows the game's message and gives nothing; with room it is added by the
/// game's own routine.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn item_give_adds_an_item_or_says_the_list_is_full() {
    let mut run = Run::start();
    let count = run.byte(ITEM_COUNT);
    run.start_scene(GIFT);
    assert!(run.mash_until(600, &mut Vec::new(), |run| run.flag(GIVEN_FLAG)));
    run.wait(60);
    assert_eq!(run.byte(ITEM_COUNT), count + 1);
    assert_eq!(run.byte(ITEM_LIST + 2 * u32::from(count)), 5);
    assert_eq!(run.byte(SCENE_STATE), 0);

    let mut run = Run::start();
    let full: Vec<u8> = (0..24).flat_map(|_| [1, 0]).collect();
    run.machine.write_wram(ITEM_LIST, &full).unwrap();
    run.machine.write_wram(ITEM_COUNT, &[24]).unwrap();
    run.start_scene(GIFT);
    // Without a press the message stays and the scene waits.
    run.wait(300);
    assert_eq!(run.byte(MESSAGE_STATE) & 0x80, 0x80, "the message is up");
    assert_eq!(run.byte(MESSAGE_NUMBER), 0x53, "You can't carry any more.");
    assert!(!run.flag(GIVEN_FLAG));
    assert!(run.mash_until(600, &mut Vec::new(), |run| run.flag(GIVEN_FLAG)), "A closes it");
    run.wait(60);
    assert_eq!(run.byte(ITEM_COUNT), 24);
    assert_eq!(run.bytes(ITEM_LIST, 48), full, "no entry is lost");
    assert_eq!(run.byte(SCENE_STATE), 0);
}

/// A gift asked for with `item.room`: with a full list the game says so and the gift's flag stays clear; once an
/// entry is free the same scene gives it.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn item_room_keeps_the_gift_until_an_entry_is_free() {
    let mut run = Run::start();
    let full: Vec<u8> = (0..24).flat_map(|_| [1, 0]).collect();
    run.machine.write_wram(ITEM_LIST, &full).unwrap();
    run.machine.write_wram(ITEM_COUNT, &[24]).unwrap();
    run.start_scene(ITEM_ROOM);
    run.wait(300);
    assert_eq!(run.byte(MESSAGE_NUMBER), 0x53, "You can't carry any more.");
    assert!(run.mash_until(600, &mut Vec::new(), |run| run.flag(PAST_FLAG)), "the label");
    run.wait(60);
    assert!(!run.flag(GIVEN_FLAG));
    assert_eq!((run.byte(ITEM_COUNT), run.byte(SCENE_STATE)), (24, 0));

    run.machine.write_wram(ITEM_COUNT, &[23]).unwrap();
    run.start_scene(ITEM_ROOM);
    assert!(run.mash_until(600, &mut Vec::new(), |run| run.flag(GIVEN_FLAG)));
    run.wait(60);
    assert_eq!((run.byte(ITEM_COUNT), run.byte(ITEM_LIST + 46)), (24, 5));
}

/// `item.take` takes one entry of the object out of the game's item list; the others close up.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn item_take_removes_the_object_from_the_item_list() {
    let mut run = Run::start();
    run.machine.write_wram(ITEM_LIST, &[1, 0x88, 5, 0x28, 2, 0x88]).unwrap();
    run.machine.write_wram(ITEM_COUNT, &[3]).unwrap();
    run.start_scene(ITEM_TAKE);
    assert!(run.mash_until(600, &mut Vec::new(), |run| run.flag(GIVEN_FLAG)));
    run.wait(60);
    assert_eq!(run.byte(ITEM_COUNT), 2);
    assert_eq!(run.bytes(ITEM_LIST, 4), [1, 0x88, 2, 0x88]);
    assert_eq!(run.byte(SCENE_STATE), 0);
}

/// `chapter.end` goes to the title through the boot, and its marker is there for the frame that reports it.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn chapter_end_reports_the_end_and_goes_to_the_title() {
    let mut run = Run::start();
    run.start_scene(END);
    let mut reported = 0;
    let mut title = false;
    for _ in 0..1_800 {
        run.step(Joypad::default());
        // What the menu driver does with the events of a frame.
        for event in chapter_end_events(run.machine.wram()) {
            match event {
                HostEvent::Wram { address, bytes } => {
                    run.machine.write_wram(address, &bytes).unwrap();
                }
                HostEvent::App { tag, .. } => reported += usize::from(tag == CHAPTER_END_TAG),
            }
        }
        title |= run.mode() == TITLE;
        if title {
            break;
        }
    }
    assert_eq!(reported, 1, "once");
    assert!(title, "the title (mode {:#04x})", run.mode());
    // And from there back into the chapter's save, so the console is in a good state.
    run.reach_the_map();
    assert_eq!(run.party().1, [0, 1, 2]);
}

/// `chapter.complete` reports the end once and the party stays on the field: the scene goes on to its `end`.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn chapter_complete_reports_the_end_and_the_party_stays_on_the_field() {
    let mut run = Run::start();
    run.start_scene(COMPLETE);
    let mut reported = 0;
    for _ in 0..600 {
        run.step(Joypad::default());
        for event in chapter_end_events(run.machine.wram()) {
            match event {
                HostEvent::Wram { address, bytes } => {
                    run.machine.write_wram(address, &bytes).unwrap();
                }
                HostEvent::App { tag, .. } => reported += usize::from(tag == CHAPTER_ROAM_TAG),
            }
        }
    }
    assert_eq!(reported, 1, "once");
    assert!(run.flag(GIVEN_FLAG), "the scene went on");
    assert_eq!((run.mode(), run.byte(SCENE_STATE)), (0, 0), "on the field");
}

/// The end save of a chapter is made from the work RAM of the frame that reports the end, as the application does it: the
/// boot that follows has not cleared the party yet, so the save holds the party with the levels it has.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn chapter_end_makes_an_end_save_of_the_party_with_its_levels() {
    let mut run = Run::start();
    run.start_scene(END);
    let mut save = None;
    for _ in 0..1_800 {
        run.step(Joypad::default());
        for event in chapter_end_events(run.machine.wram()) {
            match event {
                HostEvent::Wram { address, bytes } => {
                    run.machine.write_wram(address, &bytes).unwrap();
                }
                HostEvent::App { tag, .. } if tag == CHAPTER_END_TAG => {
                    let levels: Vec<u8> =
                        (0..3).map(|slot| run.byte(PARTY + 0x20 * slot + 2)).collect();
                    save = Some((ssd_game::mods::chapter::end_save(run.machine.wram()), levels));
                }
                HostEvent::App { .. } => {}
            }
        }
        if save.is_some() {
            break;
        }
    }
    let (end, levels) = save.expect("the end is reported");
    let end = end.expect("a party in the work RAM of the frame");
    assert!(levels.iter().all(|&level| level > 1), "the party has its levels: {levels:?}");
    let file = SaveFile::from_bytes(&end.sram).unwrap();
    let slot = file.slot(0).unwrap();
    assert_eq!(slot.party(), [0, 1, 2]);
    for (id, level) in levels.iter().enumerate() {
        assert_eq!(slot.record(id as u8).unwrap().level(), *level, "character {id}");
    }
}

/// A chapter's session goes past the title into its save: the start of a fresh one, and the spot a later one was
/// saved at.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_chapter_starts_and_continues_with_no_input() {
    let run = Run::start();
    assert_eq!((run.leader(), run.party().1), ((1024, 768), vec![0, 1, 2]), "the chapter's start");

    let mut run = Run::power_on(Some("scenes"), |save| {
        let mut slot = save.slot(0).unwrap();
        slot.set_position(Position { x: 1040, y: 784 }, Position { x: 912, y: 664 });
        save.set_slot(0, &slot).unwrap();
    });
    run.reach_the_map();
    assert_eq!(run.leader(), (1040, 784), "the saved spot");
    run.wait(300);
    assert_eq!((run.mode(), run.leader()), (0, (1040, 784)), "and the party stays there");
}

/// A save in the second slot too: the original's slot list asks which one, with no New Game before it. A save in the
/// second slot alone is loaded at once.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_chapter_with_two_saves_asks_which_slot() {
    let second = |save: &mut SaveFile| {
        let mut slot = save.slot(0).unwrap();
        slot.set_position(Position { x: 1040, y: 784 }, Position { x: 912, y: 664 });
        save.set_slot(1, &slot).unwrap();
    };
    let mut run = Run::power_on(Some("scenes"), second);
    run.wait(TO_THE_MAP);
    assert_eq!(run.mode(), SLOT_LIST, "the list waits");
    let a = Joypad { a: true, ..Joypad::default() };
    run.press(Joypad { down: true, ..Joypad::default() }, 4);
    run.wait(30);
    run.press(a, 4);
    run.wait(200);
    run.press(a, 8);
    run.wait(600);
    assert_eq!((run.mode(), run.leader()), (0, (1040, 784)), "slot 2's spot");

    let mut run = Run::power_on(Some("scenes"), |save| {
        second(save);
        let mut bytes = save.as_bytes().to_vec();
        // Slot 1 and its backup copy lose their marks: the boot reads it as empty.
        for base in [ssd_save::SLOT_BASES[0], ssd_save::SLOT_BASES[0] + ssd_save::BACKUP_OFFSET] {
            bytes[base + ssd_save::MARK_OFFSET..][..ssd_save::MARK.len()].fill(0);
        }
        *save = SaveFile::from_bytes(&bytes).unwrap();
    });
    run.reach_the_map();
    assert_eq!(run.leader(), (1040, 784), "the only save, in slot 2");
}

/// The main story, on the same packs and with a save in the cartridge, stays on its title.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_main_story_still_shows_its_title() {
    let mut run = Run::power_on(None, |_| {});
    run.wait(ON_THE_TITLE);
    assert_eq!(run.mode(), TITLE);
}

/// Runs the story scene `id` until one of its two ways on is taken, never through a Game Over. Returns the party at the
/// battle's first frame.
fn fight_story(run: &mut Run, id: u8) -> Vec<u8> {
    run.start_scene(id);
    let mut seen = Vec::new();
    assert!(run.mash_until(2_000, &mut seen, |run| run.mode() & 0x7F == BATTLE), "the battle");
    let first = run.bytes(PARTY, 0x120);
    let over = run.mash_until(40_000, &mut seen, |run| {
        run.flag(WON_FLAG) || run.flag(PAST_FLAG) || run.mode() == GAME_OVER
    });
    assert!(over && run.mode() != GAME_OVER, "the story goes on (mode {:#04x})", run.mode());
    run.wait(300);
    assert_eq!((run.mode(), run.byte(MAP_ID), run.byte(SCENE_STATE)), (0, 5, 0), "on the map");
    first
}

/// Every one of the party's three stands with full HP and KI.
fn assert_rested(run: &Run) {
    let (records, order, count) = run.party();
    assert_eq!((order, count), (vec![0, 1, 2], 3));
    for slot in 0..3 {
        let record = &records[0x20 * slot..0x20 * (slot + 1)];
        assert_eq!(record[0] & 0xC0, 0xC0, "slot {slot} stands");
        assert_eq!(record[3..7], record[0x0A..0x0E], "slot {slot}: full HP and KI");
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_lost_story_battle_goes_on_to_its_label_with_the_party_restored() {
    let mut run = Run::start();
    fight_story(&mut run, STORY_LOST);
    assert!(run.flag(PAST_FLAG) && !run.flag(WON_FLAG), "the lost label");
    assert_rested(&run);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_won_story_battle_takes_its_won_label() {
    let mut run = Run::start();
    let exp = run.exp(PICCOLO);
    fight_story(&mut run, STORY_WON);
    assert!(run.flag(WON_FLAG) && !run.flag(PAST_FLAG), "the won label");
    assert!(run.exp(PICCOLO) > exp);
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn hold_ends_a_story_battle_as_lost_with_everyone_still_standing() {
    let mut run = Run::start();
    fight_story(&mut run, HELD);
    assert!(run.flag(PAST_FLAG) && !run.flag(WON_FLAG), "the lost label");
    assert_rested(&run);
    // The enemy is still there: the fight ended on the rounds.
    assert_eq!(run.byte(0x7E_0E00) & 0x40, 0x40, "the partner stands");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn until_ends_a_story_battle_as_won_with_the_enemy_still_standing() {
    let mut run = Run::start();
    fight_story(&mut run, BROUGHT_DOWN);
    assert!(run.flag(WON_FLAG) && !run.flag(PAST_FLAG), "the won label");
    assert_eq!(run.byte(0x7E_0E00) & 0x40, 0x40, "the partner stands");
}

/// The EXP of an enemy that fell in a fight that is then lost is paid to the three.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_lost_story_battle_pays_the_exp_of_the_fight() {
    let mut run = Run::start();
    let before: Vec<u32> = (0..3).map(|slot| run.exp(PARTY + 0x20 * slot)).collect();
    fight_story(&mut run, HELD_WITH_EXP);
    assert!(run.flag(PAST_FLAG), "the lost label");
    for (slot, &exp) in before.iter().enumerate() {
        assert_eq!(run.exp(PARTY + 0x20 * slot as u32), exp + 5, "slot {slot}");
    }
    assert_rested(&run);
}

/// A scene still in the real game: the dispatch of a command that waits runs each frame, so the still fades in and pans
/// while the scene waits, `still.off` fades it out, and the scene's `end` takes away the one left on screen.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_still_fades_and_pans_while_the_scene_waits_and_goes_with_it() {
    use ssd_mod::still::{FADE_FRAMES, Pan, STATE, STATE_LEN, State};
    let mut run = Run::start();
    let still = |run: &Run| State::from_bytes(&run.bytes(STATE, STATE_LEN));
    assert_eq!(still(&run), None);
    run.start_scene(STILL);
    run.wait(60);
    let shown = still(&run).expect("a still on screen");
    assert_eq!((shown.id, shown.pan, shown.level), (1, Pan::Right, FADE_FRAMES));
    // A frame of the pan for each frame of the wait.
    run.wait(20);
    assert_eq!(still(&run).map(|state| state.age), Some(shown.age + 20));
    assert!(!run.flag(WON_FLAG));
    // Past `still.off` and its 30 frames.
    run.wait(60);
    assert!(run.flag(WON_FLAG) && !run.flag(PAST_FLAG));
    assert_eq!(still(&run), None, "faded out");
    run.wait(90);
    assert!(run.flag(PAST_FLAG));
    assert_eq!(still(&run).map(|state| state.pan), Some(Pan::None));
    run.wait(120);
    assert_eq!((run.byte(SCENE_STATE), still(&run)), (0, None), "gone with the scene");
}

/// Piccolo's fusion: the scene gives his record the pack unit and its stats, he keeps his level and EXP and his share of
/// HP, and the save made afterwards has the unit and the stats.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_fusion_gives_piccolo_the_pack_unit_and_keeps_his_level_and_share() {
    let mut run = Run::start();
    let max = u16::from_le_bytes(run.bytes(PICCOLO + 0x0A, 2).try_into().unwrap());
    let half = max / 2;
    run.machine.write_wram(PICCOLO + 3, &half.to_le_bytes()).unwrap();
    let before = run.bytes(PICCOLO, 0x20);
    let (level, exp) = (before[2], run.exp(PICCOLO));
    assert_ne!(before[1], FUSED);
    run.start_scene(FUSION);
    assert!(run.mash_until(600, &mut Vec::new(), |run| run.flag(GIVEN_FLAG)));
    run.wait(60);
    let after = run.bytes(PICCOLO, 0x20);
    assert_eq!(after[1], FUSED, "the pack unit");
    assert_eq!((after[2], run.exp(PICCOLO)), (level, exp), "his level and EXP");
    // The row is level 1 with 900 HP: at his level it is 900 * (level + 5) / 6, and never less than he had.
    let new_max = (900 * (u32::from(level) + 5) / 6).max(u32::from(max)) as u16;
    assert_eq!(u16::from_le_bytes([after[0x0A], after[0x0B]]), new_max, "the maximum HP");
    assert!(new_max > max, "a jump in power");
    let hp = u16::from_le_bytes([after[3], after[4]]);
    let share =
        ((u32::from(half) * u32::from(new_max) + u32::from(max) / 2) / u32::from(max)) as u16;
    assert_eq!(hp, share, "his share of HP");
    let bp = |record: &[u8]| u32::from_le_bytes([record[7], record[8], record[9], 0]);
    assert!(bp(&after) > bp(&before), "the BP rose: {} then {}", bp(&before), bp(&after));
    assert_eq!(run.byte(PICCOLO + 0x1C), 2);
    // A save made now keeps him fused.
    let end = ssd_game::mods::chapter::end_save(run.machine.wram()).expect("a party");
    let file = SaveFile::from_bytes(&end.sram).unwrap();
    let saved = file.slot(0).unwrap().record(2).unwrap();
    assert_eq!((saved.unit_id(), saved.level(), saved.max_hp()), (FUSED, level, new_max));
    assert_eq!(saved.exp(), exp);
}
