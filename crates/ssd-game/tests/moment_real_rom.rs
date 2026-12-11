//! The party of the moment and the guests (`docs/mods/scenes.md`, "The party of the moment" and "Guests") on the real game,
//! played with a player's input: a session of "Perfect Cell" (`examples/story-trunks`) whose test scenes put the party aside
//! for Piccolo alone, who walks the countryside (map 71), wins a random battle, saves with the game's own Save and is loaded
//! again with the save's mod state; then the party comes back with what Piccolo gained. Android 16, who is not a member,
//! fights a battle alone as the party of the moment, and one as a guest of `battle.with` beside a unit that is nobody's
//! (`battle.guest`).
//!
//! The test session: the chapter starts on the countryside (the map is given to the chapter's scope), and the enemies are
//! not scaled (`enemy_scaling` left out), so that the fights are short. The scenes are started as the game's triggers start
//! one. With `SSD_FRAMES=<dir>` the Enhanced picture of the play is written to `<dir>/t6/` (`look`); the data the HD menus
//! draw (the Status screen's members) is checked on the way.
//!
//! Needs the game's ROM: `SSD_ROM_PATH=... cargo test -p ssd-game --release --test moment_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_game::menu::MenuProbe;
use ssd_game::mods::state;
use ssd_menus::mods_state::{ModState, ModsSidecar};
use ssd_mod::SceneEntry;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
};
use std::path::PathBuf;

mod look;

const GAME_MODE: usize = 0x24;
/// The frame the mod state is bound (the title is gone by, the save not read yet), and the frame the field is up.
const STATE_AT: u32 = 700;
const BOOTED: u32 = 1500;
const BATTLE: u8 = 0x02;
const GAME_OVER: u8 = 0x0D;
const FIELD_STATE: usize = 0x25;
const MAP_ID: usize = 0x01A0;
const SCENE_ID: u32 = 0x7E_01D8;
const SCENE_STATE: u32 = 0x7E_1648;
const PARTY: u32 = 0x7E_0B00;
const PARTY_ORDER: u32 = 0x7E_0190;
const PARTY_COUNT: u32 = 0x7E_01BB;
const ROSTER: u32 = 0x7E_2800;
/// The game's own buffer of a record displaced by its temporary fighters (`03:BCD8`), after the twelve roster records: a
/// guest's record is never put there.
const DISPLACED: u32 = 0x7E_2980;

const COUNTRYSIDE: u8 = 71;
const START: (u16, u16) = (136, 488);
const PICCOLO: u8 = 2;
const SIXTEEN: u8 = 8;
const SIXTEEN_UNIT: u8 = 125;
const FUSED_PICCOLO: u8 = 121;
/// The guest of `battle.guest`: the unit of the pack's Trunks, here nobody's.
const GUEST_UNIT: u8 = 105;
const GUEST_CHARACTER: u8 = 13;
/// A guard robot alone (`androids-tables.toml`).
const ROBOT_GROUP: u8 = 135;
/// The party of the chapter's start.
const PARTY_AT_START: [u8; 7] = [1, 2, 3, 4, 5, 0, 9];

/// The test scenes and the extended flags of their outcomes.
const ALONE: u8 = 200;
const BACK: u8 = 201;
const SIXTEEN_ALONE: u8 = 202;
const GUESTS: u8 = 203;
const WON_ALONE: u16 = 150;
const WON_TOGETHER: u16 = 152;

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let rom = ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

fn pack_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/story-trunks")
}

