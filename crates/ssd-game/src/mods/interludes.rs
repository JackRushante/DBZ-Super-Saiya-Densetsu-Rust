//! Interludes: a pack's scene played inside a story battle, and the battle taken up again where it stopped
//! (`docs/mods/scenes.md`, "Interludes"). `battle.interlude <scene>, <trigger>, <a>, <b>` (`$59`) stands with the objectives
//! before `battle.lose`, `battle.with.lose` or `trial`; the scene plays once, when its trigger first holds. Every hook here
//! declines without the marker of [`STATE`], which only that command writes, so a battle without interludes is the
//! original's.
//!
//! **The pause.** The battle is a state machine run once a frame (`05:8336` jumps through the table at `05:834E`, indexed by
//! `battle_phase`). While an interlude plays, the hook at [`DISPATCH_KEY`] runs a frame of the scene instead and returns
//! (the `RTL` at `05:844D`): the phase, its state, the round, the turn order, the cards, the records and the side records
//! stay as they are, and the message engine, the figures and the screen go on. When the scene is over the dispatch runs the
//! phase it held.
//!
//! **The triggers.** An HP trigger (`enemy`, `enemies`, `fighter`) is tested at the end of an attack (`story_battle`'s hook
//! at `05:9FA8`, after `battle.until` and a change of form), with the share's arithmetic of `battle.until`: the HP at or
//! under `percent` of the maximum, with some HP left. A hit that would knock out the enemy of an `enemy` trigger, or the
//! fighter of a `fighter` trigger, before its scene has played leaves it 1 HP (the hit step's hook at `05:A46E`). `round`
//! counts the ends of the rounds (`05:855D`). A move (`move`, `move_instead`) is tested by the dispatch itself in phase 3,
//! when the message that names the move is over and the damage is about to be computed: the party's fighter of the side
//! record A (`+1C`) uses the attack (`+12`). `move` plays the scene and then the move; `move_instead` plays it in place of
//! the move, whose turn then ends as a move that does nothing ends (`05:9C57`: the KI is paid, the next fighter acts).
//! A trigger that holds makes its scene due, and a due scene starts at the same point of the next action (see [`ready`]):
//! the screen of the actions stands there with both fighters on it, and the round's end has gone by.
//!
//! **The scene.** It is read from the script of its id (`Family::Script`) and run here, a command at a time: `text` shows
//! the message's pages in the battle's window, one page a message, each laid out again for the window (17 cells, 3 lines;
//! the portrait left out) and given to the engine as battle message 61, whose string pointer [`redirect`] sends to the
//! page; the message is the battle's own (`05:93A9`), and the scene waits until it is closed. `wait`, `setflag`,
//! `clrflag`, `flagx.set`, `flagx.clear`, `still`, `still.off` and `theme` are the scene's; `battle.form` is `unit_form`'s; and
//! `battle.hp`, `battle.ki` (the share of the maximum, written to the record and to the side record that holds it) and
//! `battle.end` (the battle ends there, as won or as lost, through the objectives' road) change the battle. At its `end`
//! a still on screen fades out before the battle goes on. A theme given by the scene holds for the rest of the battle; with
//! none the battle's own goes on.
//!
//! The state is in upper work RAM beside the battle in progress (`story_battle`, `$7F:F980`): [`STATE`], 45 bytes. A save
//! state made inside an interlude holds it; no save does (a battle has no save).

use super::scene_ext::{self, Bus, Cpu};
use super::state::{ENEMY_SLOTS, PARTY_SLOTS, enemy_record, party_record, side_record};
use super::{stills, story_battle, unit_form};
use ssd_mod::Family;
use ssd_mod::scene::interludes::{
    ENEMIES, ENEMY, FIGHTER, MAX_INTERLUDES, MOVE, MOVE_INSTEAD, ROUND,
};
use ssd_oracle::{Ctx, ReturnKind};

/// The scene command that declares an interlude, and the three that change the battle.
pub(super) const DECLARE: u8 = 0x59;
pub(super) const SET_HP: u8 = 0x5A;
pub(super) const SET_KI: u8 = 0x5B;
pub(super) const END_BATTLE: u8 = 0x5C;

/// `05:8336`: the battle's state machine, run once a frame.
pub(super) const DISPATCH_KEY: u32 = 0x05_8336;
/// An `RTL` of the battle's phases: the frame of the machine is over.
const PHASE_RETURN: u32 = 0x05_844D;
/// `05:9C57`: the end of a turn whose move does nothing more (the KI is paid, the records go back, the next one acts).
const TURN_END: u32 = 0x05_9C57;
/// `05:93A9`: the battle's message (`Y` the string of table 1): the window cleared, the names, the engine started.
const BATTLE_MESSAGE: u32 = 0x05_93A9;
/// The battle string the pages are given as (the original's "{name:1} is transforming…").
const PAGE_STRING: u16 = 61;
/// The battle's strings (table 1): their word pointers in bank 7.
const BATTLE_STRINGS: u32 = 0x07_8F82;

