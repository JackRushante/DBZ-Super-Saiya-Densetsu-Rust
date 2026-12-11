//! What the chapter play tests look at (`docs/mods/writing-a-chapter.md`, "Looking at the play test"): with
//! `SSD_FRAMES=<dir>` the Enhanced picture of the play, at 744 x 478 (the 16:9 view at scale 2), is written every two
//! seconds of walking and at every event, each with a JSON sidecar, and the exact checks of [`checks`] are made on it.
//!
//! Environment: `SSD_FRAMES` (the folder; the chapter's frames go to `<dir>/<chapter>/`), `SSD_FRAMES_EVERY` (frames of
//! walking between two captures, 120), `SSD_HD_PACK` (the converted HD pack; without it the newest one of the data
//! folder's cache, as the game's).

#![allow(dead_code)]

pub mod checks;

use ssd_game::mods::state;
use ssd_hd::pack::{Overlay, Pack};
use ssd_hd::world::{WideHd, WideRun};
use ssd_hd::{Font, HdOptions, Look as Style, Stills};
use ssd_oracle::{FrameLog, Machine};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Write as _;
use std::path::PathBuf;
use std::sync::Arc;

/// Pixels of the picture per game pixel.
pub const SCALE: u32 = 2;

const GAME_MODE: usize = 0x24;
const BATTLE_PHASE: usize = 0xAB;
const MAP_ID: usize = 0x1A0;
const LEADER: usize = 0x1A2;
const CAMERA: usize = 0x33;
const FLYING: usize = 0x1BC;
const SCENE_ID: usize = 0x1D8;
const SCENE_STATE: usize = 0x1648;
const MESSAGE_STATE: usize = 0x71B;
const MESSAGE_NUMBER: usize = 0x72C;
const MESSAGE_STRING: usize = 0x723;
const MESSAGE_OFFSET: usize = 0x71D;
const MESSAGE_LINE: usize = 0x71E;
const MESSAGE_CELL: usize = 0x71F;
const MESSAGE_TABLE: usize = 0x733;
const FACE: usize = 0xD01;
const SHOP_MODE: usize = 0x7AF;
const SHOP_STEP: usize = 0x7B0;
const BATTLE_GROUP: usize = 0xEA3;
const ESCAPE: usize = 0xEA2;
/// The map object table: 32 entries of 6 bytes, the world position at 2 and 4.
const OBJECTS: usize = 0x1000;
const TITLE: u8 = 0x87;
const COMMAND_PHASE: u8 = 19;
/// The gravity trial's bytes in the mod state block (`mods::gravity`): the marker, then the phase (1: the selector).
const TRIAL: u32 = state::BLOCK + 0xC0;

/// The frames a page of text must stay as it is before it counts as written.
const WRITTEN: u32 = 10;
/// The attack animations captured of one battle.
const ANIMATIONS_A_BATTLE: u32 = 10;

fn offset(bus: u32) -> usize {
    (bus - 0x7E_0000) as usize
}

fn word(wram: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([wram[at], wram[at + 1]])
}

/// Whether a line of the frame is drawn in blocks (the mosaic of the game's transitions).
fn mosaic(log: &FrameLog) -> bool {
    log.entries.iter().any(|e| e.regs.mosaic_size > 0 && e.regs.mosaic_bg.contains(&true))
}

/// Whether the frame shows a settled screen: not forced blank, not faded, not in blocks.
fn visible(log: Option<&FrameLog>) -> bool {
    log.is_some_and(|log| {
        log.entries.iter().any(|e| !e.regs.forced_blanking && e.regs.brightness >= 12)
            && !mosaic(log)
    })
}

/// Whether the frame is at full brightness all over (the checks against the art need it).
fn bright(log: &FrameLog) -> bool {
    !mosaic(log) && log.entries.iter().all(|e| !e.regs.forced_blanking && e.regs.brightness == 15)
}

fn in_battle(mode: u8) -> bool {
    matches!(mode & 0x7F, 0x02 | 0x04 | 0x0C)
}

