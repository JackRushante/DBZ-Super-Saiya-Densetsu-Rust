//! An enemy changes form in the middle of a battle: a pack unit's `next_form` (`[[unit]]` `next_form`, `form_at`,
//! `form_skippable`, `form_line`; `Family::UnitForm`, `docs/mods/tables.md`) and the scene command `battle.form`
//! (`docs/mods/scenes.md`). Every hook declines for a unit without a next form, so a run without one is the original's.
//!
//! **The original's road** (`docs/re/data/battle.md`, "An enemy's next form"): Zarbon and Frieza withdraw at an HP floor
//! (`05:A4F5`), the battle is won, the end of the win (`05:9010`) shows the enemy's line and battle message 61, "{name:1} is
//! transforming…", sets `battle_phase` `$16`, and the battle's end (`05:983A`) builds the next form's group with the record
//! builder (`01:F692`, `01:F719`) and starts a battle again. A pack's form takes the same builder and the same message, in
//! the battle that goes on: the other enemies and the party stay as they are.
//!
//! **The hit** ([`hit`], from `scaling`'s hook at `05:A46E`, after the HP subtraction): a hit on side B whose unit has a next
//! form, which leaves its HP at or under the floor (`form_at` percent of the maximum), or takes it to 0 or below when the
//! form is not `form_skippable`, leaves the enemy standing (at least 1 HP) and marks the change ([`PENDING`]). The hit's
//! message ("took N damage!", or a drain's) gets two more pages ([`redirect`]): the pack's line, when the rule names one,
//! and battle message 61 with the enemy's name.
//!
//! **The attack's end** ([`attack_end`], from `story_battle`'s hook at `05:9FA8`): the objective of `battle.until` is tested
//! first, so that a fight it ends is won with the form that stands; otherwise the marked enemy changes ([`change`]): the
//! form left behind pays its EXP with the game's award (`1D:8C33`, as the withdrawal does at `05:A528`) and counts for the
//! battle's money, and the record builder `01:F719` runs for its slot alone (the other slots' flags are put aside for the
//! call): the new unit's row, the pack's when it has one, at full HP and KI, scaled by `enemy_scaling` as a battle of the
//! same kind, with its wide BP. Its paralysis is cleared.
//!
//! The mod state block bytes `+4A` to `+4F` ([`PENDING`]) hold the mark and the forms left behind; the record builder's hook
//! clears them at every battle's start, so nothing is saved.

use super::scene_ext::{Bus, Cpu};
use super::state::{BLOCK, ENEMY_HIGH, ENEMY_SLOTS, MARKER, MARKER_AT, SIDE_HIGH, enemy_record};
use ssd_mod::Family;
use ssd_mod::pose::{LEFT_FORMS, LEFT_LEN, LEFT_MARKER};
use ssd_mod::tables::{
    FORM_AT_AT, FORM_FLAGS_AT, FORM_LINE, FORM_LINE_AT, FORM_NEXT_AT, FORM_SKIPPABLE, MAX_FORM_AT,
};
use ssd_oracle::{Ctx, ReturnKind};

/// The scene command `battle.form <enemy slot>, <unit>`.
pub(super) const COMMAND: u8 = 0x54;

/// `01:F719`: the enemy record builder (RTL, M8 X16): every slot whose flags are not zero gets its unit's row.
const BUILD: u32 = 0x01_F719;
/// `1D:8C33`: the EXP award of one beaten enemy (RTL): the slot of `$14C5`, its unit from `$17C1`.
const AWARD: u32 = 0x1D_8C33;

/// The side record of the enemies, and the enemy slot it holds (`battle_enemy_offset`, `$20` a slot).
const SIDE_B: u32 = 0x7E_1440;
const ENEMY_OFFSET: u32 = 0x7E_14C5;
/// The unit of each enemy slot the EXP award reads (`05:973E` writes it at a battle's start).
const EXP_UNITS: u32 = 0x7E_17C1;
/// `in_battle`: `$FF` in a battle.
const IN_BATTLE: u32 = 0x7E_0364;
/// `$1700`: the sides the story protects from damage (bit 1 side B).
const PROTECTION: u32 = 0x7E_1700;
const SIDE_B_PROTECTED: u8 = 0x02;

/// A record's flags (bit 6: it stands), unit, level, HP and maximum HP, paralysis, class and character, and its length.
const FLAGS: u32 = 0x00;
const UNIT: u32 = 0x01;
const LEVEL: u32 = 0x02;
const HP: u32 = 0x03;
const MAX_HP: u32 = 0x0A;
const PARALYSIS: u32 = 0x19;
const CLASS: u32 = 0x1B;
const CHARACTER: u32 = 0x1C;
const RECORD: u32 = 0x20;
const STANDING: u8 = 0x40;