/// `battle_phase` and the phase of an action's damage; the move's id of the original's own tests (`$B7`).
const PHASE: u32 = 0x7E_00AB;
/// `game_mode`: an interlude starts on the battle's screens, the first (2) and the one of the actions (4), not on a
/// knockback (`$0C`).
const GAME_MODE: u32 = 0x7E_0024;
const BATTLE_SCREEN: u8 = 0x02;
const ACTION_SCREEN: u8 = 0x04;
const DAMAGE_PHASE: u8 = 3;
const ANIMATION_ID: u32 = 0x7E_00B7;
/// From this animation id on, phase 3 waits for its countdown (`$0726`) rather than for the message.
const SPECIAL_ANIMATION: u8 = 0x20;
/// `message_state` (bit 7: a message is up), the countdown of a battle message, the string of the battle's list.
const MESSAGE_STATE: u32 = 0x7E_071B;
const TIMER: u32 = 0x7E_0726;
/// The state of a battle message that counts its time down (`01:CF11`): a negative count holds it up.
const COUNTING: u8 = 0x06;
const HELD_UP: u16 = 0xFFFF;
/// `joy1_new_low`: bit 7, A pressed this frame.
const PRESSED: u32 = 0x7E_0047;
const A_BUTTON: u8 = 0x80;
const LIST_STRING: u32 = 0x7E_14E4;
const MESSAGE_TABLE: u32 = 0x7E_0733;
const MESSAGE_STRING: u32 = 0x7E_0723;
const BATTLE_TABLE: u8 = 1;
/// `active_side`: bit 0 the enemy acts, bit 1 a counter-attack.
const ACTIVE_SIDE: u32 = 0x7E_14C2;
/// The enemy slot of the side record B (`battle_enemy_offset`) and the party slot of the side record A.
const ENEMY_OFFSET: u32 = 0x7E_14C5;
const PARTY_OFFSET: u32 = 0x7E_14C3;
/// The story flags.
const STORY_FLAGS: u32 = 0x7E_0170;

/// A record's flags (bit 6: it stands; bit 7: in use), HP, KI and their maxima, its command and character.
const FLAGS: u32 = 0x00;
const HP: u32 = 0x03;
const KI: u32 = 0x05;
/// (the maximum KI follows the KI as the maximum HP follows the HP)
const MAX_HP: u32 = 0x0A;
const COMMAND: u32 = 0x12;
const CHARACTER: u32 = 0x1C;
const RECORD: u32 = 0x20;
const STANDING: u8 = 0x40;
const IN_USE: u8 = 0x80;

/// The interludes of the battle in progress: the marker, then the bytes below.
pub(super) const STATE: u32 = 0x7F_F990;
const MARKER: [u8; 4] = *b"SSDb";
/// The rounds over, the entries due (a bit each) and those played.
const ROUNDS: u32 = STATE + 4;
const DUE: u32 = STATE + 5;
const PLAYED: u32 = STATE + 6;
/// The entries: the scene, the trigger and its two numbers (scene 0: none).
const ENTRIES: u32 = STATE + 7;
const ENTRY: u32 = 4;
/// The entry playing plus one (0: none), its script offset, the frames to wait, the step and the page of a text.
const ACTIVE: u32 = ENTRIES + ENTRY * MAX_INTERLUDES as u32;
const OFFSET: u32 = ACTIVE + 1;
const WAIT: u32 = ACTIVE + 3;
const STEP: u32 = ACTIVE + 4;
const PAGE: u32 = ACTIVE + 5;
/// The page shown, for [`redirect`].
const SHOWN: u32 = ACTIVE + 6;
/// The battle's countdown and string when the scene started, given back at its end.
const SAVED_TIMER: u32 = ACTIVE + 7;
const SAVED_STRING: u32 = ACTIVE + 9;
/// How the battle ends (0: it goes on, 1 won, 2 lost), and the theme the scene gave (a flag, then the theme).
const ENDING: u32 = ACTIVE + 11;
const THEME_SET: u32 = ACTIVE + 12;
const THEME: u32 = ACTIVE + 13;
/// The bytes of the state.
pub(super) const LEN: u32 = THEME + 1 - STATE;

/// The steps of the scene: commands, the pages of a text, the end (a still fading out).
const COMMANDS: u8 = 0;
const TEXT: u8 = 1;
const CLOSING: u8 = 2;

/// The scene's commands that this runner reads (`ssd_mod::interlude::COMMANDS`; any other, `end` among them, ends it).
const TEXT_COMMAND: u8 = 0x05;
const SETFLAG: u8 = 0x0C;
const CLRFLAG: u8 = 0x0D;
const WAIT_COMMAND: u8 = 0x10;
const FLAGX_SET: u8 = 0x33;
const FLAGX_CLEAR: u8 = 0x34;
const STILL: u8 = 0x44;
const STILL_OFF: u8 = 0x45;
const THEME_COMMAND: u8 = 0x4C;
/// The commands run in one frame at most (a scene with no wait never holds the battle for long).
const COMMANDS_A_FRAME: u32 = 32;

/// The end of a battle `battle.end` gives.
const WON: u8 = 1;
const LOST: u8 = 2;
/// The codes of a battle string: a line end, a page end, the close.
const LINE_END: u8 = 0xFF;
const PAGE_END: u8 = 0xFE;
const CLOSE: u8 = 0xFD;

fn word(bus: &impl Bus, at: u32) -> u16 {
    u16::from_le_bytes([bus.read(at), bus.read(at + 1)])
}

fn store(bus: &mut impl Bus, at: u32, value: u16) {
    let [low, high] = value.to_le_bytes();
    bus.write(at, low);
    bus.write(at + 1, high);
}

/// Whether the marker is in place: interludes were declared.
fn marked(bus: &impl Bus) -> bool {
    MARKER.iter().enumerate().all(|(k, &byte)| bus.read(STATE + k as u32) == byte)
}

/// Whether the interludes hold: declared, for the story battle in progress.
fn live(bus: &impl Bus) -> bool {
    marked(bus) && story_battle::is_story(bus)
}

/// Forgets the interludes (a new battle's objectives, the battle's end, the boot).
pub(super) fn forget(bus: &mut impl Bus) {
    if marked(bus) {
        for k in 0..MARKER.len() as u32 {
            bus.write(STATE + k, 0);
        }
    }
}

/// An entry: the scene, the trigger, its two numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Entry {
    scene: u8,
    trigger: u8,
    a: u8,
    b: u8,
}

