//! The chapter commands of the scene language against the real game (`mods::scene_ext`): a test chapter starts from its
//! own save with no input (`mods::chapter` goes past the title), and a scene of its pack runs `battle.with`, `item.give`
//! or `chapter.end`. A battle of chosen fighters is fought by the game, won and lost; after the loss the chapter's save
//! is loaded again, with the full party. And the way past the title itself: a chapter's start and its saved spot, the
//! original's slot list with two saves, and the main story's title.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test scene_commands_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_game::mods::chapter::{CHAPTER_END_TAG, chapter_end_events};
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

/// The files of the test pack: a chapter on map 5 with Goku, Gohan and Piccolo, two groups of its own, and the scenes.
fn pack_files(rom: &[u8]) -> Vec<(String, String)> {
    let manifest = format!(
        "[pack]\nid = \"test.scenes\"\nname = \"Scenes\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
         [[tables]]\nfile = \"tables.toml\"\n\n[[chapters]]\nfile = \"chapters.toml\"\n\n\
         [[scene]]\nid = {WON}\nfile = \"won.scene\"\n[[scene]]\nid = {LOST}\nfile = \"lost.scene\"\n\
         [[scene]]\nid = {GIFT}\nfile = \"gift.scene\"\n[[scene]]\nid = {END}\nfile = \"end.scene\"\n\
         [[scene]]\nid = {JOIN}\nfile = \"join.scene\"\n[[scene]]\nid = {PLAIN}\nfile = \"plain.scene\"\n\
         [[scene]]\nid = {FLEEABLE}\nfile = \"fleeable.scene\"\n",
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
        "{}{}[[group]]\nid = {WEAK}\nunits = [105]\n\n[[group]]\nid = {STRONG}\nunits = [106, 106, 106]\n",
        unit(105, "Weakling", 1, 1000),
        unit(106, "Giant", 60000, 16_000_000)
    );
    let chapters =
        "[[chapter]]\nid = \"scenes\"\nname = \"Scenes\"\nmap = 5\nleader = [1024, 768]\n\
                    follower = [896, 648]\nparty = [{ character = 0, level = 20 }, \
                    { character = 1, level = 18 }, { character = 2, level = 19 }]\nroster = [3]\n"
            .to_owned();
    vec![
        ("pack.toml".to_owned(), manifest),
        ("tables.toml".to_owned(), tables),
        ("chapters.toml".to_owned(), chapters),
        ("won.scene".to_owned(), fight("2", WEAK)),
        ("lost.scene".to_owned(), fight("2", STRONG)),
        (
            "gift.scene".to_owned(),
            format!("scene gift:\n    item.give 5\n    setflag {GIVEN_FLAG}\n    end\n"),
        ),
        ("end.scene".to_owned(), "scene over:\n    chapter.end\n".to_owned()),
        ("plain.scene".to_owned(), plain("battle", WEAK)),
        ("fleeable.scene".to_owned(), plain("battle.fleeable", STRONG)),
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