/// The mod state block's bytes: the enemy slot plus one of the change under way, the unit it becomes and a check of the two
/// (the power-on fill of work RAM is random); then the forms left behind in this battle, their levels and their classes.
pub(super) const PENDING: usize = 0x4A;
const NEXT: usize = 0x4B;
const CHECK: usize = 0x4C;
const LEFT: usize = 0x4D;
const LEFT_LEVELS: usize = 0x4E;
const LEFT_CLASSES: usize = 0x4F;
/// The bytes from [`PENDING`].
pub(super) const BYTES: usize = 6;
const CHECK_KEY: u8 = 0x5A;

/// The battle messages "{name:2} took {num:1} damage!" and "{name:1} drained {num:1} HP from {name:2}!", which a hit
/// returns, and "{name:1} is transforming…", which the original shows before a next form (`05:9132`).
const TOOK_DAMAGE: u16 = 1;
const DRAINED: u16 = 84;
const TRANSFORMING: u16 = 61;
/// The battle's strings (table 1): their word pointers in bank 7.
const BATTLE_STRINGS: u32 = 0x07_8F82;
const BATTLE_TABLE: u8 = 1;
/// The three name slots of a message (`message_name_slots`: the id, then the type) and the codes that write them.
const NAME_SLOTS: u32 = 0x7E_1640;
const NAME_CODES: [u8; 3] = [0xFB, 0xFA, 0xF9];
const TYPE_UNIT: u8 = 0x80;

/// The codes of a string: a space, a line end, a page end (`FE FF`), a portrait (`F4 nn` in the dialogue), the name and
/// number slots, the close.
const SPACE: u8 = 0x01;
const LINE_END: u8 = 0xFF;
const PAGE_END: u8 = 0xFE;
const PORTRAIT: u8 = 0xF4;
const SLOTS: std::ops::RangeInclusive<u8> = 0xF6..=0xFB;
const CLOSE: u8 = 0xFD;
/// The cells of a line of the battle's window and the lines a page shows.
const WIDTH: usize = 17;
const HEIGHT: usize = 3;
/// The longest string the battle's window is given here (the scratch the wrap writes to).
const MAX_STRING: usize = 128;

/// A unit's next form: the unit, the floor in percent, whether a blow from above the floor to 0 beats it, and the line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Form {
    pub next: u8,
    pub floor: u8,
    pub skippable: bool,
    pub line: Option<u16>,
}

fn at(offset: usize) -> u32 {
    BLOCK + offset as u32
}

fn word(bus: &impl Bus, at: u32) -> u16 {
    u16::from_le_bytes([bus.read(at), bus.read(at + 1)])
}

fn store(bus: &mut impl Bus, at: u32, value: u16) {
    let [low, high] = value.to_le_bytes();
    bus.write(at, low);
    bus.write(at + 1, high);
}

/// The next form of `unit`, `None` for a unit without one.
pub(super) fn form(bus: &impl Bus, unit: u8) -> Option<Form> {
    let item = ssd_mod::find(|address| bus.read(address), Family::UnitForm, u16::from(unit))?;
    let flags = bus.read(item + FORM_FLAGS_AT);
    Some(Form {
        next: bus.read(item + FORM_NEXT_AT),
        floor: bus.read(item + FORM_AT_AT),
        skippable: flags & FORM_SKIPPABLE != 0,
        line: (flags & FORM_LINE != 0).then(|| word(bus, item + FORM_LINE_AT)),
    })
}

/// The HP floor of a form: `percent` (at most 99) of `maximum`, rounded down. At 0 it is the original's rule, the end of
/// the HP.
#[must_use]
pub(super) fn floor(maximum: u16, percent: u8) -> u16 {
    let percent = u32::from(percent).min(MAX_FORM_AT as u32);
    (u32::from(maximum) * percent / 100) as u16
}

/// The change under way: the enemy slot and the unit it becomes, when the bytes agree.
fn pending(bus: &impl Bus) -> Option<(u32, u8)> {
    let (slot, next) = (bus.read(at(PENDING)), bus.read(at(NEXT)));
    let valid =
        (1..=ENEMY_SLOTS as u8).contains(&slot) && bus.read(at(CHECK)) == slot ^ next ^ CHECK_KEY;
    valid.then(|| (u32::from(slot - 1), next))
}

fn mark(bus: &mut impl Bus, slot: u32, next: u8) {
    let slot = slot as u8 + 1;
    bus.write(at(PENDING), slot);
    bus.write(at(NEXT), next);
    bus.write(at(CHECK), slot ^ next ^ CHECK_KEY);
}

/// The packs' directory (`$20:8000`): its magic, version, count of families and first descriptor (8 bytes each).
const DIRECTORY: u32 = 0x20_8000;
const DESCRIPTORS: u32 = DIRECTORY + 8;

/// Whether the image holds a next form at all. Without one this module writes nothing, not even its own bytes, so that a
/// run without such a unit leaves work RAM as the original does.
fn in_image(bus: &impl Bus) -> bool {
    has_forms(|address| bus.read(address))
}

