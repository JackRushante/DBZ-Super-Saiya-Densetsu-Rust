//! The new objects of the packs against the real game: each of the game's own routines that reads an object by its id, called
//! by a `JSL` staged in the upper work RAM, with the pack's object 40, and the effect of its model run to its end.
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test objects_real_rom -- --ignored --nocapture`.

use ssd_mod::Family;
use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
    StatusRegister, Stopped, Stops,
};

/// Where the test stages its call: the upper work RAM, which the game's boot does not clear.
const CALL: u32 = 0x7F_FE00;
/// A call that returns here has run its routine to the `RTL`.
const BACK: u32 = CALL + 4;

const ITEM_LIST: u32 = 0x7E_0100;
const ITEM_COUNT: u32 = 0x7E_01B2;
const CONTEXT: u32 = 0x7E_0061;
const ITEM_ID: u32 = 0x7E_0D7C;
const PARTY: u32 = 0x7E_0B00;
/// The new object of the tests.
const OBJECT: u8 = 40;
const PRICE: u8 = 37;
/// The defence factor of the member an object is used on.
const DEFENCE: u8 = 30;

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

/// A booted machine on the image of a pack whose object 40 is modelled on object `like`, saved where a call can be staged.
struct Rig {
    machine: Machine,
    state: Vec<u8>,
    image: ssd_mod::Image,
}

impl Rig {
    fn new(like: u8) -> Self {
        let attributes = rom()[0x8000 + 0x4584 + usize::from(like)];
        Self::with(attributes, &format!("effect_like = {like}"))
    }

    /// A rig whose object 40 has the attribute byte `attributes` and the effect the lines `effect` give.
    fn with(attributes: u8, effect: &str) -> Self {
        let rom = rom();
        let manifest = format!(
            "[pack]\nid = \"test.object\"\nname = \"Object\"\nversion = \"1.0.0\"\ngame = \"{:08X}\"\n\n[[tables]]\nfile = \"tables.toml\"\n",
            ssd_rom::crc32(&rom)
        );
        let tables = format!(
            "[[object]]\nid = {OBJECT}\nname = \"Senzu\"\nattributes = {attributes}\nprice = {PRICE}\n\
             help = [\"Test help\"]\nportrait = \"senzu.png\"\n{effect}\n"
        );
        let dir = std::env::temp_dir().join(format!(
            "ssd-object-pack-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("pack.toml"), manifest).unwrap();
        std::fs::write(dir.join("tables.toml"), tables).unwrap();
        std::fs::write(dir.join("senzu.png"), picture()).unwrap();
        let pack = ssd_mod::Pack::open(&dir);
        std::fs::remove_dir_all(&dir).unwrap();
        let packs = [pack.unwrap()];
        ssd_mod::check_set(&rom, &packs, ssd_mod::CheckOptions::default()).expect("accepted");
        let image = ssd_mod::build(&rom, &packs, None).unwrap();
        let saves = Box::new(MemorySaveStore::default());
        let mut machine = Machine::with_image(
            image.bytes.clone(),
            ssd_rom::crc32(&rom),
            saves,
            DEFAULT_WRAM_SEED,
        )
        .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        machine.set_hook_table(Some(table));
        for _ in 0..400 {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        let stops = Stops { instructions: Some(1), ..Stops::default() };
        let stopped = machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 4).unwrap();
        assert!(matches!(stopped, Stopped::Instructions), "{stopped:?}");
        let state = machine.save_state();
        Self { machine, state, image }
    }

    fn reset(&mut self) {
        self.machine.load_state(&self.state).unwrap();
        self.write(PARTY, &[0; 0x120]);
        self.write(ITEM_LIST, &[0; 0x30]);
        self.write(ITEM_COUNT, &[0]);
        self.write(CONTEXT, &[0]);
    }

    fn write(&mut self, address: u32, bytes: &[u8]) {
        self.machine.write_wram(address, bytes).unwrap();
    }

    fn bytes(&self, address: u32, len: usize) -> Vec<u8> {
        let at = (address - 0x7E_0000) as usize;
        self.machine.wram()[at..at + len].to_vec()
    }

    fn byte(&self, address: u32) -> u8 {
        self.bytes(address, 1)[0]
    }

    fn word(&self, address: u32) -> u16 {
        u16::from_le_bytes([self.byte(address), self.byte(address + 1)])
    }

    /// The bytes of the pack's slot of `family` for the object.
    fn slot(&self, family: Family) -> Vec<u8> {
        let placement =
            self.image.placements.iter().find(|p| p.family == family && p.id == u16::from(OBJECT));
        let placement = placement.expect("the object's slot");
        let at = ((placement.address & 0x7F_0000) >> 1 | (placement.address & 0x7FFF)) as usize;
        self.image.bytes[at..at + placement.len as usize].to_vec()
    }

    /// `JSL entry` with the accumulator 8-bit, the index registers 16-bit and `x` in `X`; runs until it returns.
    fn call(&mut self, entry: u32, x: u16) {
        self.write(CALL, &[0x22, entry as u8, (entry >> 8) as u8, (entry >> 16) as u8]);
        let mut registers = self.machine.cpu_registers();
        registers.pbr = (CALL >> 16) as u8;
        registers.pc = (CALL & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.a = 0;
        registers.x = x;
        registers.y = 0;
        registers.p = StatusRegister::from(0x24);
        self.machine.set_cpu_registers(registers);
        self.machine.set_breakpoint(BACK);
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        for _ in 0..6 {
            let stopped =
                self.machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
            if matches!(stopped, Stopped::Breakpoint { .. }) {
                return;
            }
        }
        panic!("${entry:06X} did not return");
    }

    /// The game's add (`01:C671`) of object `object`.
    fn add(&mut self, object: u8) {
        self.write(0x7E_1640, &[object]);
        self.call(0x01_C671, 0);
    }

    /// The effect of the object in use on the first party record, `01:DBDC` once a frame until the use ends: the record.
    fn use_on_first_member(&mut self, object: u8) -> Vec<u8> {
        let mut record = [0_u8; 0x20];
        record[0] = 0xC0;
        // HP 10 of 500, KI 5 of 200.
        record[3..5].copy_from_slice(&10_u16.to_le_bytes());
        record[5..7].copy_from_slice(&5_u16.to_le_bytes());
        record[0x0A..0x0C].copy_from_slice(&500_u16.to_le_bytes());
        record[0x0C..0x0E].copy_from_slice(&200_u16.to_le_bytes());
        record[0x17] = DEFENCE;
        self.write(PARTY, &record);
        self.write(0x7E_01BB, &[1]);
        self.add(object);
        self.write(ITEM_ID, &[object]);
        self.write(0x7E_0D62, &[0, 0]);
        self.write(0x7E_0C3F, &[0]);
        self.write(0x7E_073C, &[0, 0]);
        self.write(0x7E_073B, &[0x80]);
        for _ in 0..600 {
            if self.byte(0x7E_073B) & 0x80 == 0 {
                break;
            }
            self.call(0x01_DBDC, 0);
        }
        assert_eq!(self.byte(0x7E_073B) & 0x80, 0, "the effect of {object} did not end");
        self.bytes(PARTY, 0x20)
    }
}

/// An object modelled on a heal gives the heal its model gives, and the use takes its entry from the list.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_pack_object_heals_like_its_model() {
    for like in [0, 2] {
        let mut rig = Rig::new(like);
        rig.reset();
        let model = rig.use_on_first_member(like);
        assert!(model[3] != 10 || model[4] != 0, "object {like} healed: {model:?}");
        assert_eq!(rig.byte(ITEM_COUNT), 0);
        rig.reset();
        let object = rig.use_on_first_member(OBJECT);
        assert_eq!(object[3..7], model[3..7], "the HP and KI of effect_like {like}");
        assert_eq!(rig.byte(ITEM_COUNT), 0, "the entry is gone");
        assert_eq!(rig.byte(ITEM_ID), OBJECT, "the object in use keeps its own id");
    }
}

/// A defence object raises the factor of the member it is used on by its amount, up to 255, and nothing else; the use
/// takes its entry from the list. The next battle's start (`06:E8EE`) gives the factor of the member's unit again.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn a_defence_object_raises_a_members_defence_factor_until_the_next_battle() {
    let rom = rom();
    let effect = |amount: u8| format!("effect = \"defence\"\namount = {amount}");
    for (amount, raised) in [(20, DEFENCE + 20), (250, 255)] {
        let mut rig = Rig::with(0x88, &effect(amount));
        rig.reset();
        let record = rig.use_on_first_member(OBJECT);
        assert_eq!(record[0x17], raised, "amount {amount}");
        assert_eq!((record[0], record[3], record[5]), (0xC0, 10, 5), "flags, HP and KI");
        assert_eq!(record[7..10], [0, 0, 0], "no battle power");
        assert_eq!(rig.byte(ITEM_COUNT), 0, "the entry is gone");
        assert_eq!(rig.byte(ITEM_ID), OBJECT, "the object in use keeps its own id");
        rig.call(0x06_E8EE, 0);
        // The member's unit is 0.
        let of_the_unit = rom[0x02 * 0x8000 + (0xB214 - 0x8000) + 9];
        assert_eq!(rig.byte(PARTY + 0x17), of_the_unit, "a new battle");
    }
    // The original whose flow it takes still boosts the battle power, and leaves the factor.
    let mut rig = Rig::with(0x88, &effect(20));
    rig.reset();
    assert_eq!(rig.use_on_first_member(5)[0x17], DEFENCE);
}

/// The game's own reads of an object give the pack's attribute byte, name, price, help and palette.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_games_reads_of_a_pack_object_give_its_row() {
    let mut rig = Rig::new(0);
    let row = rig.slot(Family::Object);
    let (attributes, name) = (row[0], row[5..5 + usize::from(row[4])].to_vec());

    // The add, then the refresh of a menu's opening (`01:C535`), on the map.
    rig.reset();
    rig.add(OBJECT);
    assert_eq!(rig.bytes(ITEM_LIST, 2), [OBJECT, attributes], "the add");
    rig.write(ITEM_LIST + 1, &[0]);
    rig.call(0x01_C535, 0);
    assert_eq!(rig.bytes(ITEM_LIST, 2), [OBJECT, attributes], "the refresh");

    // The name (`01:C517`, the id in `$03`), written into the tile-map buffer at the offset `$00`.
    rig.reset();
    rig.write(0x7E_0000, &[0, 0, 0, OBJECT]);
    rig.call(0x01_C517, 0);
    let buffer = rig.bytes(0x7E_3000, 0x200);
    let low: Vec<u8> = buffer.iter().step_by(2).copied().collect();
    assert!(low.windows(name.len()).any(|w| w == name), "the name in the buffer: {low:02X?}");

    // The price box (`01:CACB`): the digits of 37.
    rig.reset();
    rig.write(ITEM_ID, &[OBJECT]);
    rig.call(0x01_CACB, 0);
    assert_eq!([rig.byte(0x7E_0D6C) & 0x0F, rig.byte(0x7E_0D6D) & 0x0F], [PRICE % 10, PRICE / 10]);

    // The shop's sale adds the price to the money (`03:A790`, which goes on to remove the entry: only the money is read).
    rig.reset();
    rig.write(ITEM_ID, &[OBJECT]);
    rig.write(0x7E_01B4, &100_u16.to_le_bytes());
    rig.write(CALL + 0x40, &[0]);
    rig.write(CALL, &[0x22, 0x90, 0xA7, 0x03]);
    let mut registers = rig.machine.cpu_registers();
    (registers.pbr, registers.pc) = ((CALL >> 16) as u8, (CALL & 0xFFFF) as u16);
    (registers.dbr, registers.d, registers.p) = (0, 0, StatusRegister::from(0x24));
    rig.machine.set_cpu_registers(registers);
    rig.machine.set_breakpoint(0x03_A7B1);
    let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
    let stopped = rig.machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 2).unwrap();
    assert!(matches!(stopped, Stopped::Breakpoint { .. }), "{stopped:?}");
    assert_eq!(rig.word(0x7E_01B4), 100 + u16::from(PRICE));

    // The palette of the picture (`01:C8E5`: the id in `$04`, the CGRAM slot in `$03`).
    rig.reset();
    rig.write(0x7E_0003, &[0x20, OBJECT]);
    rig.call(0x01_C8E5, 0);
    let picture = rig.slot(Family::ObjectPortrait);
    assert_eq!(rig.bytes(0x7E_0500, 32), picture[..32], "the palette at $0300 + 16 x the slot");
}

/// With the endless items the use leaves a pack object in the list, with the attribute byte of its row: the original
/// table of the attributes ends at object 39.
#[test]
#[ignore = "needs the ROM (SSD_ROM_PATH)"]
fn the_endless_items_keep_a_pack_object_with_its_own_attribute_byte() {
    let mut rig = Rig::new(0);
    let attributes = rig.slot(Family::Object)[0];
    assert_ne!(
        attributes,
        rom()[0x8000 + 0x4584 + usize::from(OBJECT)],
        "the bytes past the original table are not the row's"
    );
    let mut table = HookTable::new();
    ssd_game::mods::install(&mut table);
    ssd_game::cheats::install(&mut table);
    rig.machine.set_hook_table(Some(table));
    rig.reset();
    let mut cheats = ssd_menus::cheats::Cheats::default();
    cheats.set_endless(true);
    for event in ssd_game::cheats::block_events(&cheats) {
        if let HostEvent::Wram { address, bytes } = event {
            rig.write(address, &bytes);
        }
    }
    rig.use_on_first_member(OBJECT);
    assert_eq!(rig.byte(ITEM_COUNT), 1, "the object stays");
    assert_eq!(rig.bytes(ITEM_LIST, 2), [OBJECT, attributes]);
}
