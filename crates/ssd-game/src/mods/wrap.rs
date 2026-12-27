//! Battle messages that name a pack's unit wrap at a word. The battle's strings (`message_table` 1) have their lines
//! broken by hand for the names of the original's units; the window holds [`WIDTH`] cells, and a name of up to
//! `NAME_CELLS` (15) makes a line such as "Android 19 drained" one cell too long, so that its last letter covers the
//! window's border. The engine writes a string as it finds it and has no wrap of its own (`docs/re/data/text-engine.md`).
//!
//! **The redirect.** [`super::families::string_wrapper`] runs after the engine has stored the string's pointer
//! (`01:CF63`). For a string of table 1 that holds a name slot (`FB`, `FA`, `F9`) whose name is a pack's (a unit, an
//! object or an attack of an overlay), [`wrap`] reads the original string and its slots: a name's cells are the length
//! of the name the slot holds, a number's the tiles of its slot up to the end (`$FF`). In a page with a line that passes
//! the [`WIDTH`]th cell, the page is laid out again from that line on: its line ends become spaces, and a space becomes a
//! line end where the next word would pass the window. A space and a line end are both one byte, so the offsets the
//! engine counts (`$071D`) stay what they are, and the string is copied to [`SCRATCH`], work RAM that nothing else of
//! the game or of the packs writes, where the pointer is sent. A string that needs no wrap, or holds a code the wrap does
//! not know (`E0` to `E7`, the inline phrases), is left as it is, and so is every message of a run without a pack name:
//! the original's output is untouched.
//!
//! Laying the whole rest of the page out again, not only the word that overflows, keeps the message at the lines it had
//! ("Android 19 drained 84 HP from Vegeta!" is three lines, not four with "drained" alone). The window shows three lines:
//! a page that would get a fourth is filled from its start, and if that is not enough the rest goes on a new page (`FE FF`
//! in place of a line end, one byte more), which waits for A like the original's. A name stuck to other tiles with no
//! space (`item "{name:1}"!`) has no word boundary: those lines stay as they are.
//!
//! **The stray apostrophes.** The original's message 149 has three apostrophes before the name of the one attacked
//! ("'''Saibai"). A Remastered run reads a copy without them, whoever the names are ([`unquote`]).
//!
//! **The missing page.** One dialogue of the original (table 2, string `$117`: Bulma's welcome in her house on Namek) has
//! no page end between its two sentences, and the second runs over the window's border and round the screen. A Remastered
//! run reads a copy with the page end ([`paged`]).
//!
//! **Dialogue inside its box.** A Remastered run lays out again every string whose lines leave their window
//! ([`super::boxes`]); in a battle that window is the business of the HD text pass.
//!
//! **Who leaves the party.** The original has one message for the guests of Namek who leave (table 3, string `$67`), and
//! "and Emi" is part of its text, although its scenes fill two name slots: Nail, Tsumuri or Maima leaves "and Emi" too. A
//! Remastered run reads a copy that names the slots in use, one or two ([`farewell`]).

use super::boxes::{self, Cells};
use super::objects::{
    ATTACK_NAME_TABLE, NAME_TABLE, UNIT_NAME_TABLE, guest_name_address, slot_name_address,
};
use super::redirect::overlay;
use ssd_oracle::Ctx;

/// The cells of a line of the battle's window (columns 8 to 24; column 25 is its border).
pub(super) const WIDTH: usize = 17;
/// The lines the window shows; a fourth is drawn under its border, as in the original's own three pages of four.
const HEIGHT: usize = 3;
/// Where the wrapped string is written ([`MAX_STRING`] bytes, to `$7F:F77F`): upper work RAM that no reference replay
/// writes, below the party that `scene_ext` keeps at `$7F:F800` during a story battle, while messages are read.
/// Rewritten whenever the engine asks for the string.
const SCRATCH: u32 = 0x7F_F700;
/// Where a dialogue laid out again is written ([`MAX_TEXT`] bytes, to `$7F:F6FF`): upper work RAM the original never
/// writes, apart from the battle's [`SCRATCH`].
const TEXT_SCRATCH: u32 = 0x7F_F500;
/// What [`TEXT_SCRATCH`] holds, for what reads the message from outside the game (`ssd_catalogue::engine::on_screen`,
/// which keys a translation by the original's pages): [`RELAID_MARKER`], `message_table`, `message_string` (a word), the
/// number of pages, and for each page of the copy the page of the original it comes from. `$7F:F480..F4FF`.
const RELAID: u32 = 0x7F_F480;
const RELAID_MARKER: u8 = 0xA5;
/// The pages a record holds.
const RELAID_PAGES: usize = 0x80 - 5;
/// The longest dialogue read and written; the original's longest is well under half of it.
const MAX_TEXT: usize = 0x200;
/// `game_mode` of a battle and of its menus, without bit 7.
const GAME_MODE: u32 = 0x7E_0024;
const BATTLE_MODES: [u8; 2] = [0x02, 0x04];
/// The longest string the wrap reads. The original's longest battle string is a fraction of it.
const MAX_STRING: usize = 128;
/// `message_name_slots`: three words (the index, then the type), for `FB`, `FA` and `F9`.
const NAME_SLOTS: u32 = 0x7E_1640;
/// `message_number_slots`: three `$FF`-ended tile strings of 16 bytes, for `F8`, `F7` and `F6`.
const NUMBER_SLOTS: u32 = 0x7E_1610;
const NUMBER_SLOT_LEN: u32 = 0x10;
/// The type bits of a name slot, in the order the engine tests them (`01:D115`): a unit, an object, an attack, the table at
/// `02:B204`.
const TYPE_UNIT: u8 = 0x80;
const TYPE_OBJECT: u8 = 0x40;
const TYPE_ATTACK: u8 = 0x20;
const TYPE_OTHER: u8 = 0x10;
/// The tables of bank 2, and the longest name the wrap believes (the game's own are far shorter).
const NAME_BANK: u32 = 0x02_0000;
const OTHER_NAME_TABLE: u16 = 0xB204;
const LONGEST_NAME: u32 = 24;
/// `message_table` of the battle's messages and its address.
const TABLE: u32 = 0x7E_0733;
const BATTLE_TABLE: u8 = 1;
/// `message_table` of the dialogue, whose portrait code has one operand.
const DIALOGUE_TABLE: u8 = 2;
const DIALOGUE_PORTRAIT_LEN: usize = 2;
/// `message_table` of the narration, its string for the guests who leave, and `message_string`.
const NARRATION_TABLE: u8 = 3;
const FAREWELL: u16 = 0x67;
const STRING: u32 = 0x7E_0723;