/// [`in_image`], read through `read`.
fn has_forms(read: impl Fn(u32) -> u8) -> bool {
    let magic = (0..4).all(|k| read(DIRECTORY + k) == b"SSDP"[k as usize]);
    magic
        && read(DIRECTORY + 4) == 1
        && (0..u32::from(read(DIRECTORY + 5)))
            .any(|index| read(DESCRIPTORS + 8 * index) == Family::UnitForm as u8)
}

/// Forgets the change under way: an objective has ended the fight with the form that stands.
pub(super) fn forget(bus: &mut impl Bus) {
    if !in_image(bus) {
        return;
    }
    for offset in [PENDING, NEXT, CHECK] {
        bus.write(at(offset), 0);
    }
}

/// The enemy of `slot` was `before` and is now `unit`: the note the Enhanced picture reads ([`LEFT_FORMS`]).
fn note_left(bus: &mut impl Bus, slot: u32, before: u8, unit: u8) {
    if !noted(bus) {
        for k in LEFT_MARKER.len()..LEFT_LEN {
            bus.write(LEFT_FORMS + k as u32, 0xFF);
        }
        for (k, &byte) in LEFT_MARKER.iter().enumerate() {
            bus.write(LEFT_FORMS + k as u32, byte);
        }
    }
    let at = LEFT_FORMS + (LEFT_MARKER.len() as u32) + 2 * slot;
    bus.write(at, unit);
    bus.write(at + 1, before);
}

/// Whether the notes of the forms left are there.
fn noted(bus: &impl Bus) -> bool {
    LEFT_MARKER.iter().enumerate().all(|(k, &byte)| bus.read(LEFT_FORMS + k as u32) == byte)
}

/// A battle's records are built: no change is under way and no form is left behind.
pub(super) fn battle_start(bus: &mut impl Bus) {
    // (a scene's `battle.form` needs no next form in the image; without notes nothing is written)
    if noted(bus) {
        for k in 0..LEFT_MARKER.len() {
            bus.write(LEFT_FORMS + k as u32, 0);
        }
    }
    if !in_image(bus) {
        return;
    }
    for offset in PENDING..PENDING + BYTES {
        bus.write(at(offset), 0);
    }
}

/// The forms left behind in this battle: how many, the sum of their levels and of their classes (each held to a byte).
pub(super) fn left_behind(read: impl Fn(u32) -> u8) -> (u32, u32, u32) {
    // Without the data the bytes are not this module's: no battle start has cleared them.
    let count = if has_forms(&read) { u32::from(read(at(LEFT))) } else { 0 };
    if count == 0 {
        return (0, 0, 0);
    }
    (count, u32::from(read(at(LEFT_LEVELS))), u32::from(read(at(LEFT_CLASSES))))
}

/// The hit on the record `target` has been taken off its HP (`lethal`: the HP went to 0 or below). Whether the enemy stays
/// standing for a change of form, at least 1 HP; the change is marked for the attack's end.
pub(super) fn hit(bus: &mut impl Bus, target: u32, lethal: bool) -> bool {
    if target != SIDE_B || bus.read(PROTECTION) & SIDE_B_PROTECTED != 0 {
        return false;
    }
    let Some(form) = form(bus, bus.read(SIDE_B + UNIT)) else { return false };
    let slot = u32::from(word(bus, ENEMY_OFFSET)) / RECORD;
    if slot >= ENEMY_SLOTS {
        return false;
    }
    let marked = pending(bus).is_some_and(|(pending, _)| pending == slot);
    let hp = if lethal { 0 } else { word(bus, SIDE_B + HP) };
    let changes = marked
        || if lethal {
            !form.skippable
        } else {
            hp <= floor(word(bus, SIDE_B + MAX_HP), form.floor)
        };
    if !changes {
        return false;
    }
    store(bus, SIDE_B + HP, hp.max(1));
    if !marked {
        mark(bus, slot, form.next);
    }
    true
}

/// The registers the record builder and the award are called with: 8-bit A, 16-bit X and Y, the direct page and the data
/// bank 0 (both read work RAM through absolute addresses).
pub(super) fn call(ctx: &mut Ctx<'_>, address: u32) -> bool {
    ctx.set_m8(true);
    ctx.set_x8(false);
    ctx.set_d(0);
    ctx.set_dbr(0);
    ctx.call_original(address, ReturnKind::Rtl).is_ok()
}

/// An attack is over and its objective has not ended the fight: the change it marked is made.
pub(super) fn attack_end(ctx: &mut Ctx<'_>) {
    let mut bus = Cpu(&mut *ctx);
    if !in_image(&bus) {
        return;
    }
    let Some((slot, next)) = pending(&bus) else { return };
    forget(&mut bus);
    // The mark is the rule of the unit that stands in the slot, or a stale one.
    let unit = bus.read(enemy_record(slot) + UNIT);
    if form(&bus, unit).is_some_and(|form| form.next == next) {
        change(ctx, slot, next);
    }
}

