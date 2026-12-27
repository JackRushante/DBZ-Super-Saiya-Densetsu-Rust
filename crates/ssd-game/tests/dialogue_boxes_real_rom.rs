//! Every dialogue of the game stays inside its box in a Remastered run (`ssd_game::mods`, module `boxes`). The string
//! reader `01:CF3A` of the game is run on every string of the tables that show dialogue, and the string it points at is
//! measured against its window: the original's text in Classic, the copy in a Remastered run. In a battle the battle's
//! window is the business of the HD text pass, whose own test is in `ssd-hd` (`reflow`).
//!
//! Needs the game's ROM:
//! `SSD_ROM_PATH=... cargo test -p ssd-game --release --test dialogue_boxes_real_rom -- --ignored --nocapture`.

use ssd_oracle::{
    DEFAULT_WRAM_SEED, HookTable, HostEvent, Joypad, Machine, MemorySaveStore, NullAudio,
    StatusRegister, Stopped, Stops,
};

const CALL: u32 = 0x7F_FE00;
const BACK: u32 = CALL + 4;
const BOOT_FRAMES: u64 = 400;
const POINTER: u32 = 0x7E_0000;
const GAME_MODE: u32 = 0x7E_0024;
const MESSAGE_TABLE: u32 = 0x7E_0733;
const MESSAGE_STRING: u32 = 0x7E_0723;
const COUNTERS: u32 = 0x7E_071D;
const NAMES: u32 = 0x7E_1640;
/// The field: not a battle.
const FIELD: u8 = 0x05;

/// A table of dialogue: its `message_table`, its strings, the column its text starts at, the cells of a line, the lines
/// of a page and the bytes of its portrait code.
struct Table {
    id: u8,
    strings: u16,
    column: u16,
    width: usize,
    height: usize,
    portrait: usize,
}

/// The battle's window (in the story stills), the field's dialogue box, the narration, the box beside the dragon.
const TABLES: [Table; 4] = [
    Table { id: 1, strings: 338, column: 8, width: 17, height: 3, portrait: 3 },
    Table { id: 2, strings: 366, column: 9, width: 20, height: 5, portrait: 2 },
    Table { id: 3, strings: 167, column: 4, width: 25, height: 3, portrait: 2 },
    Table { id: 4, strings: 9, column: 17, width: 11, height: 11, portrait: 2 },
];

fn rom() -> Vec<u8> {
    let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
    let bytes = std::fs::read(path).unwrap();
    ssd_rom::normalize(&bytes, None).unwrap().bytes
}

/// The offset in the image of the `LoROM` address `address`.
fn offset(address: u32) -> usize {
    ((address >> 16 & 0x7F) * 0x8000 + (address & 0x7FFF)) as usize
}

fn word(rom: &[u8], address: u32) -> u16 {
    u16::from_le_bytes([rom[offset(address)], rom[offset(address) + 1]])
}

struct Rig {
    machine: Machine,
}