/// What a slot of a message fills in: the cells of the three names and of the three numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Slots {
    pub names: [usize; 3],
    pub numbers: [usize; 3],
    /// Which of the names are a pack's.
    pub pack: [bool; 3],
}

/// The codes of a string the wrap reads.
const SPACE: u8 = 0x01;
const APOSTROPHE: u8 = 0x42;
const LETTER_S: u8 = 0x53;
const END: u8 = 0xFF;
const PAGE: u8 = 0xFE;
const CLOSE: u8 = 0xFD;
const PORTRAIT: u8 = 0xF4;
/// The portrait code and its operands in a battle string: `F4 nn mm`.
const PORTRAIT_LEN: usize = 3;
const NAME_CODES: [u8; 3] = [0xFB, 0xFA, 0xF9];
const NUMBER_CODES: [u8; 3] = [0xF8, 0xF7, 0xF6];
/// The inline phrases, which the wrap does not measure.
const PHRASES: std::ops::RangeInclusive<u8> = 0xE0..=0xE7;
/// The codes of the engine (`01:CFB4`) between the phrases and the slots that the wrap does not know.
const UNKNOWN: std::ops::RangeInclusive<u8> = 0xF0..=0xF5;

/// What the engine does with the code at a place of a string, for the wrap.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    /// A space: a cell that is skipped.
    Space,
    /// A line end (`FF`, not followed by another).
    Line,
    /// The end of a page (`FE FF`).
    Page,
    /// The end of the string (`FF FF`, or `FD`).
    End,
    /// A code that takes no cell (the portrait).
    Skip,
    /// A tile, a name or a number: that many cells.
    Cells(usize),
}

/// The step at `at` and the place after it; `None` for a code the wrap does not know. `pack` is set when the step is
/// the name slot of a pack's name.
fn step(string: &[u8], at: usize, slots: &Slots, pack: &mut bool) -> Option<(Step, usize)> {
    let code = string[at];
    Some(match code {
        SPACE => (Step::Space, at + 1),
        END if string.get(at + 1) == Some(&END) => (Step::End, at + 2),
        END => (Step::Line, at + 1),
        PAGE => (Step::Page, at + 2),
        CLOSE => (Step::End, at + 1),
        PORTRAIT => (Step::Skip, at + PORTRAIT_LEN),
        code if PHRASES.contains(&code) || UNKNOWN.contains(&code) => return None,
        code => {
            let cells = if let Some(slot) = NAME_CODES.iter().position(|&name| name == code) {
                *pack |= slots.pack[slot];
                slots.names[slot]
            } else if let Some(slot) = NUMBER_CODES.iter().position(|&number| number == code) {
                slots.numbers[slot]
            } else {
                1
            };
            (Step::Cells(cells), at + 1)
        }
    })
}