/// Filming a play: with `SSD_FILM_EVERY=<n>` and `SSD_PLAY_STATES=<dir>`, the machine's state every `n` frames, as
/// `film@<frame>.state`, so that a moment can be drawn again (`xtask shots --state-in`).
pub fn film(machine: &Machine) {
    static FILM: std::sync::OnceLock<Option<(u64, PathBuf)>> = std::sync::OnceLock::new();
    let film = FILM.get_or_init(|| {
        let every = std::env::var("SSD_FILM_EVERY").ok()?.parse().ok()?;
        let dir = PathBuf::from(std::env::var_os("SSD_PLAY_STATES")?);
        std::fs::create_dir_all(&dir).unwrap();
        Some((every, dir))
    });
    if let Some((every, dir)) = film {
        let frame = machine.frame_count();
        if frame.is_multiple_of(*every) {
            std::fs::write(dir.join(format!("film@{frame:07}.state")), machine.save_state())
                .unwrap();
        }
    }
}

/// What the frames before the last one showed, to see the events.
#[derive(Default)]
struct Seen {
    started: bool,
    mode: u8,
    map: u8,
    scene: u8,
    leader: (u16, u16),
    /// The text being written (its message, string and place), and how many frames it has stayed so.
    page: [u16; 5],
    held: u32,
    battle_pages: BTreeSet<(u16, u16)>,
    still: Option<u8>,
    battle: bool,
    command: bool,
    animations: u32,
    knockbacks: u32,
    fled: bool,
    shop: (u8, u8),
    /// A shop's screen is up: from its first mode to the end of the keeper's last words, which come after the mode.
    in_shop: bool,
    selecting: bool,
    walked: u32,
}

/// A capture asked for: it is made `wait` frames on, or at the first frame after that which shows something.
struct Pending {
    wait: u32,
    patience: u32,
    /// Not before the screen has gone dark: a new map's picture comes after the fade, its number before.
    after_dark: bool,
    event: String,
}

/// The art tile a picture is being read from: its column and row, and the picture if the pack has it.
type TileHeld = ((i32, i32), Option<Arc<checks::Picture>>);

/// The capture of one play.
pub struct Look {
    dir: PathBuf,
    image: Vec<u8>,
    run: WideRun,
    maps: checks::Maps,
    /// The pack's overlay and messages, the installed layers' pictures: what the checks compare against.
    pack: Arc<Pack>,
    pack_dir: PathBuf,
    art: Vec<ssd_mod::MapArt>,
    props: Vec<ssd_mod::MapProp>,
    battle_art: Vec<ssd_mod::BattleArt>,
    portraits: BTreeMap<u16, u8>,
    tiles: HashMap<PathBuf, Option<Arc<checks::Picture>>>,
    /// The camera at the end of the frame before: what the frame was drawn from.
    camera: (u16, u16),
    /// The map art's share of each judged frame, for the report.
    shares: Vec<f64>,
    every: u32,
    seen: Seen,
    pending: Vec<Pending>,
    last_picture: u64,
    count: u32,
    /// The exact checks that failed, one line each.
    pub failures: Vec<String>,
}

impl Look {
    /// The capture of a play of `chapter` on `image` (the build of the pack in `pack_dir` over `rom`), when `SSD_FRAMES`
    /// asks for one. The machine must then log its render ([`Machine::set_line_log`]).
    pub fn from_env(
        chapter: &str,
        rom: &[u8],
        image: &ssd_mod::Image,
        pack_dir: &std::path::Path,
    ) -> Option<Self> {
        let dir = PathBuf::from(std::env::var_os("SSD_FRAMES")?).join(chapter);
        std::fs::create_dir_all(&dir).unwrap();
        for file in ["frames.jsonl", "checks.txt"] {
            let _ = std::fs::remove_file(dir.join(file));
        }
        let every =
            std::env::var("SSD_FRAMES_EVERY").ok().and_then(|v| v.parse().ok()).unwrap_or(120);
        let pack = ssd_mod::Pack::open(pack_dir).expect("the pack opens");
        let overlay = Overlay::of_pack(image, &pack.manifest.pack.id, pack_dir);
        let art = installed_pack(ssd_rom::crc32(rom)).with_overlay(overlay.clone());
        let art = Arc::new(art);
        let font = Font::standard_with_pack(rom, Some(&art.dir)).expect("the HD text font");
        let mut run = WideRun::new(&image.bytes);
        run.set_stills(Some(Arc::new(Stills::new(overlay.stills.iter().cloned()))));
        run.set_art(Some(Arc::clone(&art)));
        run.set_font(Some(Arc::new(font)));
        let maps = checks::Maps::new(rom, &pack);
        let mut portraits = BTreeMap::new();
        for entry in &pack.manifest.messages {
            for message in pack.messages(entry).expect("the messages read").unwrap_or_default() {
                // A dialogue's string starts with the portrait's code (`F4 nn`) when it names one.
                if message.string.first() == Some(&0xF4) {
                    portraits.insert(message.id, message.string[1]);
                }
            }
        }
        Some(Self {
            dir,
            image: image.bytes.clone(),
            run,
            maps,
            pack: art,
            pack_dir: pack_dir.to_path_buf(),
            art: image.map_art.clone(),
            props: image.map_props.clone(),
            battle_art: image.battle_art.clone(),
            portraits,
            tiles: HashMap::new(),
            camera: (0, 0),
            shares: Vec::new(),
            every,
            seen: Seen::default(),
            pending: Vec::new(),
            last_picture: 0,
            count: 0,
            failures: Vec::new(),
        })
    }

