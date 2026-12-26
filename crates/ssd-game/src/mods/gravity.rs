//! The gravity capsule of the packs (`docs/mods/gravity.md`): a machine on a pack map that starts a scene when it is talked to,
//! the scene command `gravity` (`$50`) that offers the pack's gravities and runs the trial, and the strength, HP and EXP of the
//! trial's enemies.
//!
//! **The original's training.** The spaceship's gravity room is a chain of messages of the map: a string, then the handler `$2D`
//! (`01:DA96`, table of 52 at `01:D43B`), which is the selector: the cursor `$0734` (0 to 9) moves with the d-pad, draws the number
//! (10, 20 ... 100) in three cells of the window (the tile map buffer at `$7E:3000`, the cell at `$06EA` and the two after it),
//! keeps the number in the slots `$1610` and on in the game's own digit tiles, and on A ends the handler (`01:D56B`); the game's
//! group is `$5B` plus the cursor. The trial is a fight, and its win gives Goku two levels (`levels`). A pack's gravities are
//! other numbers, and their count and enemies are its own, so the command takes the selector over: it starts the original's own
//! message (the narration string `$46` of table 3, "Choose the level of gravity training ... Gravity", then the handler) from a
//! list in work RAM, and while the command is in its selecting phase [`select_wrapper`] is the handler: the same keys, the same
//! window, the digits of the pack's labels (up to four) right-aligned in four cells before "x Gravity". With no such phase the handler is the
//! original's, so the spaceship is untouched.
//!
//! **The command** `gravity <won> <lost>` (`$50`, the labels of `battle.lose`) runs in three steps, each a frame or more, over
//! the same command (the script's offset goes back to the command until the selection is made, as `chapter.end`'s does):
//! 1. the selector's message starts, and its list is in work RAM (`$7F:FE80`: the table of one word, then the list `D003`, `0046`,
//!    `E02D`, `FFFF`), `message_lists` pointing at it; the phase is [`SELECTING`];
//! 2. when the message is closed the list pointer is put back (`07:8000`); the chosen gravity's row is the trial ([`BATTLE`]), and
//!    the fight is a story battle of its group (`story_battle::begin`, as `battle.lose` does), so that a lost trial is no Game
//!    Over: the command goes on at `<lost>` with the party restored; a won one at `<won>`, with the EXP paid;
//! 3. at the end of the fight the trial is cleared.
//!
//! **The trial's numbers** are read by `scaling`: with a trial on, the enemies are made for the party's level plus the row's
//! `level` (the offsets of `enemy_scaling`, whether or not the pack asks for that feature), their HP and maximum HP are
//! multiplied by the row's `hp` percent after that, and each enemy's EXP by its `exp` percent.
//!
//! **The machine** ([`machine_scene`]) is read by the talk hook (`talk`): the object of the pack map named by a `[[machine]]` table
//! starts its scene instead of speaking.
//!
//! The trial's bytes are in the mod state block at [`TRIAL`] (its own marker `SSDg`, valid whether or not the block is live; not
//! saved), the boot clears the phase.

use super::scene_ext::{self, Bus, Cpu, Then};
use super::state::BLOCK;
use super::story_battle;
use ssd_mod::Family;
use ssd_mod::gravity::{self, GRAVITY_LEN, MACHINE_LEN};
use ssd_oracle::Ctx;

/// The opcode of the scene command `gravity`.
pub(super) const COMMAND: u8 = 0x50;
/// `01:DA96`: the original's handler `$2D`, the gravity selector of the spaceship (see the module documentation).
pub(super) const SELECT_KEY: u32 = 0x01_DA96;
/// `01:D56B`: the end of a handler that goes on to the message's next word; `01:B67A`: the redraw of the window's rows.
const HANDLER_DONE: u32 = 0x01_D56B;
const REDRAW: u32 = 0x01_B67A;