/// The story pack with the test session's changes (see the module documentation).
fn pack() -> ssd_mod::Pack {
    let mut pack = ssd_mod::Pack::open(&pack_dir()).expect("the pack opens");
    for map in &mut pack.manifest.map {
        if map.id == COUNTRYSIDE {
            map.chapters.push("cell".to_owned());
        }
    }
    pack.manifest.feature.retain(|feature| feature.name != "enemy_scaling");
    let scenes = [
        (ALONE, "scene alone:\n    unit.fuse 2, 121\n    party.set 2\n    end\n".to_owned()),
        (BACK, "scene back:\n    party.back\n    end\n".to_owned()),
        (
            SIXTEEN_ALONE,
            format!(
                "scene sixteen:\n    party.set 8\n    battle.lose {ROBOT_GROUP}, $00, won, lost\nwon:\n    \
                 flagx.set {WON_ALONE}\n    party.back\n    end\nlost:\n    party.back\n    end\n"
            ),
        ),
        (
            GUESTS,
            format!(
                "scene guests:\n    battle.guest {GUEST_UNIT}\n    battle.with.lose 1 8, {ROBOT_GROUP}, won, lost\n\
                 won:\n    flagx.set {WON_TOGETHER}\n    end\nlost:\n    end\n"
            ),
        ),
    ];
    for (id, text) in scenes {
        let file = format!("scenes/test-{id}.scene");
        pack.files.insert(file.clone(), text.into_bytes());
        pack.manifest.scene.push(SceneEntry {
            id: u16::from(id),
            file,
            chapters: vec!["cell".to_owned()],
        });
    }
    pack
}

/// What a cartridge and its sidecar hold.
#[derive(Clone)]
struct Saved {
    sram: Vec<u8>,
    state: Option<ModState>,
}

struct Session {
    rom: Vec<u8>,
    image: Vec<u8>,
    labels: ssd_menus::Labels,
}

impl Session {
    fn new() -> (Self, Saved) {
        let rom = rom();
        let packs = [pack()];
        let options =
            ssd_mod::CheckOptions { chapter: Some("cell".to_owned()), ..Default::default() };
        ssd_mod::check_set(&rom, &packs, options).expect("the test session is accepted");
        let image = ssd_mod::build(&rom, &packs, Some("cell")).unwrap().bytes;
        let chapters = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap();
        let mut chapter = chapters.into_iter().find(|c| c.id == "cell").unwrap();
        chapter.map = COUNTRYSIDE;
        (chapter.leader.x, chapter.leader.y) = START;
        (chapter.follower.x, chapter.follower.y) = (START.0 - 128, START.1 - 120);
        let objects = ssd_mod::pack_objects(&packs, Some("cell")).unwrap();
        let game = Game::from_rom(&rom)
            .unwrap()
            .with_image(&image)
            .with_objects(objects.iter().map(|o| (o.row.id, o.row.attributes)));
        let made = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap();
        let sram = made.save.as_bytes().to_vec();
        let at = ssd_save::SLOT_BASES[0] + ssd_save::CHECKSUM_OFFSET;
        let sum = u16::from_le_bytes([sram[at], sram[at + 1]]);
        let state = made
            .sidecar()
            .and_then(|bytes| ModsSidecar::from_bytes(&bytes).unwrap().entry_for(0, sum).cloned());
        let catalogue = ssd_catalogue::Catalogue::from_rom(&rom).unwrap();
        let labels = ssd_catalogue::menus::labels(&catalogue);
        (Self { rom, image, labels }, Saved { sram, state })
    }

    /// Power on with the cartridge: the chapter's Continue, with no input, and the sidecar's state bound as the menu driver
    /// binds it when the save is loaded (the markers cleared, then the save's state), until the field is up.
    fn power_on(&self, saved: &Saved, name: &str) -> Run {
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), saved.sram.clone());
        let mut machine = Machine::with_image(
            self.image.clone(),
            ssd_rom::crc32(&self.rom),
            Box::new(saves),
            DEFAULT_WRAM_SEED,
        )
        .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        ssd_game::cheats::install(&mut table);
        machine.set_hook_table(Some(table));
        let built = ssd_mod::build(&self.rom, &[pack()], Some("cell")).unwrap();
        let look = look::Look::from_env(name, &self.rom, &built, &pack_dir());
        machine.set_line_log(look.is_some());
        let mut run = Run { machine, look };
        run.wait(STATE_AT);
        let mut events = state::clear_events(run.machine.wram());
        if let Some(state) = &saved.state {
            events.extend(state::apply_events(state));
        }
        for event in events {
            if let HostEvent::Wram { address, bytes } = event {
                run.machine.write_wram(address, &bytes).unwrap();
            }
        }
        run.wait(BOOTED - STATE_AT);
        assert_eq!((run.mode(), run.byte_at(MAP_ID)), (0, COUNTRYSIDE), "on the field");
        run
    }
}