impl Rig {
    fn new(rom: &[u8], remastered: bool) -> Self {
        let saves = Box::new(MemorySaveStore::default());
        let mut machine =
            Machine::with_image(rom.to_vec(), ssd_rom::crc32(rom), saves, DEFAULT_WRAM_SEED)
                .unwrap();
        let mut table = HookTable::new();
        ssd_game::mods::install(&mut table);
        machine.set_hook_table(Some(table));
        while machine.frame_count() < BOOT_FRAMES {
            machine.run_frame(Joypad::default(), &mut NullAudio).unwrap();
        }
        let stops = Stops { instructions: Some(1), ..Stops::default() };
        let stopped = machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 4).unwrap();
        assert!(matches!(stopped, Stopped::Instructions), "{stopped:?}");
        let mut rig = Self { machine };
        if remastered {
            for event in ssd_game::cheats::block_events(&ssd_menus::cheats::Cheats::neutral()) {
                let HostEvent::Wram { address, bytes } = event else { panic!("a WRAM event") };
                rig.write(address, &bytes);
            }
        }
        rig
    }

    fn write(&mut self, address: u32, bytes: &[u8]) {
        self.machine.write_wram(address, bytes).unwrap();
    }

    fn bytes(&self, address: u32, len: usize) -> Vec<u8> {
        let at = (address - 0x7E_0000) as usize;
        self.machine.wram()[at..at + len].to_vec()
    }

    /// Runs `01:CF3A` for the string `string` of the table `table`, with the unit `unit` in the three name slots, and
    /// returns the string it points at, up to its `FF FF` or `FD`.
    fn string(&mut self, rom: &[u8], table: u8, string: u16, unit: u8) -> Vec<u8> {
        self.write(GAME_MODE, &[FIELD]);
        self.write(MESSAGE_TABLE, &[table]);
        self.write(MESSAGE_STRING, &string.to_le_bytes());
        self.write(COUNTERS, &[0]);
        self.write(NAMES, &[unit, 0x80, unit, 0x80, unit, 0x80]);
        self.write(CALL, &[0x22, 0x3A, 0xCF, 0x01]);
        let mut registers = self.machine.cpu_registers();
        registers.pbr = (CALL >> 16) as u8;
        registers.pc = (CALL & 0xFFFF) as u16;
        registers.dbr = 0;
        registers.d = 0;
        registers.p = StatusRegister::from(0x24);
        self.machine.set_cpu_registers(registers);
        for stale in self.machine.breakpoints().clone() {
            self.machine.clear_breakpoint(stale);
        }
        self.machine.set_breakpoint(BACK);
        let stops = Stops { frame_end: true, breakpoint: true, ..Stops::default() };
        for _ in 0..12 {
            let stopped =
                self.machine.run(&stops, &mut |_| Joypad::default(), &mut NullAudio, 1).unwrap();
            if matches!(stopped, Stopped::Breakpoint { .. }) {
                let at = self.bytes(POINTER, 3);
                let address = u32::from(at[0]) | u32::from(at[1]) << 8 | u32::from(at[2]) << 16;
                return if address >> 16 == 0x7F {
                    ended(&self.bytes(address, 0x200))
                } else {
                    ended(&rom[offset(address)..offset(address) + 0x200])
                };
            }
        }
        panic!("01:CF3A did not return");
    }
}

fn ended(bytes: &[u8]) -> Vec<u8> {
    let end = (0..bytes.len())
        .find(|&at| bytes[at] == 0xFD || (at > 0 && bytes[at] == 0xFF && bytes[at - 1] == 0xFF))
        .expect("a string's end");
    bytes[..=end].to_vec()
}

/// The pages of a string, each the cells of its lines up to their last drawn one.
fn pages(string: &[u8], table: &Table, name: usize) -> Vec<Vec<usize>> {
    let (mut pages, mut lines, mut cells, mut spaces) = (Vec::new(), Vec::new(), 0, 0);
    let mut at = 0;
    while at < string.len() {
        match string[at] {
            0xFD => break,
            0xFF if string.get(at + 1) == Some(&0xFF) => break,
            0xFF => {
                lines.push(cells);
                (cells, spaces) = (0, 0);
            }
            0xFE => {
                lines.push(cells);
                pages.push(std::mem::take(&mut lines));
                (cells, spaces) = (0, 0);
                at += 1;
            }
            0x01 => spaces += 1,
            0xF4 => at += table.portrait - 1,
            code => {
                let wide = match code {
                    0xF9..=0xFB => name,
                    0xF6..=0xF8 => 0,
                    code => {
                        assert!(
                            !(0xE0..=0xE7).contains(&code) && !(0xF0..=0xF5).contains(&code),
                            "code {code:#04x} at {at} of table {}: {string:02x?}",
                            table.id
                        );
                        1
                    }
                };
                cells += spaces + wide;
                spaces = 0;
            }
        }
        at += 1;
    }
    lines.push(cells);
    pages.push(lines);
    for page in &mut pages {
        while page.last() == Some(&0) {
            page.pop();
        }
    }
    pages
}

fn leaves(pages: &[Vec<usize>], table: &Table) -> usize {
    pages
        .iter()
        .filter(|page| page.len() > table.height || page.iter().any(|&cells| cells > table.width))
        .count()
}

/// The words of a string: what is left without its faces (a new page repeats the speaker's), its spaces, line and page
/// ends and the hyphen of a split word.
fn words(string: &[u8], portrait: usize) -> Vec<u8> {
    let (mut words, mut at) = (Vec::new(), 0);
    while at < string.len() {
        match string[at] {
            0xF4 => at += portrait - 1,
            0x01 | 0x1C | 0xFE | 0xFF => {}
            code => words.push(code),
        }
        at += 1;
    }
    words
}