/// The cursor, the d-pad and the A button, as the original's selector reads them.
const CURSOR: u32 = 0x7E_0734;
const KEYS_LOW: u32 = 0x7E_0047;
const KEYS_HIGH: u32 = 0x7E_0048;
const KEY_A: u8 = 0x80;
const KEY_UP: u8 = 0x08;
const KEY_DOWN: u8 = 0x04;
/// The tile map buffer of the windows, and the offset of the number in it: the string's third line is
/// "         {number}x Gravity", so the number's cells are the four from its ninth column (the line starts at `$06C8`, a cell
/// is a tile word, two bytes). The original's handler writes seven columns further, over the word that follows.
const TILE_BUFFER: u32 = 0x7E_3000;
const NUMBER_CELL: u32 = 0x06C8 + 2 * 9;
const CELLS: u32 = 4;
/// The bytes of the tile map buffer: a `choose` clears them all, as the game's own clear of the buffer does (`01:B631`).
const TILE_BYTES: u32 = 0x800;
/// [`DRAWN`] of a `choose` that has taken its row and cleared its window: the handler ends at its next frame.
const CLOSED: u8 = 2;
/// The tile words of the number's cells: a blank (tile 1, palette 1 as the original writes it) and the digit `d` (`$80 + d`).
const BLANK_TILE: u8 = 0x01;
const DIGIT_TILE: u8 = 0x80;
const TILE_ATTRIBUTE: u8 = 0x24;
/// The number slots of the messages (`message_number_slots`): digits as `$80 + d`, ended by `$FF`.
const NUMBER_SLOTS: u32 = 0x7E_1610;
const SLOT_END: u8 = 0xFF;
/// The message in progress: its state (bit 7 while one is up), its number, the word it is at, and the pointer to the lists.
const MESSAGE_STATE: u32 = 0x7E_071B;
const MESSAGE_NUMBER: u32 = 0x7E_072C;
const MESSAGE_WORD: u32 = 0x7E_072A;
const MESSAGE_LISTS: u32 = 0x7E_0738;
const FIELD_LISTS: [u8; 3] = [0x00, 0x80, 0x07];
const MESSAGE_UP: u8 = 0x80;
/// The list the selector's message reads, in work RAM: a table of one word (the address of the list), then the list.
const LIST: u32 = 0x7F_FE80;
const LIST_WORDS: [u16; 5] = [0xFE82, 0xD003, 0x0046, 0xE02D, 0xFFFF];
/// The scene in progress, and `state_1648` (bit 7: a scene is starting), as `03:F7DE` writes them.
const SCENE_ID: u32 = 0x7E_01D8;
const STATE_1648: u32 = 0x7E_1648;
const SCENE_START: u8 = 0x80;

/// The trial's bytes in the mod state block: the marker, the phase, the chosen row, the level over the party's (signed), the HP
/// and EXP percents (words), and whether the selector has drawn its first number.
pub(super) const TRIAL: u32 = BLOCK + 0xC0;
const MARKER: [u8; 4] = *b"SSDg";
const PHASE: u32 = TRIAL + 4;
const ROW: u32 = TRIAL + 5;
const LEVEL: u32 = TRIAL + 6;
const HP: u32 = TRIAL + 7;
const EXP: u32 = TRIAL + 9;
const DRAWN: u32 = TRIAL + 11;
const TRIAL_LEN: u32 = 12;
/// The phases: none, the selector's message is up, the fight is on.
const SELECTING: u8 = 1;
const BATTLE: u8 = 2;
/// The fight of a ladder's trial is on (`ladder`).
const LADDER: u8 = 3;
/// The message of a `choose` is up (`LEVEL` holds its rows).
const CHOOSING: u8 = 4;
/// The opcode of the scene command `choose`, and the length of each `jump` after it.
pub(super) const CHOOSE: u8 = 0x60;
const JUMP_LEN: u16 = 3;
/// A row of [`ROW`] that is none: the message closed without a choice.
const NO_ROW: u8 = 0xFF;

/// The trial of the fight in progress, as `scaling` applies it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Trial {
    /// The levels over the party's that the enemies are made for.
    pub(super) level: i8,
    /// The enemies' HP and the EXP they pay, in percent.
    pub(super) hp: u16,
    pub(super) exp: u16,
}

fn word(bus: &impl Bus, address: u32) -> u16 {
    u16::from_le_bytes([bus.read(address), bus.read(address + 1)])
}

fn write_word(bus: &mut impl Bus, address: u32, value: u16) {
    for (k, byte) in value.to_le_bytes().into_iter().enumerate() {
        bus.write(address + k as u32, byte);
    }
}

fn marked(read: &impl Fn(u32) -> u8) -> bool {
    MARKER.iter().enumerate().all(|(k, &byte)| read(TRIAL + k as u32) == byte)
}

/// Puts the trial's bytes in place when their marker is not, because the power-on fill of work RAM is random.
fn ensure(bus: &mut impl Bus) {
    if !marked(&|address| bus.read(address)) {
        for k in 0..TRIAL_LEN {
            bus.write(TRIAL + k, 0);
        }
        for (k, &byte) in MARKER.iter().enumerate() {
            bus.write(TRIAL + k as u32, byte);
        }
        bus.write(ROW, NO_ROW);
    }
}

fn phase_of(read: &impl Fn(u32) -> u8) -> u8 {
    if marked(read) { read(PHASE) } else { 0 }
}

/// The number a pack's gravity selector shows, from the slots it keeps it in; `None` while no selector of a pack is up (the
/// ship's own machine counts by its cursor).
#[must_use]
pub fn selected(wram: &[u8]) -> Option<u16> {
    let read = |address: u32| wram.get((address - 0x7E_0000) as usize).copied().unwrap_or(SLOT_END);
    (phase_of(&read) == SELECTING).then(|| {
        (0..=CELLS)
            .map(|cell| read(NUMBER_SLOTS + cell))
            .take_while(|&tile| tile != SLOT_END)
            .filter(|tile| (DIGIT_TILE..DIGIT_TILE + 10).contains(tile))
            .fold(0, |number, tile| number * 10 + u16::from(tile - DIGIT_TILE))
    })
}