struct Run {
    machine: Machine,
    look: Option<look::Look>,
}

impl Run {
    fn step(&mut self, pad: Joypad) {
        self.machine.run_frame(pad, &mut NullAudio).unwrap();
        if let Some(look) = self.look.as_mut() {
            look.after_frame(&self.machine);
        }
    }

    fn wait(&mut self, frames: u32) {
        for _ in 0..frames {
            self.step(Joypad::default());
        }
    }

    fn byte_at(&self, at: usize) -> u8 {
        self.machine.wram()[at]
    }

    fn byte(&self, address: u32) -> u8 {
        self.byte_at((address - 0x7E_0000) as usize)
    }

    fn mode(&self) -> u8 {
        self.byte_at(GAME_MODE) & 0x7F
    }

    fn order(&self) -> Vec<u8> {
        (0..u32::from(self.byte(PARTY_COUNT))).map(|k| self.byte(PARTY_ORDER + k)).collect()
    }

    fn record(&self, at: u32) -> Vec<u8> {
        (0..0x20).map(|k| self.byte(at + k)).collect()
    }

    /// The party record of `character`.
    fn member(&self, character: u8) -> Vec<u8> {
        (0..9)
            .map(|slot| self.record(PARTY + 0x20 * slot))
            .find(|record| record[0] >= 0xC0 && record[0x1C] == character)
            .unwrap_or_else(|| {
                panic!("character {character} is not in the party: {:?}", self.order())
            })
    }

    fn roster(&self, character: u8) -> Vec<u8> {
        self.record(ROSTER + 0x20 * u32::from(character))
    }

    /// The EXP of a record, its 24 bits and the high byte of the wide levels.
    fn exp(&self, record: &[u8]) -> u64 {
        let high = state::exp_high_in(self.machine.wram(), record[0x1C]);
        u64::from(u32::from_le_bytes([record[0x0F], record[0x10], record[0x11], 0]))
            | u64::from(high) << 24
    }

    fn aside(&self) -> Vec<u8> {
        let wram = self.machine.wram();
        if !state::moment_live(wram) {
            return Vec::new();
        }
        (0..9).map(|k| self.byte(state::ASIDE_PARTY_AT + k)).take_while(|&id| id != 0xFF).collect()
    }

    fn flagx(&self, flag: u16) -> bool {
        let at = state::FLAGS + u32::from(flag / 8);
        state::flags_live(self.machine.wram()) && self.byte(at) & (1 << (flag % 8)) != 0
    }

    /// Starts scene `id` as the game's triggers start one, and plays it to its end with A pressed now and then, fighting
    /// its battles. The party of each battle, seen on its first frame, is returned.
    fn scene(&mut self, id: u8) -> Vec<Vec<Vec<u8>>> {
        self.machine.write_wram(SCENE_ID, &[id]).unwrap();
        self.machine.write_wram(SCENE_STATE, &[0x80]).unwrap();
        let mut battles = Vec::new();
        let mut in_battle = false;
        for frame in 0..40_000 {
            if frame > 4 && self.byte(SCENE_STATE) == 0 && self.mode() == 0 {
                self.wait(60);
                return battles;
            }
            assert_ne!(self.mode(), GAME_OVER, "scene {id}: no Game Over");
            if self.mode() == BATTLE && !in_battle {
                let fighters = (0..9)
                    .map(|slot| self.record(PARTY + 0x20 * slot))
                    .filter(|record| record[0] != 0)
                    .collect();
                battles.push(fighters);
            }
            in_battle = self.mode() == BATTLE;
            self.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        }
        panic!("scene {id} does not end (mode {:#04x})", self.mode());
    }