/// The string `string` (up to its `FF FF` or `FD`) laid out again for the window, given the cells of its slots: a page
/// with a line that is too long is filled word by word from that line on. Its line ends from there become spaces, and a
/// space becomes a line end where the next word would pass the window's last cell. A space and a line end are one byte
/// each, so the string keeps its length. A page that would then have more than [`HEIGHT`] lines is filled from its start;
/// one that still has more goes on a new page, as the original's long messages do: `FE` is put before the line end that
/// follows the third line. `None` when nothing changes, when the string holds a code the wrap does not know, when it uses
/// no slot of a pack's name, or when the pages would make it longer than [`MAX_STRING`].
pub(super) fn wrap(string: &[u8], slots: &Slots) -> Option<Vec<u8>> {
    let (unquoted, dropped) = unquote(string);
    let string = &unquoted[..];
    let mut out = string.to_vec();
    let mut breaks = Vec::new();
    let mut pack = false;
    let mut page = 0;
    while page < string.len() {
        // The page's first line that passes the window, and where the page ends.
        let (mut at, mut column, mut line) = (page, 0, page);
        let mut overflow = None;
        let end = loop {
            if at >= string.len() {
                break at;
            }
            let (step, next) = step(string, at, slots, &mut pack)?;
            match step {
                Step::Space => column += 1,
                Step::Line => (column, line) = (0, next),
                Step::Cells(cells) => {
                    if column + cells > WIDTH && overflow.is_none() {
                        overflow = Some(line);
                    }
                    column += cells;
                }
                Step::Skip => {}
                Step::Page | Step::End => break at,
            }
            at = next;
        };
        if let Some(start) = overflow {
            fill(&mut out, string, start, end, slots)?;
            let mut ends = line_ends_of(&out, page, end, slots)?;
            if ends.len() >= HEIGHT {
                fill(&mut out, string, page, end, slots)?;
                ends = line_ends_of(&out, page, end, slots)?;
                breaks.extend(ends.into_iter().skip(HEIGHT - 1).step_by(HEIGHT));
            }
        }
        if string.get(end) != Some(&PAGE) {
            break;
        }
        page = end + 2;
    }
    // From the last to the first, so that the places before stay where they are.
    for &at in breaks.iter().rev() {
        out.insert(at, PAGE);
    }
    (pack && (dropped || out != string) && out.len() <= MAX_STRING).then_some(out)
}

/// The original's battle message 149 writes three apostrophes before the name of the one attacked, which show as stray
/// marks ("'''Saibai"): they are dropped before a name slot.
/// Returns the string and whether any were dropped.
fn unquote(string: &[u8]) -> (Vec<u8>, bool) {
    let mut out = string.to_vec();
    for code in NAME_CODES {
        let quoted = [APOSTROPHE, APOSTROPHE, APOSTROPHE, code];
        while let Some(at) = out.windows(quoted.len()).position(|w| w == quoted) {
            out.drain(at..at + 3);
        }
    }
    let dropped = out.len() != string.len();
    (out, dropped)
}

/// The dialogue `string` with a page end (`FE FF`) before each portrait that comes in the middle of a line, where the
/// original's text goes on past the window; `None` when there is no such portrait. A portrait at the start of a line only
/// changes the face, and stays as it is.
fn paged(string: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(string.len() + 2);
    let (mut at, mut line) = (0, true);
    while at < string.len() {
        if string[at] == PORTRAIT {
            if !line {
                out.extend([PAGE, END]);
            }
            let end = (at + DIALOGUE_PORTRAIT_LEN).min(string.len());
            out.extend(&string[at..end]);
            (at, line) = (end, true);
            continue;
        }
        // Spaces draw nothing: a portrait after them is still at the start of the line
        line = string[at] == END || (line && string[at] == SPACE);
        out.push(string[at]);
        at += 1;
    }
    (out.len() > string.len() && out.len() <= MAX_TEXT).then_some(out)
}

/// The farewell `string` (`{name:1} and Emi`, then `leave the group.`) with the names of the slots in use (`present`, the
/// first two): both with the original's "and", or one with the verb in the singular. `None` when no slot is in use, or
/// when the string does not have that form (a changed ROM).
fn farewell(string: &[u8], present: [bool; 2]) -> Option<Vec<u8>> {
    let line = string.iter().position(|&code| code == END)?;
    let (names, rest) = string.split_at(line);
    let mut words = names.split(|&code| code == SPACE);
    let (first, and, _emi) = (words.next()?, words.next()?, words.next()?);
    if first != [NAME_CODES[0]] || and.is_empty() || words.any(|word| !word.is_empty()) {
        return None;
    }
    let verb = rest.iter().position(|&code| code == SPACE)?;
    let mut out = match present {
        [true, true] => [first, &[SPACE], and, &[SPACE, NAME_CODES[1]]].concat(),
        [true, false] => vec![NAME_CODES[0]],
        [false, true] => vec![NAME_CODES[1]],
        [false, false] => return None,
    };
    out.extend(&rest[..verb]);
    if present != [true, true] {
        out.push(LETTER_S);
    }
    out.extend(&rest[verb..]);
    Some(out)
}

/// The places of the line ends of the page from `page` to `end`.
fn line_ends_of(string: &[u8], page: usize, end: usize, slots: &Slots) -> Option<Vec<usize>> {
    let (mut at, mut ends) = (page, Vec::new());
    while at < end {
        let (step, next) = step(string, at, slots, &mut false)?;
        if step == Step::Line {
            ends.push(at);
        }
        at = next;
    }
    Some(ends)
}

/// Fills the page from `start` to `end` word by word into `out`.
fn fill(out: &mut [u8], string: &[u8], start: usize, end: usize, slots: &Slots) -> Option<()> {
    let (mut at, mut column, mut word, mut space): (usize, usize, usize, Option<usize>) =
        (start, 0, 0, None);
    while at < end {
        let (step, next) = step(string, at, slots, &mut false)?;
        match step {
            Step::Space | Step::Line => {
                // A line end of the original is a space now; the fill puts the line ends where they are needed.
                out[at] = SPACE;
                (column, word, space) = (column + 1, 0, Some(at));
            }
            Step::Cells(cells) => {
                if column + cells > WIDTH
                    && let Some(space) = space.take()
                {
                    out[space] = END;
                    column = word;
                }
                column += cells;
                word += cells;
            }
            Step::Skip | Step::Page | Step::End => {}
        }
        at = next;
    }
    Some(())
}