/// The trial of the fight in progress: `Some` while the fight of a gravity trial is on.
#[must_use]
pub(super) fn trial(read: impl Fn(u32) -> u8) -> Option<Trial> {
    matches!(phase_of(&read), BATTLE | LADDER).then(|| Trial {
        level: read(LEVEL) as i8,
        hp: u16::from_le_bytes([read(HP), read(HP + 1)]),
        exp: u16::from_le_bytes([read(EXP), read(EXP + 1)]),
    })
}

/// Whether the trial of the fight in progress is a ladder's.
#[must_use]
pub(super) fn ladder_on(read: impl Fn(u32) -> u8) -> bool {
    phase_of(&read) == LADDER
}

/// The trial of a ladder's fight (`ladder`): its enemies are made as a gravity's are.
pub(super) fn begin_ladder(bus: &mut impl Bus, level: i8, hp: u16, exp: u16) {
    ensure(bus);
    clear(bus);
    bus.write(PHASE, LADDER);
    bus.write(LEVEL, level as u8);
    write_word(bus, HP, hp);
    write_word(bus, EXP, exp);
}

/// `value` times `percent` over 100, at most `max`.
#[must_use]
pub(super) fn percent(value: u64, percent: u16, max: u64) -> u64 {
    (value * u64::from(percent) / 100).min(max)
}

/// The base of the capsule's item, `None` when the image has none.
fn item(bus: &impl Bus) -> Option<u32> {
    ssd_mod::find(|address| bus.read(address), Family::Triggers, gravity::SLOT)
}

/// The scene of the machine on object `object` of pack map `map`, if a `[[machine]]` table names it.
#[must_use]
pub(super) fn machine_scene(bus: &impl Bus, map: u8, object: u8) -> Option<u8> {
    machine_in(bus, item(bus)?, map, object)
}

fn machine_in(bus: &impl Bus, base: u32, map: u8, object: u8) -> Option<u8> {
    let count = u32::from(bus.read(base));
    (0..count).map(|k| base + 1 + k * MACHINE_LEN as u32).find_map(|at| {
        (bus.read(at) == map && bus.read(at + 1) == object).then(|| bus.read(at + 2))
    })
}

/// The gravities of the item at `base`, from the smallest label.
fn gravities_in(bus: &impl Bus, base: u32) -> Vec<gravity::Gravity> {
    let machines = u32::from(bus.read(base));
    let at = base + 1 + machines * MACHINE_LEN as u32;
    let count = u32::from(bus.read(at));
    (0..count)
        .map(|k| at + 1 + k * GRAVITY_LEN as u32)
        .map(|row| gravity::Gravity {
            label: word(bus, row),
            group: bus.read(row + 2),
            level: bus.read(row + 3) as i8,
            hp: word(bus, row + 4),
            exp: word(bus, row + 6),
        })
        .collect()
}

fn gravities(bus: &impl Bus) -> Vec<gravity::Gravity> {
    item(bus).map(|base| gravities_in(bus, base)).unwrap_or_default()
}

/// The digits of `label`, the most significant first.
fn digits(label: u16) -> Vec<u8> {
    label.to_string().bytes().map(|digit| digit - b'0').collect()
}

/// Writes the number of a label in the window's cells (right-aligned, blank before it) and in the number slots.
fn draw_number(bus: &mut impl Bus, label: u16) {
    let digits = digits(label);
    for cell in 0..CELLS {
        let from_right = (CELLS - 1 - cell) as usize;
        let tile = if from_right < digits.len() {
            DIGIT_TILE + digits[digits.len() - 1 - from_right]
        } else {
            BLANK_TILE
        };
        let at = TILE_BUFFER + NUMBER_CELL + 2 * cell;
        bus.write(at, tile);
        bus.write(at + 1, TILE_ATTRIBUTE);
    }
    draw_number_slots(bus, label);
}

/// What the selector did with its frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Select {
    /// Not a trial's selector: the original's handler runs.
    Original,
    /// Nothing to do this frame.
    Idle,
    /// The window's rows changed: the game redraws them.
    Redraw,
    /// A was pressed: the handler is over and the message goes on.
    Done,
}

/// A frame of the selector (see the module documentation).
fn select(bus: &mut impl Bus) -> Select {
    let rows: Vec<u16> = match phase_of(&|address| bus.read(address)) {
        SELECTING => gravities(bus).iter().map(|row| row.label).collect(),
        CHOOSING => (1..=u16::from(bus.read(LEVEL))).collect(),
        _ => return Select::Original,
    };
    if rows.is_empty() {
        return Select::Done;
    }
    let cursor = usize::from(bus.read(CURSOR)).min(rows.len() - 1);
    if bus.read(DRAWN) == 0 {
        bus.write(CURSOR, cursor as u8);
        bus.write(DRAWN, 1);
        draw_number(bus, rows[cursor]);
        return Select::Redraw;
    }
    if bus.read(DRAWN) == CLOSED {
        return Select::Done;
    }
    if bus.read(KEYS_LOW) & KEY_A != 0 {
        bus.write(ROW, cursor as u8);
        draw_number(bus, rows[cursor]);
        keep_number(bus, rows[cursor]);
        // A choice's window goes before the scene goes on: the message's end leaves it on screen.
        if phase_of(&|address| bus.read(address)) == CHOOSING {
            for k in 0..TILE_BYTES {
                bus.write(TILE_BUFFER + k, 0);
            }
            bus.write(DRAWN, CLOSED);
            return Select::Redraw;
        }
        return Select::Done;
    }
    let next = match bus.read(KEYS_HIGH) & (KEY_UP | KEY_DOWN) {
        0 => return Select::Idle,
        KEY_UP => cursor.checked_sub(1).unwrap_or(rows.len() - 1),
        _ => (cursor + 1) % rows.len(),
    };
    bus.write(CURSOR, next as u8);
    draw_number(bus, rows[next]);
    Select::Redraw
}