fn entry(bus: &impl Bus, index: u32) -> Option<Entry> {
    let at = ENTRIES + ENTRY * index;
    let scene = bus.read(at);
    (scene != 0).then(|| Entry {
        scene,
        trigger: bus.read(at + 1),
        a: bus.read(at + 2),
        b: bus.read(at + 3),
    })
}

/// The entries still to play, with their index.
fn waiting(bus: &impl Bus) -> impl Iterator<Item = (u32, Entry)> + '_ {
    let done = bus.read(PLAYED) | bus.read(DUE);
    (0..MAX_INTERLUDES as u32)
        .filter(move |&index| done & (1 << index) == 0)
        .filter_map(|index| entry(bus, index).map(|entry| (index, entry)))
}

fn set_bit(bus: &mut impl Bus, at: u32, index: u32) {
    let bits = bus.read(at) | 1 << index;
    bus.write(at, bits);
}

/// `battle.interlude <scene>, <trigger>, <a>, <b>` (`$59`): an entry for the next story battle. The offset moves past the
/// operands. Beyond the most a battle takes, the entry is left out.
pub(super) fn declare(bus: &mut impl Bus, pointer: u32, at: u16) {
    let [scene, trigger] = scene_ext::operand(bus, pointer, at).to_le_bytes();
    let [a, b] = scene_ext::operand(bus, pointer, at + 2).to_le_bytes();
    scene_ext::set_offset(bus, at + 4);
    // The objectives of the next battle: a state left from a battle before is forgotten with them.
    story_battle::pending(bus);
    if !marked(bus) {
        for k in 0..LEN {
            bus.write(STATE + k, 0);
        }
        for (k, &byte) in MARKER.iter().enumerate() {
            bus.write(STATE + k as u32, byte);
        }
    }
    let Some(free) = (0..MAX_INTERLUDES as u32).find(|&index| entry(bus, index).is_none()) else {
        return;
    };
    let at = ENTRIES + ENTRY * free;
    for (k, byte) in [scene, trigger, a, b].into_iter().enumerate() {
        bus.write(at + k as u32, byte);
    }
}

/// Whether `hp` is at or under `percent` of `maximum`, with some HP left: the share of `battle.until`.
#[must_use]
fn at_or_under(hp: u32, maximum: u32, percent: u8) -> bool {
    hp > 0 && hp * 100 <= maximum * u32::from(percent)
}

/// The party slot of `character`, among the records in use.
fn party_slot(bus: &impl Bus, character: u8) -> Option<u32> {
    (0..PARTY_SLOTS).find(|&slot| {
        let record = party_record(slot);
        bus.read(record + FLAGS) & IN_USE != 0 && bus.read(record + CHARACTER) == character
    })
}

/// Whether the HP trigger of `entry` holds.
fn hp_holds(bus: &impl Bus, entry: Entry) -> bool {
    let standing = |record: u32| bus.read(record + FLAGS) & STANDING != 0;
    let share = |record: u32| {
        standing(record)
            && at_or_under(
                u32::from(word(bus, record + HP)),
                u32::from(word(bus, record + MAX_HP)),
                entry.a,
            )
    };
    match entry.trigger {
        ENEMY => u32::from(entry.b) < ENEMY_SLOTS && share(enemy_record(u32::from(entry.b))),
        ENEMIES => {
            let (mut hp, mut maxima) = (0, 0);
            for slot in 0..ENEMY_SLOTS {
                let record = enemy_record(slot);
                if standing(record) {
                    hp += u32::from(word(bus, record + HP));
                }
                maxima += u32::from(word(bus, record + MAX_HP));
            }
            at_or_under(hp, maxima, entry.a)
        }
        FIGHTER => party_slot(bus, entry.b).is_some_and(|slot| share(party_record(slot))),
        _ => false,
    }
}

/// An attack is over and the battle goes on: the HP triggers that hold are due.
pub(super) fn attack_end(bus: &mut impl Bus) {
    if !live(bus) {
        return;
    }
    let due: Vec<u32> =
        waiting(bus).filter(|&(_, entry)| hp_holds(bus, entry)).map(|(index, _)| index).collect();
    for index in due {
        set_bit(bus, DUE, index);
    }
}

/// A round is over: the round triggers of this round are due.
pub(super) fn round_over(bus: &mut impl Bus) {
    if !live(bus) {
        return;
    }
    let rounds = bus.read(ROUNDS).saturating_add(1);
    bus.write(ROUNDS, rounds);
    let due: Vec<u32> = waiting(bus)
        .filter(|&(_, entry)| entry.trigger == ROUND && entry.a == rounds)
        .map(|(index, _)| index)
        .collect();
    for index in due {
        set_bit(bus, DUE, index);
    }
}

/// The hit on the record `target` has been taken off its HP (`lethal`: to 0 or below). Whether the fighter stays standing
/// with 1 HP: the enemy of an `enemy` trigger, or the party's fighter of a `fighter` trigger, whose scene is still to play.
pub(super) fn hit(bus: &mut impl Bus, target: u32, lethal: bool) -> bool {
    if !lethal || !live(bus) {
        return false;
    }
    let enemy = target == side_record(true);
    let who = if enemy {
        (word(bus, ENEMY_OFFSET) / RECORD as u16) as u8
    } else if target == side_record(false) {
        bus.read(target + CHARACTER)
    } else {
        return false;
    };
    let trigger = if enemy { ENEMY } else { FIGHTER };
    let unplayed = bus.read(PLAYED);
    let held = (0..MAX_INTERLUDES as u32).any(|index| {
        unplayed & (1 << index) == 0
            && entry(bus, index).is_some_and(|entry| entry.trigger == trigger && entry.b == who)
    });
    if held {
        store(bus, target + HP, 1);
    }
    held
}