/// The longest unit name of the game and the unit that has it.
fn longest_name(rom: &[u8]) -> (u8, usize) {
    (0..105)
        .map(|unit: u8| {
            let name = 0x02_0000 | u32::from(word(rom, 0x02_ACE8 + 2 * u32::from(unit)));
            (unit, usize::from(rom[offset(name)]))
        })
        .max_by_key(|&(_, len)| len)
        .unwrap()
}

/// No message of the game shows a string of the tables 5 and 6, whose windows are not measured here.
fn assert_no_message_uses_the_other_wish_tables(rom: &[u8]) {
    for message in 0..368_u32 {
        let mut at = 0x07_0000 | u32::from(word(rom, 0x07_8000 + 2 * message));
        loop {
            let entry = word(rom, at);
            assert!(!matches!(entry, 0xD005 | 0xD006), "message {message:#x}");
            if entry >= 0xF000 {
                break;
            }
            at += 2;
        }
    }
}

#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn every_dialogue_stays_inside_its_box_in_a_remastered_run() {
    let rom = rom();
    assert_no_message_uses_the_other_wish_tables(&rom);
    let (unit, name) = longest_name(&rom);
    let mut classic = Rig::new(&rom, false);
    let mut remastered = Rig::new(&rom, true);
    let (mut before, mut after) = (0, Vec::new());
    for table in &TABLES {
        // The engine's own window: where the text of the table starts
        let origin = word(&rom, 0x01_CCB4 + 2 * u32::from(table.id));
        assert_eq!((origin % 64) / 2, table.column, "table {}", table.id);
        let (mut affected, mut added) = (0, 0);
        for string in 0..table.strings {
            let original = classic.string(&rom, table.id, string, unit);
            let laid = remastered.string(&rom, table.id, string, unit);
            let was = leaves(&pages(&original, table, name), table);
            affected += was;
            added += pages(&laid, table, name).len() - pages(&original, table, name).len();
            if leaves(&pages(&laid, table, name), table) > 0 {
                after.push(format!("{}:{string:#05x} {:?}", table.id, pages(&laid, table, name)));
            }
            // The farewell names who leaves in place of its own words; battle message 149 drops its stray apostrophes
            if !matches!((table.id, string), (3, 0x67) | (1, 149)) {
                let mut same = original.clone();
                if let Some(at) = same.windows(3).position(|w| w[0] == 0x00 && w[2] == 0x80) {
                    same[at] = 0xF4;
                }
                let (laid, same) = (words(&laid, table.portrait), words(&same, table.portrait));
                assert_eq!(laid, same, "table {} string {string:#x}", table.id);
            }
        }
        println!(
            "table {}: {affected} pages leave the box in Classic, {added} pages added",
            table.id
        );
        before += affected;
    }
    println!("{before} pages leave their box in Classic, {} in a Remastered run", after.len());
    assert!(before > 0);
    assert!(after.is_empty(), "{after:#?}");
}

const MESSAGE_STATE: u32 = 0x7E_071B;
/// The engine writing a string (`message_state`).
const WRITING: u8 = 0x81;

/// The letters of a string's pages, without what a layout moves or drops: faces, spaces, line ends, hyphens and quotes.
fn page_letters(string: &[u8], portrait: usize) -> Vec<Vec<u8>> {
    let (mut pages, mut at) = (vec![Vec::new()], 0);
    while at < string.len() {
        match string[at] {
            0xFD => break,
            0xFF if string.get(at + 1) == Some(&0xFF) => break,
            0xFE => {
                pages.push(Vec::new());
                at += 1;
            }
            0xF4 => at += portrait - 1,
            0x00 if string.get(at + 2) == Some(&0x80) => at += 2,
            0x01 | 0x1C | 0x7E | 0x7F | 0xFF => {}
            code => pages.last_mut().unwrap().push(code),
        }
        at += 1;
    }
    pages
}

/// The offsets of each page's first and last byte.
fn page_ends(string: &[u8], portrait: usize) -> Vec<(usize, usize)> {
    let (mut pages, mut start, mut at) = (Vec::new(), 0, 0);
    while at < string.len() {
        match string[at] {
            0xFD => break,
            0xFF if string.get(at + 1) == Some(&0xFF) => break,
            0xFE => {
                pages.push((start, at - 1));
                start = at + 2;
                at += 1;
            }
            0xF4 => at += portrait - 1,
            _ => {}
        }
        at += 1;
    }
    pages.push((start, at.saturating_sub(1).max(start)));
    pages
}