/// `01:DA96`: the handler `$2D` (see the module documentation).
pub(super) fn select_wrapper(ctx: &mut Ctx<'_>) {
    let step = select(&mut Cpu(&mut *ctx));
    let next = match step {
        Select::Original => SELECT_KEY,
        Select::Idle => return,
        Select::Redraw => REDRAW,
        Select::Done => HANDLER_DONE,
    };
    ctx.set_m8(true);
    ctx.resume_at(next);
}

/// Starts the selector's message: the list in work RAM, the lists pointer at it, message 0.
fn start_selector(bus: &mut impl Bus, first_label: u16) {
    ensure(bus);
    for (k, &value) in LIST_WORDS.iter().enumerate() {
        write_word(bus, LIST + 2 * k as u32, value);
    }
    bus.write(MESSAGE_LISTS, LIST as u8);
    bus.write(MESSAGE_LISTS + 1, (LIST >> 8) as u8);
    bus.write(MESSAGE_LISTS + 2, (LIST >> 16) as u8);
    bus.write(PHASE, SELECTING);
    bus.write(ROW, NO_ROW);
    bus.write(DRAWN, 0);
    bus.write(CURSOR, 0);
    draw_number_slots(bus, first_label);
    write_word(bus, MESSAGE_NUMBER, 0);
    bus.write(MESSAGE_STATE, MESSAGE_UP);
    write_word(bus, MESSAGE_WORD, 0);
}

/// The number slots alone (the string's first draw reads them): blanks before the number fill it to [`CELLS`], so that the
/// word after it stays where it is whatever the number's length.
fn draw_number_slots(bus: &mut impl Bus, label: u16) {
    let digits = digits(label);
    let blanks = (CELLS as usize).saturating_sub(digits.len());
    let tiles = std::iter::repeat_n(BLANK_TILE, blanks)
        .chain(digits.iter().map(|&digit| DIGIT_TILE + digit))
        .chain([SLOT_END]);
    for (k, tile) in tiles.enumerate() {
        bus.write(NUMBER_SLOTS + k as u32, tile);
    }
}

/// The chosen number in the number slots without the blanks (a later message names it).
fn keep_number(bus: &mut impl Bus, label: u16) {
    let digits = digits(label);
    for (k, &digit) in digits.iter().enumerate() {
        bus.write(NUMBER_SLOTS + k as u32, DIGIT_TILE + digit);
    }
    bus.write(NUMBER_SLOTS + digits.len() as u32, SLOT_END);
}

/// Puts the game's own message lists back.
fn restore_lists(bus: &mut impl Bus) {
    for (k, &byte) in FIELD_LISTS.iter().enumerate() {
        bus.write(MESSAGE_LISTS + k as u32, byte);
    }
}

/// The trial is over (or never was): no phase, the lists back.
fn clear(bus: &mut impl Bus) {
    if marked(&|address| bus.read(address)) {
        if matches!(bus.read(PHASE), SELECTING | CHOOSING) {
            restore_lists(bus);
        }
        bus.write(PHASE, 0);
        bus.write(ROW, NO_ROW);
        bus.write(DRAWN, 0);
    }
}

/// The boot (`00:8000`): a reset in the middle of a trial leaves no trial.
pub(super) fn forget(bus: &mut impl Bus) {
    clear(bus);
}

/// A frame of `gravity` whose step is the command's first (see the module documentation). `at` is the script position of the
/// labels.
pub(super) fn run(bus: &mut impl Bus, pointer: u32, at: u16) -> Then {
    let phase = phase_of(&|address| bus.read(address));
    if phase == SELECTING && bus.read(MESSAGE_STATE) & MESSAGE_UP != 0 {
        // The selector is up: this command runs again next frame.
        scene_ext::set_offset(bus, at - 1);
        return Then::Tail;
    }
    if phase == SELECTING {
        restore_lists(bus);
        let rows = gravities(bus);
        let row = usize::from(bus.read(ROW));
        let Some(chosen) = rows.get(row).copied() else {
            clear(bus);
            story_battle::jump(bus, pointer, at + 2);
            return Then::Tail;
        };
        bus.write(PHASE, BATTLE);
        bus.write(LEVEL, chosen.level as u8);
        write_word(bus, HP, chosen.hp);
        write_word(bus, EXP, chosen.exp);
        scene_ext::set_offset(bus, at);
        story_battle::begin(bus, true);
        scene_ext::start_battle(bus, chosen.group);
        return Then::StartBattle;
    }
    // A fresh command (or the leftover of a trial that never ended): the selector starts.
    clear(bus);
    let rows = gravities(bus);
    let Some(first) = rows.first() else {
        story_battle::jump(bus, pointer, at + 2);
        return Then::Tail;
    };
    start_selector(bus, first.label);
    scene_ext::set_offset(bus, at - 1);
    Then::Tail
}