/// Whether the battle stands where an interlude starts: phase 3, its action named and its message over (or a special
/// move's countdown), the damage about to be computed, on the screen of the actions with the fighter on it.
fn ready(bus: &impl Bus) -> bool {
    if bus.read(PHASE) != DAMAGE_PHASE
        || !matches!(bus.read(GAME_MODE) & 0x7F, BATTLE_SCREEN | ACTION_SCREEN)
    {
        return false;
    }
    if bus.read(ANIMATION_ID) < SPECIAL_ANIMATION {
        bus.read(MESSAGE_STATE) == 0
    } else {
        matches!(word(bus, TIMER), 0xFFFF | 1)
    }
}

/// The entry of the party's move about to be computed, when one waits for it.
fn move_due(bus: &impl Bus) -> Option<u32> {
    if bus.read(ACTIVE_SIDE) & 0x03 != 0 {
        return None;
    }
    let user = side_record(false);
    let (character, attack) = (bus.read(user + CHARACTER), bus.read(user + COMMAND));
    waiting(bus)
        .find(|&(_, entry)| {
            matches!(entry.trigger, MOVE | MOVE_INSTEAD)
                && entry.a == character
                && entry.b == attack
        })
        .map(|(index, _)| index)
}

/// The script of `scene`, `None` when the image has none.
fn script(bus: &impl Bus, scene: u8) -> Option<u32> {
    ssd_mod::find(|address| bus.read(address), Family::Script, u16::from(scene))
}

/// Starts the scene of entry `index`: it is played, the battle's countdown and string are kept.
fn start(bus: &mut impl Bus, index: u32) {
    set_bit(bus, PLAYED, index);
    let bits = bus.read(DUE) & !(1 << index);
    bus.write(DUE, bits);
    bus.write(ACTIVE, index as u8 + 1);
    store(bus, OFFSET, 0);
    for at in [WAIT, STEP, PAGE, SHOWN, ENDING] {
        bus.write(at, 0);
    }
    let (timer, string) = (word(bus, TIMER), word(bus, LIST_STRING));
    store(bus, SAVED_TIMER, timer);
    store(bus, SAVED_STRING, string);
    // A message the battle holds up (a special move's name while it is computed) is closed for the scene's own.
    if bus.read(MESSAGE_STATE) & 0x0F == COUNTING && timer & 0x8000 != 0 {
        bus.write(MESSAGE_STATE, 0);
    }
}

/// The entry playing, with its script; `None` when none plays (or its scene is not in the image).
fn playing(bus: &impl Bus) -> Option<(Entry, u32)> {
    let active = bus.read(ACTIVE);
    let entry = entry(bus, u32::from(active).checked_sub(1)?)?;
    Some((entry, script(bus, entry.scene)?))
}

/// What a frame of the scene leaves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Frame {
    /// The scene goes on: the battle waits.
    Waits,
    /// The scene is over.
    Over,
}

/// The pages of pack message `number`, each a battle string of its own: the lines of each string laid out for the battle's
/// window, a page at a time, closed as the battle's strings are.
fn pages(ctx: &Ctx<'_>, number: u16) -> Vec<Vec<u8>> {
    let read = |address: u32| ctx.peek8(address);
    let Some(list) = ssd_mod::find(read, Family::Message, number) else { return Vec::new() };
    let close = {
        let pointer =
            0x07_0000 | u32::from(ctx.peek16(BATTLE_STRINGS + 2 * u32::from(PAGE_STRING)));
        let string = super::wrap::read_string(|k| ctx.peek8(pointer + k));
        string
            .iter()
            .position(|&byte| byte == CLOSE)
            .map_or_else(|| vec![LINE_END, LINE_END], |end| string[end..].to_vec())
    };
    let mut family = Family::String2;
    let mut pages = Vec::new();
    for k in 0..64_u32 {
        let value = u16::from_le_bytes([read(list + 2 * k), read(list + 2 * k + 1)]);
        match value {
            0xF000..=0xFFFF => break,
            0xD002 => family = Family::String2,
            0xD003 => family = Family::String3,
            0xD000..=0xEFFF => {}
            string => {
                let Some(at) = ssd_mod::find(read, family, string) else { continue };
                let laid = unit_form::lay_out(&super::wrap::read_string(|k| ctx.peek8(at + k)));
                for page in laid.split(|&byte| byte == PAGE_END) {
                    let page: Vec<u8> = page.strip_prefix(&[LINE_END]).unwrap_or(page).to_vec();
                    if !page.is_empty() {
                        pages.push(page.into_iter().chain(close.iter().copied()).collect());
                    }
                }
            }
        }
    }
    pages
}

/// Shows the next page of the text in progress as a battle message; whether there was one.
fn show_page(ctx: &mut Ctx<'_>, script: u32) -> bool {
    let bus = Cpu(&mut *ctx);
    let number = scene_ext::operand(&bus, script, word(&bus, OFFSET).wrapping_sub(2));
    let page = bus.read(PAGE);
    if usize::from(page) >= pages(ctx, number).len() {
        return false;
    }
    let mut bus = Cpu(&mut *ctx);
    bus.write(PAGE, page + 1);
    bus.write(SHOWN, page);
    let registers = ctx.registers();
    ctx.set_m8(true);
    ctx.set_x8(false);
    ctx.set_y(PAGE_STRING);
    let _ = ctx.call_original(BATTLE_MESSAGE, ReturnKind::Rtl);
    ctx.set_registers(registers);
    // The page stays up until the player's A, as the scene's lines do ([`frame`]).
    ctx.write16(TIMER, HELD_UP);
    true
}