    /// A capture a play asks for itself, of the next frame that shows something.
    #[allow(dead_code)]
    pub fn sample(&mut self, event: &str) {
        self.ask(0, event);
    }

    fn ask(&mut self, wait: u32, event: impl Into<String>) {
        self.pending.push(Pending { wait, patience: 180, after_dark: false, event: event.into() });
    }

    /// The same, `wait` frames after the screen has been dark (or after the patience, when it never is).
    fn ask_after_dark(&mut self, wait: u32, event: impl Into<String>) {
        self.ask(wait, event);
        if let Some(pending) = self.pending.last_mut() {
            pending.after_dark = true;
        }
    }

    /// What changed in the frame just run: the captures to ask for.
    fn events(&mut self, wram: &[u8]) {
        let mode = wram[GAME_MODE];
        let map = wram[MAP_ID];
        let leader = (word(wram, LEADER), word(wram, LEADER + 2));
        let scene = if wram[SCENE_STATE] != 0 { wram[SCENE_ID] } else { 0 };
        let battle = in_battle(mode);
        let first = !self.seen.started;
        self.seen.started = true;

        if first {
            self.ask(0, "map-load");
            self.ask(30, "map-load+30");
        } else if map != self.seen.map && !battle {
            self.ask_after_dark(0, "map-load");
            self.ask_after_dark(30, "map-load+30");
        }
        if scene != 0 && scene != self.seen.scene {
            self.ask(1, format!("scene-start-{scene}"));
        }
        if wram[MESSAGE_STATE] & 0x80 == 0 {
            self.seen.page = [0; 5];
            self.seen.held = 0;
        } else {
            let page = [
                word(wram, MESSAGE_NUMBER),
                word(wram, MESSAGE_STRING),
                u16::from(wram[MESSAGE_OFFSET]),
                u16::from(wram[MESSAGE_LINE]),
                u16::from(wram[MESSAGE_CELL]),
            ];
            self.seen.held = if page == self.seen.page { self.seen.held + 1 } else { 0 };
            self.seen.page = page;
            // Written: it has stayed as it is. The battle's own lines come over and over: each is looked at once.
            // (a window just opened has no character yet: nothing of the string is read)
            if self.seen.held == WRITTEN
                && page[2] != 0
                && (!battle || self.seen.battle_pages.insert((page[1], page[2])))
            {
                self.ask(0, "message");
            }
        }
        let still = {
            let at = offset(ssd_mod::still::STATE);
            ssd_mod::still::State::from_bytes(&wram[at..at + ssd_mod::still::STATE_LEN])
        };
        match (still, self.seen.still) {
            (Some(shown), previous)
                if shown.level >= ssd_mod::still::FADE_FRAMES && previous != Some(shown.id) =>
            {
                self.ask(0, format!("still-on-{}", shown.id));
                self.seen.still = Some(shown.id);
            }
            (None, Some(id)) => {
                self.ask(5, format!("still-off-{id}"));
                self.seen.still = None;
            }
            _ => {}
        }
        if battle && !self.seen.battle {
            self.seen.command = false;
            self.seen.animations = 0;
            self.seen.knockbacks = 0;
            self.seen.fled = false;
            self.ask(0, "battle-first-frame");
            self.ask(45, "battle-start");
        }
        if battle {
            if wram[BATTLE_PHASE] == COMMAND_PHASE && !self.seen.command {
                self.seen.command = true;
                self.ask(10, "command-screen");
            }
            if mode & 0x7F == 0x04
                && self.seen.mode & 0x7F != 0x04
                && self.seen.animations < ANIMATIONS_A_BATTLE
            {
                self.seen.animations += 1;
                self.ask(1, "attack-first-frame");
                self.ask(40, "attack");
            }
            if wram[ESCAPE] & 0x80 != 0 && !self.seen.fled {
                self.seen.fled = true;
                self.ask(30, "flee");
            }
            // The figure thrown back against the speed lines (mode C), which comes over and over like the attacks.
            if mode & 0x7F == 0x0C
                && self.seen.mode & 0x7F != 0x0C
                && self.seen.knockbacks < ANIMATIONS_A_BATTLE
            {
                self.seen.knockbacks += 1;
                self.ask(20, "knockback");
            }
        } else if self.seen.battle {
            self.ask(0, "battle-end");
            self.ask(30, "battle-end+30");
        }
        let shop = (wram[SHOP_MODE], wram[SHOP_STEP]);
        if shop.0 != 0 && shop != self.seen.shop && !battle {
            self.ask(30, format!("shop-{}-{}", shop.0, shop.1));
        }
        let trial = offset(TRIAL);
        let selecting = wram[trial..trial + 4] == *b"SSDg" && wram[trial + 4] == 1;
        if selecting && !self.seen.selecting {
            self.ask(40, "gravity-selector");
        }
        if mode == TITLE && self.seen.mode != TITLE && !first {
            self.ask(60, "chapter-end-title");
        }
        // A door names its map while the screen still shows the one it leaves: no step is captured then.
        let stepped = !battle && scene == 0 && map == self.seen.map && leader != self.seen.leader;
        if stepped && mode & 0x7F != 0x0D {
            self.seen.walked += 1;
            if self.seen.walked >= self.every {
                self.seen.walked = 0;
                self.ask(0, "walk");
            }
        }
        self.seen.mode = mode;
        self.seen.map = if battle { self.seen.map } else { map };
        self.seen.scene = scene;
        self.seen.leader = leader;
        self.seen.battle = battle;
        self.seen.shop = shop;
        if shop.0 != 0 {
            self.seen.in_shop = true;
        } else if wram[MESSAGE_STATE] & 0x80 == 0 {
            self.seen.in_shop = false;
        }
        self.seen.selecting = selecting;
    }