/// The enemy of `slot` becomes `unit`, in the battle in progress: the form left behind pays its EXP and counts for the money,
/// and the record builder gives the slot the new unit at full HP and KI. Whether it changed: an empty slot, one whose enemy
/// is down, and a slot out of range are left alone.
pub(super) fn change(ctx: &mut Ctx<'_>, slot: u32, unit: u8) -> bool {
    let record = enemy_record(slot);
    if slot >= ENEMY_SLOTS || ctx.peek8(record + FLAGS) & STANDING == 0 {
        return false;
    }
    let registers = ctx.registers();
    let before = ctx.peek8(record + UNIT);
    leave_behind(ctx, slot);
    build(ctx, slot, unit);
    note_left(&mut Cpu(&mut *ctx), slot, before, unit);
    ctx.set_registers(registers);
    true
}

/// The game's EXP award for the enemy in `slot`, as when it is beaten: added to the battle's.
pub(super) fn award(ctx: &mut Ctx<'_>, slot: u32) {
    let record = enemy_record(slot);
    let offset = ctx.peek16(ENEMY_OFFSET);
    ctx.write16(ENEMY_OFFSET, (slot * RECORD) as u16);
    let unit = ctx.peek8(record + UNIT);
    ctx.write8(EXP_UNITS + slot, unit);
    call(ctx, AWARD);
    ctx.write16(ENEMY_OFFSET, offset);
}

/// The form of `slot` is left behind: its EXP is added to the battle's, and it counts for the money.
fn leave_behind(ctx: &mut Ctx<'_>, slot: u32) {
    award(ctx, slot);
    let record = enemy_record(slot);
    // The money counts the forms left behind where a battle start has cleared the count: a pack with `next_form` data.
    if !in_image(&Cpu(&mut *ctx)) {
        return;
    }
    let add = |ctx: &mut Ctx<'_>, offset: usize, value: u8| {
        let sum = ctx.peek8(at(offset)).saturating_add(value);
        ctx.write8(at(offset), sum);
    };
    add(ctx, LEFT, 1);
    add(ctx, LEFT_LEVELS, ctx.peek8(record + LEVEL));
    add(ctx, LEFT_CLASSES, ctx.peek8(record + CLASS));
}

/// The record builder for `slot` alone, with `unit`: the other slots' flags, wide BP parts, the charged moves and this
/// module's bytes are put back after it.
fn build(ctx: &mut Ctx<'_>, slot: u32, unit: u8) {
    let record = enemy_record(slot);
    let others: Vec<u32> = (0..ENEMY_SLOTS).filter(|&other| other != slot).collect();
    let flags: Vec<u8> = others.iter().map(|&other| ctx.peek8(enemy_record(other))).collect();
    let live = MARKER.iter().enumerate().all(|(k, &byte)| ctx.peek8(MARKER_AT + k as u32) == byte);
    let high = |slot: u32| BLOCK + (ENEMY_HIGH + 2 * slot as usize) as u32;
    let highs: Vec<u16> = others.iter().map(|&other| ctx.peek16(high(other))).collect();
    let own: Vec<u8> = (PENDING..PENDING + BYTES).map(|offset| ctx.peek8(at(offset))).collect();
    let notes: [u8; LEFT_LEN] = std::array::from_fn(|k| ctx.peek8(LEFT_FORMS + k as u32));
    for &other in &others {
        ctx.write8(enemy_record(other), 0);
    }
    ctx.write8(record + UNIT, unit);
    ctx.write8(record + CHARACTER, unit);
    if live {
        ctx.write16(high(slot), 0);
    }
    super::scaling::rebuild_same_kind(ctx);
    let charges = super::moves::charges(&Cpu(&mut *ctx));
    super::scaling::with_the_battles_choice(ctx, |ctx| {
        call(ctx, BUILD);
    });
    super::moves::put_back(&mut Cpu(&mut *ctx), charges.as_ref(), slot);
    for (k, &other) in others.iter().enumerate() {
        ctx.write8(enemy_record(other), flags[k]);
        if live {
            ctx.write16(high(other), highs[k]);
        }
    }
    for (k, &byte) in (PENDING..).zip(&own) {
        ctx.write8(at(k), byte);
    }
    for (k, &byte) in notes.iter().enumerate() {
        ctx.write8(LEFT_FORMS + k as u32, byte);
    }
    ctx.write8(record + PARALYSIS, 0);
    ctx.write8(EXP_UNITS + slot, unit);
    // The side record that holds the slot's enemy is its copy.
    if u32::from(ctx.peek16(ENEMY_OFFSET)) == slot * RECORD {
        for k in 0..RECORD {
            let byte = ctx.peek8(record + k);
            ctx.write8(SIDE_B + k, byte);
        }
        let side = BLOCK + (SIDE_HIGH + 2) as u32;
        let wide = ctx.peek16(high(slot));
        if live || wide != 0 {
            ctx.write16(side, wide);
        }
    }
}