/// A later frame of `gravity`: the fight is over, and the story battle's result takes the command to its label.
pub(super) fn result(bus: &mut impl Bus, pointer: u32, at: u16) -> Then {
    clear(bus);
    story_battle::result(bus, pointer, at)
}

/// A frame of `choose <message>, <rows>` (`$60`): the pack's message with the selector's cursor, whose number runs from 1
/// to `rows` in the message's `{number}` (the ninth column of its third line, as the gravity's). When the message is
/// closed the scene goes on at the chosen one of the `jump`s that follow the command. `at` is the position of the operands.
/// A message the image does not hold, or a message closed with no choice, takes the last jump.
pub(super) fn choose(bus: &mut impl Bus, pointer: u32, at: u16) -> Then {
    let byte = |bus: &dyn Fn(u32) -> u8, k: u16| bus((pointer + u32::from(at + k)) & 0xFF_FFFF);
    let read = |address| bus.read(address);
    let number = u16::from_le_bytes([byte(&read, 0), byte(&read, 1)]);
    let rows = byte(&read, 2).max(1);
    let phase = phase_of(&read);
    let list = ssd_mod::find(read, Family::Message, number);
    let goes_on = |bus: &mut _, row: u8| {
        scene_ext::set_offset(bus, at + 3 + JUMP_LEN * u16::from(row.min(rows - 1)));
        Then::Tail
    };
    if phase == CHOOSING {
        if bus.read(MESSAGE_STATE) & MESSAGE_UP != 0 {
            scene_ext::set_offset(bus, at - 1);
            return Then::Tail;
        }
        let row = bus.read(ROW);
        clear(bus);
        return goes_on(bus, row);
    }
    clear(bus);
    let Some(list) = list else {
        return goes_on(bus, NO_ROW);
    };
    // The pack's list is its string alone (`D0tt`, the index, `FFFF`): the selector's handler goes after it.
    let string = [word(bus, list), word(bus, list + 2)];
    start_selector(bus, 1);
    for (k, value) in [0xFE82, string[0], string[1], 0xE02D, 0xFFFF].into_iter().enumerate() {
        write_word(bus, LIST + 2 * k as u32, value);
    }
    bus.write(PHASE, CHOOSING);
    bus.write(LEVEL, rows);
    scene_ext::set_offset(bus, at - 1);
    Then::Tail
}