/// The record of `who` on `side` (0 an enemy slot, 1 a party character) and the side record that holds a copy of it now.
fn fighter(bus: &impl Bus, side: u8, who: u8) -> Option<(u32, Option<u32>)> {
    if side == 0 {
        let slot = u32::from(who);
        let held = u32::from(word(bus, ENEMY_OFFSET)) == slot * RECORD;
        (slot < ENEMY_SLOTS).then(|| (enemy_record(slot), held.then(|| side_record(true))))
    } else {
        let slot = party_slot(bus, who)?;
        let held = u32::from(word(bus, PARTY_OFFSET)) == slot * RECORD;
        Some((party_record(slot), held.then(|| side_record(false))))
    }
}

/// `battle.hp` and `battle.ki`: the HP (at least 1) or the KI of a fighter who stands, to `percent` of its maximum.
fn set_share(bus: &mut impl Bus, field: u32, side: u8, who: u8, percent: u8) {
    let Some((record, held)) = fighter(bus, side, who) else { return };
    if bus.read(record + FLAGS) & STANDING == 0 {
        return;
    }
    let maximum = u32::from(word(bus, record + field + (MAX_HP - HP)));
    let mut value = (maximum * u32::from(percent.min(100)) / 100) as u16;
    if field == HP {
        value = value.max(1);
    }
    store(bus, record + field, value);
    if let Some(side) = held {
        store(bus, side + field, value);
    }
}

/// A frame of the scene playing (see the module documentation).
fn frame(ctx: &mut Ctx<'_>) -> Frame {
    let mut bus = Cpu(&mut *ctx);
    stills::tick(&mut bus);
    let Some((_, script)) = playing(&bus) else { return Frame::Over };
    let state = bus.read(MESSAGE_STATE);
    if state != 0 {
        // A page of the scene, written, goes when A is pressed: the countdown ends on the engine's next frame.
        let held = state & 0x0F == COUNTING && word(&bus, TIMER) == HELD_UP;
        if held && bus.read(STEP) == TEXT && bus.read(PRESSED) & A_BUTTON != 0 {
            store(&mut bus, TIMER, 1);
        }
        return Frame::Waits;
    }
    let wait = bus.read(WAIT);
    if wait > 0 {
        bus.write(WAIT, wait - 1);
        return Frame::Waits;
    }
    match bus.read(STEP) {
        TEXT => {
            if show_page(ctx, script) {
                return Frame::Waits;
            }
            Cpu(&mut *ctx).write(STEP, COMMANDS);
        }
        CLOSING => {
            return if stills::state(&bus).is_some() { Frame::Waits } else { Frame::Over };
        }
        _ => {}
    }
    for _ in 0..COMMANDS_A_FRAME {
        let mut bus = Cpu(&mut *ctx);
        let at = word(&bus, OFFSET);
        let code = bus.read(script + u32::from(at));
        let operand = |bus: &Cpu<'_, '_>, k: u16| scene_ext::operand(bus, script, at + 1 + k);
        let [first, second] = operand(&bus, 0).to_le_bytes();
        let length = match code {
            TEXT_COMMAND | FLAGX_SET | FLAGX_CLEAR | STILL | unit_form::COMMAND => 3,
            SETFLAG | CLRFLAG | WAIT_COMMAND | THEME_COMMAND | END_BATTLE => 2,
            SET_HP | SET_KI => 4,
            _ => 1,
        };
        store(&mut bus, OFFSET, at + length);
        match code {
            TEXT_COMMAND => {
                bus.write(STEP, TEXT);
                bus.write(PAGE, 0);
                if show_page(ctx, script) {
                    return Frame::Waits;
                }
                Cpu(&mut *ctx).write(STEP, COMMANDS);
            }
            WAIT_COMMAND => {
                bus.write(WAIT, first);
                return Frame::Waits;
            }
            SETFLAG | CLRFLAG => {
                let at = STORY_FLAGS + u32::from(first / 8);
                let mask = 1 << (first % 8);
                let byte = bus.read(at);
                bus.write(at, if code == SETFLAG { byte | mask } else { byte & !mask });
            }
            FLAGX_SET => scene_ext::set(&mut bus, u16::from_le_bytes([first, second])),
            FLAGX_CLEAR => scene_ext::clear(&mut bus, u16::from_le_bytes([first, second])),
            STILL => stills::show(&mut bus, first, second),
            STILL_OFF => stills::off(&mut bus),
            THEME_COMMAND => {
                bus.write(THEME_SET, u8::from(first != ssd_mod::music::NONE));
                bus.write(THEME, first);
            }
            unit_form::COMMAND => {
                if bus.read(enemy_record(u32::from(first)) + 1) != second {
                    unit_form::change(ctx, u32::from(first), second);
                }
            }
            SET_HP | SET_KI => {
                let third = operand(&bus, 2).to_le_bytes()[0];
                set_share(&mut bus, if code == SET_HP { HP } else { KI }, first, second, third);
            }
            END_BATTLE => {
                bus.write(ENDING, if first == 0 { WON } else { LOST });
                return close(&mut bus);
            }
            // `end`, and a command no scene inside a battle holds (the pack's check refuses it).
            _ => return close(&mut bus),
        }
    }
    Frame::Waits
}

/// The scene's end: a still on screen fades out first.
fn close(bus: &mut impl Bus) -> Frame {
    if stills::state(bus).is_none() {
        return Frame::Over;
    }
    stills::off(bus);
    bus.write(STEP, CLOSING);
    Frame::Waits
}

/// The scene is over: the battle's countdown and string are given back, and the battle ends when the scene said so.
/// Where the battle goes on.
fn finish(bus: &mut impl Bus) -> u32 {
    let active = bus.read(ACTIVE);
    bus.write(ACTIVE, 0);
    stills::clear(bus);
    let (timer, string) = (word(bus, SAVED_TIMER), word(bus, SAVED_STRING));
    store(bus, TIMER, timer);
    store(bus, LIST_STRING, string);
    let instead =
        entry(bus, u32::from(active.saturating_sub(1))).is_some_and(|e| e.trigger == MOVE_INSTEAD);
    match bus.read(ENDING) {
        WON => {
            story_battle::end_now(bus, true);
            DISPATCH_KEY
        }
        LOST => {
            story_battle::end_now(bus, false);
            DISPATCH_KEY
        }
        _ if instead => TURN_END,
        _ => DISPATCH_KEY,
    }
}

