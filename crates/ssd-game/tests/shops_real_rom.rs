//! A pack shop (`docs/mods/shops.md`) against the real game: a pack map with one shopkeeper, a shop that sells an original
//! object and a pack object at the pack's prices and buys another original object. The party talks to it, buys, sells, leaves,
//! and is back on the field; the money and the bag change as the prices say, and an object the shop does not buy is refused.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test shops_real_rom -- --ignored --nocapture`.

use ssd_catalogue::Game;
use ssd_game::menu::driver::Driver;
use ssd_menus::Labels;
use ssd_menus::cheats::{CheatSidecar, GAIN};
use ssd_menus::nav::Key;
use ssd_mod::chapter::Source;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio, Stopped,
    Stops,
};

const MAP_ID: usize = 0x01A0;
const ITEM_LIST: usize = 0x0100;
const ITEM_COUNT: usize = 0x01B2;
const ZENI: usize = 0x01B4;
const SHOP_MODE: usize = 0x07AF;
const SHOP_STEP: usize = 0x07B0;
const MESSAGE_STATE: usize = 0x071B;
const FIELD_STATE: usize = 0x25;
const MESSAGE_NUMBER: usize = 0x072C;
/// The block drawer of the windows, which a shop with no keeper does not run for the face's block.
const DRAWER: u32 = 0x01_A74E;
/// The shop machine's steps of the lists.
const BUY_LIST: u8 = 7;
const SELL_LIST: u8 = 2;
/// No input: the chapter's session goes past the title into its save.
const TO_THE_MAP: u32 = 1200;
/// The shop's lists: an original object and a pack object sold (and eight more originals after them, as a shop sells ten),
/// an original object bought.
const SOLD_ORIGINAL: u8 = 1;
const SOLD_PACK: u8 = 40;
const BOUGHT: u8 = 2;
const REFUSED: u8 = 3;
/// The Dragon Radar: the story needs it, and every shop refuses it.
const RADAR: u8 = 23;
const PRICE_ORIGINAL: u16 = 12;
const PRICE_PACK: u16 = 30;
const PRICE_BOUGHT: u16 = 9;
/// The chapter's bag of the pack shop's test: the object the shop buys, one it does not list, the Radar.
const ITEMS: &str =
    "{ object = 2, count = 1 }, { object = 3, count = 1 }, { object = 23, count = 1 }";
/// The rest of the stock: it only fills the list.
const FILLERS: [u8; 8] = [4, 5, 6, 7, 8, 9, 10, 11];

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    let rom = ssd_rom::normalize(&bytes, None).unwrap();
    assert_eq!(ssd_rom::crc32(&rom.bytes), ssd_rom::CANONICAL_CRC32, "not the canonical ROM");
    rom.bytes
}

/// A 128 x 128 PNG of one colour.
fn picture() -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 128, 128);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().unwrap().write_image_data(&[255, 0, 0, 255].repeat(128 * 128)).unwrap();
    out
}

/// The names, prices and attributes of the game's objects and of the pack's.
fn labels(objects: &[ssd_mod::PackObject]) -> Labels {
    let catalogue = ssd_catalogue::Catalogue::from_rom(&rom()).unwrap();
    ssd_catalogue::with_pack_objects(ssd_catalogue::menu_labels(&catalogue), objects)
}

/// A 2 x 2 pack map with the shopkeeper (record 9) at (304, 248).
fn pack_map(message: u8) -> String {
    r#"{ "type": "map", "orientation": "orthogonal", "width": 2, "height": 2, "tilewidth": 256, "tileheight": 256,
  "properties": [ { "name": "music_like", "type": "int", "value": 5 },
    { "name": "palette_like", "type": "int", "value": 5 } ],
  "tilesets": [ { "firstgid": 1, "name": "blocks", "tilecount": 120 } ],
  "layers": [ { "type": "tilelayer", "name": "blocks", "width": 2, "height": 2, "data": [2, 2, 2, 2] },
    { "type": "objectgroup", "name": "objects", "objects": [ { "x": 304, "y": 248, "properties": [
      { "name": "object", "type": "int", "value": 9 }, { "name": "message", "type": "int", "value": @MESSAGE@ } ] } ] },
    { "type": "objectgroup", "name": "zones", "objects": [] },
    { "type": "objectgroup", "name": "start", "objects": [ { "name": "start", "x": 256, "y": 248 } ] } ] }"#
        .replace("@MESSAGE@", &message.to_string())
}

/// A run of the test chapter as the app drives it: the menu driver reads work RAM and its writes go in.
struct Run {
    machine: Machine,
    driver: Driver,
    /// The shops of the image, as the driver reads them.
    shops: Vec<u8>,
    /// The new objects of the pack.
    objects: Vec<ssd_mod::PackObject>,
    /// The machine gets the pad the menus leave it, as in the game ([`Run::remastered`]); without, the player's own.
    menus: bool,
    /// The calls of the block drawer watched, when they are.
    watch: Option<Watch>,
}