/// `battle.form <enemy slot>, <unit>` (`$54`): the change at once, in a battle; nothing outside one. The offset moves past
/// the operands.
pub(super) fn command(ctx: &mut Ctx<'_>) {
    let mut bus = Cpu(&mut *ctx);
    let (pointer, offset) = (super::scene_ext::pointer(&bus), super::scene_ext::offset(&bus));
    let [slot, unit] = super::scene_ext::operand(&bus, pointer, offset).to_le_bytes();
    super::scene_ext::set_offset(&mut bus, offset + 2);
    if bus.read(IN_BATTLE) == 0xFF && bus.read(enemy_record(u32::from(slot)) + UNIT) != unit {
        change(ctx, u32::from(slot), unit);
    }
}

/// The string pointer the engine has just stored, sent to a copy with the change's pages when the message is the hit's of an
/// enemy that changes. Called by the string reader's hook before the money and the wrap.
pub(super) fn redirect(ctx: &mut Ctx<'_>, pointer: u32) -> Option<u32> {
    let string = ctx.peek16(crate::data::MESSAGE_STRING);
    if ctx.peek8(crate::data::MESSAGE_TABLE) != BATTLE_TABLE
        || !matches!(string, TOOK_DAMAGE | DRAINED)
    {
        return None;
    }
    let (slot, _) = pending(&Cpu(&mut *ctx))?;
    let unit = ctx.peek8(enemy_record(slot) + UNIT);
    let line = form(&Cpu(&mut *ctx), unit)?.line.and_then(|line| line_text(ctx, line));
    let hit = super::wrap::read_string(|k| ctx.peek8(pointer + k));
    let transforming = BATTLE_STRINGS + 2 * u32::from(TRANSFORMING);
    let transforming = 0x07_0000 | u32::from(ctx.peek16(transforming));
    let transforming = super::wrap::read_string(|k| ctx.peek8(transforming + k));
    let names: Vec<(u8, u8)> = (0..3)
        .map(|k| (ctx.peek8(NAME_SLOTS + 2 * k), ctx.peek8(NAME_SLOTS + 2 * k + 1)))
        .collect();
    let code = names
        .iter()
        .position(|&(id, kind)| id == ctx.peek8(SIDE_B + UNIT) && kind & TYPE_UNIT != 0)
        .map_or(NAME_CODES[1], |k| NAME_CODES[k]);
    let combined = combine(&hit, line.as_deref(), &transforming, code)?;
    Some(super::wrap::write_wrapped(ctx, combined))
}

/// The tiles of the first string of the pack's message `number`, the window's codes left out; `None` without one.
fn line_text(ctx: &Ctx<'_>, number: u16) -> Option<Vec<u8>> {
    let bus = |address: u32| ctx.peek8(address);
    let list = ssd_mod::find(bus, Family::Message, number)?;
    let word = |k: u32| u16::from_le_bytes([ctx.peek8(list + k), ctx.peek8(list + k + 1)]);
    let family = match word(0) {
        0xD002 => Family::String2,
        0xD003 => Family::String3,
        _ => return None,
    };
    let string = ssd_mod::find(bus, family, word(2))?;
    Some(super::wrap::read_string(|k| ctx.peek8(string + k)))
}

/// The hit's message `hit`, then a page of the `line` laid out for the battle's window, then a page of `transforming` with
/// its name written by `code`; `None` when the string would not fit the scratch even without the line.
fn combine(hit: &[u8], line: Option<&[u8]>, transforming: &[u8], code: u8) -> Option<Vec<u8>> {
    let body = |string: &[u8]| {
        let end = string
            .iter()
            .position(|&byte| byte == CLOSE)
            .unwrap_or_else(|| string.len().saturating_sub(2));
        string[..end].to_vec()
    };
    let close = |string: &[u8]| {
        string
            .iter()
            .position(|&byte| byte == CLOSE)
            .map_or_else(|| vec![LINE_END, LINE_END], |end| string[end..].to_vec())
    };
    if hit.is_empty() || transforming.is_empty() {
        return None;
    }
    let tail: Vec<u8> = body(transforming)
        .into_iter()
        .map(|byte| if byte == NAME_CODES[0] { code } else { byte })
        .chain(close(transforming))
        .collect();
    let make = |line: Option<&[u8]>| {
        let mut out = body(hit);
        if let Some(line) = line {
            out.extend([PAGE_END, LINE_END]);
            out.extend(lay_out(line));
        }
        out.extend([PAGE_END, LINE_END]);
        out.extend(&tail);
        out
    };
    let full = make(line);
    if full.len() <= MAX_STRING {
        return Some(full);
    }
    let short = make(None);
    (short.len() <= MAX_STRING).then_some(short)
}