/// [`DISPATCH_KEY`]: a frame of the battle's machine, or of the interlude that holds it.
pub(super) fn dispatch_wrapper(ctx: &mut Ctx<'_>) {
    let mut bus = Cpu(&mut *ctx);
    if !live(&bus) {
        ctx.resume_at(DISPATCH_KEY);
        return;
    }
    if bus.read(ACTIVE) == 0 {
        let due = bus.read(DUE);
        let next = if ready(&bus) {
            move_due(&bus).or_else(|| (0..MAX_INTERLUDES as u32).find(|&k| due & (1 << k) != 0))
        } else {
            None
        };
        match next {
            Some(index) => start(&mut bus, index),
            None => {
                ctx.resume_at(DISPATCH_KEY);
                return;
            }
        }
    }
    let next = match frame(ctx) {
        Frame::Waits => PHASE_RETURN,
        Frame::Over => finish(&mut Cpu(&mut *ctx)),
    };
    ctx.resume_at(next);
}

/// The string pointer the engine has just stored, sent to the page of the interlude's text when the battle's window is
/// given one. Called by the string reader's hook.
pub(super) fn redirect(ctx: &mut Ctx<'_>) -> Option<u32> {
    let bus = Cpu(&mut *ctx);
    if bus.read(MESSAGE_TABLE) != BATTLE_TABLE
        || word(&bus, MESSAGE_STRING) != PAGE_STRING
        || bus.read(STEP) != TEXT
        || !live(&bus)
    {
        return None;
    }
    let (_, script) = playing(&bus)?;
    let number = scene_ext::operand(&bus, script, word(&bus, OFFSET).wrapping_sub(2));
    let shown = usize::from(bus.read(SHOWN));
    let page = pages(ctx, number).into_iter().nth(shown)?;
    Some(super::wrap::write_wrapped(ctx, page))
}

/// The theme a scene inside the battle gave, which holds for the rest of the battle: a theme's code or `OFF`.
pub(super) fn theme(bus: &impl Bus) -> Option<u8> {
    (live(bus) && bus.read(THEME_SET) != 0).then(|| bus.read(THEME))
}

/// The scene commands that change a battle, run by a scene outside one: they do nothing, past their operands.
pub(super) fn skip(bus: &mut impl Bus, code: u8, at: u16) {
    let length = match code {
        DECLARE => 4,
        SET_HP | SET_KI => 3,
        _ => 1,
    };
    scene_ext::set_offset(bus, at + length);
}

#[cfg(test)]
mod tests {
    use super::super::scene_ext::tests::Memory;
    use super::*;

    /// The script of the declarations: `pointer` 3 bytes at the scene's pointer, the offset at 1.
    const SCRIPT: u32 = 0x82_9000;
    const SCENE_POINTER: u32 = 0x7E_00A5;

    /// Declares `entries` (each `battle.interlude scene, trigger, a, b`), then the battle starts.
    fn declared(entries: &[[u8; 4]]) -> Memory {
        let mut bus = Memory::default();
        for entry in entries {
            for (k, &byte) in SCRIPT.to_le_bytes()[..3].iter().enumerate() {
                bus.write(SCENE_POINTER + k as u32, byte);
            }
            for (k, &byte) in entry.iter().enumerate() {
                bus.write(SCRIPT + 1 + k as u32, byte);
            }
            declare(&mut bus, SCRIPT, 1);
        }
        story_battle::begin_story(&mut bus);
        bus
    }

    /// A fighter's record: in use and standing, `hp` of `max` HP, 20 of 80 KI, `character`.
    fn put_record(bus: &mut Memory, record: u32, character: u8, hp: u16, max: u16) {
        bus.write(record + FLAGS, IN_USE | STANDING);
        store(bus, record + HP, hp);
        store(bus, record + MAX_HP, max);
        store(bus, record + KI, 20);
        store(bus, record + KI + (MAX_HP - HP), 80);
        bus.write(record + CHARACTER, character);
    }

    fn due(bus: &Memory) -> u8 {
        bus.read(DUE)
    }

    #[test]
    fn a_declaration_fills_the_next_entry_moves_past_its_operands_and_six_is_the_most() {
        let bus = declared(&[[90, ENEMY, 60, 0], [91, ROUND, 2, 0]]);
        assert_eq!(MARKER, [0, 1, 2, 3].map(|k| bus.read(STATE + k)));
        assert_eq!(entry(&bus, 0), Some(Entry { scene: 90, trigger: ENEMY, a: 60, b: 0 }));
        assert_eq!(entry(&bus, 1), Some(Entry { scene: 91, trigger: ROUND, a: 2, b: 0 }));
        assert_eq!(entry(&bus, 2), None);
        assert_eq!(word(&bus, 0x7E_01DC), 5, "the offset is past the four operands");
        let seven: Vec<[u8; 4]> = (90..97).map(|scene| [scene, MOVE, 0, 1]).collect();
        let bus = declared(&seven);
        let scenes: Vec<u8> =
            (0..MAX_INTERLUDES as u32).filter_map(|k| entry(&bus, k)).map(|e| e.scene).collect();
        assert_eq!(scenes, [90, 91, 92, 93, 94, 95], "the seventh is left out");
    }