    /// Looks at the frame the machine has just run: call it after every frame of the play, in order.
    pub fn after_frame(&mut self, machine: &Machine) {
        let wram = machine.wram();
        self.run.skip(wram);
        let camera =
            std::mem::replace(&mut self.camera, (word(wram, CAMERA), word(wram, CAMERA + 2)));
        self.events(wram);
        let shows = visible(machine.frame_log());
        let mut due = Vec::new();
        self.pending.retain_mut(|p| {
            if p.after_dark {
                p.patience = p.patience.saturating_sub(1);
                if !shows || p.patience == 0 {
                    p.after_dark = false;
                    p.patience = 180;
                }
                true
            } else if p.wait > 0 {
                p.wait -= 1;
                true
            } else if !shows && p.patience > 0 {
                p.patience -= 1;
                true
            } else {
                due.push(p.event.clone());
                false
            }
        });
        if due.is_empty() {
            return;
        }
        let options = HdOptions { scale: SCALE, look: Style::Crisp };
        let Some(shown) = self.run.redraw_hd(machine.frame_log(), options) else { return };
        self.write(machine, &shown, &due, camera);
    }

    fn write(&mut self, machine: &Machine, shown: &WideHd, events: &[String], camera: (u16, u16)) {
        let wram = machine.wram();
        let picture = &shown.picture;
        let crc = u64::from(ssd_rom::crc32(&picture.rgba));
        // A step of the walk that draws the picture the last capture drew says nothing new.
        if crc == self.last_picture && events.iter().all(|e| e == "walk") {
            return;
        }
        self.last_picture = crc;
        let frame = machine.frame_count();
        let mode = wram[GAME_MODE];
        let battle = in_battle(mode);
        let leader = (word(wram, LEADER), word(wram, LEADER + 2));
        let page = ssd_catalogue::engine::on_screen(&self.image, wram, None);
        let message = (wram[MESSAGE_STATE] & 0x80 != 0).then(|| {
            serde_json::json!({
                "id": word(wram, MESSAGE_NUMBER),
                "table": wram[MESSAGE_TABLE],
                "window": match wram[MESSAGE_TABLE] { 1 => "battle", 2 => "dialogue", 3 => "narration", _ => "other" },
                "portrait": self.portraits.get(&word(wram, MESSAGE_NUMBER)),
                "face": wram[FACE],
                "page": page.as_ref().map(|p| p.key.clone()),
                "lines": page.as_ref().map(|p| p.lines.clone()),
            })
        });
        let name = format!("f{frame:07}-{}", events[0].replace('+', "-"));
        let sidecar = serde_json::json!({
            "file": format!("{name}.png"),
            "frame": frame,
            "events": events,
            "mode": mode,
            "map": wram[MAP_ID],
            "leader_px": [leader.0, leader.1],
            "leader_cell": [leader.0 / 16, leader.1 / 16],
            "camera": [word(wram, CAMERA), word(wram, CAMERA + 2)],
            "scene": (wram[SCENE_STATE] != 0).then(|| wram[SCENE_ID]),
            "scene_class": format!("{:?}", shown.scene),
            "message": message,
            "battle_group": battle.then(|| wram[BATTLE_GROUP]),
            "still": self.seen.still,
        });
        let png = ssd_hd::png::encode_rgba_compressed(picture.width, picture.height, &picture.rgba);
        std::fs::write(self.dir.join(format!("{name}.png")), png).unwrap();
        std::fs::write(self.dir.join(format!("{name}.json")), sidecar.to_string()).unwrap();
        let mut index = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.dir.join("frames.jsonl"))
            .unwrap();
        writeln!(index, "{sidecar}").unwrap();
        self.count += 1;
        if std::env::var_os("SSD_FRAMES_WRAM").is_some() {
            std::fs::write(self.dir.join(format!("{name}.wram")), wram).unwrap();
        }
        self.check(machine, shown, camera, &name, events);
    }

    fn check(
        &mut self,
        machine: &Machine,
        shown: &WideHd,
        camera: (u16, u16),
        name: &str,
        events: &[String],
    ) {
        let wram = machine.wram();
        let Some(log) = machine.frame_log() else { return };
        let mode = wram[GAME_MODE] & 0x7F;
        let field = matches!(mode, 0 | 5 | 6);
        let scene = wram[SCENE_STATE] != 0;
        let mut found: Vec<String> = Vec::new();
        let leader = (word(wram, LEADER), word(wram, LEADER + 2));
        if mode == 0
            && !scene
            && wram[FLYING] & 1 == 0
            && let Some(why) = self.maps.leader_blocked(wram[MAP_ID], leader)
        {
            found.push(format!("E1 leader on blocked ground: {why}"));
        }
        let picture = checks::Picture::new(
            shown.picture.width as usize,
            shown.picture.height as usize,
            shown.picture.rgba.clone(),
        );
        let windows = bg3_map(log);
        let still = self.seen.still.is_some();
        // A shop's screen is its own: the counter's pictures over the map, its lists and cards over its windows.
        let shop = self.seen.in_shop;
        // Words on the field outside a scene are a talk, which darkens everything round its windows.
        let talking = !scene && events.iter().any(|e| e == "message");
        if bright(log)
            && !shop
            && !talking
            && field
            && !scene
            && !still
            && shown.scene == ssd_hd::world::Scene::Field
            && let Some(result) = self.map_match(wram, log, shown, camera, &picture, &windows)
        {
            self.shares.push(result.share());
            if let Some(why) = result.fault() {
                found.push(format!("E2 map art: {why}"));
            }
        }
        // The text and the portrait: of a page that is written, on the field or in a scene.
        if events.iter().any(|e| e == "message") && bright(log) {
            if wram[MESSAGE_TABLE] != 1 && !shop {
                for why in checks::text_outside(&windows) {
                    found.push(format!("E3 text outside its window: {why}"));
                }
            }
            if field
                && wram[MESSAGE_TABLE] == 2
                && self.portraits.contains_key(&word(wram, MESSAGE_NUMBER))
                && let Some(why) = portrait_fault(shown, &picture, &windows)
            {
                found.push(format!("E4 portrait: {why}"));
            }
        }
        // The battle's first frame is still the field's picture while the battle's own is loaded, and an attack's first
        // frame is the wipe from one picture to the other, line by line.
        if bright(log)
            && in_battle(wram[GAME_MODE])
            && !events.iter().any(|e| e == "battle-first-frame" || e == "attack-first-frame")
        {
            found.extend(self.background_faults(wram[MAP_ID], shown, &picture));
        }
        if !found.is_empty() {
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(self.dir.join("checks.txt"))
                .unwrap();
            for line in found {
                let line = format!("{name}: {line}");
                writeln!(file, "{line}").unwrap();
                self.failures.push(line);
            }
        }
    }

    /// A picture file, read once.
    fn read(&mut self, path: PathBuf) -> Option<Arc<checks::Picture>> {
        self.tiles
            .entry(path)
            .or_insert_with_key(|path| {
                let bytes = std::fs::read(path).ok()?;
                let (w, h, rgba) = ssd_hd::png::read_rgba(&bytes).ok()?;
                Some(Arc::new(checks::Picture::new(w as usize, h as usize, rgba)))
            })
            .clone()
    }

    /// E2's measure: the picture against the pack's art of the map at the camera, outside the figures, the props and the
    /// windows.
    fn map_match(
        &mut self,
        wram: &[u8],
        log: &FrameLog,
        shown: &WideHd,
        camera: (u16, u16),
        picture: &checks::Picture,
        windows: &[u16],
    ) -> Option<checks::MapMatch> {
        let map = wram[MAP_ID];
        let entry = self.art.iter().find(|art| art.map == map)?.clone();
        let regs = &log.entries.iter().find(|e| !e.regs.forced_blanking)?.regs;
        let signed = |value: i32, ring: i32| (value + ring / 2).rem_euclid(ring) - ring / 2;
        let (cx, cy) = (i32::from(camera.0), i32::from(camera.1));
        // The world pixel at the top left of the original's window, and where that window is in the picture.
        let window_left = cx + signed(i32::from(regs.bg_h_scroll[1]) - cx, 512);
        let window_top = cy + signed(i32::from(regs.bg_v_scroll[1]) - cy, 256);
        let offset = shown.logical.x;
        let left = window_left - offset;
        let size = (i32::from(entry.blocks.0) * 256, i32::from(entry.blocks.1) * 256);
        let scale = SCALE as i32;
        // What is not the map: the figures, the props and the windows.
        let mut masked = Vec::new();
        let area = |x: i32, y: i32, w: i32, h: i32| checks::Area {
            x: x * scale,
            y: y * scale,
            w: w * scale,
            h: h * scale,
        };
        for sprite in 0..128 {
            let low = &log.oam_low[sprite * 4..sprite * 4 + 4];
            let high = log.oam_high[sprite / 4] >> (2 * (sprite % 4));
            let x = i32::from(low[0]) - if high & 1 != 0 { 256 } else { 0 };
            let y = i32::from(low[1]);
            if !(224..=232).contains(&y) {
                let y = if y > 232 { y - 256 } else { y };
                let side = if high & 2 != 0 { 32 } else { 16 };
                masked.push(area(offset + x - 8, y - 8, side + 16, side + 16));
            }
        }
        for object in 0..32 {
            let at = OBJECTS + object * 6;
            let (x, y) = (i32::from(word(wram, at + 2)), i32::from(word(wram, at + 4)));
            if x != 0 || y != 0 {
                masked.push(area(x - left - 20, y - window_top - 32, 40, 48));
            }
        }
        let props: Vec<_> = self.props.iter().filter(|p| p.map == map).cloned().collect();
        for prop in props {
            if let Some(art) = self.read(self.pack_dir.join(&prop.file)) {
                let (w, h) = (art.width as i32 / 4, art.height as i32 / 4);
                let (x, y) = (i32::from(prop.at[0]), i32::from(prop.at[1]));
                masked.push(area(x - w / 2 - left, y - h - window_top - 2, w, h + 4));
            }
        }
        for window in checks::windows(windows) {
            masked.push(area(
                offset + window.left as i32 * 8 - 1,
                window.top as i32 * 8 - 2,
                (window.right - window.left + 1) as i32 * 8 + 2,
                (window.bottom - window.top + 1) as i32 * 8 + 4,
            ));
        }
        // The view's lines may be one off the registers: the best of the neighbours is the map's place.
        let mut best: Option<checks::MapMatch> = None;
        for (dx, dy) in [(0, 0), (0, 1), (0, -1), (1, 0), (-1, 0), (0, 2)] {
            let expected = self.expected(
                &entry,
                (left + dx, window_top + dy),
                size,
                (picture.width, picture.height),
            );
            let result = checks::match_map(picture, &expected, &masked);
            if best.as_ref().is_none_or(|b| result.share() > b.share()) {
                best = Some(result);
            }
            if best.as_ref().is_some_and(|b| b.share() > 0.97) {
                break;
            }
        }
        best
    }

    /// The map's art (4x tiles of 256 x 256 game pixels) as a picture of `size` at scale 2 shows it with the world pixel
    /// `(left, top)` at its top left corner.
    fn expected(
        &mut self,
        entry: &ssd_mod::MapArt,
        (left, top): (i32, i32),
        map: (i32, i32),
        (width, height): (usize, usize),
    ) -> checks::Picture {
        let mut rgba = vec![0_u8; width * height * 4];
        let mut tile: Option<TileHeld> = None;
        for y in 0..height {
            for x in 0..width {
                // In half game pixels, which are 2 x 2 art pixels
                let (u, v) = (left * 2 + x as i32, top * 2 + y as i32);
                if u < 0 || v < 0 || u >= map.0 * 2 || v >= map.1 * 2 {
                    continue;
                }
                let at = (u / 512, v / 512);
                if tile.as_ref().is_none_or(|(held, _)| *held != at) {
                    let file = entry
                        .tiles
                        .replace("{x}", &at.0.to_string())
                        .replace("{y}", &at.1.to_string());
                    tile = Some((at, self.read(self.pack_dir.join(file))));
                }
                let Some((_, Some(art))) = &tile else { continue };
                let (ax, ay) = ((u % 512) as usize * 2, (v % 512) as usize * 2);
                let mut sum = [0_u32; 3];
                for (i, j) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let pixel = art.pixel(ax + i, ay + j);
                    for c in 0..3 {
                        sum[c] += u32::from(pixel[c]);
                    }
                }
                let at = (y * width + x) * 4;
                for c in 0..3 {
                    rgba[at + c] = (sum[c] / 4) as u8;
                }
            }
        }
        checks::Picture::new(width, height, rgba)
    }

    /// E5: each background layer of the battle that has art of the game's is the map's own picture where the map declares
    /// one.
    fn background_faults(
        &mut self,
        map: u8,
        shown: &WideHd,
        picture: &checks::Picture,
    ) -> Vec<String> {
        let declared: Vec<_> =
            self.battle_art.iter().filter(|art| art.maps.contains(&map)).cloned().collect();
        if declared.is_empty() {
            return Vec::new();
        }
        let mut faults = Vec::new();
        let scale = SCALE as i32;
        // The upper part of the picture: above the windows. A Mode 7 slot is not one of these layers: its entry
        // numbers a plane.
        let area =
            checks::Area { x: shown.logical.x * scale, y: 0, w: 256 * scale, h: 150 * scale };
        let entries: BTreeSet<u32> = self
            .run
            .bg_slot_report()
            .into_iter()
            .filter(|slot| slot.2 != 7)
            .map(|slot| slot.0)
            .collect();
        for at in entries {
            let Some(layer) = self.pack.bg.layer.get(at as usize) else { continue };
            let (id, original) = (layer.id.clone(), layer.art.clone());
            if !(id.starts_with("far-earth") || id.starts_with("cmd-earth")) {
                continue;
            }
            let Some(own) = declared.iter().find(|art| art.replaces == id) else {
                faults.push(format!("E5 background: map {map} declares none for the layer {id}"));
                continue;
            };
            let Some(file) = &own.file else { continue };
            let (Some(own), Some(original)) =
                (self.read(self.pack_dir.join(file)), self.read(self.pack.dir.join(original)))
            else {
                faults.push(format!("E5 background: the picture of the layer {id} is not read"));
                continue;
            };
            let whole = |p: &checks::Picture| checks::Area {
                x: 0,
                y: 0,
                w: p.width as i32,
                h: p.height as i32,
            };
            if let Some(why) = checks::wrong_background(
                &checks::signature(picture, area),
                &checks::signature(&own, whole(&own)),
                &checks::signature(&original, whole(&original)),
            ) {
                faults.push(format!("E5 background, layer {id} on map {map}: {why}"));
            }
        }
        faults
    }

    /// The end of the play: the number of frames written, and the failed checks, which fail the test.
    pub fn finish(&self) {
        println!("captured {} frames in {}", self.count, self.dir.display());
        let mut shares = self.shares.clone();
        shares.sort_by(f64::total_cmp);
        if !shares.is_empty() {
            println!(
                "E2 map art share over {} frames: lowest {:.2}, 5th percentile {:.2}, median {:.2}",
                shares.len(),
                shares[0],
                shares[shares.len() / 20],
                shares[shares.len() / 2]
            );
        }
        assert!(
            self.failures.is_empty(),
            "{} checks of the captured frames failed (checks.txt), the first: {:#?}",
            self.failures.len(),
            &self.failures[..self.failures.len().min(10)]
        );
    }
}