/// The pages of the translation's side of the message the rig just read: for each page the engine writes, the key, the
/// original's page it is of, whether the page's first and last byte are given the same, and the lines the overlay paints.
fn named(rom: &[u8], rig: &Rig, laid: &[u8], portrait: usize) -> Vec<(String, usize, bool, usize)> {
    let mut wram = rig.machine.wram().to_vec();
    let at = |address: u32| (address - 0x7E_0000) as usize;
    wram[at(MESSAGE_STATE)] = WRITING;
    let (mut out, mut hint) = (Vec::new(), None);
    for (first, last) in page_ends(laid, portrait) {
        let [first, last] = [first, last].map(|offset| {
            wram[at(COUNTERS)] = (offset & 0xFF) as u8;
            let shown =
                ssd_catalogue::engine::on_screen(rom, &wram, hint).expect("a message is up");
            (shown.key, shown.page, shown.lines.len())
        });
        hint = Some(last.1);
        let steady = first == last;
        out.push((first.0, first.1, steady, first.2));
    }
    out
}

/// A translation is keyed by the original's page: whatever the layout does to a string, each page the engine writes is
/// given the key of the original page its words come from, and no page of the original is left out.
#[test]
#[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
fn a_translation_follows_a_dialogue_that_is_laid_out_again() {
    let rom = rom();
    let (unit, _) = longest_name(&rom);
    let mut classic = Rig::new(&rom, false);
    let mut remastered = Rig::new(&rom, true);
    let (mut wrong, mut longer) = (Vec::new(), Vec::new());
    for table in &TABLES {
        for string in 0..table.strings {
            let original = classic.string(&rom, table.id, string, unit);
            let laid = remastered.string(&rom, table.id, string, unit);
            if laid == original {
                continue;
            }
            let (from, to) =
                (page_letters(&original, table.portrait), page_letters(&laid, table.portrait));
            let shown = named(&rom, &remastered, &laid, table.portrait);
            let named_pages: Vec<usize> = shown.iter().map(|page| page.1).collect();
            // The farewell's names are not the original's words, and message 149 drops apostrophes
            let words_match = matches!((table.id, string), (3, 0x67) | (1, 149))
                || to.iter().zip(&named_pages).all(|(words, &page)| {
                    from.get(page).is_some_and(|all| {
                        words.is_empty() || all.windows(words.len()).any(|run| run == &words[..])
                    })
                });
            let complete =
                (0..from.len()).all(|page| from[page].is_empty() || named_pages.contains(&page));
            if !words_match
                || !complete
                || !named_pages.is_sorted()
                || !shown.iter().all(|page| page.2)
                || shown
                    .iter()
                    .zip(pages(&laid, table, 1))
                    .any(|(page, lines)| page.3 < lines.len())
            {
                wrong.push(format!("{}:{string:#05x} {named_pages:?}", table.id));
            }
            if to.len() > from.len() {
                longer.push((table.id, string, shown, from.len()));
            }
        }
    }
    assert!(wrong.is_empty(), "{} strings name the wrong page: {wrong:?}", wrong.len());
    println!("{} strings with a page more than the original", longer.len());

    // A made-up language file that translates one of them: its pages come out whole and in order, the one that was
    // split in two saying the same on both
    let (table, _, shown, originals) = &longer[0];
    let rows = (0..*originals).map(|page| {
        let key = &shown.iter().find(|shown| shown.1 == page).unwrap().0;
        format!("{key}\t\u{7b2c}{}\u{9801}\n", page + 1)
    });
    let file: String = std::iter::once("key\tzh\n".to_owned()).chain(rows).collect();
    let language = ssd_catalogue::translation::Translation::parse(&file).unwrap();
    let mut texts: Vec<&str> = shown.iter().map(|(key, ..)| language.text(key).unwrap()).collect();
    assert!(texts.len() > *originals, "table {table}: {texts:?}");
    texts.dedup();
    let wanted: Vec<String> =
        (1..=*originals).map(|page| format!("\u{7b2c}{page}\u{9801}")).collect();
    assert_eq!(texts, wanted, "table {table}");
    // A message the file does not translate has no text: the game's own stays, laid out as above
    assert!(
        longer[1..]
            .iter()
            .all(|(.., shown, _)| shown.iter().all(|(key, ..)| language.text(key).is_none()))
    );
}