    #[test]
    fn the_objectives_of_a_new_battle_forget_the_interludes_of_the_one_before() {
        let mut bus = declared(&[[90, ENEMY, 60, 0]]);
        for (k, &byte) in [91, ROUND, 1, 0].iter().enumerate() {
            bus.write(SCRIPT + 1 + k as u32, byte);
        }
        declare(&mut bus, SCRIPT, 1);
        assert_eq!(entry(&bus, 0).map(|e| e.scene), Some(91));
        assert_eq!(entry(&bus, 1), None);
    }

    #[test]
    fn the_share_is_at_or_under_the_percent_with_some_hp_left() {
        assert!(at_or_under(60, 100, 60));
        assert!(!at_or_under(61, 100, 60));
        assert!(!at_or_under(0, 100, 99), "a fighter down is no share");
        assert!(at_or_under(1, 100, 1));
        assert!(!at_or_under(2, 100, 1));
        assert!(at_or_under(64_879, 65_535, 99));
        assert!(!at_or_under(65_535, 65_535, 99));
        assert!(at_or_under(1, 65_535 * 5, 1), "five maxima together do not overflow");
    }

    #[test]
    fn an_enemy_trigger_is_due_once_its_slot_is_under_the_share_and_plays_once() {
        let mut bus = declared(&[[90, ENEMY, 60, 1]]);
        put_record(&mut bus, enemy_record(0), 0, 100, 3000);
        put_record(&mut bus, enemy_record(1), 0, 1801, 3000);
        attack_end(&mut bus);
        assert_eq!(due(&bus), 0, "1801 of 3000 is over 60%; slot 0 is not the trigger's");
        store(&mut bus, enemy_record(1) + HP, 1800);
        attack_end(&mut bus);
        assert_eq!(due(&bus), 1);
        start(&mut bus, 0);
        assert_eq!((due(&bus), bus.read(PLAYED), bus.read(ACTIVE)), (0, 1, 1));
        attack_end(&mut bus);
        assert_eq!(due(&bus), 0, "played once");
    }

    #[test]
    fn an_enemy_that_has_fallen_is_no_trigger() {
        let mut bus = declared(&[[90, ENEMY, 60, 0]]);
        put_record(&mut bus, enemy_record(0), 0, 10, 3000);
        bus.write(enemy_record(0) + FLAGS, IN_USE);
        attack_end(&mut bus);
        assert_eq!(due(&bus), 0);
    }

    #[test]
    fn the_enemies_trigger_counts_the_hp_of_those_standing_against_all_maxima() {
        let mut bus = declared(&[[90, ENEMIES, 50, 0]]);
        put_record(&mut bus, enemy_record(0), 0, 1000, 1000);
        put_record(&mut bus, enemy_record(1), 0, 1001, 3000);
        attack_end(&mut bus);
        assert_eq!(due(&bus), 0, "2001 of 4000 is over half");
        bus.write(enemy_record(0) + FLAGS, IN_USE);
        attack_end(&mut bus);
        assert_eq!(due(&bus), 1, "the one down counts no HP: 1001 of 4000");
    }

    #[test]
    fn a_fighter_trigger_finds_its_character_in_the_party() {
        let mut bus = declared(&[[90, FIGHTER, 25, 2]]);
        put_record(&mut bus, party_record(0), 0, 10, 1000);
        put_record(&mut bus, party_record(3), 2, 251, 1000);
        attack_end(&mut bus);
        assert_eq!(due(&bus), 0, "Goku is low but the trigger is Piccolo's (2), at 25.1%");
        store(&mut bus, party_record(3) + HP, 250);
        attack_end(&mut bus);
        assert_eq!(due(&bus), 1);
        let mut absent = declared(&[[90, FIGHTER, 25, 7]]);
        put_record(&mut absent, party_record(0), 0, 1, 1000);
        attack_end(&mut absent);
        assert_eq!(due(&absent), 0, "a character not in the party");
    }

    #[test]
    fn a_round_trigger_is_due_at_the_end_of_its_round_only() {
        let mut bus = declared(&[[90, ROUND, 2, 0], [91, ROUND, 255, 0]]);
        round_over(&mut bus);
        assert_eq!(due(&bus), 0);
        round_over(&mut bus);
        assert_eq!(due(&bus), 1);
        start(&mut bus, 0);
        for _ in 0..300 {
            round_over(&mut bus);
        }
        assert_eq!(bus.read(ROUNDS), 255, "the count stops at 255");
        assert_eq!((due(&bus), bus.read(PLAYED)), (2, 1), "round 255 once, round 2 not again");
    }

    #[test]
    fn a_lethal_hit_leaves_the_trigger_s_fighter_one_hp_until_its_scene_has_played() {
        let mut bus = declared(&[[90, ENEMY, 60, 1], [91, FIGHTER, 30, 2]]);
        let enemy = side_record(true);
        store(&mut bus, ENEMY_OFFSET, 0x20);
        assert!(!hit(&mut bus, enemy, false), "not lethal");
        assert!(hit(&mut bus, enemy, true));
        assert_eq!(word(&bus, enemy + HP), 1);
        store(&mut bus, ENEMY_OFFSET, 0);
        assert!(!hit(&mut bus, enemy, true), "slot 0 is no trigger's");
        let party = side_record(false);
        bus.write(party + CHARACTER, 2);
        assert!(hit(&mut bus, party, true));
        bus.write(party + CHARACTER, 0);
        assert!(!hit(&mut bus, party, true));
        store(&mut bus, ENEMY_OFFSET, 0x20);
        start(&mut bus, 0);
        assert!(!hit(&mut bus, enemy, true), "played");
    }