/// The calls of the block drawer (`01:A74E`) seen with breakpoints: at each, the stack pointer, the flags and `$10` at the
/// entry and the place it returns to; at that place, what the caller finds.
#[derive(Default)]
struct Watch {
    /// The call under way: `S`, `P` and `$10` at the entry, and the place after the `JSL`.
    pending: Option<(u16, u8, u16, u32)>,
    calls: usize,
    /// The calls that drew nothing (`$10` unchanged: the original moves it down a row for each row it draws).
    skipped: usize,
    problems: Vec<String>,
}

/// The packs written so far: the tests run at the same time, and each pack has a folder of its own.
static PACKS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

impl Run {
    /// The test chapter with its pack shop (`shops`: the shopkeeper's talk is the shop's) or, without one, the original's own
    /// shop (the main story's): the shopkeeper's talk starts the original's shopkeeper message, and `items` is the bag.
    fn start(shops: bool, items: &str) -> Self {
        Self::start_with(shops, items, 100, "", "")
    }

    /// [`Run::start`] with `zeni`, `own` more keys of the shop's table and the pack's `messages`.
    fn start_with(shops: bool, items: &str, zeni: u16, own: &str, messages: &str) -> Self {
        let rom = rom();
        let manifest = format!(
            "[pack]\nid = \"test.shops\"\nname = \"Shops\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n\
             [[map]]\nid = 64\nfile = \"map.tmj\"\n\n[[triggers]]\nfile = \"triggers.toml\"\n\n\
             [[tables]]\nfile = \"tables.toml\"\n\n[[messages]]\nfile = \"messages.toml\"\n\n\
             [[chapters]]\nfile = \"chapters.toml\"\n",
            ssd_rom::crc32(&rom)
        );
        let chapter = format!(
            "[[chapter]]\nid = \"shops\"\nname = \"Shops\"\nmap = 64\nleader = [256, 248]\n\
             follower = [128, 128]\nparty = [{{ character = 0 }}]\nitems = [{items}]\nzeni = {zeni}\n"
        );
        let fillers: String =
            FILLERS.map(|id| format!(", {{ object = {id}, price = 90 }}")).concat();
        let triggers = if !shops {
            String::new()
        } else {
            format!(
                "[[shop]]\nmap = 64\nobject = 0\n\
             sells = [{{ object = {SOLD_ORIGINAL}, price = {PRICE_ORIGINAL} }}, {{ object = {SOLD_PACK}, price = {PRICE_PACK} }}{fillers}]\n\
             buys = [{{ object = {BOUGHT}, price = {PRICE_BOUGHT} }}]\n{own}"
            )
        };
        let attributes = rom[0x8000 + 0x4584];
        let tables = format!(
            "[[object]]\nid = {SOLD_PACK}\nname = \"Senzu\"\nattributes = {attributes}\nprice = 37\n\
             help = [\"Test help\"]\nportrait = \"senzu.png\"\neffect_like = 0\n"
        );
        let dir = std::env::temp_dir().join(format!(
            "ssd-shops-pack-{}-{}",
            std::process::id(),
            PACKS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        for (name, bytes) in [
            ("pack.toml", manifest.into_bytes()),
            ("map.tmj", pack_map(if shops { 0 } else { 0x1B }).into_bytes()),
            ("triggers.toml", triggers.into_bytes()),
            ("tables.toml", tables.into_bytes()),
            ("messages.toml", messages.as_bytes().to_vec()),
            ("chapters.toml", chapter.as_bytes().to_vec()),
            ("senzu.png", picture()),
        ] {
            std::fs::write(dir.join(name), bytes).unwrap();
        }
        let pack = ssd_mod::Pack::open(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let packs = [pack.unwrap()];
        let options =
            ssd_mod::CheckOptions { chapter: Some("shops".to_owned()), ..Default::default() };
        ssd_mod::check_set(&rom, &packs, options).expect("accepted");
        let built = ssd_mod::build(&rom, &packs, Some("shops")).unwrap();
        let shops = built.commands().shops;
        let objects = ssd_mod::pack_objects(&packs, Some("shops")).unwrap();
        let image = built.bytes;
        let chapter = packs[0].chapters(&packs[0].manifest.chapters[0]).unwrap().unwrap().remove(0);
        let game = Game::from_rom(&rom).unwrap().with_image(&image);
        let synthesized = ssd_mod::chapter::synthesize(&game, &chapter, &Source::Fresh).unwrap();
        let mut saves = MemorySaveStore::default();
        saves.0.insert("sav".to_owned(), synthesized.save.as_bytes().to_vec());
        let mut machine =
            Machine::with_image(image, ssd_rom::crc32(&rom), Box::new(saves), DEFAULT_WRAM_SEED)
                .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        machine.set_hook_table(Some(table));
        // Without prices the menus leave the original's shop alone: the pads of these runs are the machine's own
        let mut labels = labels(&objects);
        labels.objects.iter_mut().for_each(|label| label.price = None);
        let driver = Driver::new(labels);
        Self { machine, driver, shops, objects, menus: false, watch: None }
    }

    /// The chapter as a Remastered run has it: the names and prices of the game and of the pack in the menus, and the
    /// cheats installed.
    fn remastered(mut self) -> Self {
        self.driver = Driver::new(labels(&self.objects))
            .with_cheats(CheatSidecar::empty())
            .with_shops(ssd_game::mods::pack_shops(&self.shops));
        let mut table = HookTable::new();
        ssd_game::cheats::install(&mut table);
        ssd_game::mods::install(&mut table);
        self.machine.set_hook_table(Some(table));
        self.menus = true;
        self
    }

    fn step(&mut self, pad: Joypad) {
        let sram = self.machine.sram().map(<[u8]>::to_vec);
        let frame = self.driver.frame(self.machine.wram(), sram.as_deref(), pad);
        for event in &frame.events {
            if let HostEvent::Wram { address, bytes } = event {
                self.machine.write_wram(*address, bytes).unwrap();
            }
        }
        let pad = if self.menus { frame.pad } else { pad };
        if self.watch.is_none() {
            self.machine.run_frame(pad, &mut NullAudio).unwrap();
            return;
        }
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        loop {
            match self.machine.run(&stops, &mut |_| pad, &mut NullAudio, 1).unwrap() {
                Stopped::FrameEnd => return,
                Stopped::Breakpoint { .. } => self.watched(),
                other => panic!("{other:?}"),
            }
        }
    }

    /// A breakpoint of [`Watch`]: the drawer's entry, or the place its call returns to.
    fn watched(&mut self) {
        let registers = self.machine.cpu_registers();
        let at = u32::from(registers.pbr) << 16 | u32::from(registers.pc);
        let (s, p) = (registers.s, u8::from(registers.p));
        let low = |address: u16| self.machine.peek(u32::from(address)).unwrap();
        let place = u16::from_le_bytes([low(0x10), low(0x11)]);
        let watch = self.watch.as_mut().unwrap();
        if at == DRAWER {
            let back = u16::from_le_bytes([low(s.wrapping_add(1)), low(s.wrapping_add(2))]);
            let back = u32::from(low(s.wrapping_add(3))) << 16 | u32::from(back.wrapping_add(1));
            assert!(watch.pending.is_none(), "a call inside a call");
            watch.pending = Some((s, p, place, back));
            self.machine.set_breakpoint(back);
            return;
        }
        let Some((entry_s, entry_p, entry_place, back)) = watch.pending else { return };
        if at != back {
            return;
        }
        watch.pending = None;
        watch.calls += 1;
        watch.skipped += usize::from(place == entry_place);
        // The drawer (`00:9CDE`) ends with `SEP #$20`: the caller finds M at 8 bits, X as it was.
        let wanted = (entry_s.wrapping_add(3), entry_p & 0x10 | 0x20);
        if (s, p & 0x30) != wanted {
            watch.problems.push(format!(
                "a call from ${back:06X}: S {s:#06x} P {p:#04x}, wanted S {:#06x} widths {:#04x}",
                wanted.0, wanted.1
            ));
        }
        self.machine.clear_breakpoint(back);
        self.machine.set_breakpoint(DRAWER);
    }

    fn wait(&mut self, frames: u32) {
        for _ in 0..frames {
            self.step(Joypad::default());
        }
    }

    /// A press of A held for 4 frames, then `after` frames of nothing.
    fn press_a(&mut self, after: u32) {
        for _ in 0..4 {
            self.step(Joypad { a: true, ..Joypad::default() });
        }
        self.wait(after);
    }

    fn press_down(&mut self, after: u32) {
        for _ in 0..4 {
            self.step(Joypad { down: true, ..Joypad::default() });
        }
        self.wait(after);
    }

    fn press_right(&mut self, after: u32) {
        for _ in 0..4 {
            self.step(Joypad { right: true, ..Joypad::default() });
        }
        self.wait(after);
    }

    fn press_left(&mut self, after: u32) {
        for _ in 0..4 {
            self.step(Joypad { left: true, ..Joypad::default() });
        }
        self.wait(after);
    }

    fn press_up(&mut self, after: u32) {
        for _ in 0..4 {
            self.step(Joypad { up: true, ..Joypad::default() });
        }
        self.wait(after);
    }

    fn press_b(&mut self, after: u32) {
        for _ in 0..4 {
            self.step(Joypad { b: true, ..Joypad::default() });
        }
        self.wait(after);
    }

    fn byte(&self, at: usize) -> u8 {
        self.machine.wram()[at]
    }

    fn word(&self, at: usize) -> u16 {
        u16::from_le_bytes([self.byte(at), self.byte(at + 1)])
    }

    fn zeni(&self) -> u16 {
        self.word(ZENI)
    }

    /// The object ids of the bag.
    fn bag(&self) -> Vec<u8> {
        (0..usize::from(self.byte(ITEM_COUNT))).map(|k| self.byte(ITEM_LIST + 2 * k)).collect()
    }
}

/// Talks to the shopkeeper: A opens the command menu, A again chooses Talk.
fn talk(run: &mut Run) {
    run.press_a(60);
    if run.menus {
        // The Remastered command menu takes the keys, and presses the original's Talk
        run.driver.key(Key::Confirm, run.machine.wram());
        run.wait(254);
    } else {
        run.press_a(250);
    }
}

/// B closes the list, B again the goodbye; the party is free on the field again.
fn leave(run: &mut Run) {
    for _ in 0..6 {
        if run.byte(SHOP_MODE) == 0 && run.byte(FIELD_STATE) == 0 {
            break;
        }
        run.press_b(100);
    }
    assert_eq!((run.byte(SHOP_MODE), run.byte(FIELD_STATE), run.byte(MAP_ID)), (0, 0, 64));
}

/// The cursor of the list (`menu_row`, an index over its pages) moved to `row`: the list has two columns, so Down and Up move
/// two rows and Left and Right one.
fn to_row(run: &mut Run, row: usize) {
    for _ in 0..12 {
        let at = usize::from(run.byte(0x0C3F));
        match (at / 2).cmp(&(row / 2)) {
            std::cmp::Ordering::Less => run.press_down(10),
            std::cmp::Ordering::Greater => run.press_up(10),
            std::cmp::Ordering::Equal if at < row => run.press_right(10),
            std::cmp::Ordering::Equal if at > row => run.press_left(10),
            std::cmp::Ordering::Equal => return,
        }
    }
    panic!("the cursor is at {} and not on row {row}", run.byte(0x0C3F));
}

/// Presses A through the shop's messages until the machine is at the step of a list.
fn back_to(run: &mut Run, step: u8) {
    for _ in 0..8 {
        if run.byte(SHOP_STEP) == step && run.byte(MESSAGE_STATE) == 0 {
            return;
        }
        run.press_a(100);
    }
    panic!("the shop did not come back to step {step}");
}

#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_pack_shop_sells_at_its_prices_buys_what_it_lists_and_leaves_the_party_on_the_field() {
    let mut run = Run::start(true, ITEMS);
    run.wait(TO_THE_MAP);
    assert_eq!(run.byte(MAP_ID), 64);
    // The chapter's bag: the object the shop buys, one it does not list, the Radar; 100 zeni.
    assert_eq!((run.bag(), run.zeni()), (vec![BOUGHT, REFUSED, RADAR], 100));
    // Walk right into the shopkeeper, which stops the party facing it.
    for _ in 0..90 {
        run.step(Joypad { right: true, ..Joypad::default() });
    }
    run.wait(10);

    // Talk: the original's shopkeeper message, and the choice between BUY and SELL.
    talk(&mut run);
    assert_eq!(run.word(MESSAGE_NUMBER), 0x1B, "the original's shopkeeper message");

    // BUY: the first row is the original object, at the pack's price, not the original's.
    run.press_a(200);
    assert_ne!(run.byte(SHOP_MODE) & 0x80, 0, "the shop runs on the pack map");
    assert_eq!(run.byte(SHOP_STEP), BUY_LIST);
    run.press_a(250);
    assert_eq!(run.zeni(), 100 - PRICE_ORIGINAL);
    assert_eq!(run.bag(), vec![BOUGHT, REFUSED, RADAR, SOLD_ORIGINAL]);
    // Back to the list (the thanks, then "anything else"), the second row: the pack object.
    back_to(&mut run, BUY_LIST);
    run.press_right(20);
    run.press_a(250);
    assert_eq!(run.zeni(), 100 - PRICE_ORIGINAL - PRICE_PACK);
    assert_eq!(run.bag(), vec![BOUGHT, REFUSED, RADAR, SOLD_ORIGINAL, SOLD_PACK]);

    // Leave: B on the list says goodbye, B again closes, and the party is free on the field.
    back_to(&mut run, BUY_LIST);
    leave(&mut run);
    let money = run.zeni();

    // SELL: the second choice. The list is the bag, row by row: the object the shop buys, one it does not list (it pays the
    // original's price), the Radar (refused, with nothing changed), an original object and the pack's own.
    let original = |id: u8| u16::from(rom()[0xCB8B + usize::from(id)]);
    assert!(original(REFUSED) > 0 && original(SOLD_ORIGINAL) > 0, "the originals have a price");
    talk(&mut run);
    run.press_down(10);
    run.press_a(200);
    assert_eq!(run.byte(SHOP_STEP), SELL_LIST);
    // The Radar (row 2): refused.
    to_row(&mut run, 2);
    run.press_a(250);
    assert_eq!(run.zeni(), money, "the Radar is not bought");
    assert_eq!(run.bag(), vec![BOUGHT, REFUSED, RADAR, SOLD_ORIGINAL, SOLD_PACK]);
    back_to(&mut run, SELL_LIST);
    // The first row: the object it buys, at the pack's price. After a sale the cursor is back on the first row.
    to_row(&mut run, 0);
    run.press_a(250);
    assert_eq!(run.zeni(), money + PRICE_BOUGHT);
    back_to(&mut run, SELL_LIST);
    assert_eq!(run.bag(), vec![REFUSED, RADAR, SOLD_ORIGINAL, SOLD_PACK]);
    // The last row: the pack's object, at its own price.
    to_row(&mut run, 3);
    run.press_a(250);
    assert_eq!(run.zeni(), money + PRICE_BOUGHT + 37);
    back_to(&mut run, SELL_LIST);
    assert_eq!(run.bag(), vec![REFUSED, RADAR, SOLD_ORIGINAL]);
    // A middle row: an original object the shop does not list, at the original's price.
    to_row(&mut run, 2);
    run.press_a(250);
    assert_eq!(run.zeni(), money + PRICE_BOUGHT + 37 + original(SOLD_ORIGINAL));
    back_to(&mut run, SELL_LIST);
    assert_eq!(run.bag(), vec![REFUSED, RADAR]);
    // The first row again: the other original object.
    to_row(&mut run, 0);
    run.press_a(250);
    assert_eq!(run.zeni(), money + PRICE_BOUGHT + 37 + original(SOLD_ORIGINAL) + original(REFUSED));
    back_to(&mut run, SELL_LIST);
    assert_eq!(run.bag(), vec![RADAR]);
    leave(&mut run);
}

/// The original's own shop (the main story's, no pack shop): its Sell list sells the first, a middle and the last row at the
/// game's prices, and refuses the real Radar, a row of its own, whatever the bag holds around it.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_originals_shop_sells_every_row_and_refuses_only_the_radar() {
    let bag = [2_u8, 3, RADAR, 1, 4];
    let items: Vec<String> =
        bag.iter().map(|id| format!("{{ object = {id}, count = 1 }}")).collect();
    let mut run = Run::start(false, &items.join(", "));
    run.wait(TO_THE_MAP);
    assert_eq!((run.bag(), run.zeni()), (bag.to_vec(), 100));
    for _ in 0..90 {
        run.step(Joypad { right: true, ..Joypad::default() });
    }
    run.wait(10);
    talk(&mut run);
    assert_eq!(run.word(MESSAGE_NUMBER), 0x1B, "the original's shopkeeper message");
    run.press_down(10);
    run.press_a(200);
    assert_eq!(run.byte(SHOP_STEP), SELL_LIST);
    let original = |id: u8| u16::from(rom()[0xCB8B + usize::from(id)]);
    let mut money = run.zeni();
    // The Radar, the middle row: refused, and nothing changes.
    to_row(&mut run, 2);
    run.press_a(250);
    assert_eq!((run.zeni(), run.bag()), (money, bag.to_vec()), "the Radar is not bought");
    back_to(&mut run, SELL_LIST);
    // The first row, the last row, then a row after the Radar's, each at the game's price.
    for (row, sold, left) in [
        (0, 2_u8, vec![3, RADAR, 1, 4]),
        (3, 4, vec![3, RADAR, 1]),
        (2, 1, vec![3, RADAR]),
        (0, 3, vec![RADAR]),
    ] {
        to_row(&mut run, row);
        run.press_a(250);
        money += original(sold);
        assert_eq!(run.zeni(), money, "row {row}, object {sold}");
        back_to(&mut run, SELL_LIST);
        assert_eq!(run.bag(), left, "after the sale of object {sold}");
    }
    leave(&mut run);
}

const MESSAGE_STRING: usize = 0x0723;
/// The tile map the message engine writes its words to, and its length.
const WINDOWS: std::ops::Range<usize> = 0x3000..0x3800;

/// Whether the window's tile map holds `word`, spelled in the tiles `tiles`.
fn shows(run: &Run, tiles: &[u8]) -> bool {
    let words: Vec<u8> = run.machine.wram()[WINDOWS].iter().step_by(2).copied().collect();
    words.windows(tiles.len()).any(|found| found == tiles)
}

/// A shop with nobody in it, with lines of its own for the greeting, too little money and a full bag: the same lists, the
/// original's prices and refusals, and the original's words where the shop has none.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_keeperless_shop_sells_and_buys() {
    // "Note", "Poor" and "Full" in the font's tiles.
    const NOTE: [u8; 4] = [0x50, 0x1B, 0x54, 0x0C];
    const POOR: [u8; 4] = [0x8B, 0x1B, 0x1B, 0x52];
    const FULL: [u8; 4] = [0xEC, 0x55, 0x18, 0x18];
    let own = "keeper = false
[shop.lines]
greeting = 400
no_money = 401
full = 402
";
    let messages: String = [(400, "Note"), (401, "Poor"), (402, "Full")]
        .map(|(id, word)| {
            format!(
                "[[message]]
id = {id}
window = \"dialogue\"
pages = [[\"{word}\"]]
"
            )
        })
        .concat();
    let start = |items: &str, zeni: u16| {
        let mut run = Run::start_with(true, items, zeni, own, &messages);
        run.wait(TO_THE_MAP);
        for _ in 0..90 {
            run.step(Joypad { right: true, ..Joypad::default() });
        }
        run.wait(10);
        talk(&mut run);
        assert!(shows(&run, &NOTE), "the shop's own greeting");
        run
    };

    // Too little money for the first row.
    let mut run = start(ITEMS, PRICE_ORIGINAL - 1);
    run.press_a(200);
    assert_eq!(run.byte(SHOP_STEP), BUY_LIST);
    run.press_a(250);
    assert!(shows(&run, &POOR), "the shop's own line for too little money");
    assert_eq!((run.zeni(), run.bag()), (PRICE_ORIGINAL - 1, vec![BOUGHT, REFUSED, RADAR]));
    back_to(&mut run, BUY_LIST);
    leave(&mut run);

    // It sells and buys: the first row of each list. The thanks and "anything else" are the original's words.
    let mut run = start(ITEMS, 100);
    run.press_a(200);
    run.press_a(250);
    assert_eq!(run.zeni(), 100 - PRICE_ORIGINAL);
    back_to(&mut run, BUY_LIST);
    leave(&mut run);
    talk(&mut run);
    run.press_down(10);
    run.press_a(200);
    to_row(&mut run, 2);
    run.press_a(250);
    assert_eq!(
        run.word(MESSAGE_STRING),
        0x12D,
        "the original's refusal, which the shop has no line for"
    );
    back_to(&mut run, SELL_LIST);
    to_row(&mut run, 0);
    run.press_a(250);
    assert_eq!(run.zeni(), 100 - PRICE_ORIGINAL + PRICE_BOUGHT);
    back_to(&mut run, SELL_LIST);
    leave(&mut run);

    // A full bag: the list's 24 entries written into work RAM, as the Classic game holds them (its menus' keeper, which
    // keeps a bag of its own and writes the list from it, left out).
    let mut run = start(ITEMS, 100);
    let list = [REFUSED, 0].repeat(24);
    run.machine.write_wram(0x7E_0000 + ITEM_LIST as u32, &list).unwrap();
    run.machine.write_wram(0x7E_0000 + ITEM_COUNT as u32, &[24]).unwrap();
    for (pad, frames) in [(true, 4), (false, 200), (true, 4), (false, 250)] {
        for _ in 0..frames {
            run.machine.run_frame(Joypad { a: pad, ..Joypad::default() }, &mut NullAudio).unwrap();
        }
    }
    assert!(shows(&run, &FULL), "the shop's own line for a full bag");
    assert_eq!((run.zeni(), run.bag().len()), (100, 24));
}

/// A shop with no keeper in the Classic shop's window: the hook at `01:A74E` goes to the `RTL` at `01:A756` for the block of
/// the face, which is not drawn. Opened and left twenty times in a row, then a walk, a talk and the command menu: every call
/// of the drawer returns where its caller called it from, with the stack pointer three above the entry and the widths the
/// drawer leaves (M at 8 bits, as `00:9CDE` ends; X as it was), and the main loop's stack pointer is where it was.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_keeperless_shop_opened_twenty_times_leaves_the_stack_and_the_widths_as_the_caller_expects() {
    let mut run = Run::start_with(true, ITEMS, 100, "keeper = false\n", "");
    run.wait(TO_THE_MAP);
    for _ in 0..90 {
        run.step(Joypad { right: true, ..Joypad::default() });
    }
    run.wait(10);
    let stack = run.machine.cpu_registers().s;
    run.machine.set_breakpoint(DRAWER);
    run.watch = Some(Watch::default());
    for _ in 0..20 {
        talk(&mut run);
        assert_eq!(run.word(MESSAGE_NUMBER), 0x1B, "the shop");
        leave(&mut run);
    }
    let skipped = run.watch.as_ref().unwrap().skipped;
    assert!(skipped >= 20, "a face's block skipped each time: {skipped}");
    // A walk away and back, a talk, and the command menu opened and closed.
    for pad in
        [Joypad { left: true, ..Joypad::default() }, Joypad { right: true, ..Joypad::default() }]
    {
        for _ in 0..40 {
            run.step(pad);
        }
    }
    talk(&mut run);
    leave(&mut run);
    run.press_a(60);
    run.press_b(60);
    run.press_b(60);
    run.wait(30);
    assert_eq!((run.byte(SHOP_MODE), run.byte(FIELD_STATE), run.byte(MAP_ID)), (0, 0, 64));
    let watch = run.watch.take().unwrap();
    assert!(watch.problems.is_empty(), "{:#?}", watch.problems);
    assert_eq!(watch.calls, watch.skipped, "each call on the way is the face's block, skipped");
    assert_eq!(run.machine.cpu_registers().s, stack, "the main loop's stack pointer");
}

/// Walks to the shopkeeper of [`Run::remastered`] and opens the list `step`.
fn open_list(run: &mut Run, step: u8) {
    run.wait(TO_THE_MAP);
    for _ in 0..90 {
        run.step(Joypad { right: true, ..Joypad::default() });
    }
    run.wait(10);
    talk(run);
    if step == SELL_LIST {
        run.press_down(10);
    }
    run.press_a(200);
    assert_eq!(run.byte(SHOP_STEP), step);
}

/// Everything a trade changes: the list, its count and state words, the money, the shop's own copy, and the bag.
fn traded(run: &Run) -> (Vec<u8>, u16, Vec<u8>, ssd_menus::bag::Bag) {
    let wram = run.machine.wram();
    let list = wram[ITEM_LIST..ITEM_LIST + 48].to_vec();
    let words = ssd_game::data::ITEM_EXTRA as usize - 0x7E_0000;
    let stock = ssd_game::data::SHOP_STOCK as usize - 0x7E_0000;
    let count = [run.byte(ITEM_COUNT)];
    let rest = [&count[..], &wram[words..words + 48], &wram[stock..stock + 0x42]].concat();
    (list, run.zeni(), rest, run.driver.bag().expect("bound").clone())
}

/// Trades `units` of the entry under the cursor at once: A opens the counter, Right counts, A trades.
fn trade(run: &mut Run, step: u8, units: u32) {
    run.press_a(10);
    assert_eq!(run.byte(SHOP_STEP), step, "the counter is open and the game has not had the A");
    for _ in 1..units {
        run.press_right(2);
    }
    run.press_a(250);
    back_to(run, step);
}

/// The money multiplier of the cheats, as the Cheats screen's zeni gained writes it.
fn zeni_gained(run: &mut Run, times: u8) {
    let at = ssd_game::cheats::BLOCK + GAIN as u32;
    run.machine.write_wram(at, &[times, 1]).unwrap();
}

/// Several units sold at once leave the bag, the list, the shop's copy of it and the money as as many sales of one unit do:
/// in the original's shop and in a pack's, for a part of a stack and for a whole one, at x1 and x3 zeni, and past the 999.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn several_units_sold_at_once_are_as_many_sales_of_one() {
    let items = "{ object = 2, count = 7 }, { object = 3, count = 5 }, { object = 23, count = 1 }";
    for (pack, zeni, row, units, times) in [
        (false, 100, 0, 3, 1),
        (false, 100, 1, 5, 1),
        (false, 100, 0, 6, 3),
        (false, 990, 0, 4, 1),
        (true, 100, 0, 7, 1),
        (true, 100, 0, 4, 3),
    ] {
        let case = format!("pack {pack}, zeni {zeni}, row {row}, {units} units, x{times}");
        let start = || {
            let mut run = Run::start_with(pack, items, zeni, "", "").remastered();
            open_list(&mut run, SELL_LIST);
            assert_eq!(run.bag(), [2, 3, RADAR], "{case}: a row a stack");
            zeni_gained(&mut run, times);
            to_row(&mut run, row);
            run
        };
        let mut at_once = start();
        let before = traded(&at_once);
        trade(&mut at_once, SELL_LIST, units);
        let mut one_by_one = start();
        assert!(before == traded(&one_by_one), "{case}: the same start");
        for left in (1..=units).rev() {
            to_row(&mut one_by_one, row);
            let all = if row == 0 { 7 } else { 5 } - (units - left);
            if all > 1 {
                trade(&mut one_by_one, SELL_LIST, 1);
            } else {
                // The last unit has no counter: the A is the game's
                one_by_one.press_a(250);
                back_to(&mut one_by_one, SELL_LIST);
            }
        }
        let (sold, singly) = (traded(&at_once), traded(&one_by_one));
        println!("{case}: zeni {} -> {}, list {:?}", before.1, sold.1, at_once.bag());
        assert_eq!(sold.1, singly.1, "{case}: the money");
        assert!(sold.1 > before.1);
        assert_eq!(sold.0, singly.0, "{case}: the list");
        assert_eq!(sold.2, singly.2, "{case}: the count, the state words and the shop's copy");
        assert_eq!(sold.3, singly.3, "{case}: the bag");
        let object = if row == 0 { 2 } else { 3 };
        let held = if row == 0 { 7 } else { 5 };
        assert_eq!(sold.3.units_of(object), held - units, "{case}");
        leave(&mut at_once);
        assert_eq!(traded(&at_once).3, sold.3, "{case}: the same bag on the field");
    }
}