    /// Waits until the field takes the player's input (`field_state` 0), as after a battle's return.
    fn free(&mut self) {
        for _ in 0..3_000 {
            if self.mode() == 0 && self.byte_at(FIELD_STATE) == 0 {
                self.wait(30);
                return;
            }
            self.step(Joypad::default());
        }
        panic!("the field is not free (state {:#04x})", self.byte_at(FIELD_STATE));
    }

    fn tap(&mut self, pad: Joypad, then: u32) {
        for _ in 0..4 {
            self.step(pad);
        }
        self.wait(then);
    }

    /// Walks to and fro on the countryside until a random battle starts, then fights it with A pressed now and then
    /// until the field is back. The fighters of the battle on its first frame.
    fn random_battle(&mut self) -> Vec<Vec<u8>> {
        let mut walked = 0;
        while self.mode() != BATTLE {
            let pad = match walked / 40 % 2 {
                0 => Joypad { right: true, ..Joypad::default() },
                _ => Joypad { left: true, ..Joypad::default() },
            };
            self.step(pad);
            walked += 1;
            assert!(walked < 40_000, "a random battle on the countryside");
        }
        let fighters =
            (0..9).map(|slot| self.record(PARTY + 0x20 * slot)).filter(|r| r[0] != 0).collect();
        for frame in 0..30_000 {
            if self.mode() == 0 && self.byte(SCENE_STATE) == 0 {
                self.wait(60);
                return fighters;
            }
            assert_ne!(self.mode(), GAME_OVER, "the random battle is won");
            self.step(Joypad { a: frame % 32 < 4, ..Joypad::default() });
        }
        panic!("the random battle does not end");
    }

    /// The game's own Save, from the field to the first slot: the command menu, Menu, Save, Yes, the slot. The state is
    /// captured as the menu driver captures it for the sidecar.
    fn save(&mut self) -> Saved {
        let a = Joypad { a: true, ..Joypad::default() };
        let b = Joypad { b: true, ..Joypad::default() };
        let down = Joypad { down: true, ..Joypad::default() };
        let before = self.machine.sram().expect("a cartridge").to_vec();
        self.free();
        self.tap(a, 120);
        for _ in 0..4 {
            self.tap(down, 30);
        }
        self.tap(a, 120);
        for _ in 0..4 {
            self.tap(down, 30);
        }
        self.tap(a, 120);
        self.tap(a, 120);
        self.tap(a, 200);
        let sram = self.machine.sram().unwrap().to_vec();
        assert!(sram != before, "the game saved (mode {:#04x})", self.mode());
        let state = Some(state::capture(self.machine.wram())).filter(|s| !s.is_empty());
        for _ in 0..3 {
            self.tap(a, 60);
            self.tap(b, 60);
        }
        Saved { sram, state }
    }