    #[test]
    fn nothing_is_read_or_written_without_the_marker_or_outside_a_story_battle() {
        // The work RAM at power on is noise: everything but the marker, in a story battle.
        let mut noise = Memory::default();
        let mut seed = 0x2545_F491_u32;
        for at in STATE..STATE + 0x80 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            noise.write(at, seed as u8);
        }
        noise.write(STATE, 0);
        for (k, &byte) in b"SSDl".iter().enumerate() {
            noise.write(0x7F_F980 + k as u32, byte);
        }
        story_battle::begin_story(&mut noise);
        // Interludes declared, and the battle not started.
        let mut pending = declared(&[[90, ENEMY, 60, 0], [91, ROUND, 1, 0]]);
        pending.write(0x7F_F984, 0);
        for bus in [&mut noise, &mut pending] {
            put_record(bus, enemy_record(0), 0, 1, 3000);
            store(bus, ENEMY_OFFSET, 0);
            let before = bus.0.clone();
            attack_end(bus);
            round_over(bus);
            assert!(!hit(bus, side_record(true), true));
            assert_eq!(theme(bus), None);
            assert!(bus.0 == before, "nothing written");
        }
    }

    #[test]
    fn hp_and_ki_are_set_to_a_share_of_the_maximum_in_the_record_and_the_side_record_that_holds_it()
    {
        let mut bus = declared(&[]);
        put_record(&mut bus, enemy_record(1), 0, 9000, 9000);
        store(&mut bus, ENEMY_OFFSET, 0x20);
        set_share(&mut bus, HP, 0, 1, 50);
        assert_eq!(word(&bus, enemy_record(1) + HP), 4500);
        assert_eq!(word(&bus, side_record(true) + HP), 4500, "the side record holds slot 1");
        set_share(&mut bus, HP, 0, 1, 0);
        assert_eq!(word(&bus, enemy_record(1) + HP), 1, "never down");
        set_share(&mut bus, HP, 0, 1, 200);
        assert_eq!(word(&bus, enemy_record(1) + HP), 9000, "at most the maximum");
        set_share(&mut bus, KI, 0, 1, 0);
        assert_eq!(word(&bus, enemy_record(1) + KI), 0);
        put_record(&mut bus, party_record(2), 4, 100, 1000);
        store(&mut bus, PARTY_OFFSET, 0);
        set_share(&mut bus, KI, 1, 4, 75);
        assert_eq!(word(&bus, party_record(2) + KI), 60);
        assert_eq!(word(&bus, side_record(false) + KI), 0, "the side record holds another slot");
        bus.write(party_record(2) + FLAGS, IN_USE);
        set_share(&mut bus, HP, 1, 4, 100);
        assert_eq!(word(&bus, party_record(2) + HP), 100, "a fighter down stays down");
        set_share(&mut bus, HP, 0, 5, 100);
        assert_eq!(word(&bus, enemy_record(4) + HP + RECORD), 0, "slot 5 is none");
    }

    #[test]
    fn a_move_is_due_when_the_party_s_fighter_uses_it() {
        let mut bus = declared(&[[90, ROUND, 9, 0], [91, MOVE_INSTEAD, 0, 1]]);
        let user = side_record(false);
        bus.write(user + CHARACTER, 0);
        bus.write(user + COMMAND, 0);
        assert_eq!(move_due(&bus), None, "another attack");
        bus.write(user + COMMAND, 1);
        assert_eq!(move_due(&bus), Some(1));
        bus.write(ACTIVE_SIDE, 1);
        assert_eq!(move_due(&bus), None, "the enemy acts");
        bus.write(ACTIVE_SIDE, 2);
        assert_eq!(move_due(&bus), None, "a counter-attack");
        bus.write(ACTIVE_SIDE, 0);
        start(&mut bus, 1);
        assert_eq!(move_due(&bus), None, "played");
    }

    #[test]
    fn an_interlude_starts_at_the_damage_phase_once_the_action_s_message_is_over() {
        let mut bus = declared(&[]);
        bus.write(GAME_MODE, ACTION_SCREEN);
        bus.write(PHASE, 1);
        assert!(!ready(&bus));
        bus.write(PHASE, DAMAGE_PHASE);
        assert!(ready(&bus));
        bus.write(MESSAGE_STATE, 0x86);
        assert!(!ready(&bus), "the message is up");
        bus.write(ANIMATION_ID, SPECIAL_ANIMATION);
        for (timer, ready_then) in [(0x3C, false), (1, true), (HELD_UP, true)] {
            store(&mut bus, TIMER, timer);
            assert_eq!(ready(&bus), ready_then, "a special move, countdown {timer:#x}");
        }
        bus.write(GAME_MODE, 0x0C);
        assert!(!ready(&bus), "a knockback");
    }

    #[test]
    fn the_end_gives_back_the_battle_s_countdown_and_string_and_where_it_goes_on() {
        let mut bus = declared(&[[90, ENEMY, 60, 0], [91, MOVE_INSTEAD, 0, 1]]);
        store(&mut bus, TIMER, 0x3C);
        store(&mut bus, LIST_STRING, 0x1234);
        start(&mut bus, 0);
        store(&mut bus, TIMER, HELD_UP);
        store(&mut bus, LIST_STRING, PAGE_STRING);
        assert_eq!(finish(&mut bus), DISPATCH_KEY);
        assert_eq!(
            (word(&bus, TIMER), word(&bus, LIST_STRING), bus.read(ACTIVE)),
            (0x3C, 0x1234, 0)
        );
        start(&mut bus, 1);
        assert_eq!(finish(&mut bus), TURN_END, "in place of the move");
    }

    #[test]
    fn outside_a_battle_the_commands_that_change_one_are_skipped_past_their_operands() {
        for (code, offset) in [(DECLARE, 14), (SET_HP, 13), (SET_KI, 13), (END_BATTLE, 11)] {
            let mut bus = Memory::default();
            skip(&mut bus, code, 10);
            assert_eq!(word(&bus, 0x7E_01DC), offset, "{code:#x}");
        }
    }
}