/// The address of the name a slot holds (its length byte, then its tiles), and whether the name is a pack's; `None` for
/// an empty slot.
fn name_address(ctx: &Ctx<'_>, slot: u32) -> Option<(u32, bool)> {
    let (id, kind) = (ctx.peek8(slot), ctx.peek8(slot + 1));
    let table = if kind & TYPE_UNIT != 0 {
        UNIT_NAME_TABLE
    } else if kind & TYPE_OBJECT != 0 {
        NAME_TABLE
    } else if kind & TYPE_ATTACK != 0 {
        ATTACK_NAME_TABLE
    } else if kind & TYPE_OTHER != 0 {
        OTHER_NAME_TABLE
    } else {
        return None;
    };
    let pack = slot_name_address(table, u16::from(id), |family, id| overlay(ctx, family, id));
    let address =
        pack.or_else(|| guest_name_address(ctx, table, u16::from(id))).unwrap_or_else(|| {
            NAME_BANK | u32::from(ctx.peek16(NAME_BANK + u32::from(table) + 2 * u32::from(id)))
        });
    Some((address, pack.is_some()))
}

/// The cells of the name a slot holds, and whether the name is a pack's.
fn name_cells(ctx: &Ctx<'_>, slot: u32) -> (usize, bool) {
    name_address(ctx, slot).map_or((0, false), |(address, pack)| {
        (u32::from(ctx.peek8(address)).min(LONGEST_NAME) as usize, pack)
    })
}

/// Whether a slot names someone: the original's scenes fill the slot of a guest who is not there with a unit whose name
/// is a space.
fn names_someone(ctx: &Ctx<'_>, slot: u32) -> bool {
    let cells = name_cells(ctx, slot).0 as u32;
    name_address(ctx, slot)
        .is_some_and(|(address, _)| (1..=cells).any(|k| ctx.peek8(address + k) != SPACE))
}

/// The cells of the number slot at `slot`: its tiles up to the `$FF`.
fn number_cells(ctx: &Ctx<'_>, slot: u32) -> usize {
    (0..NUMBER_SLOT_LEN).take_while(|&k| ctx.peek8(slot + k) != END).count()
}

/// The slots of the message under way.
fn slots_of(ctx: &Ctx<'_>) -> Slots {
    let mut slots = Slots::default();
    for k in 0..3 {
        (slots.names[k], slots.pack[k]) = name_cells(ctx, NAME_SLOTS + 2 * k as u32);
        slots.numbers[k] = number_cells(ctx, NUMBER_SLOTS + NUMBER_SLOT_LEN * k as u32);
    }
    slots
}

/// The string `byte_at` gives from its start (`byte_at(k)` its `k`th byte), up to its end: `FF FF`, or `FD` with the two
/// bytes that follow it. The engine reads those: when the text speed writes several characters a frame, it stops the
/// run after an `FF` or an `FE`, not after an `FD` (`01:CD27`).
pub(super) fn read_string(byte_at: impl Fn(u32) -> u8) -> Vec<u8> {
    read_within(byte_at, MAX_STRING)
}

/// [`read_string`] for a string of at most `max` bytes.
fn read_within(byte_at: impl Fn(u32) -> u8, max: usize) -> Vec<u8> {
    let mut string = Vec::new();
    // Two bytes are left for what follows an `FD`.
    for k in 0..max as u32 - 2 {
        let byte = byte_at(k);
        string.push(byte);
        if byte == CLOSE {
            string.extend([byte_at(k + 1), byte_at(k + 2)]);
            return string;
        }
        if byte == END && string.len() > 1 && string[string.len() - 2] == END {
            return string;
        }
    }
    // No end within the limit: not a string the wrap understands.
    Vec::new()
}

/// Writes `string` to the scratch, laid out again as [`wrap`] does when a pack's name passes the window, and returns the
/// scratch's address (`forms`, a string of its own making).
pub(super) fn write_wrapped(ctx: &mut Ctx<'_>, string: Vec<u8>) -> u32 {
    let string = wrap(&string, &slots_of(ctx)).unwrap_or(string);
    for (k, byte) in (0..).zip(string.into_iter().take(MAX_STRING)) {
        ctx.write8(SCRATCH + k, byte);
    }
    SCRATCH
}

/// The string pointer the engine has just stored (`$00..$02`), sent to the copy when the message needs one: a pack's name
/// to wrap, or, in a Remastered run, the apostrophes of message 149 and a dialogue that leaves its box ([`boxed`]).
pub(super) fn redirect(ctx: &mut Ctx<'_>, pointer: u32) -> Option<u32> {
    let table = ctx.peek8(TABLE);
    let battle = BATTLE_MODES.contains(&(ctx.peek8(GAME_MODE) & 0x7F));
    let (copy, at) = if table == BATTLE_TABLE && (battle || slots_of(ctx).pack.contains(&true)) {
        (battle_copy(ctx, pointer)?, SCRATCH)
    } else if crate::cheats::remastered(ctx) {
        let (copy, origins) = boxed(ctx, table, pointer)?;
        record(ctx, table, &origins);
        (copy, TEXT_SCRATCH)
    } else {
        return None;
    };
    for (k, byte) in (0..).zip(copy) {
        ctx.write8(at + k, byte);
    }
    Some(at)
}