/// The text of a dialogue or narration string laid out for the battle's window: its words, the portrait and the slots left
/// out, in lines of at most [`WIDTH`] cells and pages of [`HEIGHT`] lines (a page of the string starts a page). Lines end
/// with `FF`, pages with `FE FF`; nothing ends the last line.
#[must_use]
pub(super) fn lay_out(string: &[u8]) -> Vec<u8> {
    // The pages of the string, each a list of words.
    let mut pages: Vec<Vec<Vec<u8>>> = vec![Vec::new()];
    let mut word: Vec<u8> = Vec::new();
    let mut k = 0;
    let flush = |pages: &mut Vec<Vec<Vec<u8>>>, word: &mut Vec<u8>| {
        if !word.is_empty() {
            pages.last_mut().expect("a page").push(std::mem::take(word));
        }
    };
    while k < string.len() {
        let byte = string[k];
        match byte {
            PORTRAIT => k += 1,
            CLOSE => break,
            LINE_END if string.get(k + 1) == Some(&LINE_END) => break,
            PAGE_END => {
                flush(&mut pages, &mut word);
                pages.push(Vec::new());
                k += 1;
            }
            SPACE | LINE_END => flush(&mut pages, &mut word),
            _ if SLOTS.contains(&byte) || (0xE0..=0xE7).contains(&byte) || byte >= 0xF0 => {}
            _ => word.push(byte),
        }
        k += 1;
    }
    flush(&mut pages, &mut word);
    let mut out = Vec::new();
    for words in pages.into_iter().filter(|words| !words.is_empty()) {
        let mut lines: Vec<Vec<u8>> = vec![Vec::new()];
        for mut word in words {
            loop {
                let line = lines.last_mut().expect("a line");
                if line.is_empty() && word.len() <= WIDTH {
                    line.extend(&word);
                    break;
                }
                if !line.is_empty() && line.len() + 1 + word.len() <= WIDTH {
                    line.push(SPACE);
                    line.extend(&word);
                    break;
                }
                if line.is_empty() {
                    // A word longer than a line is cut.
                    let rest = word.split_off(WIDTH);
                    line.extend(&word);
                    word = rest;
                }
                lines.push(Vec::new());
            }
        }
        for (index, line) in lines.iter().enumerate() {
            if index > 0 {
                out.extend(if index % HEIGHT == 0 {
                    [PAGE_END, LINE_END].as_slice()
                } else {
                    &[LINE_END]
                });
            }
            out.extend(line);
        }
        out.extend([PAGE_END, LINE_END]);
    }
    // The last page's end is the caller's.
    out.truncate(out.len().saturating_sub(2));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[derive(Default, Clone, PartialEq)]
    struct Memory(BTreeMap<u32, u8>);

    impl Bus for Memory {
        fn read(&self, address: u32) -> u8 {
            self.0.get(&address).copied().unwrap_or(0)
        }

        fn write(&mut self, address: u32, value: u8) {
            self.0.insert(address, value);
        }
    }

    const BRUTE: u8 = 105;
    const BEAST: u8 = 106;
    const SKIPPER: u8 = 107;

    #[test]
    fn a_change_notes_the_form_it_leaves_and_a_battle_start_forgets_the_notes() {
        use ssd_mod::pose::{LEFT_FORMS, left_forms};
        let mut memory = Memory::default();
        battle_start(&mut memory);
        assert!(memory == Memory::default(), "a battle with no change writes nothing");
        note_left(&mut memory, 0, BRUTE, BEAST);
        note_left(&mut memory, 2, SKIPPER, BRUTE);
        let read = |memory: &Memory| {
            left_forms(&std::array::from_fn::<_, { ssd_mod::pose::LEFT_LEN }, _>(|k| {
                memory.read(LEFT_FORMS + k as u32)
            }))
        };
        assert_eq!(read(&memory)[..3], [Some((BEAST, BRUTE)), None, Some((BRUTE, SKIPPER))]);
        // A second change of one slot keeps the form it has just left.
        note_left(&mut memory, 0, BEAST, SKIPPER);
        assert_eq!(read(&memory)[0], Some((SKIPPER, BEAST)));
        battle_start(&mut memory);
        assert_eq!(read(&memory), [None; 5]);
    }

    impl Memory {
        fn put(&mut self, address: u32, bytes: &[u8]) {
            for (k, &byte) in bytes.iter().enumerate() {
                self.write(address + k as u32, byte);
            }
        }

        /// A directory of the packs' items, as the image has it.
        fn directory(&mut self, items: &[(Family, u16, &[u8])]) {
            let bus =
                |address: u32| [address as u8, (address >> 8) as u8, (address >> 16) as u8, 0];
            let mut families: Vec<Family> = items.iter().map(|item| item.0).collect();
            families.sort_unstable();
            families.dedup();
            self.put(0x20_8000, b"SSDP");
            self.put(0x20_8004, &[1, families.len() as u8, 0, 0]);
            let (mut array, mut data) = (0x20_8100_u32, 0x20_8400_u32);
            for (index, &family) in families.iter().enumerate() {
                let mut of: Vec<_> = items.iter().filter(|item| item.0 == family).collect();
                of.sort_unstable_by_key(|item| item.1);
                let descriptor = 0x20_8008 + 8 * index as u32;
                self.put(descriptor, &[family as u8, 0, of.len() as u8, 0]);
                self.put(descriptor + 4, &bus(array));
                for (_, id, bytes) in of {
                    self.put(array, &id.to_le_bytes());
                    self.put(array + 2, &bus(data));
                    self.put(data, bytes);
                    array += 6;
                    data += bytes.len() as u32;
                }
            }
        }
    }

    /// Side B holds the enemy of slot 1, `unit`, at `hp` of `maximum`; Brute becomes Beast at 50 percent, Skipper at the
    /// end of its HP unless a blow skips it.
    fn battle(unit: u8, hp: u16, maximum: u16) -> Memory {
        let mut memory = Memory::default();
        memory.directory(&[
            (Family::UnitForm, u16::from(BRUTE), &[BEAST, 50, 0, 0, 0]),
            (Family::UnitForm, u16::from(SKIPPER), &[BEAST, 0, FORM_SKIPPABLE, 0, 0]),
        ]);
        memory.put(SIDE_B, &[0xC0, unit]);
        memory.put(SIDE_B + HP, &hp.to_le_bytes());
        memory.put(SIDE_B + MAX_HP, &maximum.to_le_bytes());
        memory.put(ENEMY_OFFSET, &[0x20, 0]);
        memory
    }

    #[test]
    fn the_floor_is_a_share_of_the_maximum_rounded_down() {
        assert_eq!([0, 1, 50, 99].map(|percent| floor(1000, percent)), [0, 10, 500, 990]);
        assert_eq!([0, 1, 99].map(|percent| floor(65_535, percent)), [0, 655, 64_879]);
        assert_eq!(floor(65_535, 200), 64_879, "never past 99");
        assert_eq!([1, 50].map(|percent| floor(1, percent)), [0, 0]);
        assert_eq!(floor(0, 50), 0);
    }

    #[test]
    fn a_hit_to_the_floor_or_under_it_marks_the_change_and_leaves_the_enemy_standing() {
        let mut memory = battle(BRUTE, 501, 1000);
        assert!(!hit(&mut memory, SIDE_B, false), "above the floor");
        assert_eq!(pending(&memory), None);
        let mut memory = battle(BRUTE, 500, 1000);
        assert!(hit(&mut memory, SIDE_B, false), "at the floor");
        assert_eq!(pending(&memory), Some((1, BEAST)));
        assert_eq!(word(&memory, SIDE_B + HP), 500, "the HP the hit left");
        // A blow to 0 from above the floor: the form never falls while it has a next one.
        let mut memory = battle(BRUTE, 0, 1000);
        assert!(hit(&mut memory, SIDE_B, true));
        assert_eq!((word(&memory, SIDE_B + HP), pending(&memory)), (1, Some((1, BEAST))));
        // A second hit of the same attack keeps it standing.
        assert!(hit(&mut memory, SIDE_B, true));
        assert_eq!(word(&memory, SIDE_B + HP), 1);
    }

    #[test]
    fn a_skippable_form_falls_to_a_blow_that_takes_it_to_0_and_changes_at_its_floor() {
        let mut memory = battle(SKIPPER, 0, 1000);
        assert!(!hit(&mut memory, SIDE_B, true), "it falls");
        assert_eq!(pending(&memory), None);
        // Its floor is 0: only the end of its HP would reach it, and that is a fall.
        let mut memory = battle(SKIPPER, 1, 1000);
        assert!(!hit(&mut memory, SIDE_B, false));
    }

    #[test]
    fn a_unit_without_a_next_form_a_party_member_and_a_protected_side_are_left_alone() {
        for (unit, target, protection) in
            [(4, SIDE_B, 0), (BRUTE, 0x7E_1400, 0), (BRUTE, SIDE_B, 2), (BRUTE, SIDE_B, 3)]
        {
            let mut memory = battle(unit, 0, 1000);
            memory.put(PROTECTION, &[protection]);
            let before = memory.clone();
            assert!(!hit(&mut memory, target, true), "unit {unit}, protection {protection}");
            assert!(memory == before);
        }
        // With no pack, nothing at all, even over random bytes.
        let mut memory = Memory::default();
        memory.put(SIDE_B, &[0xC0, BRUTE]);
        memory.put(at(PENDING), &[2, BEAST, 2 ^ BEAST ^ CHECK_KEY, 1, 2, 3]);
        let before = memory.clone();
        assert!(!hit(&mut memory, SIDE_B, true));
        forget(&mut memory);
        battle_start(&mut memory);
        assert!(memory == before, "no write");
        assert_eq!(left_behind(|address| memory.read(address)), (0, 0, 0), "no count read");
        // A pack without a next form is the same.
        memory.directory(&[(Family::UnitRules, u16::from(BRUTE), &[4, 0xFF, 0, 8])]);
        let before = memory.clone();
        forget(&mut memory);
        battle_start(&mut memory);
        assert!(memory == before);
        assert_eq!(left_behind(|address| memory.read(address)), (0, 0, 0));
    }

    #[test]
    fn a_mark_is_valid_only_with_its_check_and_is_forgotten() {
        let mut memory = battle(BRUTE, 0, 1000);
        memory.put(at(PENDING), &[2, BEAST, 0]);
        assert_eq!(pending(&memory), None, "random bytes");
        mark(&mut memory, 4, BEAST);
        assert_eq!(pending(&memory), Some((4, BEAST)));
        forget(&mut memory);
        assert_eq!(pending(&memory), None);
        memory.put(at(LEFT), &[2, 90, 4]);
        assert_eq!(left_behind(|address| memory.read(address)), (2, 90, 4));
        battle_start(&mut memory);
        assert_eq!(left_behind(|address| memory.read(address)), (0, 0, 0));
        assert!((0..BYTES).all(|k| memory.read(at(PENDING + k)) == 0));
    }

    #[test]
    fn the_rule_reads_its_item() {
        let mut memory = Memory::default();
        memory.directory(&[(
            Family::UnitForm,
            u16::from(BRUTE),
            &[BEAST, 30, FORM_LINE | FORM_SKIPPABLE, 0x90, 0x01],
        )]);
        assert_eq!(
            form(&memory, BRUTE),
            Some(Form { next: BEAST, floor: 30, skippable: true, line: Some(400) })
        );
        assert_eq!(form(&memory, BEAST), None);
    }

    /// Text as tiles: a space is `01`, `|` a line end, `#` a page end, other characters as the letters.
    fn tiles(text: &str) -> Vec<u8> {
        let mut out = Vec::new();
        for ch in text.chars() {
            match ch {
                ' ' => out.push(SPACE),
                '|' => out.push(LINE_END),
                '#' => out.extend([PAGE_END, LINE_END]),
                other => out.push(other as u8),
            }
        }
        out
    }

    #[test]
    fn a_line_is_laid_out_in_lines_of_the_battle_window_and_pages_of_three() {
        // A dialogue page: the portrait, two lines of 20 cells, the end.
        let mut string = vec![PORTRAIT, 5];
        string.extend(tiles("aaaa bbbb cccc dddd| eeee ffff gggg"));
        string.extend([LINE_END, LINE_END]);
        assert_eq!(lay_out(&string), tiles("aaaa bbbb cccc|dddd eeee ffff|gggg"));
        // Four lines make two pages; a page of the string starts a page.
        let string = tiles("aaaaaaaaaaaaaaaa b c d e f g h i j k l m n o#zz||");
        let laid = lay_out(&string);
        assert_eq!(laid, tiles("aaaaaaaaaaaaaaaa|b c d e f g h i j|k l m n o#zz"));
        // A word longer than a line is cut; the slots and a close are not read.
        let mut string = tiles("abcdefghijklmnopqrstu x");
        string.extend([0xFB, CLOSE, b'y']);
        assert_eq!(lay_out(&string), tiles("abcdefghijklmnopq|rstu x"));
        // Nothing past the window.
        for line in lay_out(&tiles(&"word ".repeat(30))).split(|&b| b == LINE_END || b == PAGE_END)
        {
            assert!(line.len() <= WIDTH, "{line:?}");
        }
    }

    #[test]
    fn the_hits_message_gets_the_line_and_the_transformation_on_pages_of_their_own() {
        let mut hit = vec![0xFA];
        hit.extend(tiles(" took|"));
        hit.extend([0xF8]);
        hit.extend(tiles(" damage!"));
        hit.extend([CLOSE, 0, 0]);
        let mut transforming = vec![0xFB];
        transforming.extend(tiles(" is|transforming"));
        transforming.extend([CLOSE, 1, 2]);
        let line = tiles("Not yet!||");
        let out = combine(&hit, Some(&line), &transforming, 0xFA).unwrap();
        let mut expected = hit[..hit.len() - 3].to_vec();
        expected.extend(tiles("#Not yet!#"));
        expected.push(0xFA);
        expected.extend(tiles(" is|transforming"));
        expected.extend([CLOSE, 1, 2]);
        assert_eq!(out, expected);
        let out = combine(&hit, None, &transforming, 0xFB).unwrap();
        assert_eq!(out.len(), expected.len() - 10, "no line: one page less");
        // A line too long for the scratch is left out.
        let long = tiles(&"a".repeat(200));
        assert_eq!(combine(&hit, Some(&long), &transforming, 0xFA).unwrap().len(), out.len());
        assert_eq!(combine(&[], None, &transforming, 0xFA), None);
    }
}