/// Several units bought at once: as many purchases of one, and never more than the money pays.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn several_units_bought_at_once_are_as_many_purchases_of_one() {
    for (row, price, units) in [(0, PRICE_ORIGINAL, 4), (1, PRICE_PACK, 3)] {
        let start = || {
            let mut run = Run::start(true, ITEMS).remastered();
            open_list(&mut run, BUY_LIST);
            to_row(&mut run, row);
            run
        };
        let mut at_once = start();
        trade(&mut at_once, BUY_LIST, units);
        let mut one_by_one = start();
        for _ in 0..units {
            to_row(&mut one_by_one, row);
            if one_by_one.zeni() >= 2 * price {
                trade(&mut one_by_one, BUY_LIST, 1);
            } else {
                one_by_one.press_a(250);
                back_to(&mut one_by_one, BUY_LIST);
            }
        }
        let bought = traded(&at_once);
        assert_eq!(bought, traded(&one_by_one));
        assert_eq!(bought.1, 100 - price * units as u16);
        // Left goes from one to the most the money pays: nothing is left for one more
        let mut most = start();
        most.press_a(10);
        most.press_left(4);
        most.press_a(250);
        back_to(&mut most, BUY_LIST);
        assert_eq!(most.zeni(), 100 % price);
        leave(&mut most);
    }
}