/// Starts the scene of a machine, as `03:F7DE` does.
pub(super) fn start_scene(ctx: &mut Ctx<'_>, scene: u8) {
    ctx.write8(SCENE_ID, scene);
    ctx.write8(STATE_1648, SCENE_START);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A bus of sparse bytes: an unwritten address reads zero.
    #[derive(Default)]
    struct Memory(BTreeMap<u32, u8>);

    impl Bus for Memory {
        fn read(&self, address: u32) -> u8 {
            self.0.get(&address).copied().unwrap_or(0)
        }

        fn write(&mut self, address: u32, value: u8) {
            self.0.insert(address, value);
        }
    }

    const ITEM: u32 = 0x21_9000;

    /// The item of a capsule with one machine and the gravities (label, group, level, hp, exp) at `ITEM`.
    fn memory(rows: &[(u16, u8, i8, u16, u16)]) -> Memory {
        let capsule = gravity::Capsule {
            machines: vec![gravity::Machine { map: 66, object: 2, scene: 90 }],
            gravities: rows
                .iter()
                .map(|&(label, group, level, hp, exp)| gravity::Gravity {
                    label,
                    group,
                    level,
                    hp,
                    exp,
                })
                .collect(),
        };
        let mut memory = Memory::default();
        for (k, byte) in gravity::encode(&capsule).unwrap().into_iter().enumerate() {
            memory.write(ITEM + k as u32, byte);
        }
        // The image's directory: the magic, one family (triggers), its descriptor and its one entry, slot 4.
        let array = 0x20_8100_u32;
        let mut put = |at: u32, bytes: &[u8]| {
            for (k, &byte) in bytes.iter().enumerate() {
                memory.write(at + k as u32, byte);
            }
        };
        put(0x20_8000, &[b'S', b'S', b'D', b'P', 1, 1, 0, 0]);
        put(
            0x20_8008,
            &[
                Family::Triggers as u8,
                0,
                1,
                0,
                array as u8,
                (array >> 8) as u8,
                (array >> 16) as u8,
                0,
            ],
        );
        put(array, &[gravity::SLOT as u8, 0, ITEM as u8, (ITEM >> 8) as u8, (ITEM >> 16) as u8, 0]);
        memory
    }

    fn selecting(memory: &mut Memory) {
        ensure(memory);
        memory.write(PHASE, SELECTING);
    }

    fn cell(memory: &Memory, k: u32) -> (u8, u8) {
        let at = TILE_BUFFER + NUMBER_CELL + 2 * k;
        (memory.read(at), memory.read(at + 1))
    }

    #[test]
    fn the_item_gives_its_machines_and_its_gravities() {
        let memory = memory(&[(10, 120, 0, 100, 100), (1000, 121, 12, 900, 2500)]);
        assert_eq!(machine_in(&memory, ITEM, 66, 2), Some(90));
        assert_eq!(machine_in(&memory, ITEM, 66, 1), None);
        assert_eq!(machine_in(&memory, ITEM, 67, 2), None);
        let rows = gravities_in(&memory, ITEM);
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[1],
            gravity::Gravity { label: 1000, group: 121, level: 12, hp: 900, exp: 2500 }
        );
    }

    #[test]
    fn a_number_is_right_aligned_in_four_cells_and_its_slots_end_in_ff() {
        let mut memory = Memory::default();
        draw_number(&mut memory, 100);
        let tiles: Vec<u8> = (0..4).map(|k| cell(&memory, k).0).collect();
        assert_eq!(tiles, [BLANK_TILE, 0x81, 0x80, 0x80]);
        assert!((0..4).all(|k| cell(&memory, k).1 == TILE_ATTRIBUTE));
        let slots = |m: &Memory| (0..5).map(|k| m.read(NUMBER_SLOTS + k)).collect::<Vec<u8>>();
        assert_eq!(
            slots(&memory),
            [BLANK_TILE, 0x81, 0x80, 0x80, SLOT_END],
            "padded to four cells"
        );
        assert_eq!(
            NUMBER_CELL, 0x06DA,
            "the ninth column of the string's third line, before \"x Gravity\""
        );
        keep_number(&mut memory, 100);
        assert_eq!(slots(&memory)[..4], [0x81, 0x80, 0x80, SLOT_END]);
        draw_number(&mut memory, 1000);
        let tiles: Vec<u8> = (0..4).map(|k| cell(&memory, k).0).collect();
        assert_eq!(tiles, [0x81, 0x80, 0x80, 0x80]);
        draw_number(&mut memory, 50);
        let tiles: Vec<u8> = (0..4).map(|k| cell(&memory, k).0).collect();
        assert_eq!(tiles, [BLANK_TILE, BLANK_TILE, 0x85, 0x80], "the leftover digits are blanked");
        assert_eq!(memory.read(NUMBER_SLOTS + 4), SLOT_END);
    }

    #[test]
    fn the_selector_is_the_originals_outside_a_trials_selecting_phase() {
        let mut memory = memory(&[(10, 120, 0, 100, 100)]);
        assert_eq!(select(&mut memory), Select::Original);
        ensure(&mut memory);
        memory.write(PHASE, BATTLE);
        assert_eq!(select(&mut memory), Select::Original);
    }

    #[test]
    fn the_selector_draws_first_then_moves_with_the_pad_wrapping_and_takes_a_on_the_cursors_row() {
        let mut memory =
            memory(&[(10, 120, 0, 100, 100), (50, 121, 3, 200, 300), (1000, 122, 12, 900, 2500)]);
        selecting(&mut memory);
        assert_eq!(select(&mut memory), Select::Redraw, "the first frame draws");
        assert_eq!(cell(&memory, 2).0, 0x81);
        memory.write(KEYS_HIGH, KEY_DOWN);
        assert_eq!(select(&mut memory), Select::Redraw);
        assert_eq!((memory.read(CURSOR), cell(&memory, 3).0, cell(&memory, 2).0), (1, 0x80, 0x85));
        memory.write(KEYS_HIGH, KEY_DOWN);
        select(&mut memory);
        memory.write(KEYS_HIGH, KEY_DOWN);
        select(&mut memory);
        assert_eq!(memory.read(CURSOR), 0, "down from the last row wraps");
        memory.write(KEYS_HIGH, KEY_UP);
        select(&mut memory);
        assert_eq!(memory.read(CURSOR), 2, "up from the first row wraps");
        memory.write(KEYS_HIGH, 0);
        assert_eq!(select(&mut memory), Select::Idle);
        memory.write(KEYS_LOW, KEY_A);
        assert_eq!(select(&mut memory), Select::Done);
        assert_eq!(memory.read(ROW), 2);
        assert_eq!(cell(&memory, 0).0, 0x81, "1000 stays on the window");
    }

    #[test]
    fn the_trial_is_read_only_in_its_battle_phase_and_the_percent_saturates() {
        let mut memory = Memory::default();
        let read = |m: &Memory| trial(|address| m.read(address));
        assert_eq!(read(&memory), None, "no marker, no trial");
        ensure(&mut memory);
        assert_eq!(read(&memory), None);
        memory.write(PHASE, BATTLE);
        memory.write(LEVEL, (-3_i8) as u8);
        write_word(&mut memory, HP, 400);
        write_word(&mut memory, EXP, 800);
        assert_eq!(read(&memory), Some(Trial { level: -3, hp: 400, exp: 800 }));
        assert_eq!(percent(1000, 400, 65535), 4000);
        assert_eq!(percent(30000, 400, 65535), 65535);
        assert_eq!(percent(7, 150, 1 << 24), 10);
        forget(&mut memory);
        assert_eq!(read(&memory), None, "the boot forgets a trial");
    }

    /// A scene whose script is `gravity won, lost` at `SCRIPT`: the operands are at script position 1.
    const SCRIPT: u32 = 0x06_8100;

    fn scene(memory: &mut Memory) {
        memory.write(0x7E_00A5, SCRIPT as u8);
        memory.write(0x7E_00A6, (SCRIPT >> 8) as u8);
        memory.write(0x7E_00A7, (SCRIPT >> 16) as u8);
        for (k, byte) in [0x50, 0x20, 0x81, 0x30, 0x81].into_iter().enumerate() {
            memory.write(SCRIPT + k as u32, byte);
        }
    }

    #[test]
    fn the_command_starts_the_selector_waits_for_the_message_and_starts_the_chosen_battle() {
        let mut memory = memory(&[(10, 120, 0, 100, 100), (100, 121, 5, 400, 800)]);
        scene(&mut memory);
        let pointer = SCRIPT;
        assert_eq!(run(&mut memory, pointer, 1), Then::Tail);
        assert_eq!(memory.read(PHASE), SELECTING);
        assert_eq!(memory.read(MESSAGE_STATE), MESSAGE_UP);
        assert_eq!(memory.read(0x7E_01DC), 0, "back to the command");
        assert_eq!(
            [
                memory.read(MESSAGE_LISTS),
                memory.read(MESSAGE_LISTS + 1),
                memory.read(MESSAGE_LISTS + 2)
            ],
            [0x80, 0xFE, 0x7F]
        );
        assert_eq!(word(&memory, LIST + 4), 0x0046);
        assert_eq!(run(&mut memory, pointer, 1), Then::Tail, "still waiting");
        assert_eq!(memory.read(PHASE), SELECTING);
        // The player picks the second row; the message closes.
        memory.write(ROW, 1);
        memory.write(MESSAGE_STATE, 0);
        assert_eq!(run(&mut memory, pointer, 1), Then::StartBattle);
        assert_eq!(memory.read(PHASE), BATTLE);
        assert_eq!(memory.read(0x7E_0EA3), 121, "the row's group");
        assert_eq!(memory.read(0x7E_01DC), 1, "the offset is at the labels");
        assert_eq!(
            [
                memory.read(MESSAGE_LISTS),
                memory.read(MESSAGE_LISTS + 1),
                memory.read(MESSAGE_LISTS + 2)
            ],
            FIELD_LISTS
        );
        assert_eq!(trial(|a| memory.read(a)), Some(Trial { level: 5, hp: 400, exp: 800 }));
        result(&mut memory, pointer, 1);
        assert_eq!(trial(|a| memory.read(a)), None, "the trial ends with the fight");
    }

    #[test]
    fn the_number_of_a_packs_selector_is_read_back_from_its_slots() {
        let at = |address: u32| (address - 0x7E_0000) as usize;
        let mut wram = vec![0; 0x2_0000];
        assert_eq!(selected(&wram), None, "the ship's own machine");
        wram[at(TRIAL)..at(TRIAL) + 4].copy_from_slice(&MARKER);
        wram[at(PHASE)] = SELECTING;
        for (tiles, number) in [
            ([BLANK_TILE, BLANK_TILE, 0x81, 0x80, SLOT_END], 10),
            ([0x81, 0x80, 0x80, 0x85, SLOT_END], 1005),
        ] {
            wram[at(NUMBER_SLOTS)..at(NUMBER_SLOTS) + 5].copy_from_slice(&tiles);
            assert_eq!(selected(&wram), Some(number));
        }
    }

    #[test]
    fn a_message_closed_without_a_choice_and_a_set_without_gravities_go_to_the_lost_label() {
        let mut memory = memory(&[(10, 120, 0, 100, 100)]);
        scene(&mut memory);
        run(&mut memory, SCRIPT, 1);
        memory.write(MESSAGE_STATE, 0);
        assert_eq!(run(&mut memory, SCRIPT, 1), Then::Tail);
        assert_eq!(memory.read(PHASE), 0);
        assert_eq!(memory.read(0x7E_01DC), 0x30, "the lost label's offset");
        let mut none = memory_without_rows();
        scene(&mut none);
        assert_eq!(run(&mut none, SCRIPT, 1), Then::Tail);
        assert_eq!(none.read(PHASE), 0, "no selector for an empty table");
    }

    /// The image's directory holding the list of one narration message, `number`, whose string is `index`.
    fn message(number: u16, index: u16) -> Memory {
        let mut memory = Memory::default();
        let (array, list) = (0x20_8100_u32, 0x21_A000_u32);
        let mut put = |at: u32, bytes: &[u8]| {
            for (k, &byte) in bytes.iter().enumerate() {
                memory.write(at + k as u32, byte);
            }
        };
        put(0x20_8000, &[b'S', b'S', b'D', b'P', 1, 1, 0, 0]);
        put(0x20_8008, &[Family::Message as u8, 0, 1, 0, 0x00, 0x81, 0x20, 0]);
        let [low, high] = number.to_le_bytes();
        put(array, &[low, high, list as u8, (list >> 8) as u8, (list >> 16) as u8, 0]);
        let [low, high] = index.to_le_bytes();
        put(list, &[0x03, 0xD0, low, high, 0xFF, 0xFF]);
        memory
    }

    /// `choose 2410, 3` at the script's offset 1, its three jumps after it.
    fn choosing() -> Memory {
        let mut memory = message(2410, 0x0123);
        scene(&mut memory);
        for (k, byte) in [0x60, 0x6A, 0x09, 3].into_iter().enumerate() {
            memory.write(SCRIPT + k as u32, byte);
        }
        memory
    }

    #[test]
    fn choose_shows_its_message_with_a_cursor_of_its_rows_and_goes_on_at_the_chosen_jump() {
        let mut memory = choosing();
        assert_eq!(choose(&mut memory, SCRIPT, 1), Then::Tail);
        assert_eq!(memory.read(0x7E_01DC), 0, "back to the command");
        let list: Vec<u16> = (0..5).map(|k| word(&memory, LIST + 2 * k)).collect();
        assert_eq!(list, [0xFE82, 0xD003, 0x0123, 0xE02D, 0xFFFF], "the pack's own string");
        assert_eq!(select(&mut memory), Select::Redraw);
        assert_eq!(cell(&memory, 3).0, 0x81, "row 1");
        memory.write(KEYS_HIGH, KEY_UP);
        assert_eq!(select(&mut memory), Select::Redraw);
        assert_eq!(cell(&memory, 3).0, 0x83, "up from the first row is the last");
        memory.write(KEYS_HIGH, KEY_DOWN);
        select(&mut memory);
        select(&mut memory);
        assert_eq!(cell(&memory, 3).0, 0x82);
        memory.write(KEYS_HIGH, 0);
        memory.write(KEYS_LOW, KEY_A);
        assert_eq!(select(&mut memory), Select::Redraw, "the window goes");
        assert_eq!(select(&mut memory), Select::Done);
        assert_eq!(choose(&mut memory, SCRIPT, 1), Then::Tail, "still up");
        memory.write(MESSAGE_STATE, 0);
        assert_eq!(choose(&mut memory, SCRIPT, 1), Then::Tail);
        assert_eq!(memory.read(0x7E_01DC), 1 + 3 + 3, "the second jump");
        assert_eq!(memory.read(PHASE), 0);
        let lists: Vec<u8> = (0..3).map(|k| memory.read(MESSAGE_LISTS + k)).collect();
        assert_eq!(lists, FIELD_LISTS);
        assert_eq!(trial(|a| memory.read(a)), None, "no fight is made stronger");
    }

    #[test]
    fn choose_with_no_choice_made_takes_the_last_row_and_a_missing_message_too() {
        let mut memory = choosing();
        choose(&mut memory, SCRIPT, 1);
        memory.write(MESSAGE_STATE, 0);
        choose(&mut memory, SCRIPT, 1);
        assert_eq!(memory.read(0x7E_01DC), 1 + 3 + 6, "the last row, which stays");
        let mut none = message(2411, 0);
        scene(&mut none);
        for (k, byte) in [0x60, 0x6A, 0x09, 2].into_iter().enumerate() {
            none.write(SCRIPT + k as u32, byte);
        }
        assert_eq!(choose(&mut none, SCRIPT, 1), Then::Tail);
        assert_eq!(none.read(0x7E_01DC), 1 + 3 + 3);
        assert_eq!(none.read(PHASE), 0);
    }

    /// A `choose` closes its window with the A that takes the row: the tile map is cleared and redrawn, and only then the
    /// handler ends (a window left in the buffer would stay on screen while the scene goes on).
    #[test]
    fn a_choice_clears_its_window_before_the_handler_ends() {
        let mut memory = choosing();
        choose(&mut memory, SCRIPT, 1);
        assert_eq!(select(&mut memory), Select::Redraw, "the first draw of the number");
        memory.write(TILE_BUFFER + 0x500, 0x81);
        memory.write(KEYS_LOW, KEY_A);
        assert_eq!(select(&mut memory), Select::Redraw);
        let left = (0..TILE_BYTES).filter(|&k| memory.read(TILE_BUFFER + k) != 0).count();
        assert_eq!(left, 0, "the window is gone");
        assert_eq!(select(&mut memory), Select::Done);
    }

    fn memory_without_rows() -> Memory {
        memory(&[])
    }
}