/// Writes the record of the copy at [`TEXT_SCRATCH`] ([`RELAID`]).
fn record(ctx: &mut Ctx<'_>, table: u8, origins: &[u8]) {
    let origins = &origins[..origins.len().min(RELAID_PAGES)];
    let [low, high] = ctx.peek16(STRING).to_le_bytes();
    let head = [RELAID_MARKER, table, low, high, origins.len() as u8];
    for (k, &byte) in (0..).zip(head.iter().chain(origins)) {
        ctx.write8(RELAID + k, byte);
    }
}

/// Forgets the copy recorded ([`RELAID`]): the engine is reading a string anew, maybe not from the copy.
pub(super) fn forget(ctx: &mut Ctx<'_>) {
    if ctx.peek8(RELAID) == RELAID_MARKER {
        ctx.write8(RELAID, 0);
    }
}

/// The page of `string` each page of `copy` comes from, `copy` having page ends of its own where [`paged`] added them.
fn origins(string: &[u8], copy: &[u8]) -> Vec<u8> {
    let (mut out, mut page, mut at, mut k) = (vec![0], 0, 0, 0);
    while k < copy.len() {
        if copy[k..].starts_with(&[PAGE, END]) {
            if string.get(at..at + 2) == Some(&[PAGE, END]) {
                (page, at) = (page + 1, at + 2);
            }
            out.push(page);
            k += 2;
        } else {
            (at, k) = (at + usize::from(string.get(at) == copy.get(k)), k + 1);
        }
    }
    out
}

/// The copy of a string out of a battle that a Remastered run reads: with the missing page end of a dialogue
/// ([`paged`]), the names of the guests who leave ([`farewell`]) and the face written as a black tile
/// ([`boxes::mistyped_portrait`]), and laid out inside its box ([`boxes::fit`]). With it, the page of the original each of
/// its pages comes from.
fn boxed(ctx: &Ctx<'_>, table: u8, pointer: u32) -> Option<(Vec<u8>, Vec<u8>)> {
    let window = boxes::box_of(table)?;
    let string = read_within(|k| ctx.peek8(pointer + k), MAX_TEXT);
    let mended = match table {
        BATTLE_TABLE => {
            let (unquoted, dropped) = unquote(&string);
            boxes::mistyped_portrait(&unquoted).or_else(|| dropped.then_some(unquoted))
        }
        DIALOGUE_TABLE => paged(&string),
        NARRATION_TABLE if ctx.peek16(STRING) == FAREWELL => {
            let present = [0, 2].map(|k| names_someone(ctx, NAME_SLOTS + k));
            farewell(&string, present)
        }
        _ => None,
    };
    let slots = slots_of(ctx);
    let cells = Cells { names: slots.names, numbers: slots.numbers };
    let read = mended.as_ref().unwrap_or(&string);
    // Only the dialogue's mending adds page ends: the others keep the original's pages
    let of_read = |copy: &[u8]| origins(if table == DIALOGUE_TABLE { &string } else { copy }, copy);
    let fitted = boxes::fit(read, window, &cells).filter(|(copy, _)| copy.len() <= MAX_TEXT);
    match fitted {
        Some((copy, pages)) => {
            let of_read = of_read(read);
            let pages = pages.iter().filter_map(|&page| of_read.get(usize::from(page)).copied());
            Some((copy, pages.collect()))
        }
        None => mended.map(|copy| {
            let pages = of_read(&copy);
            (copy, pages)
        }),
    }
}