/// The BG3 map the frame was drawn from (the windows and their text): 32 x 32 words.
fn bg3_map(log: &FrameLog) -> Vec<u16> {
    let Some(entry) = log.entries.iter().rev().find(|e| !e.regs.forced_blanking) else {
        return vec![0; 32 * 32];
    };
    let base = usize::from(entry.regs.bg_map_base[2]);
    (0..32 * 32).map(|k| log.vram[(base + k) % log.vram.len()]).collect()
}

/// E4 for a dialogue whose message names a portrait: the box at the left of its window shows a picture.
fn portrait_fault(shown: &WideHd, picture: &checks::Picture, map: &[u16]) -> Option<String> {
    let Some(window) = checks::windows(map).into_iter().find(|w| w.right - w.left >= 20) else {
        return Some("no window".to_owned());
    };
    let scale = SCALE as i32;
    let area = checks::Area {
        x: (shown.logical.x + window.left as i32 * 8 + 18) * scale,
        y: (window.top as i32 * 8 + 15) * scale,
        w: 32 * scale,
        h: 32 * scale,
    };
    // The paper: the window's middle, low down, where the dialogue has no text.
    let paper = picture.pixel(
        ((shown.logical.x + window.right as i32 * 8 - 4) * scale) as usize,
        ((window.bottom as i32 * 8 - 4) * scale) as usize,
    );
    checks::portrait_missing(picture, area, paper)
}