    fn finish(&self) {
        if let Some(look) = &self.look {
            look.finish();
        }
    }
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn piccolo_alone_walks_fights_saves_and_loads_and_the_party_comes_back_with_his_gains() {
    let (session, fresh) = Session::new();
    let mut run = session.power_on(&fresh, "t6");
    assert_eq!(run.order(), PARTY_AT_START);
    let before: Vec<Vec<u8>> = PARTY_AT_START.iter().map(|&id| run.member(id)).collect();

    // Piccolo alone: the party aside whole, the leader and the HD Status screen his alone.
    assert_eq!(run.scene(ALONE), Vec::<Vec<Vec<u8>>>::new());
    assert_eq!(run.order(), [PICCOLO]);
    assert_eq!(run.aside(), PARTY_AT_START);
    let piccolo = run.member(PICCOLO);
    assert_eq!(piccolo[1], FUSED_PICCOLO, "one with Kami, as the scene made him");
    let status = MenuProbe::new(run.machine.wram(), &session.labels).status_view(0);
    assert_eq!(status.members.len(), 1, "the HD Status screen lists Piccolo alone");
    assert_eq!(status.members[0].level, u16::from(piccolo[2]));

    // A random battle of the countryside, fought by Piccolo alone.
    let fighters = run.random_battle();
    assert_eq!(fighters.len(), 1, "Piccolo alone fights: {fighters:?}");
    assert_eq!((fighters[0][0x1C], fighters[0][1]), (PICCOLO, FUSED_PICCOLO));
    let gained = run.member(PICCOLO);
    assert!(run.exp(&gained) > run.exp(&piccolo), "the battle gave him EXP");
    assert_eq!(run.order(), [PICCOLO], "still alone after the battle");

    // Save and load: the party of the moment and the party aside come back with the save.
    let saved = run.save();
    let kept = saved.state.as_ref().and_then(|state| state.party.clone());
    assert_eq!(
        kept.as_deref().map(|ids| &ids[..7]),
        Some(&PARTY_AT_START[..]),
        "the sidecar keeps it"
    );
    run.finish();
    let mut run = session.power_on(&saved, "t6-loaded");
    assert_eq!(run.order(), [PICCOLO]);
    assert_eq!(run.aside(), PARTY_AT_START);
    assert_eq!(run.member(PICCOLO), gained, "as he was saved");

    // The party comes back, Piccolo with what he gained, the others as they were.
    run.scene(BACK);
    assert_eq!(run.order(), PARTY_AT_START);
    assert_eq!(run.aside(), Vec::<u8>::new());
    assert_eq!(run.member(PICCOLO), gained);
    for (k, &id) in PARTY_AT_START.iter().enumerate() {
        if id != PICCOLO {
            assert_eq!(run.member(id), before[k], "character {id} as he was");
        }
    }
    let status = MenuProbe::new(run.machine.wram(), &session.labels).status_view(0);
    assert_eq!(status.members.len(), PARTY_AT_START.len(), "the HD Status screen lists the party");

    // 16, no member, alone as the party of the moment; then as a guest of `battle.with`, with a unit that is nobody's.
    let sixteen = run.roster(SIXTEEN);
    assert_eq!((sixteen[1], sixteen[0x1C]), (SIXTEEN_UNIT, SIXTEEN), "16 waits in the roster");
    let displaced: Vec<u8> = run.record(DISPLACED);
    let battles = run.scene(SIXTEEN_ALONE);
    assert_eq!(battles.len(), 1);
    let fought: Vec<(u8, u8)> = battles[0].iter().map(|r| (r[0x1C], r[1])).collect();
    assert_eq!(fought, [(SIXTEEN, SIXTEEN_UNIT)], "16 alone");
    assert!(run.flagx(WON_ALONE), "16 won");
    assert_eq!(run.order(), PARTY_AT_START, "the party is back");
    let after_alone = run.roster(SIXTEEN);
    assert!(run.exp(&after_alone) > run.exp(&sixteen), "16 keeps his EXP in his record");

    let gohan = run.member(1)[1];
    let battles = run.scene(GUESTS);
    assert_eq!(battles.len(), 1);
    let fought: Vec<(u8, u8)> = battles[0].iter().map(|r| (r[0x1C], r[1])).collect();
    assert_eq!(fought, [(1, gohan), (SIXTEEN, SIXTEEN_UNIT), (GUEST_CHARACTER, GUEST_UNIT)]);
    assert!(run.flagx(WON_TOGETHER), "won together");
    assert_eq!(run.order(), PARTY_AT_START, "the guest is gone");
    assert!(run.exp(&run.roster(SIXTEEN)) > run.exp(&after_alone), "16 gained again");
    assert_eq!(run.record(DISPLACED), displaced, "no record of the guest is kept");
    run.finish();
}