/// The copy a battle string needs, if any.
fn battle_copy(ctx: &Ctx<'_>, pointer: u32) -> Option<Vec<u8>> {
    let slots = slots_of(ctx);
    let pack = slots.pack.contains(&true);
    if !pack && !crate::cheats::remastered(ctx) {
        return None;
    }
    let string = read_string(|k| ctx.peek8(pointer + k));
    if pack {
        return wrap(&string, &slots);
    }
    let (unquoted, dropped) = unquote(&string);
    dropped.then_some(unquoted)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A string as a test writes it: a space is `01`, `{name:N}` and `{number:N}` their codes, any other character a
    /// letter's tile (the wrap counts cells, not letters), a newline a line end, the end `FF FF`.
    fn string(text: &str) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut rest = text;
        while let Some(c) = rest.chars().next() {
            let token = |name: &str, codes: [u8; 3]| {
                rest.strip_prefix(&format!("{{{name}:"))
                    .map(|after| (codes[usize::from(after.as_bytes()[0] - b'1')], name.len() + 4))
            };
            if let Some((code, len)) =
                token("name", NAME_CODES).or_else(|| token("number", NUMBER_CODES))
            {
                bytes.push(code);
                rest = &rest[len..];
                continue;
            }
            bytes.push(match c {
                ' ' => SPACE,
                '\n' => END,
                '\'' => APOSTROPHE,
                _ => 0x20,
            });
            rest = &rest[c.len_utf8()..];
        }
        bytes.extend([END, END]);
        bytes
    }

    /// The original's "'''" before a name (battle message 149) is dropped in a message that has a pack's name.
    #[test]
    fn the_apostrophes_before_a_packs_name_are_dropped() {
        let message = string(
            "{name:1}
attacks
'''{name:2}!",
        );
        let pack = Slots { names: [7, 11, 0], numbers: [0; 3], pack: [false, true, false] };
        assert_eq!(
            wrap(&message, &pack),
            Some(string(
                "{name:1}
attacks
{name:2}!"
            ))
        );
        // The attacker is the pack's, the one attacked is not: dropped all the same.
        let attacker = Slots { pack: [true, false, false], ..pack };
        assert!(wrap(&message, &attacker).is_some());
        // No pack's name at all: the string is the original's.
        let original = Slots { pack: [false; 3], ..pack };
        assert_eq!(wrap(&message, &original), None);
        // A Remastered run reads that one without them, and every other string as it is.
        let plain = string("{name:1}\nattacks\n{name:2}!");
        assert_eq!(unquote(&message), (plain.clone(), true));
        assert_eq!(unquote(&plain), (plain.clone(), false));
        // Apostrophes elsewhere stay.
        assert_eq!(wrap(&string("It''' {name:2}"), &pack), None);
    }

    #[test]
    fn a_second_sentence_in_the_middle_of_a_line_goes_on_a_page_of_its_own() {
        let face = 0x6B;
        let run_on = [PORTRAIT, face, 0x20, END, SPACE, 0x21, PORTRAIT, face, 0x22, END, END];
        let fixed =
            [PORTRAIT, face, 0x20, END, SPACE, 0x21, PAGE, END, PORTRAIT, face, 0x22, END, END];
        assert_eq!(paged(&run_on), Some(fixed.to_vec()));
        assert_eq!(paged(&fixed), None, "a string with its page end");
        // A face that changes at the start of a line
        let faces = [PORTRAIT, 0x09, 0x20, END, PORTRAIT, 0x61, 0x21, END, END];
        assert_eq!(paged(&faces), None);
        assert_eq!(paged(&[0x20, PAGE, END, SPACE, PORTRAIT, 0x0A, 0x21, END, END]), None);
        // A portrait's number is not a code
        assert_eq!(paged(&[PORTRAIT, PORTRAIT, 0x20, END, END]), None);
        assert_eq!(paged(&[]), None);
    }

    #[test]
    fn a_farewell_names_the_guests_who_leave_and_nobody_else() {
        // `{name:1} and Emi ` and `leave the group.`, with made-up letters
        let (one, two) = (NAME_CODES[0], NAME_CODES[1]);
        let end = [END, 0x21, 0x22, SPACE, 0x23, END, END];
        let message = [&[one, SPACE, 0x24, 0x25, SPACE, 0x26, 0x27, SPACE][..], &end].concat();
        let both = [&[one, SPACE, 0x24, 0x25, SPACE, two][..], &end].concat();
        assert_eq!(farewell(&message, [true, true]), Some(both));
        let alone = |name| vec![name, END, 0x21, 0x22, LETTER_S, SPACE, 0x23, END, END];
        assert_eq!(farewell(&message, [true, false]), Some(alone(one)));
        assert_eq!(farewell(&message, [false, true]), Some(alone(two)));
        assert_eq!(farewell(&message, [false, false]), None);
        // Another text
        assert_eq!(farewell(&end, [true, false]), None);
        assert_eq!(farewell(&[0x20, SPACE, 0x24, SPACE, 0x26, END, END], [true, false]), None);
        assert_eq!(farewell(&[], [true, false]), None);
    }

    fn slots(first: usize, second: usize) -> Slots {
        Slots { names: [first, second, 0], numbers: [2, 0, 0], pack: [true; 3] }
    }

    /// The cells each line of a string draws, up to its last drawn cell (a space at a line's end is not drawn).
    fn lines(bytes: &[u8], slots: &Slots) -> Vec<usize> {
        let (mut rows, mut spaces, mut at) = (vec![0], 0, 0);
        while at < bytes.len() {
            match bytes[at] {
                END if bytes.get(at + 1) == Some(&END) => break,
                CLOSE => break,
                END => (rows.push(0), spaces = 0).0,
                SPACE => spaces += 1,
                // The page's end takes no cell; the line end after it starts the next page's first row.
                PAGE => {}
                code => {
                    let cells = match NAME_CODES.iter().position(|&n| n == code) {
                        Some(slot) => slots.names[slot],
                        None => match NUMBER_CODES.iter().position(|&n| n == code) {
                            Some(slot) => slots.numbers[slot],
                            None => 1,
                        },
                    };
                    *rows.last_mut().unwrap() += spaces + cells;
                    spaces = 0;
                }
            }
            at += 1;
        }
        rows
    }

    fn line_ends(bytes: &[u8]) -> usize {
        bytes.iter().map(|&byte| usize::from(byte == END)).sum()
    }

    fn draining() -> Vec<u8> {
        string("{name:1} drained\n{number:1} HP from\n{name:2}!")
    }

    #[test]
    fn a_long_first_name_sends_the_last_word_of_its_line_down() {
        // "Android 19" is 10 cells: "Android 19 drained" is 18, one over.
        let slots = slots(10, 6);
        let original = draining();
        assert_eq!(lines(&original, &slots)[0], 18);
        let wrapped = wrap(&original, &slots).expect("wraps");
        assert_eq!(wrapped.len(), original.len(), "the offsets the engine counts do not move");
        let rows = lines(&wrapped, &slots);
        assert_eq!(rows, [10, 13, 12], "name / drained and the number / the rest and the name");
        assert!(rows.iter().all(|&cells| cells <= WIDTH), "{rows:?}");
    }

    #[test]
    fn the_longest_names_never_pass_the_window() {
        let original = draining();
        for first in 1..=15 {
            for second in 1..=15 {
                let slots = slots(first, second);
                let wrapped = wrap(&original, &slots).unwrap_or_else(|| original.clone());
                let rows = lines(&wrapped, &slots);
                // A line of only a name has no space to wrap at; names are at most 15 cells.
                assert!(
                    rows.iter().all(|&cells| cells <= WIDTH),
                    "names {first} and {second}: {rows:?}"
                );
            }
        }
    }

    #[test]
    fn a_string_that_fits_is_left_alone() {
        let slots = slots(8, 6);
        assert_eq!(wrap(&draining(), &slots), None);
    }

    #[test]
    fn a_string_without_a_pack_name_is_left_alone_whatever_its_length() {
        let mut slots = slots(12, 12);
        slots.pack = [false; 3];
        assert_eq!(wrap(&draining(), &slots), None);
    }

    #[test]
    fn the_message_of_a_name_alone_on_its_line_has_nothing_to_wrap() {
        let slots = slots(15, 6);
        let used = string("{name:1}\n\"Solar Flare!\"");
        assert_eq!(wrap(&used, &slots), None);
    }

    #[test]
    fn a_quoted_word_wraps_whole_after_the_name() {
        // `{name:1} "Kame` / `hame ha!"`: the name, a space and the opening quote start the word.
        let slots = slots(12, 0);
        let original = string("{name:1} \"Kame\nhame ha!\"");
        let wrapped = wrap(&original, &slots).expect("wraps");
        assert_eq!(
            lines(&wrapped, &slots),
            [12, 15],
            "the quote's word, its line end and the rest fill a line"
        );
    }

    /// A string that closes itself (`FD`) is followed by `FF FF` in the game's data, and the engine reads them: with a fast
    /// text speed it writes several characters a frame and stops that run after an `FF`, not after the `FD`. A copy
    /// without them would have the engine write whatever an earlier, longer string left behind (a stray letter).
    #[test]
    fn the_copy_of_a_string_that_closes_itself_keeps_what_ends_it() {
        let data = [0x05, CLOSE, END, END, 0x09];
        assert_eq!(read_string(|k| data[k as usize]), data[..4]);
        let data = [0x05, END, END, 0x09];
        assert_eq!(read_string(|k| data[k as usize]), data[..3], "an end of its own");
    }

    #[test]
    fn a_page_starts_a_new_line_count() {
        let slots = slots(14, 0);
        let mut original = string("{name:1} hits\nhard!");
        original.truncate(original.len() - 2);
        original.extend([PAGE, END]);
        original.extend(string("{name:1} falls"));
        let wrapped = wrap(&original, &slots).expect("wraps");
        let page = wrapped.iter().position(|&byte| byte == PAGE).unwrap();
        // The first page's name takes 14 cells and "hits" 5 more: filled again as "name" and "hits hard!", one line end.
        // The second page's "falls" does too, and its end is the string's `FF FF`.
        assert_eq!(line_ends(&wrapped[..page]), 1);
        assert_eq!(line_ends(&wrapped[page + 2..]), 3);
    }

    #[test]
    fn a_page_that_fits_keeps_its_own_line_ends() {
        let slots = slots(5, 0);
        let mut original = string(
            "{name:1}
says hi",
        );
        original.truncate(original.len() - 2);
        original.extend([PAGE, END]);
        original.extend(string("{name:1} cannot stand it any more"));
        let wrapped = wrap(&original, &slots).expect("wraps");
        let page = wrapped.iter().position(|&byte| byte == PAGE).unwrap();
        assert_eq!(wrapped[..page], original[..page], "the first page is the original's");
        assert_ne!(wrapped[page..], original[page..]);
        let rows = lines(&wrapped[page + 2..], &slots);
        assert!(rows.iter().all(|&cells| cells <= WIDTH), "{rows:?}");
    }

    /// The lines of each page of a string.
    fn pages(bytes: &[u8]) -> Vec<usize> {
        let (mut pages, mut at) = (vec![1], 0);
        while at < bytes.len() {
            match bytes[at] {
                END if bytes.get(at + 1) == Some(&END) => break,
                CLOSE => break,
                END => *pages.last_mut().unwrap() += 1,
                PAGE => (pages.push(1), at += 1).0,
                PORTRAIT => at += PORTRAIT_LEN - 1,
                _ => {}
            }
            at += 1;
        }
        pages
    }

    #[test]
    fn a_page_that_would_get_a_fourth_line_is_filled_from_its_start() {
        // "name is gone" is 20 cells. Filled from that line on, "is gone" would be a fourth line; from the start, the two
        // short lines share one.
        let slots = slots(12, 0);
        let original = string(
            "Oh
no,
{name:1} is gone",
        );
        let wrapped = wrap(&original, &slots).expect("wraps");
        assert_eq!(wrapped.len(), original.len());
        assert_eq!(pages(&wrapped), [3]);
        assert_eq!(lines(&wrapped, &slots), [6, 15, 4]);
    }

    #[test]
    fn what_does_not_fit_three_lines_goes_on_a_new_page() {
        let slots = slots(15, 15);
        let original = draining();
        let wrapped = wrap(&original, &slots).expect("wraps");
        assert_eq!(pages(&wrapped), [3, 1]);
        // The line end between the third line and the fourth is a page end now: one byte more.
        assert_eq!(wrapped.len(), original.len() + 1);
        let end = wrapped.iter().position(|&byte| byte == PAGE).expect("a page end");
        assert_eq!(wrapped[end + 1], END);
        assert_eq!(wrapped[end + 2], NAME_CODES[1]);
        assert!(lines(&wrapped[..end], &slots).iter().all(|&cells| cells <= WIDTH));
    }

    #[test]
    fn no_page_of_the_wrap_has_more_than_three_lines() {
        let original = draining();
        for first in 1..=15 {
            for second in 1..=15 {
                let slots = slots(first, second);
                let wrapped = wrap(&original, &slots).unwrap_or_else(|| original.clone());
                let pages = pages(&wrapped);
                assert!(pages.iter().all(|&lines| lines <= HEIGHT), "{first} {second}: {pages:?}");
            }
        }
    }

    #[test]
    fn an_inline_phrase_is_a_string_the_wrap_does_not_touch() {
        let mut original = vec![NAME_CODES[0], SPACE, 0xE0, SPACE, 0x05];
        original.extend([END, END]);
        assert_eq!(wrap(&original, &slots(15, 0)), None);
    }

    #[test]
    fn a_long_word_without_a_space_stays_as_it_is() {
        let slots = slots(15, 0);
        let original = string("{name:1}Kamehameha!");
        assert_eq!(wrap(&original, &slots), None);
    }

    /// The battle's strings as the game has them (the table `07:8F82`, 338 strings), read from the ROM at `$SSD_ROM_PATH`.
    fn battle_strings() -> Vec<Vec<u8>> {
        let path = std::env::var("SSD_ROM_PATH").expect("SSD_ROM_PATH");
        let rom = ssd_rom::normalize(&std::fs::read(path).unwrap(), None).unwrap().bytes;
        // Bank 7 of the LoROM image: `$07:8000` is the file offset `$38000`.
        let at = |address: usize| 0x38000 + (address & 0x7FFF);
        (0..338)
            .map(|k| {
                let pointer = at(0x8F82 + 2 * k);
                let start = at(usize::from(rom[pointer]) | usize::from(rom[pointer + 1]) << 8);
                let mut string = Vec::new();
                for &byte in &rom[start..start + MAX_STRING] {
                    string.push(byte);
                    let n = string.len();
                    if byte == CLOSE || (byte == END && n > 1 && string[n - 2] == END) {
                        break;
                    }
                }
                string
            })
            .collect()
    }

    /// Every battle string with every length of its names, 1 to 15 cells, and a number of 8 (the widest): no line passes
    /// the window unless it has no space to break at, and no page the wrap wrote has more than the window's three lines.
    #[test]
    #[ignore = "needs the game's ROM (SSD_ROM_PATH)"]
    fn every_battle_string_with_every_name_fits_the_window() {
        let (mut checked, mut wrapped, mut too_many) = (0, 0, Vec::new());
        let (mut unwrappable, mut fits_13, mut paged) = (Vec::new(), true, 0);
        for (index, original) in battle_strings().iter().enumerate() {
            let named: Vec<bool> = NAME_CODES.iter().map(|code| original.contains(code)).collect();
            if !named.contains(&true) {
                continue;
            }
            let range = |used: bool| if used { 1..=15 } else { 1..=1 };
            for a in range(named[0]) {
                for b in range(named[1]) {
                    for c in range(named[2]) {
                        let slots = Slots { names: [a, b, c], numbers: [8; 3], pack: [true; 3] };
                        checked += 1;
                        let text = wrap(original, &slots);
                        wrapped += usize::from(text.is_some());
                        let text = text.unwrap_or_else(|| original.clone());
                        let rows = lines(&text, &slots);
                        if text != *original {
                            paged += usize::from(text.len() > original.len());
                            if pages(&text).iter().any(|&lines| lines > HEIGHT)
                                && !too_many.contains(&index)
                            {
                                too_many.push(index);
                            }
                        }
                        if rows.iter().any(|&cells| cells > WIDTH) {
                            fits_13 &= [a, b, c].iter().any(|&cells| cells > 13);
                            if !unwrappable.contains(&index) {
                                unwrappable.push(index);
                            }
                        }
                    }
                }
            }
        }
        println!(
            "{checked} fillings, {wrapped} wrapped, {paged} given a page; over three lines: {too_many:?}; too wide: \
             {unwrappable:?}"
        );
        // Four strings stick a name to other tiles with no space between (battle:286 `"{name:1}…"` and the three of the
        // found item, `item "{name:1}"!`): a name of 14 or 15 cells overflows there, and no word boundary is near. A name
        // of 13 cells or fewer fits every string.
        assert_eq!(too_many, [0_usize; 0], "a wrapped page has more lines than the window");
        assert!(fits_13, "a name of 13 cells or fewer passes the window");
        assert_eq!(unwrappable, [98, 99, 100, 286]);
    }
}