/// The converted HD pack the pictures are drawn with.
fn installed_pack(rom_crc32: u32) -> Pack {
    if let Some(dir) = std::env::var_os("SSD_HD_PACK") {
        return Pack::open(&PathBuf::from(dir)).expect("SSD_HD_PACK opens");
    }
    let data = std::env::var_os("SSD_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("SSD_HD_PACK or LOCALAPPDATA"))
            .join("dbz-ssd-recompiled")
    });
    Pack::find(&data.join("cache"), rom_crc32)
        .expect("a converted HD pack (the game's, or SSD_HD_PACK)")
}

/// A run that draws the Enhanced picture of `image` (the build of the pack in `pack_dir` over `rom`) as [`Look`] does,
/// for a test that films frames itself; with `tally` it counts what each pixel is drawn from instead
/// ([`WideRun::set_tally`]).
pub fn art_run(
    rom: &[u8],
    image: &ssd_mod::Image,
    pack_dir: &std::path::Path,
    tally: bool,
) -> (WideRun, Arc<Pack>) {
    let pack = ssd_mod::Pack::open(pack_dir).expect("the pack opens");
    let overlay = Overlay::of_pack(image, &pack.manifest.pack.id, pack_dir);
    let art = Arc::new(installed_pack(ssd_rom::crc32(rom)).with_overlay(overlay.clone()));
    let font = Font::standard_with_pack(rom, Some(&art.dir)).expect("the HD text font");
    let mut run = WideRun::new(&image.bytes);
    run.set_stills(Some(Arc::new(Stills::new(overlay.stills.iter().cloned()))));
    run.set_art(Some(Arc::clone(&art)));
    run.set_font(Some(Arc::new(font)));
    run.set_tally(tally);
    (run, art)
}