/// B on the counter goes back to the list with nothing sold, and an object with one unit is sold by the A itself, as ever.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_counter_is_left_with_b_and_never_opens_for_one_unit() {
    let items = "{ object = 2, count = 3 }, { object = 3, count = 1 }, { object = 23, count = 1 }";
    let mut run = Run::start(false, items).remastered();
    open_list(&mut run, SELL_LIST);
    let before = traded(&run);
    run.press_a(10);
    run.press_right(4);
    run.press_b(120);
    assert_eq!(run.byte(SHOP_STEP), SELL_LIST, "the B closed the counter, not the list");
    assert_eq!(traded(&run), before);
    // The Radar is refused by the original, as ever
    to_row(&mut run, 2);
    run.press_a(250);
    assert_eq!(run.word(MESSAGE_STRING), 0x12D);
    back_to(&mut run, SELL_LIST);
    assert_eq!(traded(&run), before);
    to_row(&mut run, 1);
    run.press_a(250);
    back_to(&mut run, SELL_LIST);
    assert_eq!(run.bag(), [2, RADAR]);
    leave(&mut run);
}

/// "Load game" of the Options in a chapter, whose session has no title: with one save it is in it at once, and with more
/// it is on the list of them.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn load_game_goes_to_a_chapters_save_with_one_save_and_with_two() {
    for slot in [0_u8, 2] {
        let mut run = Run::start_with(true, ITEMS, 100, "", "").remastered();
        if slot == 2 {
            let mut file = ssd_save::SaveFile::from_bytes(run.machine.sram().unwrap()).unwrap();
            let mut other = file.slot(0).unwrap();
            other.set_zeni(77).unwrap();
            file.set_slot(2, &other).unwrap();
            run.machine.write_sram(0, file.as_bytes()).unwrap();
        }
        run.driver.load_slot(slot);
        let mut frames = 0;
        while run.driver.loading() {
            assert!(frames < 3_600, "slot {slot}: the party is on its map");
            run.wait(1);
            frames += 1;
        }
        println!("slot {slot}: {frames} frames");
        run.wait(60);
        assert_eq!(run.byte(MAP_ID), 64, "the chapter's map");
        assert_eq!(run.zeni(), if slot == 0 { 100 } else { 77 }, "the save of the slot");
        assert_eq!(run.driver.bag().map(|bag| bag.units_of(BOUGHT)), Some(1));
    }
}
